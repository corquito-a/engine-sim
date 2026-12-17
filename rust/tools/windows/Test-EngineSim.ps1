#requires -Version 5.1
<# Bounded Windows validation/profiling. See WINDOWS-TESTING.txt beside this file. #>
[CmdletBinding()]
param(
    [string] $Root = '',
    [string] $Exe = '',
    [string] $Output = '',
    [string] $Baseline = '',
    [string] $Script = 'assets/main.mr',
    [switch] $Build,
    [switch] $TestSource,
    [switch] $NativeSync,
    [switch] $Quick,
    [switch] $Native,
    [switch] $Trace,
    [ValidateRange(10, 120)][int] $NativeSeconds = 45,
    [ValidateRange(1, 5)][int] $Repeats = 3,
    [ValidateRange(10, 180)][int] $BenchmarkFrames = 60,
    [switch] $Zip
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'Harness.Common.ps1')
if ($env:OS -ne 'Windows_NT') { throw 'Run on Windows, in Windows PowerShell 5.1 or PowerShell 7.' }
if ($Trace -and -not $Native) { throw '-Trace requires -Native (interactive desktop, elevated shell).' }
if (-not $Root) {
    if (Test-Path (Join-Path $PSScriptRoot 'assets')) { $Root = $PSScriptRoot }
    else { $Root = Join-Path $PSScriptRoot '../../..' }
}
$Root = (Resolve-Path $Root).Path
if (-not (Test-Path (Join-Path $Root 'assets/main.mr'))) { throw 'Root must contain assets/main.mr and es/.' }
if (-not $Output) { $Output = Join-Path $Root ('build/windows-test/' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + [guid]::NewGuid().ToString('N').Substring(0, 6)) }
$Output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
if (Test-Path $Output) { throw 'Output must be a new directory: results must never overwrite a baseline.' }
if ($Baseline) { $Baseline = (Resolve-Path $Baseline).Path }
New-Item -ItemType Directory $Output | Out-Null
$results = New-Object 'System.Collections.Generic.List[object]'
$failures = New-Object 'System.Collections.Generic.List[string]'
$skips = New-Object 'System.Collections.Generic.List[string]'
$artifacts = New-Object 'System.Collections.Generic.List[object]'
$audio = New-Object 'System.Collections.Generic.List[object]'
$telemetry = New-Object 'System.Collections.Generic.List[object]'
$started = Get-Date
$oldBenchRoot = $env:ENGINE_SIM_BENCH_ROOT
$oldDebug = $env:CARGO_PROFILE_RELEASE_DEBUG
$oldProfile = $env:ENGINE_SIM_NATIVE_PROFILE
$oldProfileSeconds = $env:ENGINE_SIM_PROFILE_SECONDS
# Do not inherit a caller's profiling destination for automated checks.
Remove-Item Env:ENGINE_SIM_NATIVE_PROFILE -ErrorAction SilentlyContinue
$oldCulture = [Threading.Thread]::CurrentThread.CurrentCulture
[Threading.Thread]::CurrentThread.CurrentCulture = [Globalization.CultureInfo]::InvariantCulture
$env:ENGINE_SIM_BENCH_ROOT = $Root

function Run-Case([string] $Name, [string] $Program, [string[]] $CommandArgs, [int] $Limit = 120, [switch] $Reject, [switch] $Window, [string] $Work = $Root) {
    Write-Host "[$(Get-Date -Format HH:mm:ss)] $Name (limit $Limit s)"
    try {
        $r = Invoke-CapturedProcess -Name $Name -Executable $Program -Arguments $CommandArgs -Directory $Work -OutputDirectory $Output -TimeoutSeconds $Limit -Interactive:$Window
        $results.Add($r)
        if ($Window) {
            if ($r.timedOut) { $failures.Add("$Name exceeded its observation watchdog; termination is not a successful test.") }
            elseif ($r.exitCode -ne 0) { $failures.Add("$Name exit $($r.exitCode)") }
        } elseif ($r.timedOut -or ($Reject -and $r.exitCode -eq 0) -or (-not $Reject -and $r.exitCode -ne 0)) {
            $failures.Add("$Name unexpected exit $($r.exitCode), timeout=$($r.timedOut)")
        }
        return $r
    } catch { $failures.Add("${Name}: $_"); return $null }
}
function Add-Artifact([string] $Name) {
    $path = Join-Path $Output $Name
    if (-not (Test-Path $path)) { $failures.Add("missing artifact $Name"); return }
    if ($Name.EndsWith('.ppm')) {
        try {
            $ppm = Get-PpmMetrics $path
            $w = 960; $h = 540
            if ($Name -match '^still-(\d+)x(\d+)') { $w = [int]$Matches[1]; $h = [int]$Matches[2] }
            if ($ppm.width -ne $w -or $ppm.height -ne $h) { throw 'unexpected output resolution' }
        } catch { $failures.Add("${Name}: $_") }
    }
    $artifacts.Add([pscustomobject]@{ name = $Name; bytes = (Get-Item $path).Length; sha256 = (Get-FileHash $path -Algorithm SHA256).Hash })
}

try {
    $system = [ordered]@{ utc = $started.ToUniversalTime().ToString('o'); powershell = $PSVersionTable.PSVersion.ToString()
        os = [Environment]::OSVersion.VersionString; logicalProcessors = [Environment]::ProcessorCount
        harnessSha256 = (Get-FileHash $PSCommandPath).Hash; quick = [bool]$Quick; native = [bool]$Native
        repeats = $Repeats; benchmarkFrames = $BenchmarkFrames; nativeSync = [bool]$NativeSync
        rustflags = $env:RUSTFLAGS; toolchain = $env:RUSTUP_TOOLCHAIN
        note = 'Process samples every 250 ms; CPU percent is relative to one logical core. ETW/native observation separate from CPU proxy. Collection adds overhead.' }
    foreach ($class in @('Win32_OperatingSystem', 'Win32_Processor', 'Win32_VideoController', 'Win32_SoundDevice', 'Win32_DesktopMonitor')) {
        try {
            # Deliberately omit usernames, serial numbers and machine/network identifiers.
            $system[$class] = @(Get-CimInstance $class -OperationTimeoutSec 10 | Select-Object -Property @('Caption', 'Name', 'Version', 'DriverVersion', 'NumberOfCores', 'NumberOfLogicalProcessors', 'TotalVisibleMemorySize', 'CurrentHorizontalResolution', 'CurrentVerticalResolution', 'CurrentRefreshRate'))
        } catch { $system[$class] = "unavailable: $_" }
    }
    $system | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $Output 'environment.json') -Encoding UTF8
    if (Get-Command powercfg.exe -ErrorAction SilentlyContinue) { $null = Run-Case 'power-plan' 'powercfg.exe' @('/getactivescheme') 10 }
    if ($Build -or $TestSource) {
        $null = Run-Case 'rustc-version' 'rustc.exe' @('-Vv') 15 -Work (Join-Path $Root 'rust')
        $null = Run-Case 'cargo-version' 'cargo.exe' @('-V') 15 -Work (Join-Path $Root 'rust')
    }
    if ($TestSource) {
        $null = Run-Case 'rust-tests' 'cargo.exe' @('test', '--manifest-path', (Join-Path $Root 'rust/Cargo.toml'), '--locked', '--offline', '--all-targets') 600 -Work (Join-Path $Root 'rust')
    } else { $skips.Add('Full source unit/integration tests not requested (-TestSource).') }
    if ($Build) {
        $env:CARGO_PROFILE_RELEASE_DEBUG = '1'
        $r = Run-Case 'build' 'cargo.exe' @('build', '--manifest-path', (Join-Path $Root 'rust/Cargo.toml'), '--locked', '--offline', '--release', '-p', 'engine-sim-shell', '--examples', '--bins') 600 -Work (Join-Path $Root 'rust')
        if ($null -eq $r -or $r.exitCode -ne 0 -or $r.timedOut) { throw 'Build failed; see build logs. Initialize the pinned Rust toolchain first.' }
    }
    if (-not $Exe) {
        $Exe = Join-Path $Root 'engine-sim-shell.exe'
        if (-not (Test-Path $Exe)) { $Exe = Join-Path $Root 'rust/target/release/engine-sim-shell.exe' }
    }
    $Exe = (Resolve-Path $Exe).Path
    $binary = [ordered]@{ path = $Exe; sha256 = (Get-FileHash $Exe).Hash }
    if (Test-Path (Join-Path $Root '.git')) {
        $null = Run-Case 'git-revision' 'git.exe' @('-C', $Root, 'rev-parse', 'HEAD') 10
        $null = Run-Case 'git-status' 'git.exe' @('-C', $Root, 'status', '--porcelain') 10
    }
    if (Test-Path (Join-Path $Root 'BUILD.txt')) { Copy-Item (Join-Path $Root 'BUILD.txt') (Join-Path $Output 'BUILD.txt') }
    $binary | ConvertTo-Json | Set-Content (Join-Path $Output 'binary.json') -Encoding UTF8
    $null = Run-Case 'version' $Exe @('--version') 10
    $null = Run-Case 'selftest' $Exe @('--selftest') 30
    if ((Test-Path (Join-Path $Output 'selftest.stdout.txt')) -and (Select-String -Path (Join-Path $Output 'selftest.stdout.txt') -Pattern 'FAILED|n/a' -Quiet)) {
        $failures.Add('selftest reports an unavailable/failed backend; inspect selftest.stdout.txt (sound failure can return exit 0).')
    }
    # Boundary checks deliberately avoid huge valid allocations or OS OOM testing.
    foreach ($case in @(
        @{ n = 'reject-small'; a = @('--width', '63', '--still', (Join-Path $Output 'invalid.ppm')) },
        @{ n = 'reject-overflow'; a = @('--width', '2147483648', '--still', (Join-Path $Output 'invalid.ppm')) },
        @{ n = 'reject-no-frames'; a = @('--headless', '--frames', '0') },
        @{ n = 'reject-missing-script'; a = @((Join-Path $Output 'does-not-exist.mr'), '--headless', '--frames', '1') },
        @{ n = 'reject-bad-key'; a = @('--headless', '--frames', '1', '--hold', 'INVALID_KEY') }
    )) { $null = Run-Case $case.n $Exe $case.a 15 -Reject }
    $sizes = @(@(64,64), @(960,540), @(1280,800), @(1024,900), @(1600,1000))
    if (-not $Quick) { $sizes += ,@(1920,1080) }
    foreach ($size in $sizes) {
        $name = "still-$($size[0])x$($size[1])"
        $null = Run-Case $name $Exe @('--still', (Join-Path $Output "$name.ppm"), '--width', "$($size[0])", '--height', "$($size[1])") 30
        Add-Artifact "$name.ppm"
    }
    # Hash all supplied script/IR inputs for valid before/after comparisons.
    $inputs = @(foreach ($tree in @('assets', 'es')) {
        Get-ChildItem (Join-Path $Root $tree) -Recurse -File | Sort-Object FullName | ForEach-Object {
            [pscustomobject]@{ name = $_.FullName.Substring($Root.Length + 1).Replace('\','/'); sha256 = (Get-FileHash $_.FullName).Hash }
        }
    })
    $inputs | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $Output 'inputs.json') -Encoding UTF8
    $scriptPath = if ([System.IO.Path]::IsPathRooted($Script)) { $Script } else { Join-Path $Root $Script }
    if (-not (Test-Path $scriptPath)) { throw "Missing script: $scriptPath" }
    $seconds = if ($Quick) { '1' } else { '6' }
    $common = @($scriptPath, '--search', (Join-Path $Root 'es'), '--search', (Join-Path $Root 'assets'), '--headless', '--frames', '600', '--seconds', $seconds, '--timing', '--width', '960', '--height', '540')
    $scenarios = @(
        @{ n = 'idle'; a = @('--no-starter', '--no-ignition') },
        @{ n = 'crank'; a = @('--starter', '0.8', '--no-ignition') },
        @{ n = 'fire-lift'; a = @('--starter', '0.5', '--throttle', '1', '--lift', '0.9') },
        @{ n = 'dyno'; a = @('--starter', '0.5', '--throttle', '0.5', '--dyno', '3000') },
        @{ n = 'drive'; a = @('--starter', '0.5', '--throttle', '0.5', '--gear', '1', '--shift', '0.8', '--clutch', '0.5') },
        @{ n = 'keys'; a = @('--hold', 'S@0:0.5,A@0:0.1,R@0.6:0.9,D@0.7:0.8') }
    )
    $runs = if ($Quick) { 1 } else { 2 }
    foreach ($scenario in $scenarios) {
        foreach ($mode in @('sync','async')) {
            for ($repeat = 1; $repeat -le $runs; $repeat++) {
                $name = "$($scenario.n)-$mode-$repeat"
                $commandArgs = $common + $scenario.a + @('--out', (Join-Path $Output "$name.ppm"), '--wav', (Join-Path $Output "$name.wav"), '--csv', (Join-Path $Output "$name.csv"))
                if ($mode -eq 'sync') { $commandArgs += '--no-async-audio' }
                $null = Run-Case $name $Exe $commandArgs 120
                foreach ($extension in @('ppm','wav','csv')) { Add-Artifact "$name.$extension" }
                try {
                    $m = Get-WavMetrics (Join-Path $Output "$name.wav")
                    $audio.Add([pscustomobject]@{ case = $name; metrics = $m })
                    $t = Get-TelemetryMetrics (Join-Path $Output "$name.csv")
                    $telemetry.Add([pscustomobject]@{ case = $name; metrics = $t })
                    if ($t.audioSamples -ne $m.samples) { $failures.Add("$name WAV and telemetry sample counts differ") }
                    if ($m.peakPcm -eq 0 -and $scenario.n -eq 'fire-lift') { $failures.Add("$name produced silent audio") }
                } catch { $failures.Add("$name audio/telemetry validation: $_") }
            }
        }
        # Compare bytes, not floating-point tolerances: mode parity and repeatability.
        foreach ($extension in @('wav','csv','ppm')) {
            $reference = @($artifacts | Where-Object name -eq "$($scenario.n)-sync-1.$extension")
            $others = @($artifacts | Where-Object { $_.name -like "$($scenario.n)-*.$extension" })
            if ($reference.Count -eq 1) {
                foreach ($other in $others) { if ($other.sha256 -ne $reference[0].sha256) { $failures.Add("output mismatch: $($other.name) versus $($reference[0].name)") } }
            }
        }
    }
    if (-not $Quick) {
        $benchDirectory = Join-Path (Split-Path $Exe) 'examples'
        if (-not (Test-Path $benchDirectory)) { $benchDirectory = Split-Path $Exe }
        foreach ($bench in @('pipeline_bench','dashboard_bench','allocation_bench')) {
            $program = Join-Path $benchDirectory "$bench.exe"
            if (-not (Test-Path $program)) { $skips.Add("$bench unavailable: use -Build from source or a profiling-enabled ZIP."); continue }
            $count = if ($bench -eq 'pipeline_bench') { $Repeats } else { 1 }
            for ($i = 1; $i -le $count; $i++) {
                $n = if ($bench -eq 'dashboard_bench') { [Math]::Min(30, $BenchmarkFrames) } else { $BenchmarkFrames }
                $a = @('--frames', "$n")
                if ($bench -eq 'dashboard_bench') { $a += @('--samples', '18000') }
                $null = Run-Case "$bench-$i" $program $a 180
                if ($bench -eq 'pipeline_bench' -and (Test-Path (Join-Path $Output "$bench-$i.stdout.txt"))) {
                    $stages = @(Get-PipelineStages (Join-Path $Output "$bench-$i.stdout.txt"))
                    if ($stages.Count -ne 48) { $failures.Add("${bench}-${i}: expected 48 stage rows, got $($stages.Count)") }
                    $stages | Export-Csv (Join-Path $Output "$bench-$i.stages.csv") -NoTypeInformation
                }
            }
        }
    } else { $skips.Add('Quick mode skips stage benchmarks and repeatability runs.') }
    if ($Native) {
        Write-Host 'NATIVE: use S starter, tap A ignition, W/R throttle, D dyno; test resize/DPI/focus and overlays. Close normally when done.'
        Write-Host "Observation limit: $NativeSeconds seconds. Logs will not prove audible glitch-free playback."
        $env:ENGINE_SIM_NATIVE_PROFILE = Join-Path $Output 'native.frames.csv'
        $env:ENGINE_SIM_PROFILE_SECONDS = "$NativeSeconds"
        $recording = $false
        try {
            if ($Trace) {
                # Never cancel an existing WPR recording. Only stop if OUR start succeeded.
                $r = Run-Case 'wpr-start' 'wpr.exe' @('-start', 'GeneralProfile', '-filemode') 20
                $recording = $null -ne $r -and $r.exitCode -eq 0 -and -not $r.timedOut
                if (-not $recording) { $failures.Add('WPR did not start. Check elevation/existing recording; no session was cancelled.') }
            }
            $nativeArgs = @($scriptPath, '--search', (Join-Path $Root 'es'), '--search', (Join-Path $Root 'assets'), '--width', '1280', '--height', '800')
            if ($NativeSync) { $nativeArgs += '--no-async-audio' }
            $null = Run-Case 'native' $Exe $nativeArgs ($NativeSeconds + 15) -Window
        } finally {
            if ($recording) { $null = Run-Case 'wpr-stop' 'wpr.exe' @('-stop', (Join-Path $Output 'native.etl')) 120 }
        }
        $nativePath = Join-Path $Output 'native.frames.csv'
        if (Test-Path $nativePath) {
            $nativeRows = @(Import-Csv $nativePath)
            if ($nativeRows.Count -eq 0) { $failures.Add('Native profile contains no completed frames.') }
            else {
                $nativeMetrics = @(foreach ($field in @('frame_interval_ms','input_ms','physics_ms','audio_collect_write_ms','end_render_audio_ms','history_pose_ms','draw_ms','gdi_present_ms','pace_ms','total_ms')) {
                    $values = @($nativeRows | ForEach-Object { [double]($_.$field) } | Sort-Object)
                    [pscustomobject]@{ stage = $field; frames = $values.Count
                        medianMs = $values[[int][Math]::Floor($values.Count / 2)]
                        p95Ms = $values[[int][Math]::Ceiling(($values.Count - 1) * 0.95)]
                        maxMs = $values[-1]; over16_67ms = @($values | Where-Object { $_ -gt (1000.0 / 60) }).Count }
                })
                $queueValues = @($nativeRows | ForEach-Object { [long]$_.device_queue_samples } | Sort-Object)
                $readTotal = ($nativeRows | Measure-Object -Property audio_read -Sum).Sum
                $acceptedTotal = ($nativeRows | Measure-Object -Property audio_accepted -Sum).Sum
                [ordered]@{ completedFrames = $nativeRows.Count; audioRead = $readTotal; audioAccepted = $acceptedTotal
                    unacceptedSamples = $readTotal - $acceptedTotal; queueMinSamples = $queueValues[0]; queueMaxSamples = $queueValues[-1]
                    note = 'Sample acceptance and queue depth are not hardware underrun counters; first interval is zero. Frame intervals include observer cost.'
                } | ConvertTo-Json | Set-Content (Join-Path $Output 'native.counters.json')
                if ($readTotal -ne $acceptedTotal) { $failures.Add('Native session did not accept all audio samples; inspect device/backend logs.') }
                $nativeMetrics | Export-Csv (Join-Path $Output 'native.stage-summary.csv') -NoTypeInformation
                $nativeMetrics | Where-Object { $_.stage -notin @('total_ms','pace_ms','frame_interval_ms') } | Sort-Object p95Ms -Descending | Format-Table -AutoSize | Out-String | Set-Content (Join-Path $Output 'native.bottlenecks.txt')
            }
        } else { $skips.Add('Binary did not produce native timing CSV: use a build containing native_profile diagnostics.') }
        'NOT AUTOMATICALLY VERIFIED: audible crackles/dropouts, actual display FPS, input latency, resize/DPI correctness, device disconnect recovery. Record observations here with approximate seconds from native.process.csv. Optional WASAPI loopback/PresentMon capture must be collected separately.' | Set-Content (Join-Path $Output 'native-observations.txt')
    } else { $skips.Add('Native GDI/WinMM, DPI, focus, device and input checks not exercised: pass -Native on an interactive desktop.') }
    try {
        Get-WinEvent -FilterHashtable @{ LogName = 'Application'; StartTime = $started; Id = @(1000,1001,1002) } -MaxEvents 100 -ErrorAction Stop |
            Where-Object { $_.Message -match 'engine-sim-shell' } |
            Select-Object -Property @('TimeCreated','Id','ProviderName','Message') |
            Export-Csv (Join-Path $Output 'windows-application-events.csv') -NoTypeInformation
    } catch { $skips.Add('No matching/retrievable application crash/hang events; this is not proof of no crashes.') }
    if ($Baseline) {
        $priorInputs = Get-Content (Join-Path $Baseline 'inputs.json') -Raw | ConvertFrom-Json
        if (($priorInputs | ConvertTo-Json -Compress) -ne ($inputs | ConvertTo-Json -Compress)) { $failures.Add('Baseline input files differ: comparisons are not controlled.') }
        $prior = @(Get-Content (Join-Path $Baseline 'artifacts.json') -Raw | ConvertFrom-Json)
        foreach ($item in $artifacts) {
            $match = @($prior | Where-Object name -eq $item.name)
            if ($match.Count -ne 1 -or $match[0].sha256 -ne $item.sha256) { $failures.Add("baseline mismatch or missing: $($item.name)") }
        }
        foreach ($item in $prior) { if (-not @($artifacts | Where-Object name -eq $item.name).Count) { $failures.Add("current run missing baseline artifact: $($item.name)") } }
        # Timing is reported, never equated with deterministic output or silently accepted as a threshold.
        $deltas = @(foreach ($file in Get-ChildItem $Output -Filter '*.stages.csv') {
            $priorPath = Join-Path $Baseline $file.Name
            if (Test-Path $priorPath) {
                $before = @(Import-Csv $priorPath)
                foreach ($after in Import-Csv $file.FullName) {
                    $b = @($before | Where-Object { $_.scenario -eq $after.scenario -and $_.async -eq $after.async -and $_.stage -eq $after.stage })
                    if ($b.Count -eq 1) { [pscustomobject]@{ run = $file.BaseName; scenario = $after.scenario; async = $after.async; stage = $after.stage
                        beforeMedianMs = $b[0].medianMs; afterMedianMs = $after.medianMs
                        medianDeltaMs = [double]$after.medianMs - [double]$b[0].medianMs
                        beforeP95Ms = $b[0].p95Ms; afterP95Ms = $after.p95Ms } }
                }
            }
        })
        if ($deltas.Count) { $deltas | Export-Csv (Join-Path $Output 'performance-comparison.csv') -NoTypeInformation }
    }
} catch { $failures.Add("Harness error: $_") }
finally {
    $env:ENGINE_SIM_BENCH_ROOT = $oldBenchRoot
    $env:CARGO_PROFILE_RELEASE_DEBUG = $oldDebug
    $env:ENGINE_SIM_NATIVE_PROFILE = $oldProfile
    $env:ENGINE_SIM_PROFILE_SECONDS = $oldProfileSeconds
    [Threading.Thread]::CurrentThread.CurrentCulture = $oldCulture
    ConvertTo-Json -InputObject @($results.ToArray()) -Depth 8 | Set-Content (Join-Path $Output 'process-results.json') -Encoding UTF8
    ConvertTo-Json -InputObject @($artifacts.ToArray()) -Depth 5 | Set-Content (Join-Path $Output 'artifacts.json') -Encoding UTF8
    ConvertTo-Json -InputObject @($telemetry.ToArray()) -Depth 8 | Set-Content (Join-Path $Output 'telemetry-metrics.json') -Encoding UTF8
    ConvertTo-Json -InputObject @($audio.ToArray()) -Depth 6 | Set-Content (Join-Path $Output 'audio-metrics.json') -Encoding UTF8
    [ordered]@{ startedUtc = $started.ToUniversalTime().ToString('o'); finishedUtc = (Get-Date).ToUniversalTime().ToString('o')
        automatedPassed = ($failures.Count -eq 0); failures = @($failures.ToArray()); skippedOrUnverified = @($skips.ToArray())
        note = 'A pass only covers automated checks; native observation/ETW must be reviewed separately. No automatic physical audio/display guarantee.'
    } | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $Output 'summary.json') -Encoding UTF8
}
if ($Zip) { Compress-Archive -Path $Output -DestinationPath "$Output.zip" }
Write-Host "Results: $Output"
if ($failures.Count) { $failures | ForEach-Object { Write-Warning $_ }; exit 1 }
Write-Host 'Automated checks passed. Review summary.json for unverified/skipped coverage.'
exit 0
