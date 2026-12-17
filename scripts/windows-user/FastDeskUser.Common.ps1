$FastDeskUserExecutables = @('fastdesk-desktop.exe', 'fastdesk-sidecar.exe')

function Get-FastDeskUserInstallRoot {
    $localAppData = [Environment]::GetFolderPath('LocalApplicationData')
    if ([string]::IsNullOrWhiteSpace($localAppData)) {
        throw 'Windows did not provide a Local AppData directory for the current user.'
    }
    Join-Path $localAppData 'Programs\FastDesk-User'
}

function Assert-FastDeskUserBuildId([string]$BuildId) {
    if ($BuildId -notmatch '^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$' -or $BuildId.EndsWith('.') -or
        $BuildId -match '^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(\.|$)') {
        throw 'Use a build ID of up to 64 letters, digits, dots, hyphens or underscores, starting with a letter or digit.'
    }
}

function Assert-FastDeskUserDirectory([string]$Path) {
    if (Test-Path -LiteralPath $Path) {
        $item = Get-Item -LiteralPath $Path -Force
        if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Expected an ordinary directory at $Path."
        }
    }
}

function Get-FastDeskUserMachine([string]$Path) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        if ($reader.BaseStream.Length -lt 70 -or $reader.ReadUInt16() -ne 0x5A4D) {
            throw "Expected a Windows executable at $Path."
        }
        $reader.BaseStream.Position = 60
        $header = $reader.ReadUInt32()
        if ($header -lt 64 -or $header -gt ($reader.BaseStream.Length - 6)) {
            throw "Invalid Windows executable header at $Path."
        }
        $reader.BaseStream.Position = $header
        if ($reader.ReadUInt32() -ne 0x00004550) {
            throw "Invalid Windows executable signature at $Path."
        }
        $machine = $reader.ReadUInt16()
        if ($machine -notin @(0x8664, 0xAA64)) {
            throw "Expected an x64 or ARM64 Windows executable at $Path."
        }
        $machine
    } finally {
        $reader.Dispose()
    }
}

function Resolve-FastDeskUserCodex([string]$CodexPath) {
    if ($CodexPath) {
        if ($CodexPath -notmatch '^[A-Za-z]:[\\/]' -or
            [IO.Path]::GetFileName($CodexPath) -ine 'codex.exe' -or
            -not (Test-Path -LiteralPath $CodexPath -PathType Leaf)) {
            throw 'Provide the absolute path to a trusted local codex.exe installation.'
        }
        return (Get-Item -LiteralPath $CodexPath).FullName
    }

    if (Get-Command Get-AppxPackage -ErrorAction SilentlyContinue) {
        $packages = Get-AppxPackage -Name 'OpenAI.Codex' -ErrorAction SilentlyContinue |
            Sort-Object Version -Descending
        foreach ($package in $packages) {
            if ($package.PackageFamilyName -eq 'OpenAI.Codex_2p2nqsd0c76g0' -and $package.InstallLocation) {
                $candidate = Join-Path $package.InstallLocation 'app\resources\codex.exe'
                if (Test-Path -LiteralPath $candidate -PathType Leaf) {
                    return $candidate
                }
            }
        }
    }
}

function Read-FastDeskUserBuild([string]$Directory) {
    Assert-FastDeskUserDirectory $Directory
    $manifest = Get-Content -Raw -LiteralPath (Join-Path $Directory 'build.json') | ConvertFrom-Json
    if ($manifest.schema -ne 1 -or $manifest.build -cne (Split-Path -Leaf $Directory)) {
        throw "Invalid FastDesk User build manifest in $Directory."
    }
    foreach ($file in $FastDeskUserExecutables) {
        $expected = $manifest.sha256.PSObject.Properties[$file]
        $path = Join-Path $Directory $file
        if (-not $expected -or (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -cne $expected.Value) {
            throw "FastDesk User executable does not match the installed build: $file."
        }
    }
    $manifest
}
