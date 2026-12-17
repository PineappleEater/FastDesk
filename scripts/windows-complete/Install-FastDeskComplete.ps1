<#
.SYNOPSIS
Installs and configures the complete dual-mode FastDesk Windows platform:
  1. Unattended boot-time FastDeskService (Session 0 supervisor -> Session 1 host)
  2. Automatic Windows Defender Firewall rules (QUIC P2P, mDNS, Sidecar, Native Media)
  3. Signed virtual drivers: SudoVDA (Mobile Super Screen), ViGEmBus (Virtual Gamepad), VB-Cable (Virtual Mic)
  4. Non-elevated user-session desktop tray app + privilege-separated Codex AI assistant bridge
  5. Lossless migration from existing FastDesk-User state (preserving host EndpointId & phone pairing)

.EXAMPLE
powershell -ExecutionPolicy Bypass -File .\scripts\windows-complete\Install-FastDeskComplete.ps1 `
    -BuildDirectory .\dist-win-complete -PreserveExistingPairing -InstallDrivers -StartMenu -Desktop
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$BuildDirectory,
    [string]$InstallDir = 'C:\Program Files\FastDesk',
    [string]$TargetUserProfile = $env:USERPROFILE,
    [string]$CodexPath = '',
    [switch]$PreserveExistingPairing,
    [switch]$InstallDrivers,
    [switch]$StartMenu,
    [switch]$Desktop,
    [switch]$LaunchDesktopNow
)

$ErrorActionPreference = 'Stop'

# 0. Verify administrative elevation
$currentIdentity = [Security.Principal.WindowsIdentity]::GetCurrent()
$currentPrincipal = [Security.Principal.WindowsPrincipal]::new($currentIdentity)
if (-not $currentPrincipal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Install-FastDeskComplete.ps1 requires Administrator privileges (Run as Administrator).'
}

$BuildDirFull = (Get-Item -LiteralPath $BuildDirectory).FullName
$SidecarSrc = Join-Path $BuildDirFull 'fastdesk-sidecar.exe'
$DesktopSrc = Join-Path $BuildDirFull 'fastdesk-desktop.exe'
if (-not (Test-Path -LiteralPath $SidecarSrc -PathType Leaf)) {
    throw "Missing fastdesk-sidecar.exe in $BuildDirFull"
}
if (-not (Test-Path -LiteralPath $DesktopSrc -PathType Leaf)) {
    throw "Missing fastdesk-desktop.exe in $BuildDirFull"
}

if ([string]::IsNullOrWhiteSpace($TargetUserProfile) -or -not (Test-Path -LiteralPath $TargetUserProfile -PathType Container)) {
    throw "Invalid TargetUserProfile: $TargetUserProfile"
}
$UserLocalAppData = Join-Path $TargetUserProfile 'AppData\Local'
$UserRoamingAppData = Join-Path $TargetUserProfile 'AppData\Roaming'
$LegacyUserHostDir = Join-Path $UserLocalAppData 'FastDesk-User'
$UserFastDeskLocal = Join-Path $UserLocalAppData 'FastDesk'
$UserFastDeskRoaming = Join-Path $UserRoamingAppData 'FastDesk'
$ProgramDataDir = 'C:\ProgramData\FastDesk'

Write-Host "==> [1/7] Preparing directories & backing up existing FastDesk-User pairing state..."
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
New-Item -ItemType Directory -Force -Path $ProgramDataDir | Out-Null
New-Item -ItemType Directory -Force -Path $UserFastDeskLocal | Out-Null
New-Item -ItemType Directory -Force -Path $UserFastDeskRoaming | Out-Null

$BackupDir = $null
if (Test-Path -LiteralPath $LegacyUserHostDir -PathType Container) {
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $BackupDir = Join-Path $UserLocalAppData ("FastDesk-User-backup-$stamp")
    New-Item -ItemType Directory -Force -Path $BackupDir | Out-Null
    Get-ChildItem -LiteralPath $LegacyUserHostDir -Force | Where-Object { $_.Name -ne 'webview' } | ForEach-Object {
        Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $BackupDir $_.Name) -Recurse -Force
    }
    Write-Host "    Backed up FastDesk-User state to $BackupDir"
}

# Helper for C# PolicyConfig default audio endpoint preservation around VB-Cable install
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;

namespace FastDeskAudioSetup {
    [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
    internal class MMDeviceEnumeratorComObject { }

    [Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    internal interface IMMDeviceEnumerator {
        int EnumAudioEndpoints(int dataFlow, int dwStateMask, out IntPtr ppDevices);
        int GetDefaultAudioEndpoint(int dataFlow, int role, out IMMDevice ppEndpoint);
    }

    [Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    internal interface IMMDevice {
        int Activate(ref Guid iid, int dwClsCtx, IntPtr pActivationParams, out IntPtr ppInterface);
        int OpenPropertyStore(int stgmAccess, out IntPtr ppProperties);
        int GetId([MarshalAs(UnmanagedType.LPWStr)] out string ppstrId);
    }

    [ComImport, Guid("870AF99C-171D-4F9E-AF0D-E63DF40C2BC9")]
    internal class PolicyConfigClientComObject { }

    [Guid("F8679F50-850A-41CF-9C72-430F290290C8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    internal interface IPolicyConfig {
        int GetMixFormat([MarshalAs(UnmanagedType.LPWStr)] string pszDeviceName, IntPtr ppFormat);
        int GetDeviceFormat([MarshalAs(UnmanagedType.LPWStr)] string pszDeviceName, int bDefault, IntPtr ppFormat);
        int ResetDeviceFormat([MarshalAs(UnmanagedType.LPWStr)] string pszDeviceName);
        int SetDeviceFormat([MarshalAs(UnmanagedType.LPWStr)] string pszDeviceName, IntPtr pEndpointFormat, IntPtr mixFormat);
        int GetProcessingPeriod([MarshalAs(UnmanagedType.LPWStr)] string pszDeviceName, int bDefault, IntPtr pmftDefaultPeriod, IntPtr pmftMinimumPeriod);
        int SetProcessingPeriod([MarshalAs(UnmanagedType.LPWStr)] string pszDeviceName, IntPtr pmftPeriod);
        int GetShareMode([MarshalAs(UnmanagedType.LPWStr)] string pszDeviceName, IntPtr pMode);
        int SetShareMode([MarshalAs(UnmanagedType.LPWStr)] string pszDeviceName, IntPtr mode);
        int GetPropertyValue([MarshalAs(UnmanagedType.LPWStr)] string pszDeviceName, int bFxStore, IntPtr key, IntPtr pv);
        int SetPropertyValue([MarshalAs(UnmanagedType.LPWStr)] string pszDeviceName, int bFxStore, IntPtr key, IntPtr pv);
        int SetDefaultEndpoint([MarshalAs(UnmanagedType.LPWStr)] string pszDeviceName, int role);
    }

    public static class EndpointGuard {
        public static string GetDefaultId(int dataFlow, int role) {
            try {
                var enumerator = (IMMDeviceEnumerator)(new MMDeviceEnumeratorComObject());
                IMMDevice dev;
                if (enumerator.GetDefaultAudioEndpoint(dataFlow, role, out dev) == 0 && dev != null) {
                    string id;
                    if (dev.GetId(out id) == 0) return id;
                }
            } catch { }
            return null;
        }

        public static void RestoreDefaultId(string deviceId) {
            if (string.IsNullOrEmpty(deviceId)) return;
            try {
                var policy = (IPolicyConfig)(new PolicyConfigClientComObject());
                for (int role = 0; role <= 2; role++) {
                    policy.SetDefaultEndpoint(deviceId, role);
                }
            } catch { }
        }
    }
}
"@ -ErrorAction SilentlyContinue

Write-Host "==> [2/7] Stopping existing FastDesk instances cleanly before binary update..."
if (Get-Service -Name 'FastDeskService' -ErrorAction SilentlyContinue) {
    sc.exe stop FastDeskService 2>$null | Out-Null
    Start-Sleep -Milliseconds 800
}
Get-Process -Name 'fastdesk-desktop', 'fastdesk-sidecar', 'fastdesk-engine' -ErrorAction SilentlyContinue |
    Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 600

Write-Host "==> [3/7] Installing FastDesk binaries & headless engine..."
$SidecarDst = Join-Path $InstallDir 'fastdesk-sidecar.exe'
$DesktopDst = Join-Path $InstallDir 'fastdesk-desktop.exe'
Copy-Item -LiteralPath $SidecarSrc -Destination $SidecarDst -Force
Copy-Item -LiteralPath $DesktopSrc -Destination $DesktopDst -Force

$EngineOutDir = Join-Path $InstallDir 'engine'
$EngineSrcDir = Join-Path $BuildDirFull 'engine'
if (Test-Path -LiteralPath (Join-Path $EngineSrcDir 'fastdesk-engine.exe') -PathType Leaf) {
    Remove-Item -Recurse -Force $EngineOutDir -ErrorAction SilentlyContinue
    Copy-Item -LiteralPath $EngineSrcDir -Destination $EngineOutDir -Recurse -Force
} elseif (-not (Test-Path -LiteralPath (Join-Path $EngineOutDir 'fastdesk-engine.exe') -PathType Leaf)) {
    $FetchScript = Join-Path (Split-Path -Parent $PSScriptRoot) 'fetch-win-engine.ps1'
    if (Test-Path -LiteralPath $FetchScript -PathType Leaf) {
        & $FetchScript -OutDir $EngineOutDir
    }
}

Write-Host "==> [4/7] Migrating / initializing paired host identity, workspace & Codex AI enrollment..."
$Rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
function New-HexSecret([int]$BytesLen) {
    $buf = New-Object byte[] $BytesLen
    $Rng.GetBytes($buf)
    ($buf | ForEach-Object { $_.ToString('x2') }) -join ''
}
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

# 4a. Host & Client P2P Ed25519 keys (zero pairing loss)
$ServiceKeyDst = Join-Path $ProgramDataDir 'p2p_identity.key'
$ClientKeyDst = Join-Path $UserFastDeskLocal 'p2p_client_identity.key'
$LegacyHostKey = Join-Path $LegacyUserHostDir 'host-identity.key'
$LegacyClientKey = Join-Path $LegacyUserHostDir 'client-identity.key'

if ($PreserveExistingPairing -and (Test-Path -LiteralPath $LegacyHostKey -PathType Leaf)) {
    if ((Get-Item -LiteralPath $LegacyHostKey).Length -eq 32) {
        Copy-Item -LiteralPath $LegacyHostKey -Destination $ServiceKeyDst -Force
        Write-Host "    Migrated host-identity.key -> $ServiceKeyDst (host EndpointId preserved)"
    }
}
if ($PreserveExistingPairing -and (Test-Path -LiteralPath $LegacyClientKey -PathType Leaf)) {
    if ((Get-Item -LiteralPath $LegacyClientKey).Length -eq 32) {
        Copy-Item -LiteralPath $LegacyClientKey -Destination $ClientKeyDst -Force
        Write-Host "    Migrated client-identity.key -> $ClientKeyDst"
    }
}

# 4b. Workspace config (%APPDATA%\FastDesk\workspace.json)
$RoamingWsDst = Join-Path $UserFastDeskRoaming 'workspace.json'
$LegacyWs = Join-Path $LegacyUserHostDir 'workspace.json'
if ($PreserveExistingPairing -and (Test-Path -LiteralPath $LegacyWs -PathType Leaf)) {
    $wsObj = Get-Content -Raw -LiteralPath $LegacyWs -Encoding UTF8 | ConvertFrom-Json
    $wsObj | Add-Member -NotePropertyName 'host_mode_enabled' -NotePropertyValue $true -Force
    [System.IO.File]::WriteAllText($RoamingWsDst, ($wsObj | ConvertTo-Json -Depth 10), $Utf8NoBom)
    Write-Host "    Migrated workspace.json -> $RoamingWsDst (host_mode_enabled=true)"
}

# 4c. Sidecar config (C:\ProgramData\FastDesk\sidecar.json)
$ServiceCfgDst = Join-Path $ProgramDataDir 'sidecar.json'
$LegacySidecarCfg = Join-Path $LegacyUserHostDir 'sidecar.json'
if ($PreserveExistingPairing -and (Test-Path -LiteralPath $LegacySidecarCfg -PathType Leaf)) {
    $scObj = Get-Content -Raw -LiteralPath $LegacySidecarCfg -Encoding UTF8 | ConvertFrom-Json
    $scObj | Add-Member -NotePropertyName 'listen' -NotePropertyValue '0.0.0.0:27995' -Force
    if (-not $scObj.PSObject.Properties['media_port'] -or [int]$scObj.media_port -le 0) {
        $scObj | Add-Member -NotePropertyName 'media_port' -NotePropertyValue 37989 -Force
    }
    if ((Test-Path -LiteralPath $RoamingWsDst -PathType Leaf)) {
        $wsSync = Get-Content -Raw -LiteralPath $RoamingWsDst -Encoding UTF8 | ConvertFrom-Json
        if ($wsSync.passphrase) {
            $scObj | Add-Member -NotePropertyName 'workspace_passphrase' -NotePropertyValue $wsSync.passphrase -Force
        }
        if ($wsSync.PSObject.Properties['kdf_version']) {
            $scObj | Add-Member -NotePropertyName 'kdf_version' -NotePropertyValue $wsSync.kdf_version -Force
        }
    }
    [System.IO.File]::WriteAllText($ServiceCfgDst, ($scObj | ConvertTo-Json -Depth 10), $Utf8NoBom)
    Write-Host "    Migrated sidecar.json -> $ServiceCfgDst (listen=0.0.0.0:27995)"
} elseif (-not (Test-Path -LiteralPath $ServiceCfgDst -PathType Leaf)) {
    $Cfg = @{
        listen = '0.0.0.0:27995'
        trust_token = (New-HexSecret 32)
        workspace_passphrase = ''
        rendezvous_url = ''
        relay_url = ''
        invite_code = ''
        media_port = 37989
        enable_lan_mdns = $true
    }
    [System.IO.File]::WriteAllText($ServiceCfgDst, ($Cfg | ConvertTo-Json -Depth 6), $Utf8NoBom)
}
Remove-Item -LiteralPath (Join-Path $ProgramDataDir 'host_paused.flag') -Force -ErrorAction SilentlyContinue

# 4d. User-session AI assistant enrollment & Codex CLI path
$LegacyAssistant = Join-Path $LegacyUserHostDir 'assistant.json'
$AssistantDst = Join-Path $UserFastDeskLocal 'assistant.json'
if ($PreserveExistingPairing -and (Test-Path -LiteralPath $LegacyAssistant -PathType Leaf)) {
    Copy-Item -LiteralPath $LegacyAssistant -Destination $AssistantDst -Force
    Write-Host "    Migrated assistant.json -> $AssistantDst"
}

$ResolvedCodex = $null
if (-not [string]::IsNullOrWhiteSpace($CodexPath) -and (Test-Path -LiteralPath $CodexPath -PathType Leaf)) {
    $ResolvedCodex = (Get-Item -LiteralPath $CodexPath).FullName
} else {
    $pkg = Get-AppxPackage -AllUsers -Name 'OpenAI.Codex' -ErrorAction SilentlyContinue |
        Sort-Object Version -Descending | Select-Object -First 1
    if (-not $pkg) {
        $pkg = Get-AppxPackage -Name 'OpenAI.Codex' -ErrorAction SilentlyContinue |
            Sort-Object Version -Descending | Select-Object -First 1
    }
    if ($pkg -and $pkg.InstallLocation) {
        $cand = Join-Path $pkg.InstallLocation 'app\resources\codex.exe'
        if (Test-Path -LiteralPath $cand -PathType Leaf) {
            $ResolvedCodex = $cand
        }
    }
}
if ($ResolvedCodex) {
    [System.IO.File]::WriteAllText((Join-Path $UserFastDeskLocal 'codex-path.txt'), $ResolvedCodex, $Utf8NoBom)
    [System.IO.File]::WriteAllText((Join-Path $ProgramDataDir 'codex-path.txt'), $ResolvedCodex, $Utf8NoBom)
    Write-Host "    Registered Codex CLI -> $ResolvedCodex"
}

# Ensure target interactive user owns their user-profile FastDesk directories (not root-locked by elevation)
$TargetUserName = Split-Path -Leaf $TargetUserProfile
foreach ($uDir in @($UserFastDeskLocal, $UserFastDeskRoaming)) {
    icacls.exe $uDir /grant "${TargetUserName}:(OI)(CI)F" /T /Q | Out-Null
}

if ($InstallDrivers) {
    Write-Host "==> [5/7] Installing & verifying signed virtual drivers (SudoVDA, ViGEmBus, VB-Cable)..."
    $DriverCache = Join-Path $env:TEMP 'fastdesk-driver-cache'
    New-Item -ItemType Directory -Force -Path $DriverCache | Out-Null

    # 5a. SudoVDA Virtual Display Adapter (Mobile Large-Text Super Screen)
    $hasVda = Get-PnpDevice -Class Display -ErrorAction SilentlyContinue |
        Where-Object { $_.FriendlyName -like '*SudoMaker*' -and $_.Status -eq 'OK' }
    if (-not $hasVda) {
        $VdaDir = Join-Path $EngineOutDir 'drivers\sudovda'
        New-Item -ItemType Directory -Force -Path $VdaDir | Out-Null
        $VdaDll = Join-Path $VdaDir 'SudoVDA.dll'
        $NefconExe = Join-Path $VdaDir 'nefconc.exe'
        if (-not ((Test-Path -LiteralPath $VdaDll -PathType Leaf) -and (Test-Path -LiteralPath $NefconExe -PathType Leaf))) {
            Write-Host "    Fetching signed SudoVDA.dll & nefconc.exe from upstream v0.4.6 driver archive..."
            $SevenZip = @('C:\Program Files\7-Zip\7z.exe', 'C:\Program Files (x86)\7-Zip\7z.exe') |
                Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
            if (-not $SevenZip) {
                $SevenZr = Join-Path $DriverCache '7zr.exe'
                $Full7z = Join-Path $DriverCache '7z2409-x64.exe'
                if (-not (Test-Path -LiteralPath $SevenZr)) {
                    curl.exe -fsSL -L -o $SevenZr 'https://www.7-zip.org/a/7zr.exe'
                }
                if (-not (Test-Path -LiteralPath $Full7z)) {
                    curl.exe -fsSL -L -o $Full7z 'https://www.7-zip.org/a/7z2409-x64.exe'
                }
                & $SevenZr x $Full7z "-o$DriverCache\7zbin" -y | Out-Null
                $SevenZip = Join-Path $DriverCache '7zbin\7z.exe'
            }
            $ApolloExe = Join-Path $DriverCache 'Apollo-0.4.6.exe'
            if (-not (Test-Path -LiteralPath $ApolloExe)) {
                curl.exe -fsSL -L -o $ApolloExe 'https://github.com/ClassicOldSong/Apollo/releases/download/v0.4.6/Apollo-0.4.6.exe'
            }
            & $SevenZip x $ApolloExe "-o$DriverCache\apollo_vda" 'drivers\sudovda\*' -r -y | Out-Null
            Copy-Item -Path "$DriverCache\apollo_vda\drivers\sudovda\*" -Destination $VdaDir -Force
        }
        $VdaInf = Join-Path $VdaDir 'SudoVDA.inf'
        $VdaCer = Join-Path $VdaDir 'sudovda.cer'
        if ((Test-Path -LiteralPath $VdaInf -PathType Leaf) -and (Test-Path -LiteralPath $NefconExe -PathType Leaf)) {
            if ((Get-AuthenticodeSignature -LiteralPath $NefconExe).Status -ne 'Valid') {
                throw 'Refusing to run nefconc.exe: Authenticode signature is not Valid'
            }
            Write-Host "    Installing SudoVDA UMDF virtual display driver via nefconc..."
            Push-Location $VdaDir
            try {
                if (Test-Path -LiteralPath $VdaCer -PathType Leaf) {
                    & "$env:SystemRoot\System32\certutil.exe" -addstore -f root 'sudovda.cer' | Out-Null
                    & "$env:SystemRoot\System32\certutil.exe" -addstore -f TrustedPublisher 'sudovda.cer' | Out-Null
                }
                if ((Get-AuthenticodeSignature -LiteralPath $VdaDll).Status -ne 'Valid') {
                    throw 'Refusing to install SudoVDA.dll: Authenticode signature is not Valid'
                }
                & $NefconExe --remove-device-node --hardware-id 'root\sudomaker\sudovda' --class-guid '4D36E968-E325-11CE-BFC1-08002BE10318' | Out-Null
                & $NefconExe --create-device-node --class-name Display --class-guid '4D36E968-E325-11CE-BFC1-08002BE10318' --hardware-id 'root\sudomaker\sudovda' | Out-Null
                & $NefconExe --install-driver --inf-path 'SudoVDA.inf' | Out-Null
            } finally {
                Pop-Location
            }
            Start-Sleep -Seconds 2
        } else {
            Write-Warning "SudoVDA files incomplete at $VdaDir"
        }
    } else {
        Write-Host "    SudoVDA virtual display driver already active."
    }

    # 5b. Signed ViGEmBus 1.22.0 Virtual Gamepad Driver
    $hasVigem = Get-Service -Name 'ViGEmBus' -ErrorAction SilentlyContinue
    if (-not $hasVigem) {
        $VigemExe = Join-Path $DriverCache 'ViGEmBus_1.22.0_x64_x86_arm64.exe'
        $VigemUrl = 'https://github.com/nefarius/ViGEmBus/releases/download/v1.22.0/ViGEmBus_1.22.0_x64_x86_arm64.exe'
        if (-not (Test-Path -LiteralPath $VigemExe -PathType Leaf)) {
            Write-Host "    Downloading signed ViGEmBus v1.22.0..."
            curl.exe -fsSL -L -o $VigemExe $VigemUrl
            if ($LASTEXITCODE -ne 0) { throw "Failed to download ViGEmBus from $VigemUrl" }
        }
        $sig = Get-AuthenticodeSignature -LiteralPath $VigemExe
        if ($sig.Status -ne 'Valid') {
            throw "Refusing to install ViGEmBus: Authenticode signature status is $($sig.Status)"
        }
        Write-Host "    Installing signed ViGEmBus v1.22.0 (Signer: $($sig.SignerCertificate.Subject))..."
        $p = Start-Process -FilePath $VigemExe -ArgumentList '/exenoui', '/qn', '/norestart' -Wait -PassThru
        if ($p.ExitCode -notin @(0, 3010)) {
            Write-Warning "ViGEmBus installer exited with code $($p.ExitCode)"
        }
        Start-Sleep -Seconds 2
    } else {
        Write-Host "    ViGEmBus virtual gamepad driver already installed."
    }

    # 5c. Signed VB-Cable Virtual Audio Device (preserving user's default speaker & mic!)
    $hasCable = Get-PnpDevice -Class AudioEndpoint -ErrorAction SilentlyContinue |
        Where-Object { $_.Status -eq 'OK' -and $_.FriendlyName -match 'CABLE Input|VB-Audio Virtual|FastDesk' }
    if (-not $hasCable) {
        $prevRender = [FastDeskAudioSetup.EndpointGuard]::GetDefaultId(0, 0)
        $prevCapture = [FastDeskAudioSetup.EndpointGuard]::GetDefaultId(1, 0)

        $VbZip = Join-Path $DriverCache 'VBCABLE_Driver_Pack45.zip'
        $VbDir = Join-Path $DriverCache 'vbcable_extract'
        if (-not (Test-Path -LiteralPath $VbZip -PathType Leaf)) {
            Write-Host "    Downloading signed VB-CABLE Virtual Audio Driver..."
            curl.exe -fsSL -L -o $VbZip 'https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack45.zip'
            if ($LASTEXITCODE -ne 0) {
                curl.exe -fsSL -L -o $VbZip 'https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack43.zip'
                if ($LASTEXITCODE -ne 0) { throw 'Failed to download VB-CABLE driver package' }
            }
        }
        Remove-Item -Recurse -Force $VbDir -ErrorAction SilentlyContinue
        New-Item -ItemType Directory -Force -Path $VbDir | Out-Null
        Expand-Archive -LiteralPath $VbZip -DestinationPath $VbDir -Force

        $VbInf = Get-ChildItem -LiteralPath $VbDir -Filter '*cable64*.inf' -Recurse | Select-Object -First 1
        $VbSetup = Join-Path $VbDir 'VBCABLE_Setup_x64.exe'
        if ($VbInf) {
            $VbCat = Get-ChildItem -LiteralPath $VbInf.DirectoryName -Filter '*.cat' | Select-Object -First 1
            if (-not $VbCat -or (Get-AuthenticodeSignature -LiteralPath $VbCat.FullName).Status -ne 'Valid') {
                throw 'Refusing to install VB-Cable: catalog Authenticode signature is not Valid'
            }
        } elseif (Test-Path -LiteralPath $VbSetup -PathType Leaf) {
            if ((Get-AuthenticodeSignature -LiteralPath $VbSetup).Status -ne 'Valid') {
                throw 'Refusing to install VB-Cable: setup Authenticode signature is not Valid'
            }
        }

        Write-Host "    Installing signed VB-CABLE Virtual Audio Device..."
        if (Test-Path -LiteralPath $VbSetup -PathType Leaf) {
            Push-Location $VbDir
            try {
                Start-Process -FilePath $VbSetup -ArgumentList '-i', '-h' -Wait | Out-Null
            } finally {
                Pop-Location
            }
        } elseif ($VbInf) {
            pnputil.exe /add-driver $VbInf.FullName /install | Out-Null
        }
        Start-Sleep -Seconds 3

        # Restore user's physical speaker & microphone as default endpoints so VB-Cable never mutes audio
        [FastDeskAudioSetup.EndpointGuard]::RestoreDefaultId($prevRender)
        [FastDeskAudioSetup.EndpointGuard]::RestoreDefaultId($prevCapture)
        Write-Host "    Restored user's default playback & capture endpoints."
    } else {
        Write-Host "    Virtual audio cable already active."
    }
} else {
    Write-Host "==> [5/7] Skipping driver installation (-InstallDrivers not set)."
}

Write-Host "==> [6/7] Configuring Windows Defender Firewall & registering FastDeskService..."
$fwNames = @(
    'FastDesk P2P & Media',
    'FastDesk Control TCP',
    'FastDesk App Inbound',
    'FastDesk Host Service Inbound'
)
foreach ($n in $fwNames) {
    Remove-NetFirewallRule -DisplayName $n -ErrorAction SilentlyContinue | Out-Null
}
New-NetFirewallRule -DisplayName 'FastDesk P2P & Media' -Direction Inbound -Profile Any -Protocol UDP -LocalPort 27995,37998-38000,5353 -Action Allow | Out-Null
New-NetFirewallRule -DisplayName 'FastDesk Control TCP' -Direction Inbound -Profile Any -Protocol TCP -LocalPort 27995,37984,37989,38010 -Action Allow | Out-Null
New-NetFirewallRule -DisplayName 'FastDesk App Inbound' -Direction Inbound -Profile Any -Program $DesktopDst -Action Allow | Out-Null
New-NetFirewallRule -DisplayName 'FastDesk Host Service Inbound' -Direction Inbound -Profile Any -Program $SidecarDst -Action Allow | Out-Null

Unregister-ScheduledTask -TaskName 'FastDeskSidecar' -Confirm:$false -ErrorAction SilentlyContinue | Out-Null
if (Get-Service -Name 'FastDeskService' -ErrorAction SilentlyContinue) {
    Stop-Service -Name 'FastDeskService' -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 500
    sc.exe delete FastDeskService 2>$null | Out-Null
    Start-Sleep -Milliseconds 500
}
$svcBin = "`"$SidecarDst`" --service"
New-Service -Name 'FastDeskService' `
    -BinaryPathName $svcBin `
    -DisplayName 'FastDesk Native Remote Host' `
    -Description 'FastDesk unattended remote host supervisor (SudoVDA virtual display, lock-screen capture, P2P QUIC, and privilege-separated user AI bridge).' `
    -StartupType Automatic | Out-Null
sc.exe failure FastDeskService reset= 60 actions= restart/2000/restart/5000/restart/10000 | Out-Null
Start-Service -Name 'FastDeskService'

Write-Host "==> [7/7] Configuring user-session tray autostart & shortcuts..."
$RunVal = "`"$DesktopDst`" --background"
reg.exe add 'HKCU\Software\Microsoft\Windows\CurrentVersion\Run' /v 'FastDesk' /t REG_SZ /d $RunVal /f | Out-Null

$Wsh = New-Object -ComObject WScript.Shell
$ShortcutTargets = @()
if ($StartMenu) {
    $ShortcutTargets += (Join-Path $UserRoamingAppData 'Microsoft\Windows\Start Menu\Programs\FastDesk.lnk')
}
if ($Desktop) {
    $ShortcutTargets += (Join-Path (Join-Path $TargetUserProfile 'Desktop') 'FastDesk.lnk')
}
foreach ($lnkPath in $ShortcutTargets) {
    $parent = Split-Path -Parent $lnkPath
    if (Test-Path -LiteralPath $parent -PathType Container) {
        $lnk = $Wsh.CreateShortcut($lnkPath)
        $lnk.TargetPath = $DesktopDst
        $lnk.WorkingDirectory = $InstallDir
        $lnk.IconLocation = "$DesktopDst,0"
        $lnk.Description = 'FastDesk Remote Desktop & AI Control'
        $lnk.Save()
    }
}

# Retire old "FastDesk User.lnk" shortcut so user doesn't accidentally launch conflicting User-Host mode
foreach ($oldLnk in @(
    (Join-Path $UserRoamingAppData 'Microsoft\Windows\Start Menu\Programs\FastDesk User.lnk'),
    (Join-Path (Join-Path $TargetUserProfile 'Desktop') 'FastDesk User.lnk')
)) {
    if (Test-Path -LiteralPath $oldLnk -PathType Leaf) {
        Remove-Item -LiteralPath $oldLnk -Force -ErrorAction SilentlyContinue
    }
}

# Wait up to 12s for FastDeskService session-host to bind :27995 (bypassing any system HTTP proxy)
$healthy = $false
$prevEap = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
for ($i = 0; $i -lt 30; $i++) {
    $rawHealth = (& curl.exe -fsS --noproxy '*' --max-time 2 'http://127.0.0.1:27995/v1/health' 2>$null)
    if ($LASTEXITCODE -eq 0 -and $rawHealth) {
        try {
            $resp = $rawHealth | ConvertFrom-Json
            if ($resp.ok -eq $true) {
                $healthy = $true
                break
            }
        } catch { }
    }
    Start-Sleep -Milliseconds 400
}
$ErrorActionPreference = $prevEap

if ($LaunchDesktopNow) {
    # Launch fastdesk-desktop.exe under the non-elevated interactive explorer token via Explorer COM shell!
    explorer.exe $DesktopDst
}

$svcState = (Get-Service -Name 'FastDeskService' -ErrorAction SilentlyContinue).Status
Write-Host ""
Write-Host "=========================================================="
Write-Host " FastDesk Complete Dual-Mode Installation Summary"
Write-Host "=========================================================="
Write-Host "  FastDeskService : $svcState (Health Ready: $healthy)"
Write-Host "  Install Dir     : $InstallDir"
Write-Host "  Backup Dir      : $(if ($BackupDir) { $BackupDir } else { 'N/A' })"
Write-Host "  Codex AI CLI    : $(if ($ResolvedCodex) { $ResolvedCodex } else { 'Not Found' })"
Write-Host "=========================================================="
