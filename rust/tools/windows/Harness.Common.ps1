# Shared functions; Windows PowerShell 5.1, no external modules.
Set-StrictMode -Version Latest

function ConvertTo-NativeArgument([string] $Value) {
    # CommandLineToArgvW quoting, including embedded quotes and trailing slashes.
    '"' + [regex]::Replace([regex]::Replace($Value, '(\\*)"', '$1$1\"'), '(\\+)$', '$1$1') + '"'
}

function Stop-CapturedProcessTree([Diagnostics.Process] $Process, [string] $LogPrefix) {
    if ($Process.HasExited) { return }
    # Build tools may own rustc/linker children. Kill this PID's tree, never a
    # machine-wide image name. taskkill is itself bounded and its logs retained.
    $killer = Start-Process -FilePath "$env:SystemRoot\System32\taskkill.exe" -ArgumentList @('/PID', "$($Process.Id)", '/T', '/F') -PassThru -RedirectStandardOutput "$LogPrefix.kill.stdout.txt" -RedirectStandardError "$LogPrefix.kill.stderr.txt"
    try {
        if (-not $killer.WaitForExit(5000)) { $killer.Kill() }
    } finally { $killer.Dispose() }
    if (-not $Process.HasExited) { $Process.Kill() }
}

function Invoke-CapturedProcess {
    param([string] $Name, [string] $Executable, [string[]] $Arguments,
          [string] $Directory, [string] $OutputDirectory, [int] $TimeoutSeconds = 120,
          [switch] $Interactive)
    $stdout = Join-Path $OutputDirectory "$Name.stdout.txt"
    $stderr = Join-Path $OutputDirectory "$Name.stderr.txt"
    $samples = New-Object 'System.Collections.Generic.List[object]'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $process = $null
    $timedOut = $false
    $closed = $false
    $peakWorkingSet = 0L
    $lastCpu = 0.0
    $lastTime = 0.0
    try {
        $quoted = ($Arguments | ForEach-Object { ConvertTo-NativeArgument $_ }) -join ' '
        $start = @{ FilePath = $Executable; WorkingDirectory = $Directory; PassThru = $true;
                    RedirectStandardOutput = $stdout; RedirectStandardError = $stderr }
        if ($quoted) { $start.ArgumentList = $quoted }
        $process = Start-Process @start
        # Keep the process handle before it exits (Start-Process without -Wait
        # otherwise may not retain ExitCode on older Windows PowerShell).
        try { $null = $process.Handle } catch { if (-not $process.HasExited) { throw } }
        while (-not $process.HasExited) {
            if ($clock.Elapsed.TotalSeconds -ge $TimeoutSeconds) { $timedOut = $true; break }
            try {
                $process.Refresh()
                $seconds = $clock.Elapsed.TotalSeconds
                $cpu = $process.TotalProcessorTime.TotalSeconds
                $peakWorkingSet = [Math]::Max($peakWorkingSet, $process.PeakWorkingSet64)
                $samples.Add([pscustomobject]@{
                    elapsedSeconds = $seconds; cpuSeconds = $cpu
                    cpuPercentOneCore = 100 * ($cpu - $lastCpu) / [Math]::Max(0.001, $seconds - $lastTime)
                    workingSetBytes = $process.WorkingSet64; privateBytes = $process.PrivateMemorySize64
                    handles = $process.HandleCount; threads = $process.Threads.Count
                    responding = $process.Responding
                })
                $lastCpu = $cpu; $lastTime = $seconds
            } catch { # Process may exit between refresh and the property reads.
                if (-not $process.HasExited) { throw }
            }
            Start-Sleep -Milliseconds 250
        }
        if ($timedOut -and $Interactive) {
            # Give normal window shutdown a chance before forcibly ending OUR process.
            $closed = $process.CloseMainWindow()
            if ($closed) { $closed = $process.WaitForExit(5000) }
        }
        if (-not $process.HasExited) { Stop-CapturedProcessTree $process (Join-Path $OutputDirectory $Name) }
        if (-not $process.WaitForExit(10000)) { throw 'child did not exit after kill' }
        $process.Refresh()
        $exitCode = $process.ExitCode
        $cpuSeconds = $lastCpu
        try {
            $cpuSeconds = $process.TotalProcessorTime.TotalSeconds
            $peakWorkingSet = [Math]::Max($peakWorkingSet, $process.PeakWorkingSet64)
        } catch { # A short-lived process may no longer expose resource counters.
        }
        if ($null -eq $exitCode) { throw 'No child exit code available; cannot validate this run.' }
    } finally {
        if ($null -ne $process) {
            if (-not $process.HasExited) { Stop-CapturedProcessTree $process (Join-Path $OutputDirectory "$Name-cleanup"); [void]$process.WaitForExit(10000) }
            $process.Dispose()
        }
        $clock.Stop()
        if ($samples.Count) { $samples | Export-Csv (Join-Path $OutputDirectory "$Name.process.csv") -NoTypeInformation }
    }
    [pscustomobject]@{
        name = $Name; executable = $Executable; arguments = $Arguments
        exitCode = $exitCode; timedOut = $timedOut; interactive = [bool]$Interactive
        gracefulCloseRequested = $closed; wallSeconds = $clock.Elapsed.TotalSeconds
        cpuSeconds = $cpuSeconds; peakWorkingSetBytes = $peakWorkingSet
        sampleCount = $samples.Count; stdout = $stdout; stderr = $stderr
    }
}

function Get-WavMetrics([string] $Path) {
    # Parse RIFF chunks rather than assuming a fixed 44-byte header.
    $stream = [IO.File]::OpenRead($Path)
    $reader = New-Object IO.BinaryReader($stream)
    try {
        if ([Text.Encoding]::ASCII.GetString($reader.ReadBytes(4)) -ne 'RIFF') { throw 'not RIFF' }
        [void]$reader.ReadUInt32()
        if ([Text.Encoding]::ASCII.GetString($reader.ReadBytes(4)) -ne 'WAVE') { throw 'not WAVE' }
        $format = $null; $dataOffset = 0L; $dataLength = 0L
        while ($stream.Position + 8 -le $stream.Length) {
            $id = [Text.Encoding]::ASCII.GetString($reader.ReadBytes(4)); $length = $reader.ReadUInt32()
            $next = $stream.Position + $length + ($length % 2)
            if ($next -gt $stream.Length) { throw 'truncated WAV chunk' }
            if ($id -eq 'fmt ') {
                if ($length -lt 16) { throw 'short fmt chunk' }
                $format = @{ encoding = $reader.ReadUInt16(); channels = $reader.ReadUInt16(); rate = $reader.ReadUInt32() }
                [void]$reader.ReadUInt32(); [void]$reader.ReadUInt16(); $format.bits = $reader.ReadUInt16()
            }
            if ($id -eq 'data') { $dataOffset = $stream.Position; $dataLength = $length }
            $stream.Position = $next
        }
        if ($null -eq $format -or $format.encoding -ne 1 -or $format.channels -ne 1 -or $format.bits -ne 16 -or $format.rate -ne 44100) { throw 'expected PCM16 mono 44100 Hz' }
        if ($dataLength -eq 0 -or $dataLength % 2) { throw 'empty or unaligned audio' }
        if ($dataLength -gt (44100 * 2 * 15)) { throw 'unexpected audio over 15 seconds; refusing unbounded metric scan' }
        $stream.Position = $dataOffset
        $sum = 0.0; $square = 0.0; $peak = 0; $clips = 0L; $zeros = 0L
        $count = $dataLength / 2
        for ($i = 0L; $i -lt $count; $i++) {
            $v = [int]$reader.ReadInt16(); $a = [Math]::Abs($v)
            $sum += $v; $square += [double]$v * $v
            if ($a -gt $peak) { $peak = $a }; if ($v -eq -32768 -or $v -eq 32767) { $clips++ }; if ($v -eq 0) { $zeros++ }
        }
        [pscustomobject]@{ samples = $count; seconds = $count / 44100; sampleRate = 44100
            peakPcm = $peak; rmsPcm = [Math]::Sqrt($square / $count); dcPcm = $sum / $count
            fullScaleSamples = $clips; zeroSamples = $zeros; sha256 = (Get-FileHash $Path -Algorithm SHA256).Hash }
    } finally { $reader.Dispose(); $stream.Dispose() }
}

function Get-PipelineStages([string] $Path) {
    $scenario = ''; $asynchronous = ''
    foreach ($line in Get-Content $Path) {
        if ($line -match '^(idle|cranking|ignition) async=(true|false):') { $scenario = $Matches[1]; $asynchronous = $Matches[2] }
        if ($line -match '^\s+(.*?)\s+median\s+([\d.]+) / p95\s+([\d.]+) / max\s+([\d.]+) ms; >16.67ms (\d+)/(\d+)') {
            [pscustomobject]@{ scenario = $scenario; async = $asynchronous; stage = $Matches[1].Trim()
                medianMs = [double]::Parse($Matches[2], [Globalization.CultureInfo]::InvariantCulture)
                p95Ms = [double]::Parse($Matches[3], [Globalization.CultureInfo]::InvariantCulture)
                maxMs = [double]::Parse($Matches[4], [Globalization.CultureInfo]::InvariantCulture)
                overBudget = [int]$Matches[5]; frames = [int]$Matches[6] }
        }
    }
}

function Get-TelemetryMetrics([string] $Path) {
    $rows = @(Import-Csv $Path)
    if (-not $rows.Count) { throw 'empty telemetry' }
    $previous = -1.0
    $samples = 0L
    $metrics = @()
    foreach ($row in $rows) {
        foreach ($property in $row.PSObject.Properties) {
            $value = [double]::Parse($property.Value, [Globalization.CultureInfo]::InvariantCulture)
            if ([double]::IsNaN($value) -or [double]::IsInfinity($value)) { throw "non-finite $($property.Name)" }
        }
        $time = [double]::Parse($row.time_s, [Globalization.CultureInfo]::InvariantCulture)
        if ($time -le $previous) { throw 'non-increasing telemetry time' }
        $previous = $time
        $samples += [long]$row.audio_samples
    }
    foreach ($column in @('rpm','vehicle_kmh','throttle','dyno_torque_nm','dyno_power_w','exhaust_pa','chamber0_pa')) {
        $values = @($rows | ForEach-Object { [double]::Parse($_.$column, [Globalization.CultureInfo]::InvariantCulture) } | Sort-Object)
        $metrics += [pscustomobject]@{ column = $column; minimum = $values[0]; maximum = $values[-1] }
    }
    [pscustomobject]@{ frames = $rows.Count; finalTimeSeconds = $previous; audioSamples = $samples; ranges = $metrics }
}

function Get-PpmMetrics([string] $Path) {
    $stream = [IO.File]::OpenRead($Path)
    try {
        $header = New-Object Text.StringBuilder
        $lines = 0
        while ($lines -lt 3 -and $header.Length -lt 256) {
            $b = $stream.ReadByte()
            if ($b -lt 0) { throw 'truncated PPM header' }
            [void]$header.Append([char]$b)
            if ($b -eq 10) { $lines++ }
        }
        $match = [regex]::Match($header.ToString(), '\AP6\n(\d+) (\d+)\n255\n\z')
        if (-not $match.Success) { throw 'unexpected PPM header' }
        $width = [long]$match.Groups[1].Value; $height = [long]$match.Groups[2].Value
        if ($width -le 0 -or $height -le 0 -or $width -gt 10000 -or $height -gt 10000) { throw 'unexpected PPM dimensions' }
        if (($stream.Length - $stream.Position) -ne ($width * $height * 3)) { throw 'PPM pixel byte count mismatch' }
        [pscustomobject]@{ width = $width; height = $height; pixelBytes = $width * $height * 3 }
    } finally { $stream.Dispose() }
}
