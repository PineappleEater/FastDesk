param(
    [string]$OutDir = "dist-win-stage\engine",
    [string]$Tag = "engine-v0.4.6-headless-1",
    [string]$ExpectedSha256 = "5FC4B13127E63FB3DBAF0838F58C3D787362BA59BE623D2958DAD4F4F0B45817"
)

$ErrorActionPreference = "Stop"
$ZipName = "fastdesk-engine-win-x64-$Tag.zip"
$Url = "https://github.com/PineappleEater/FastDesk/releases/download/$Tag/fastdesk-engine-win-x64.zip"
$TmpZip = Join-Path $env:TEMP $ZipName

function Test-EngineHash([string]$Path, [string]$Expected) {
    if ([string]::IsNullOrWhiteSpace($Expected)) { return $true }
    if (-not (Test-Path $Path)) { return $false }
    $Actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToUpperInvariant()
    return $Actual -eq $Expected.Trim().ToUpperInvariant()
}

if ((Test-Path $TmpZip) -and -not (Test-EngineHash $TmpZip $ExpectedSha256)) {
    Write-Host "==> Cached $ZipName failed SHA-256 verification; re-downloading..."
    Remove-Item -Force $TmpZip -ErrorAction SilentlyContinue
}

if (-not (Test-Path $TmpZip)) {
    Write-Host "==> Downloading pure headless FastDesk Windows streaming engine ($Tag)..."
    curl.exe -fsSL -L -o $TmpZip $Url
    if ($LASTEXITCODE -ne 0) { throw "Failed to download $Url" }
}

if (-not (Test-EngineHash $TmpZip $ExpectedSha256)) {
    $Actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $TmpZip).Hash
    Remove-Item -Force $TmpZip -ErrorAction SilentlyContinue
    throw "SHA-256 mismatch for $ZipName (expected $ExpectedSha256, got $Actual)"
}

Remove-Item -Recurse -Force $OutDir -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
Expand-Archive -LiteralPath $TmpZip -DestinationPath $OutDir -Force

if (-not (Test-Path (Join-Path $OutDir "fastdesk-engine.exe"))) {
    throw "Failed to extract fastdesk-engine.exe into $OutDir"
}
Write-Host "==> Pure headless fastdesk-engine.exe verified & ready at $OutDir"
