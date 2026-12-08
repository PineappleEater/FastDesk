param(
    [Parameter(Mandatory = $true)]
    [string]$InstallDir
)

$ErrorActionPreference = "SilentlyContinue"
$DataDir = "C:\ProgramData\FastDesk"
New-Item -ItemType Directory -Force -Path $DataDir | Out-Null

# 1. Generate per-machine cryptographically random secrets (never shared across users)
$Rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
function New-HexSecret([int]$BytesLen) {
    $buf = New-Object byte[] $BytesLen
    $Rng.GetBytes($buf)
    ($buf | ForEach-Object { $_.ToString("x2") }) -join ""
}

$CfgPath = Join-Path $DataDir "sidecar.json"
if (-not (Test-Path $CfgPath)) {
    $TrustToken = New-HexSecret 32
    $Cfg = @{
        listen = "0.0.0.0:27995"
        trust_token = $TrustToken
        workspace_passphrase = ""
        rendezvous_url = ""
        relay_url = ""
        invite_code = ""
        media_port = 37989
        enable_lan_mdns = $true
    }
    $JsonText = $Cfg | ConvertTo-Json -Depth 4
    [System.IO.File]::WriteAllText($CfgPath, $JsonText, (New-Object System.Text.UTF8Encoding($false)))
}

# 2. Silently install SudoMaker Virtual Display Driver (bundled in engine\drivers\sudovda) if missing
$VdaBat = Join-Path $InstallDir "engine\drivers\sudovda\install.bat"
if (-not (Test-Path $VdaBat)) { $VdaBat = Join-Path $DataDir "engine\drivers\sudovda\install.bat" }
if (Test-Path $VdaBat) {
    $hasVda = Get-PnpDevice -Class Display -ErrorAction SilentlyContinue | Where-Object { $_.FriendlyName -like "*SudoMaker*" }
    if (-not $hasVda) {
        cmd.exe /c "`"$VdaBat`"" 2>$null | Out-Null
    }
}

# 3. Register FastDeskService (LocalSystem) so fastdesk-sidecar.exe launches as SYSTEM in the
#    active console session — supervising the embedded headless streaming engine on :37989
#    for 120Hz HDR, Virtual Display, Lock Screen, Login PIN, UAC, audio, and 20% FEC!
$SidecarExe = Join-Path $InstallDir "fastdesk-sidecar.exe"
$DesktopExe = Join-Path $InstallDir "fastdesk-desktop.exe"
Unregister-ScheduledTask -TaskName "FastDeskSidecar" -Confirm:$false -ErrorAction SilentlyContinue | Out-Null
if (Test-Path $SidecarExe) {
    sc.exe stop FastDeskService 2>$null | Out-Null
    Start-Sleep -Milliseconds 500
    sc.exe delete FastDeskService 2>$null | Out-Null
    Start-Sleep -Milliseconds 300
    $binArg = "`"$SidecarExe`" --service"
    sc.exe create FastDeskService binPath= $binArg start= auto DisplayName= "FastDesk Native Remote Host" | Out-Null
    sc.exe failure FastDeskService reset= 60 actions= restart/2000/restart/5000/restart/10000 | Out-Null
    sc.exe start FastDeskService | Out-Null
}

# 3. Allow FastDesk binaries & native media/P2P ports through Windows Defender Firewall (idempotent)
Remove-NetFirewallRule -DisplayName "FastDesk P2P & Media" -ErrorAction SilentlyContinue | Out-Null
Remove-NetFirewallRule -DisplayName "FastDesk Control TCP" -ErrorAction SilentlyContinue | Out-Null
Remove-NetFirewallRule -DisplayName "FastDesk App Inbound" -ErrorAction SilentlyContinue | Out-Null
Remove-NetFirewallRule -DisplayName "FastDesk Host Service Inbound" -ErrorAction SilentlyContinue | Out-Null

New-NetFirewallRule -DisplayName "FastDesk P2P & Media" -Direction Inbound -Protocol UDP -LocalPort 37998-38000,5353 -Action Allow | Out-Null
New-NetFirewallRule -DisplayName "FastDesk Control TCP" -Direction Inbound -Protocol TCP -LocalPort 27995,37984,37989,38010 -Action Allow | Out-Null
if (Test-Path $DesktopExe) {
    New-NetFirewallRule -DisplayName "FastDesk App Inbound" -Direction Inbound -Program $DesktopExe -Action Allow | Out-Null
}
if (Test-Path $SidecarExe) {
    New-NetFirewallRule -DisplayName "FastDesk Host Service Inbound" -Direction Inbound -Program $SidecarExe -Action Allow | Out-Null
}
