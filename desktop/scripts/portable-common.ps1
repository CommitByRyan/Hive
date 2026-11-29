$ErrorActionPreference = 'Stop'

function Get-DesktopVersion {
    param([Parameter(Mandatory = $true)][string] $DesktopRoot)

    $confPath = Join-Path $DesktopRoot 'src-tauri\tauri.conf.json'
    if (-not (Test-Path -LiteralPath $confPath -PathType Leaf)) {
        throw "tauri.conf.json not found: $confPath"
    }
    $conf = Get-Content -Raw -LiteralPath $confPath | ConvertFrom-Json
    if (-not $conf.version) {
        throw "version missing from $confPath"
    }
    [string] $conf.version
}

function Assert-UnderRoot {
    param(
        [Parameter(Mandatory = $true)][string] $Path,
        [Parameter(Mandatory = $true)][string] $Root
    )

    $full = [IO.Path]::GetFullPath($Path)
    $rootFull = [IO.Path]::GetFullPath($Root)
    if (-not $rootFull.EndsWith([IO.Path]::DirectorySeparatorChar)) {
        $rootFull += [IO.Path]::DirectorySeparatorChar
    }
    if (-not $full.StartsWith($rootFull, [StringComparison]::OrdinalIgnoreCase)) {
        throw "refusing to operate outside $rootFull`: $full"
    }
    $full
}

function Remove-Safe {
    param(
        [Parameter(Mandatory = $true)][string] $Path,
        [Parameter(Mandatory = $true)][string] $Root
    )

    if (-not (Test-Path -LiteralPath $Path)) {
        return
    }
    $full = Assert-UnderRoot -Path $Path -Root $Root
    Remove-Item -LiteralPath $full -Recurse -Force
}

function Get-PortableRequiredFiles {
    @(
        'hive-desktop.exe',
        'WebView2Loader.dll',
        'hive-server.exe',
        'start-hive-desktop.cmd',
        'README.txt',
        'INSTALL.txt',
        'SHA256SUMS.txt'
    )
}

function Assert-NoForbiddenPaths {
    param(
        [Parameter(Mandatory = $true)][string] $Root,
        [Parameter(Mandatory = $true)][string[]] $RelativePaths
    )

    $forbidden = @()
    foreach ($relative in $RelativePaths) {
        $normalized = $relative.Replace('\', '/')
        if ($normalized -match '(?i)(^|/)(node_modules|dist|work|target|data)(/|$)') {
            $forbidden += $normalized
            continue
        }
        if ($normalized -match '(?i)\.(db|db-wal|db-shm|log|token)$') {
            $forbidden += $normalized
            continue
        }
        if ((Split-Path -Leaf $normalized) -in @('.env', 'token.json', 'credentials.json')) {
            $forbidden += $normalized
        }
    }
    if ($forbidden.Count -gt 0) {
        throw "forbidden files in portable package: $($forbidden -join ', ')"
    }
}

function Get-ZipEntrySha256 {
    param([Parameter(Mandatory = $true)][System.IO.Compression.ZipArchiveEntry] $Entry)

    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $stream = $Entry.Open()
        try {
            $bytes = $sha.ComputeHash($stream)
        }
        finally {
            $stream.Dispose()
        }
        ([BitConverter]::ToString($bytes) -replace '-', '').ToLowerInvariant()
    }
    finally {
        $sha.Dispose()
    }
}

function Test-PortableZip {
    param(
        [Parameter(Mandatory = $true)][string] $ZipPath,
        [Parameter(Mandatory = $true)][string] $PackageName
    )

    if (-not (Test-Path -LiteralPath $ZipPath -PathType Leaf)) {
        throw "portable zip not found: $ZipPath"
    }
    $zipInfo = Get-Item -LiteralPath $ZipPath
    if ($zipInfo.Length -le 0) {
        throw "portable zip is empty: $ZipPath"
    }

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [System.IO.Compression.ZipFile]::OpenRead($ZipPath)
    try {
        $entries = @{}
        foreach ($entry in $archive.Entries) {
            $name = $entry.FullName.Replace('\', '/')
            if ($name.EndsWith('/')) {
                continue
            }
            $entries[$name] = $entry
        }

        $prefix = "$PackageName/"
        $relativeSet = New-Object 'System.Collections.Generic.HashSet[string]'
        foreach ($name in $entries.Keys) {
            if (-not $name.StartsWith($prefix, [StringComparison]::Ordinal)) {
                throw "zip entry is outside the package folder ${prefix}: $name"
            }
            [void] $relativeSet.Add($name.Substring($prefix.Length))
        }

        $relativePaths = @($relativeSet)
        Assert-NoForbiddenPaths -Root $ZipPath -RelativePaths $relativePaths

        foreach ($required in Get-PortableRequiredFiles) {
            if (-not $relativeSet.Contains($required)) {
                throw "required package file missing: $required"
            }
            $entry = $entries[$prefix + $required]
            if ($entry.Length -le 0) {
                throw "required package file is empty: $required"
            }
        }

        $sumsEntry = $entries[$prefix + 'SHA256SUMS.txt']
        $reader = New-Object System.IO.StreamReader($sumsEntry.Open())
        try {
            $sumText = $reader.ReadToEnd()
        }
        finally {
            $reader.Dispose()
        }

        $listed = @{}
        foreach ($line in ($sumText -split "`r?`n")) {
            if ([string]::IsNullOrWhiteSpace($line)) {
                continue
            }
            $match = [regex]::Match($line, '^([0-9a-fA-F]{64})\s{2}(.+)$')
            if (-not $match.Success) {
                throw "invalid SHA256SUMS.txt line: $line"
            }
            $listed[$match.Groups[2].Value.Replace('\', '/')] = $match.Groups[1].Value.ToLowerInvariant()
        }

        foreach ($relative in $relativeSet) {
            if ($relative -eq 'SHA256SUMS.txt') {
                continue
            }
            if (-not $listed.ContainsKey($relative)) {
                throw "package file is not listed in SHA256SUMS.txt: $relative"
            }
            $entry = $entries[$prefix + $relative]
            $actual = Get-ZipEntrySha256 -Entry $entry
            if ($actual -ne $listed[$relative]) {
                throw "SHA256 mismatch in zip for ${relative}: expected $($listed[$relative]), actual $actual"
            }
        }
        foreach ($relative in $listed.Keys) {
            if (-not $relativeSet.Contains($relative)) {
                throw "SHA256SUMS.txt lists a missing file: $relative"
            }
        }

        $zipHash = (Get-FileHash -LiteralPath $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
        [pscustomobject]@{
            Path = $ZipPath
            PackageName = $PackageName
            Sha256 = $zipHash
            SizeBytes = $zipInfo.Length
            Files = @($relativeSet | Sort-Object)
        }
    }
    finally {
        $archive.Dispose()
    }
}
