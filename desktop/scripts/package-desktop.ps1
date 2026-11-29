[CmdletBinding()]
param(
    [string] $Version,
    [string] $OutputRoot,
    [switch] $SkipBuild,
    [switch] $SkipFrontend,
    [switch] $KeepStage
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'portable-common.ps1')

$desktop = Split-Path -Parent $PSScriptRoot
$repo = Split-Path -Parent $desktop
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)

if (-not $Version) {
    $Version = Get-DesktopVersion -DesktopRoot $desktop
}
if ($Version -notmatch '^\d+\.\d+\.\d+$') {
    throw "invalid desktop version: $Version"
}
if (-not $OutputRoot) {
    $OutputRoot = Join-Path $repo 'outputs\desktop'
}
$OutputRoot = [IO.Path]::GetFullPath($OutputRoot)

$packageName = "HiveDesktop-$Version-win-x64"
$serverExe = Join-Path $repo 'target\release\hive-server.exe'
$desktopExe = Join-Path $desktop 'src-tauri\target\release\hive-desktop.exe'
$webview2Loader = Join-Path $desktop 'src-tauri\target\release\WebView2Loader.dll'
$cargoScript = Join-Path $repo 'scripts\cargo.ps1'
$tauriManifest = Join-Path $desktop 'src-tauri\Cargo.toml'

if (-not $SkipBuild) {
    if (-not $SkipFrontend) {
        if (-not (Test-Path -LiteralPath (Join-Path $desktop 'node_modules') -PathType Container)) {
            throw "desktop/node_modules is missing; run 'npm ci' in desktop first"
        }
        Write-Host '==> npm run build (desktop)' -ForegroundColor Cyan
        Push-Location $desktop
        try {
            & npm.cmd run build
            if ($LASTEXITCODE -ne 0) {
                throw "desktop frontend build failed"
            }
        }
        finally {
            Pop-Location
        }
    }

    if (-not $env:HIVE_TOOLCHAIN_ROOT -and
        -not (Test-Path -LiteralPath (Join-Path $repo 'work\cargo\bin\cargo.exe') -PathType Leaf)) {
        throw "Set HIVE_TOOLCHAIN_ROOT to the main checkout that contains the isolated work/ toolchain before building in a worktree."
    }

    Write-Host '==> cargo build -p hive-server --release' -ForegroundColor Cyan
    & pwsh -NoProfile -File $cargoScript build -p hive-server --release
    if ($LASTEXITCODE -ne 0) {
        throw "hive-server release build failed"
    }

    Write-Host '==> cargo build --manifest-path desktop/src-tauri/Cargo.toml --release' -ForegroundColor Cyan
    & pwsh -NoProfile -File $cargoScript build --manifest-path $tauriManifest --release
    if ($LASTEXITCODE -ne 0) {
        throw "hive-desktop release build failed"
    }
}

foreach ($binary in @($desktopExe, $serverExe, $webview2Loader)) {
    if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) {
        throw "release binary not found: $binary"
    }
    if ((Get-Item -LiteralPath $binary).Length -le 0) {
        throw "release binary is empty: $binary"
    }
}

New-Item -ItemType Directory -Force -Path $OutputRoot | Out-Null
$stageRoot = Join-Path $OutputRoot 'stage'
$stage = Join-Path $stageRoot $packageName
$zipPath = Join-Path $OutputRoot "$packageName.zip"

Write-Host "==> stage $packageName" -ForegroundColor Cyan
Remove-Safe -Path $stageRoot -Root $OutputRoot
New-Item -ItemType Directory -Force -Path $stage | Out-Null

Copy-Item -LiteralPath $desktopExe -Destination (Join-Path $stage 'hive-desktop.exe')
Copy-Item -LiteralPath $serverExe -Destination (Join-Path $stage 'hive-server.exe')
Copy-Item -LiteralPath $webview2Loader -Destination (Join-Path $stage 'WebView2Loader.dll')

$launcherSource = Join-Path $desktop 'package\start-hive-desktop.cmd'
$launcherText = Get-Content -Raw -LiteralPath $launcherSource
$launcherText = ($launcherText -replace "`r`n", "`n") -replace "`n", "`r`n"
[IO.File]::WriteAllText((Join-Path $stage 'start-hive-desktop.cmd'), $launcherText, $utf8NoBom)

foreach ($name in @('README.txt', 'INSTALL.txt')) {
    $template = Get-Content -Raw -LiteralPath (Join-Path $desktop "package\$name")
    [IO.File]::WriteAllText(
        (Join-Path $stage $name),
        $template.Replace('__VERSION__', $Version),
        $utf8NoBom
    )
}

$stageFiles = @(Get-ChildItem -LiteralPath $stage -Recurse -File | Sort-Object FullName)
Assert-NoForbiddenPaths -Root $stage -RelativePaths @(
    $stageFiles | ForEach-Object { [IO.Path]::GetRelativePath($stage, $_.FullName) }
)

$sumLines = foreach ($file in $stageFiles) {
    $relative = [IO.Path]::GetRelativePath($stage, $file.FullName).Replace('\', '/')
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $relative"
}
[IO.File]::WriteAllLines(
    (Join-Path $stage 'SHA256SUMS.txt'),
    @($sumLines),
    $utf8NoBom
)

Write-Host '==> zip' -ForegroundColor Cyan
Add-Type -AssemblyName System.IO.Compression.FileSystem
if (Test-Path -LiteralPath $zipPath) {
    Remove-Safe -Path $zipPath -Root $OutputRoot
}
[System.IO.Compression.ZipFile]::CreateFromDirectory(
    $stage,
    $zipPath,
    [System.IO.Compression.CompressionLevel]::Optimal,
    $true
)

$verification = Test-PortableZip -ZipPath $zipPath -PackageName $packageName
[IO.File]::WriteAllText(
    "$zipPath.sha256",
    "$($verification.Sha256)  $packageName.zip`n",
    $utf8NoBom
)

if (-not $KeepStage) {
    Remove-Safe -Path $stageRoot -Root $OutputRoot
}

$sizeMb = [math]::Round($verification.SizeBytes / 1MB, 2)
Write-Host ''
Write-Host "Package: $zipPath"
Write-Host ("Files:   " + ($verification.Files -join ', '))
Write-Host "Size:    $sizeMb MiB ($($verification.SizeBytes) bytes)"
Write-Host "SHA256:  $($verification.Sha256)"
