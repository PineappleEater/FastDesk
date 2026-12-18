param(
    [Parameter(Mandatory)] [string] $Binary,
    [Parameter(Mandatory)] [string] $ReportPath,
    [ValidateRange(1, 10000)] [int] $Rounds = 40,
    [string] $Adb,
    [string] $Serial
)

$ErrorActionPreference = 'Stop'
$Binary = (Resolve-Path -LiteralPath $Binary).Path
if ($Serial -and -not $Adb) { throw '-Serial requires -Adb' }
$adbArgs = @()
if ($Serial) { $adbArgs = @('-s', $Serial) }
$remote = '/data/local/tmp/fastdesk-kdf-bench-' + [guid]::NewGuid().ToString('N')

function Invoke-Benchmark {
    param([string[]] $BenchmarkArgs)
    if ($Adb) {
        $result = & $Adb @adbArgs shell $remote @BenchmarkArgs
    } else {
        $result = & $Binary @BenchmarkArgs
    }
    if ($LASTEXITCODE -ne 0) {
        throw "Benchmark failed ($LASTEXITCODE): $($BenchmarkArgs -join ' ') $result"
    }
    if (@($result).Count -ne 1) { throw "Expected one CSV line, received: $result" }
    $result
}

try {
    if ($Adb) {
        & $Adb @adbArgs push $Binary $remote | Out-Host
        if ($LASTEXITCODE -ne 0) { throw 'adb push failed' }
        & $Adb @adbArgs shell chmod 700 $remote
        if ($LASTEXITCODE -ne 0) { throw 'adb chmod failed' }
    }

    $data = @(
        Invoke-Benchmark @('--header')
        foreach ($profile in @('19-2-1', '32-3-1', '64-2-1', '64-3-2')) {
            foreach ($workers in 1, 2) {
                Invoke-Benchmark @($profile, [string] $workers, [string] $Rounds)
            }
        }
    )
    Set-Content -LiteralPath $ReportPath -Encoding ascii -NoNewline -Value (($data -join "`n") + "`n")
} finally {
    if ($Adb) {
        & $Adb @adbArgs shell rm -f $remote
        if ($LASTEXITCODE -ne 0) { throw "adb cleanup failed for $remote" }
    }
}
