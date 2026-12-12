#requires -Version 5.1
# Fast, device-free regression tests for the harness. Run on Windows in PS5.1/7.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
foreach ($file in Get-ChildItem $PSScriptRoot -Filter '*.ps1') {
    $tokens = $null; $errors = $null
    [void][Management.Automation.Language.Parser]::ParseFile($file.FullName, [ref]$tokens, [ref]$errors)
    if ($errors.Count) { throw ($errors | Out-String) }
}
. (Join-Path $PSScriptRoot 'Harness.Common.ps1')
function Assert($Condition, [string] $Message) { if (-not $Condition) { throw $Message } }
Assert ((ConvertTo-NativeArgument '') -eq '""') 'empty argument'
Assert ((ConvertTo-NativeArgument 'C:\space path\') -eq '"C:\space path\\"') 'trailing slash quoting'
Assert ((ConvertTo-NativeArgument 'a"b') -eq '"a\"b"') 'embedded quote'
$dir = Join-Path ([IO.Path]::GetTempPath()) ('engine harness tests ' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $dir | Out-Null
try {
    $ppmPath = Join-Path $dir 'fixture.ppm'
    [IO.File]::WriteAllBytes($ppmPath, ([Text.Encoding]::ASCII.GetBytes("P6`n2 1`n255`n") + [byte[]]@(1,2,3,4,5,6)))
    $ppm = Get-PpmMetrics $ppmPath
    Assert ($ppm.width -eq 2 -and $ppm.height -eq 1 -and $ppm.pixelBytes -eq 6) 'PPM pixels'
    [IO.File]::WriteAllBytes($ppmPath, [Text.Encoding]::ASCII.GetBytes("P6`n2 1`n255`n"))
    $rejectedPpm = $false
    try { Get-PpmMetrics $ppmPath | Out-Null } catch { $rejectedPpm = $true }
    Assert $rejectedPpm 'truncated PPM rejected'
    $wav = Join-Path $dir 'fixture.wav'
    $writer = New-Object IO.BinaryWriter([IO.File]::Create($wav))
    try {
        $writer.Write([Text.Encoding]::ASCII.GetBytes('RIFF')); $writer.Write([uint32]54)
        $writer.Write([Text.Encoding]::ASCII.GetBytes('WAVEJUNK')); $writer.Write([uint32]1)
        $writer.Write([byte]7); $writer.Write([byte]0)
        $writer.Write([Text.Encoding]::ASCII.GetBytes('fmt ')); $writer.Write([uint32]16)
        $writer.Write([uint16]1); $writer.Write([uint16]1); $writer.Write([uint32]44100)
        $writer.Write([uint32]88200); $writer.Write([uint16]2); $writer.Write([uint16]16)
        $writer.Write([Text.Encoding]::ASCII.GetBytes('data')); $writer.Write([uint32]8)
        foreach ($v in @(-32768,32767,0,1000)) { $writer.Write([int16]$v) }
    } finally { $writer.Dispose() }
    $metrics = Get-WavMetrics $wav
    Assert ($metrics.samples -eq 4 -and $metrics.peakPcm -eq 32768) 'WAV data with extra odd-sized chunk'
    Assert ($metrics.fullScaleSamples -eq 2 -and $metrics.zeroSamples -eq 1) 'WAV clipping/zero counts'
    Assert ($metrics.dcPcm -eq 249.75) 'WAV DC'
    [IO.File]::WriteAllBytes((Join-Path $dir 'bad.wav'), [byte[]]@(1,2,3))
    $rejected = $false
    try { Get-WavMetrics (Join-Path $dir 'bad.wav') | Out-Null } catch { $rejected = $true }
    Assert $rejected 'malformed WAV rejected'
    @('idle async=false: setup 1 ms', '  physics            median    1.250 / p95    2.500 / max    3.750 ms; >16.67ms 0/60') | Set-Content (Join-Path $dir 'stage.txt')
    $stages = @(Get-PipelineStages (Join-Path $dir 'stage.txt'))
    Assert ($stages.Count -eq 1 -and $stages[0].medianMs -eq 1.25 -and $stages[0].scenario -eq 'idle' -and $stages[0].async -eq 'false') 'stage parse'
    @('frame,time_s,rpm,vehicle_kmh,throttle,dyno_torque_nm,dyno_power_w,exhaust_pa,chamber0_pa,audio_samples', '0,0.016,100,0,0.5,1,2,101325,101325,735', '1,0.032,200,0,1,2,3,101325,101325,735') | Set-Content (Join-Path $dir 'telemetry.csv')
    $t = Get-TelemetryMetrics (Join-Path $dir 'telemetry.csv')
    Assert ($t.frames -eq 2 -and $t.audioSamples -eq 1470 -and $t.ranges[0].maximum -eq 200) 'telemetry metrics'
    # Test real process capture, spaces, non-zero exit, and bounded hung child.
    $hostExe = [Diagnostics.Process]::GetCurrentProcess().MainModule.FileName
    $child = Join-Path $dir 'child script.ps1'
    'param([string] $Value); [Console]::WriteLine($Value); [Console]::Error.WriteLine("stderr captured"); exit 7' | Set-Content $child
    $r = Invoke-CapturedProcess 'exit' $hostExe @('-NoProfile','-File',$child,'space path\') $dir $dir 15
    Assert ($r.exitCode -eq 7 -and -not $r.timedOut) 'nonzero exit captured'
    Assert ((Get-Content $r.stdout -Raw).Trim() -eq 'space path\') 'argument roundtrip'
    Assert ((Get-Content $r.stderr -Raw) -match 'stderr captured') 'stderr captured'
    'Start-Sleep -Seconds 60' | Set-Content $child
    $r = Invoke-CapturedProcess 'timeout' $hostExe @('-NoProfile','-File',$child) $dir $dir 2
    Assert ($r.timedOut -and $r.wallSeconds -lt 20) 'timeout bounded and child terminated'
    Write-Host 'PASS: harness syntax, argument quoting, WAV/PPM/telemetry parsing, stage parsing, process logs, exit code and timeout'
} finally { Remove-Item $dir -Recurse -Force }
