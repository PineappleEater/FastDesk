<#
.SYNOPSIS
Stages a versioned FastDesk User build for the current Windows user.
.EXAMPLE
.\Install-FastDeskUser.ps1 -BuildDirectory C:\build\fastdesk -BuildId track2-abcdef1 -StartMenu -Desktop
.NOTES
BuildDirectory contains fastdesk-desktop.exe and fastdesk-sidecar.exe from the same build.
Start the program with the optional shortcut or its installed Start-FastDeskUser.ps1.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$BuildDirectory,
    [Parameter(Mandatory)][string]$BuildId,
    [string]$CodexPath,
    [switch]$StartMenu,
    [switch]$Desktop
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'FastDeskUser.Common.ps1')

Assert-FastDeskUserBuildId $BuildId
$source = (Get-Item -LiteralPath $BuildDirectory).FullName
$root = Get-FastDeskUserInstallRoot
$destination = Join-Path $root $BuildId
Assert-FastDeskUserDirectory (Split-Path -Parent $root)
Assert-FastDeskUserDirectory $root
Assert-FastDeskUserDirectory $destination

$hashes = [ordered]@{}
$platform = $null
foreach ($file in $FastDeskUserExecutables) {
    $path = Join-Path $source $file
    $machine = Get-FastDeskUserMachine $path
    if ($platform -and $platform -ne $machine) {
        throw 'The desktop and host executables target different architectures.'
    }
    $platform = $machine
    $hashes[$file] = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
}

$explicitCodex = if ($CodexPath) { Resolve-FastDeskUserCodex $CodexPath }
$launcher = Join-Path $destination 'Start-FastDeskUser.ps1'
$powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
$shortcutArgs = '-NoProfile -File "{0}"' -f $launcher
$shell = if ($StartMenu -or $Desktop) { New-Object -ComObject WScript.Shell }
$shortcutFolders = @()
if ($StartMenu) { $shortcutFolders += [Environment]::GetFolderPath('Programs') }
if ($Desktop) { $shortcutFolders += [Environment]::GetFolderPath('DesktopDirectory') }

foreach ($folder in $shortcutFolders) {
    if (-not $folder -or -not (Test-Path -LiteralPath $folder -PathType Container)) {
        throw 'Windows did not provide the current user shortcut directory.'
    }
    $shortcutPath = Join-Path $folder 'FastDesk User.lnk'
    if (Test-Path -LiteralPath $shortcutPath) {
        $link = $shell.CreateShortcut($shortcutPath)
        $existing = [regex]::Match($link.Arguments, '^-NoProfile -File "([^"\r\n]+)"$')
        $existingLauncher = if ($existing.Success) { $existing.Groups[1].Value }
        $existingBuild = if ($existingLauncher) { Split-Path -Parent $existingLauncher }
        if ($link.TargetPath -ine $powershell -or -not $existingBuild -or
            (Split-Path -Leaf $existingLauncher) -ine 'Start-FastDeskUser.ps1' -or
            (Split-Path -Parent $existingBuild) -ine $root -or
            -not (Test-Path -LiteralPath (Join-Path $existingBuild 'build.json') -PathType Leaf)) {
            throw "A different shortcut already uses $shortcutPath. Choose a different location or keep the existing shortcut."
        }
    }
}

if (Test-Path -LiteralPath $destination) {
    $installed = Read-FastDeskUserBuild $destination
    foreach ($file in $FastDeskUserExecutables) {
        if ($installed.sha256.PSObject.Properties[$file].Value -cne $hashes[$file]) {
            throw "Build $BuildId is already installed with different files. Choose a new build ID."
        }
    }
    if ($explicitCodex) {
        $configured = Join-Path $destination 'codex-path.txt'
        if (-not (Test-Path -LiteralPath $configured -PathType Leaf) -or
            (Get-Content -Raw -LiteralPath $configured).Trim() -ine $explicitCodex) {
            throw 'This build already has a different Codex configuration. Use a new build ID or pass -CodexPath to the launcher.'
        }
    }
} else {
    New-Item -Path $root -ItemType Directory -Force | Out-Null
    $staging = Join-Path $root ('.staging-' + [Guid]::NewGuid().ToString('N'))
    $files = $FastDeskUserExecutables + @('FastDeskUser.Common.ps1', 'Start-FastDeskUser.ps1', 'build.json', 'codex-path.txt')
    New-Item -Path $staging -ItemType Directory | Out-Null
    try {
        foreach ($file in $FastDeskUserExecutables) {
            $copy = Join-Path $staging $file
            Copy-Item -LiteralPath (Join-Path $source $file) -Destination $copy
            if ((Get-FileHash -LiteralPath $copy -Algorithm SHA256).Hash -cne $hashes[$file]) {
                throw "Build output changed during copy: $file."
            }
        }
        foreach ($file in @('FastDeskUser.Common.ps1', 'Start-FastDeskUser.ps1')) {
            Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination (Join-Path $staging $file)
        }
        $manifest = @{ schema = 1; build = $BuildId; sha256 = $hashes }
        [IO.File]::WriteAllText((Join-Path $staging 'build.json'), ($manifest | ConvertTo-Json))
        if ($explicitCodex) {
            [IO.File]::WriteAllText((Join-Path $staging 'codex-path.txt'), $explicitCodex, [Text.Encoding]::UTF8)
        }
        [IO.Directory]::Move($staging, $destination)
    } finally {
        if (Test-Path -LiteralPath $staging -PathType Container) {
            foreach ($file in $files) {
                Remove-Item -LiteralPath (Join-Path $staging $file) -ErrorAction SilentlyContinue
            }
            [IO.Directory]::Delete($staging)
        }
    }
}

foreach ($folder in $shortcutFolders) {
    $link = $shell.CreateShortcut((Join-Path $folder 'FastDesk User.lnk'))
    $link.TargetPath = $powershell
    $link.Arguments = $shortcutArgs
    $link.WorkingDirectory = $destination
    $link.IconLocation = (Join-Path $destination 'fastdesk-desktop.exe') + ',0'
    $link.Description = 'Start the current-user FastDesk build'
    $link.WindowStyle = 7
    $link.Save()
}

Write-Host "Installed FastDesk User $BuildId at $destination"
Write-Host ("Launch: & '" + $launcher.Replace("'", "''") + "'")
Write-Host 'MCP stdio configuration for your local client:'
@{
    command = Join-Path $destination 'fastdesk-sidecar.exe'
    args = @('--mcp')
    env = @{ FASTDESK_USER_HOST = '1' }
} | ConvertTo-Json -Depth 3
