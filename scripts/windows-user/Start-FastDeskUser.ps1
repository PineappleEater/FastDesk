# Start the installed FastDesk User build from a non-elevated Windows session.
[CmdletBinding()]
param([string]$CodexPath)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'FastDeskUser.Common.ps1')

$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)
if ($identity.IsSystem -or $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Start FastDesk User from your regular Windows session without Run as administrator.'
}

$build = Read-FastDeskUserBuild $PSScriptRoot
$installRoot = (Get-FastDeskUserInstallRoot) + '\'
$running = Get-Process -Name 'fastdesk-desktop', 'fastdesk-sidecar' -ErrorAction SilentlyContinue
foreach ($process in $running) {
    $path = $process.Path
    if ($path -and $path.StartsWith($installRoot, [StringComparison]::OrdinalIgnoreCase) -and
        (Split-Path -Parent $path) -ine $PSScriptRoot) {
        throw 'Another FastDesk User build is running. Quit it from the notification area before opening this build.'
    }
}

$configured = Join-Path $PSScriptRoot 'codex-path.txt'
if ($CodexPath) {
    $resolvedCodex = Resolve-FastDeskUserCodex $CodexPath
} elseif (Test-Path -LiteralPath $configured -PathType Leaf) {
    $saved = (Get-Content -Raw -LiteralPath $configured).Trim()
    try {
        $resolvedCodex = Resolve-FastDeskUserCodex $saved
    } catch {
        Write-Warning 'The configured Codex executable is unavailable. Checking the installed Codex app.'
        $resolvedCodex = Resolve-FastDeskUserCodex
    }
} else {
    $resolvedCodex = Resolve-FastDeskUserCodex
}
$previousHost = [Environment]::GetEnvironmentVariable('FASTDESK_USER_HOST', 'Process')
$previousCodex = [Environment]::GetEnvironmentVariable('FASTDESK_CODEX_BIN', 'Process')
try {
    $env:FASTDESK_USER_HOST = '1'
    [Environment]::SetEnvironmentVariable('FASTDESK_CODEX_BIN', $resolvedCodex, 'Process')
    $desktop = Start-Process -FilePath (Join-Path $PSScriptRoot 'fastdesk-desktop.exe') `
        -WorkingDirectory $PSScriptRoot -WindowStyle Normal -PassThru
} finally {
    [Environment]::SetEnvironmentVariable('FASTDESK_USER_HOST', $previousHost, 'Process')
    [Environment]::SetEnvironmentVariable('FASTDESK_CODEX_BIN', $previousCodex, 'Process')
}
if ($desktop.WaitForExit(1000) -and $desktop.ExitCode -ne 0) {
    throw "FastDesk User build $($build.build) exited during launch with code $($desktop.ExitCode)."
}
