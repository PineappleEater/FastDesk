[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('Chrome', 'VSCode')]
    [string]$Application,

    [string]$ExecutablePath,

    [ValidateSet(1, 2)]
    [int]$EditorLine = 1
)

$ErrorActionPreference = 'Stop'

if (!$ExecutablePath) {
    if ($Application -eq 'Chrome') {
        $applicationPaths = @(
            (Join-Path $env:ProgramFiles 'Google\Chrome\Application\chrome.exe'),
            (Join-Path $env:LOCALAPPDATA 'Google\Chrome\Application\chrome.exe')
        )
    } else {
        $applicationPaths = @(
            (Join-Path $env:LOCALAPPDATA 'Programs\Microsoft VS Code\Code.exe'),
            (Join-Path $env:ProgramFiles 'Microsoft VS Code\Code.exe')
        )
    }
    $ExecutablePath = $applicationPaths | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } |
        Select-Object -First 1
}
if (!$ExecutablePath -or !(Test-Path -LiteralPath $ExecutablePath -PathType Leaf)) {
    throw 'Supply the full path to the application executable with -ExecutablePath.'
}
$ExecutablePath = (Resolve-Path -LiteralPath $ExecutablePath).Path
$expectedExecutable = if ($Application -eq 'Chrome') { 'chrome.exe' } else { 'Code.exe' }
if ([System.IO.Path]::GetFileName($ExecutablePath) -ine $expectedExecutable) {
    throw "Expected the $expectedExecutable application executable."
}

$fixtureDirectory = Join-Path ([System.IO.Path]::GetTempPath()) ('FastDesk-Selection-' + [guid]::NewGuid().ToString('N'))
$profileDirectory = Join-Path $fixtureDirectory 'profile'
New-Item -Path $profileDirectory -ItemType Directory | Out-Null
$launchArguments = @('--user-data-dir="' + $profileDirectory + '"')

if ($Application -eq 'Chrome') {
    $fixture = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot 'selection.html')).Path
    $fixtureUri = [uri]$fixture
    $launchArguments += @(
        ('--app="' + $fixtureUri.AbsoluteUri + '"'),
        '--no-first-run',
        '--no-default-browser-check',
        '--disable-background-networking',
        '--disable-component-update'
    )
} else {
    $profileSettings = Join-Path $profileDirectory 'User'
    $extensionDirectory = Join-Path $fixtureDirectory 'extensions'
    New-Item -Path $profileSettings, $extensionDirectory -ItemType Directory | Out-Null
    $settings = @{
        'editor.accessibilitySupport' = 'on'
        'editor.editContext' = $true
        'editor.renderRichScreenReaderContent' = $true
        'editor.fontSize' = 24
        'editor.minimap.enabled' = $false
        'extensions.autoCheckUpdates' = $false
        'extensions.autoUpdate' = $false
        'telemetry.telemetryLevel' = 'off'
        'update.mode' = 'none'
        'workbench.startupEditor' = 'none'
    }
    $settings | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $profileSettings 'settings.json') -Encoding UTF8
    $fixture = Join-Path $fixtureDirectory 'selection-editor.txt'
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'selection-editor.txt') -Destination $fixture
    $editorLocation = '{0}:{1}:1' -f $fixture, $EditorLine
    $launchArguments += @(
        ('--extensions-dir="' + $extensionDirectory + '"'),
        '--disable-extensions',
        '--skip-welcome',
        '--skip-release-notes',
        '--force-renderer-accessibility',
        '--enable-features=UiaProvider',
        '--new-window',
        '--goto',
        ('"' + $editorLocation + '"')
    )
}

$fixtureProcess = Start-Process -FilePath $ExecutablePath -ArgumentList $launchArguments -WindowStyle Normal -PassThru
[PSCustomObject]@{
    Application = $Application
    ProcessId = $fixtureProcess.Id
    Fixture = $fixture
    IsolatedProfile = $profileDirectory
}
