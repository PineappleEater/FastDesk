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
    $ApolloPass = New-HexSecret 16
    $Cfg = @{
        listen = "0.0.0.0:27995"
        trust_token = $TrustToken
        apollo_web_url = "https://127.0.0.1:27990"
        apollo_user = "fastdesk"
        apollo_pass = $ApolloPass
        workspace_passphrase = ""
        rendezvous_url = "http://52.220.1.233:3341"
        relay_url = "http://52.220.1.233:3340"
        invite_code = ""
        media_port = 27989
        enable_lan_mdns = $true
    }
    $Cfg | ConvertTo-Json -Depth 4 | Set-Content -Path $CfgPath -Encoding UTF8
}

# 2. Install Apollo host engine silently via winget if missing
$ApolloExe = "${env:ProgramFiles}\Apollo\Apollo.exe"
if (-not (Test-Path $ApolloExe)) {
    $winget = Get-Command winget -ErrorAction SilentlyContinue
    if ($winget) {
        & winget install --id ClassicOldSong.Apollo --exact --silent --accept-source-agreements --accept-package-agreements | Out-Null
    }
}

# 3. Copy Sidecar binary to ProgramData & register logon scheduled task in interactive user session
$SidecarSrc = Join-Path $InstallDir "fastdesk-sidecar.exe"
$SidecarDst = Join-Path $DataDir "fastdesk-sidecar.exe"
if (Test-Path $SidecarSrc) {
    Copy-Item -Force $SidecarSrc $SidecarDst
    $Action = New-ScheduledTaskAction -Execute $SidecarDst -WorkingDirectory $DataDir
    $Trigger = New-ScheduledTaskTrigger -AtLogOn
    $Principal = New-ScheduledTaskPrincipal -UserId $env:USERNAME -RunLevel Highest
    Register-ScheduledTask -TaskName "FastDeskSidecar" -Action $Action -Trigger $Trigger -Principal $Principal -Force | Out-Null
    Start-ScheduledTask -TaskName "FastDeskSidecar" | Out-Null
}

# 4. Open Windows Firewall for LAN mDNS / Apollo / iroh P2P (no router setup needed)
New-NetFirewallRule -DisplayName "FastDesk P2P & Media" -Direction Inbound -Protocol UDP -LocalPort 27998-28000,5353 -Action Allow | Out-Null
New-NetFirewallRule -DisplayName "FastDesk Control TCP" -Direction Inbound -Protocol TCP -LocalPort 27984,27989,27995,28010 -Action Allow | Out-Null
