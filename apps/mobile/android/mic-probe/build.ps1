param(
    [string]$JavaHome = $env:JAVA_HOME,
    [string]$AndroidSdk = "$env:LOCALAPPDATA/Android/Sdk",
    [string]$BuildTools = '35.0.1',
    [string]$NativeCore,
    [switch]$CorePrepare,
    [string]$SigningKey
)

$ErrorActionPreference = 'Stop'

function Invoke-BuildStep {
    param([string]$Program, [string[]]$Arguments)
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$([IO.Path]::GetFileName($Program)) failed (exit $LASTEXITCODE)"
    }
}

if (-not $JavaHome) {
    $javac = Get-Command javac -ErrorAction SilentlyContinue
    if ($javac) { $JavaHome = Split-Path (Split-Path $javac.Source) }
}
if (-not $JavaHome) { throw 'Provide -JavaHome with the path to a JDK.' }

$javaBin = Join-Path $JavaHome 'bin'
$androidJar = Join-Path $AndroidSdk 'platforms/android-35/android.jar'
$tools = Join-Path $AndroidSdk "build-tools/$BuildTools"
$required = @(
    (Join-Path $javaBin 'javac.exe'), (Join-Path $javaBin 'java.exe'),
    (Join-Path $javaBin 'keytool.exe'), $androidJar,
    (Join-Path $tools 'aapt2.exe'), (Join-Path $tools 'd8.bat'),
    (Join-Path $tools 'zipalign.exe'), (Join-Path $tools 'apksigner.bat')
)
if ($NativeCore) {
    $NativeCore = (Resolve-Path -LiteralPath $NativeCore).Path
    $required += $NativeCore
}
foreach ($path in $required) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Required tool missing at $path" }
}

$out = Join-Path ([IO.Path]::GetTempPath()) "fastdesk-mic-probe-$([Guid]::NewGuid())"
$classes = Join-Path $out 'classes'
$dex = Join-Path $out 'dex'
$manifest = Join-Path $PSScriptRoot 'AndroidManifest.xml'
$source = Join-Path $PSScriptRoot 'MicProbeActivity.java'
$apkName = 'fastdesk-mic-probe.apk'
if ($NativeCore -or $CorePrepare) {
    $manifest = Join-Path $PSScriptRoot 'CoreAndroidManifest.xml'
    $source = Join-Path $PSScriptRoot 'CoreMicProbeActivity.java'
    $apkName = 'fastdesk-core-mic-qa.apk'
}
$unsigned = Join-Path $out 'unsigned.apk'
$aligned = Join-Path $out 'aligned.apk'
$keystore = if ($SigningKey) {
    $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($SigningKey)
} else {
    Join-Path $out 'probe-signing.p12'
}
$apk = Join-Path $out $apkName
$oldJavaHome = $env:JAVA_HOME

try {
    $env:JAVA_HOME = $JavaHome
    New-Item -ItemType Directory -Path $out, $classes, $dex | Out-Null
    Invoke-BuildStep (Join-Path $javaBin 'javac.exe') @('--release', '8', '-classpath', $androidJar, '-d', $classes, $source)
    $classFiles = Get-ChildItem -LiteralPath $classes -Filter '*.class' -File -Recurse | Select-Object -ExpandProperty FullName
    Invoke-BuildStep (Join-Path $tools 'd8.bat') (@('--min-api', '29', '--lib', $androidJar, '--output', $dex) + $classFiles)
    Invoke-BuildStep (Join-Path $tools 'aapt2.exe') @('link', '-I', $androidJar, '--manifest', $manifest, '--min-sdk-version', '29', '--target-sdk-version', '35', '-o', $unsigned)
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::Open($unsigned, [IO.Compression.ZipArchiveMode]::Update)
    try {
        [IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
            $archive, (Join-Path $dex 'classes.dex'), 'classes.dex'
        ) | Out-Null
        if ($NativeCore) {
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive, $NativeCore, 'lib/arm64-v8a/libfastdesk_mobile_core.so'
            ) | Out-Null
        }
    } finally {
        $archive.Dispose()
    }
    Invoke-BuildStep (Join-Path $tools 'zipalign.exe') @('-f', '4', $unsigned, $aligned)
    if (-not (Test-Path -LiteralPath $keystore -PathType Leaf)) {
        Invoke-BuildStep (Join-Path $javaBin 'keytool.exe') @('-genkeypair', '-keystore', $keystore, '-storepass', 'android', '-alias', 'micprobe', '-keyalg', 'RSA', '-keysize', '2048', '-validity', '7', '-dname', 'CN=FastDesk Local Mic Probe')
    }
    Invoke-BuildStep (Join-Path $tools 'apksigner.bat') @('sign', '--ks', $keystore, '--ks-pass', 'pass:android', '--out', $apk, $aligned)
    Invoke-BuildStep (Join-Path $tools 'apksigner.bat') @('verify', $apk)
    Write-Output $apk
} finally {
    $env:JAVA_HOME = $oldJavaHome
}
