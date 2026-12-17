#Requires -Version 7.0
# One foreground QA run. The default sends only a synthetic tone.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Receiver,
    [ValidateSet('synthetic','mic','mic_raw','mic_auto')][string]$Mode = 'synthetic',
    [string]$Apk,
    [switch]$PrioritizeUsbForwarder,
    [string]$Adb = 'adb',
    [ipaddress]$Address = '127.0.0.1',
    [ValidateSet(10,20,40,60)][int]$LanPrefillMs = 20,
    [switch]$LowLatencyWifi
)
$ErrorActionPreference = 'Stop'
$package = 'com.fastdesk.qa.coremicprobe'
$activity = "$package/com.fastdesk.qa.micprobe.CoreMicProbeActivity"
$ticket = [Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(32)).ToLowerInvariant()
$expectedRoute = if ($Address.Equals([ipaddress]::Loopback)) { 'usb' } else { 'lan' }
if ($LowLatencyWifi -and $expectedRoute -ne 'lan') { throw 'LowLatencyWifi requires a private LAN address' }
$expectedPrefill = if ($expectedRoute -eq 'usb') { 40 } else { $LanPrefillMs }
$ports = @(27997)
if ($expectedRoute -eq 'usb') { $ports += 27998 }
$serial = (& $Adb get-serialno | Out-String).Trim()
if ($LASTEXITCODE -or !$serial -or $serial -match '\s' -or $serial -eq 'unknown') {
    throw 'Select one Android QA device before running this probe.'
}
$owned = @()
$process = $null
$boosted = $null

function Invoke-ProbeAdb {
    param([string[]]$Arguments)
    # Never echo am start arguments or the one-time approval.
    & $Adb -s $serial @Arguments | Out-Null
    if ($LASTEXITCODE) { throw "ADB step failed ($($Arguments[0]))" }
}

try {
    $exe = (Resolve-Path -LiteralPath $Receiver).Path
    Invoke-ProbeAdb @('get-state')
    if ($Apk) { Invoke-ProbeAdb @('install','--no-incremental','-r','-t',(Resolve-Path -LiteralPath $Apk).Path) }
    foreach ($port in $ports) {
        Invoke-ProbeAdb @('reverse','--no-rebind',"tcp:$port","tcp:$port")
        $owned += $port
    }
    if ($PrioritizeUsbForwarder) {
        if ($expectedRoute -ne 'usb') { throw 'PrioritizeUsbForwarder requires USB mode' }
        $adbPath = [IO.Path]::GetFullPath((Get-Command $Adb -CommandType Application).Source)
        $server = @(Get-Process -Name adb | Where-Object { $_.Path -eq $adbPath })
        if ($server.Count -ne 1) { throw 'Expected one ADB server for the selected SDK' }
        if ($server[0].PriorityClass -eq 'Normal') {
            $boosted = $server[0]
            $boosted.PriorityClass = 'AboveNormal'
        }
    }
    $info = [Diagnostics.ProcessStartInfo]::new($exe)
    $info.ArgumentList.Add($Address.ToString())
    if ($expectedRoute -eq 'lan') { $info.ArgumentList.Add($LanPrefillMs.ToString()) }
    $info.Environment['FASTDESK_QA_TICKET'] = $ticket
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $process = [Diagnostics.Process]::Start($info)
    $ready = $process.StandardOutput.ReadLineAsync()
    if (!$ready.Wait(10000) -or $ready.Result -ne 'MIC_QA waiting for foreground probe') {
        throw 'Receiver did not start'
    }
    Invoke-ProbeAdb @('shell',"run-as $package sh -c 'mkdir -p files && echo $Mode $ticket > files/qa-approval'")
    $launchArguments = @('shell','am','start','-S','-n',$activity,'--es','mode',$Mode,'--es','ticket',$ticket)
    if ($LowLatencyWifi) { $launchArguments += @('--ez','low_latency_wifi','true') }
    Invoke-ProbeAdb $launchArguments
    if (!$process.WaitForExit(65000)) { throw 'Receiver timeout' }
    $result = $process.StandardOutput.ReadToEnd()
    Write-Output $result.Trim()
    $pidText = (& $Adb -s $serial shell pidof $package | Out-String).Trim()
    if ($pidText -notmatch '^\d+$') { throw 'Probe stopped' }
    $stats = & $Adb -s $serial logcat -d --pid=$pidText -s FastDeskCoreMicQA:I |
        Where-Object { $_ -match 'status=(pass|inconclusive|cancelled|failed) ' } | Select-Object -Last 1
    Write-Output $stats
    $expectedMode = if ($Mode -eq 'mic') { 'microphone' } else { $Mode }
    if ($stats -match "status=inconclusive reason=silent_input mode=$expectedMode ") {
        throw 'Silent input on the phone. Decoded DTX packets do not verify microphone capture. Compare the mic_raw source.'
    }
    if ($stats -match "status=inconclusive reason=(microphone_muted|recording_silenced|recording_state_unknown) mode=$expectedMode ") {
        throw 'The Android microphone state prevented this capture. The probe stopped.'
    }
    if ($stats -match "status=failed mode=$expectedMode .*stage=connect ") {
        throw 'Core connection failed before capture. Check the selected route and receiver reachability.'
    }
    if ($process.ExitCode -ne 0 -or $stats -notmatch "status=pass mode=$expectedMode " -or $result -notmatch 'decoded=[1-9]') {
        throw 'Missing phone or receiver confirmation. Check foreground and microphone permission.'
    }
    if ($stats -notmatch "\broute=$expectedRoute\b" -or $result -notmatch "\btransport=$expectedRoute\b") {
        throw 'Phone and receiver must both confirm the selected route.'
    }
    if ($result -notmatch "\bprefill_ms=$expectedPrefill\b") { throw 'Receiver used an unexpected prefill' }
    if ($LowLatencyWifi -and $stats -notmatch '\bwifi_lock_held=true\b') {
        throw 'The phone could not acquire its foreground low-latency Wi-Fi lock.'
    }
    if ($Mode -ne 'synthetic') {
        if ($stats -notmatch '\bframes=(\d+) nonzero_samples=(\d+)\b') { throw 'Missing source sample counts' }
        $samples = [int64]$Matches[1] * 960
        if ([int64]$Matches[2] * 1000 -lt $samples) {
            throw 'Inconclusive microphone input. Fewer than one in a thousand source samples was nonzero.'
        }
    }
    if ($stats -notmatch 'packets_queued=(\d+)') { throw 'Missing send count' }
    $sent = [int]$Matches[1]
    if ($result -notmatch 'rx=(\d+) decoded=(\d+)') { throw 'Missing receiver counters' }
    if ([int]$Matches[1] -ne $sent -or [int]$Matches[2] -ne $sent) {
        throw 'Some queued packets were lost or missed playout. Inspect both counters.'
    }
}
finally {
    if ($boosted -and !$boosted.HasExited) {
        try {
            $boosted.Refresh()
            if ($boosted.PriorityClass -eq 'AboveNormal') { $boosted.PriorityClass = 'Normal' }
        } catch { Write-Warning 'Unable to restore the QA ADB process priority' }
    }
    if ($process) {
        if (!$process.HasExited) { $process.Kill($true) }
        $process.Dispose()
    }
    foreach ($port in $owned) { & $Adb -s $serial reverse --remove "tcp:$port" | Out-Null }
}
