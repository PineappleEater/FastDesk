#Requires -Version 7.0
<#
.SYNOPSIS
Runs the Windows microphone loopback with synthetic PCM under a bounded CPU load.

.DESCRIPTION
Pass a built mic_loopback executable or a renamed copy. The script runs it in
--drift mode with 48 kHz mono signed little-endian 16-bit synthetic PCM.
Workers are ordinary-priority threads in the script process. The worker count
limits how many may compete at once without setting processor affinity. Use
-Workers 0 for an unloaded comparison. MIC_LOAD reports script-process CPU
time and wall time from worker startup through the child exit.

The default timeout is the requested audio duration plus 60 seconds for setup
and shutdown. Ctrl+C stops the workers and terminates the spawned benchmark.

.EXAMPLE
./Test-MicLoad.ps1 -Exe ./mic_loopback.exe -Speech ./speech.pcm -Seconds 60 -Workers 8
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateNotNullOrEmpty()]
    [string]$Exe,

    [Parameter(Mandatory)]
    [ValidateNotNullOrEmpty()]
    [string]$Speech,

    [ValidateRange(1, 3600)]
    [int]$Seconds = 15,

    [ValidateRange(0, [int]::MaxValue)]
    [int]$Workers = [Environment]::ProcessorCount,

    [ValidateRange(0, 10)]
    [int]$Loss = 5,

    [ValidateRange(-100, 100)]
    [int]$Ppm = -100,

    [ValidateRange(2, 7200)]
    [int]$TimeoutSeconds
)

$ErrorActionPreference = 'Stop'
$logicalCpus = [Environment]::ProcessorCount
if ($Workers -gt $logicalCpus) {
    throw "-Workers must be at most the available logical processor count ($logicalCpus)."
}
if (-not $PSBoundParameters.ContainsKey('TimeoutSeconds')) {
    $TimeoutSeconds = $Seconds + 60
}
if ($TimeoutSeconds -le $Seconds) {
    throw '-TimeoutSeconds must be greater than -Seconds.'
}

$exeFile = Get-Item -LiteralPath $Exe
$speechFile = Get-Item -LiteralPath $Speech
if ($exeFile -isnot [IO.FileInfo] -or $exeFile.Extension -ne '.exe') {
    throw '-Exe must be a Windows executable file.'
}
if ($speechFile -isnot [IO.FileInfo] -or $speechFile.Length -lt 1920 -or ($speechFile.Length % 2) -ne 0) {
    throw '-Speech must be raw 48 kHz mono s16le PCM containing at least one 20 ms frame.'
}

Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Threading;

namespace FastDesk.WindowsValidation
{
    public sealed class MicLoadWorkers : IDisposable
    {
        private volatile bool stop;
        private readonly Thread[] workers;
        private readonly Stopwatch timer = Stopwatch.StartNew();

        public MicLoadWorkers(int count, int timeoutSeconds)
        {
            workers = new Thread[count];
            try
            {
                for (int i = 0; i < count; i++)
                {
                    Thread worker = new Thread(() =>
                    {
                        while (!stop && timer.Elapsed.TotalSeconds < timeoutSeconds)
                            Thread.SpinWait(4096);
                    });
                    worker.IsBackground = true;
                    workers[i] = worker;
                    worker.Start();
                }
            }
            catch
            {
                Dispose();
                throw;
            }
        }

        public void Dispose()
        {
            stop = true;
            foreach (Thread worker in workers)
                if (worker != null && worker.IsAlive)
                    worker.Join();
        }
    }
}
'@

$startInfo = [Diagnostics.ProcessStartInfo]::new($exeFile.FullName)
$startInfo.UseShellExecute = $false
$startInfo.CreateNoWindow = $true
$startInfo.RedirectStandardOutput = $true
$startInfo.RedirectStandardError = $true
foreach ($arg in @('--drift', $Seconds, $speechFile.FullName, $Loss, $Ppm)) {
    $startInfo.ArgumentList.Add([string]$arg)
}

$benchmark = [Diagnostics.Process]::new()
$benchmark.StartInfo = $startInfo
$load = $null
$started = $false
try {
    $loadProcess = [Diagnostics.Process]::GetCurrentProcess()
    $cpuStart = $loadProcess.TotalProcessorTime
    $elapsed = [Diagnostics.Stopwatch]::StartNew()
    $load = [FastDesk.WindowsValidation.MicLoadWorkers]::new($Workers, $TimeoutSeconds)

    $started = $benchmark.Start()
    if (-not $started) {
        throw 'Could not start the microphone loopback.'
    }
    $stdout = $benchmark.StandardOutput.ReadToEndAsync()
    $stderr = $benchmark.StandardError.ReadToEndAsync()

    while (-not $benchmark.WaitForExit(100)) {
        if ($elapsed.Elapsed.TotalSeconds -ge $TimeoutSeconds) {
            throw "Microphone loopback exceeded the $TimeoutSeconds second timeout."
        }
    }

    $exitCode = $benchmark.ExitCode
    $elapsed.Stop()
    $load.Dispose()
    $load = $null
    $loadProcess.Refresh()
    $cpuSeconds = ($loadProcess.TotalProcessorTime - $cpuStart).TotalSeconds
    $wallSeconds = $elapsed.Elapsed.TotalSeconds
    $cpuPercent = 100 * $cpuSeconds / $wallSeconds / $logicalCpus

    $outText = $stdout.GetAwaiter().GetResult()
    $errText = $stderr.GetAwaiter().GetResult()
    if ($outText) { Write-Output $outText.TrimEnd() }
    if ($errText) { [Console]::Error.WriteLine($errText.TrimEnd()) }
    $fields = 'MIC_LOAD workers={0} logical_cpus={1} wall_s={2:F3} load_cpu_s={3:F3} load_cpu_pct={4:F1}'
    Write-Output ([string]::Format([Globalization.CultureInfo]::InvariantCulture, $fields,
        $Workers, $logicalCpus, $wallSeconds, $cpuSeconds, $cpuPercent))
}
finally {
    try {
        if ($null -ne $load) {
            $load.Dispose()
        }
        if ($started -and -not $benchmark.HasExited) {
            try {
                $benchmark.Kill($true)
            }
            catch [InvalidOperationException] {
                if (-not $benchmark.HasExited) { throw }
            }
            [void]$benchmark.WaitForExit(5000)
        }
    }
    finally {
        $benchmark.Dispose()
    }
}
exit $exitCode
