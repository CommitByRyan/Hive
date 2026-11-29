[CmdletBinding()]
param(
    [string] $ZipPath,
    [int] $TimeoutSeconds = 45,
    [switch] $KeepExtract
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'portable-common.ps1')

$desktop = Split-Path -Parent $PSScriptRoot
$repo = Split-Path -Parent $desktop
$version = Get-DesktopVersion -DesktopRoot $desktop
$packageName = "HiveDesktop-$version-win-x64"

if (-not $ZipPath) {
    $outputRoot = Join-Path $repo 'outputs\desktop'
    $candidate = Get-ChildItem -LiteralPath $outputRoot -Filter "HiveDesktop-*-win-x64.zip" -File -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending |
        Select-Object -First 1
    if (-not $candidate) {
        throw "no portable zip found under $outputRoot"
    }
    $ZipPath = $candidate.FullName
}
$ZipPath = [IO.Path]::GetFullPath($ZipPath)

if ($env:HIVE_SERVER_EXE -or $env:HIVE_DATA_DIR) {
    throw "QA must run without HIVE_SERVER_EXE/HIVE_DATA_DIR so the package proves its default discovery."
}

Write-Host '==> verify zip contents and hashes' -ForegroundColor Cyan
$verification = Test-PortableZip -ZipPath $ZipPath -PackageName $packageName
Write-Host "zip sha256: $($verification.Sha256)"
Write-Host "zip size:   $($verification.SizeBytes) bytes"

$tempRoot = Join-Path ([IO.Path]::GetTempPath()) ("hive-desktop-qa-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $tempRoot | Out-Null
Expand-Archive -LiteralPath $ZipPath -DestinationPath $tempRoot

$appDir = Join-Path $tempRoot $packageName
$desktopExe = Join-Path $appDir 'hive-desktop.exe'
$serverExe = Join-Path $appDir 'hive-server.exe'
$launcher = Join-Path $appDir 'start-hive-desktop.cmd'
$beforeIds = @(Get-Process -Name hive-desktop, hive-server -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })

function Get-PortableProcess {
    param(
        [Parameter(Mandatory = $true)][string] $Name,
        [Parameter(Mandatory = $true)][string] $Executable
    )

    @(Get-Process -Name $Name -ErrorAction SilentlyContinue | Where-Object {
        $path = $null
        try { $path = $_.Path } catch { }
        $path -and $path.Equals($Executable, [StringComparison]::OrdinalIgnoreCase) -and
            $beforeIds -notcontains $_.Id
    })
}

try {
    Write-Host '==> launch through the packaged launcher' -ForegroundColor Cyan
    $launch = Start-Process -FilePath $env:ComSpec -ArgumentList @('/c', "`"$launcher`"") -PassThru -WindowStyle Hidden

    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    $desktopProc = $null
    while ((Get-Date) -lt $deadline -and -not $desktopProc) {
        $desktopProc = Get-PortableProcess -Name 'hive-desktop' -Executable $desktopExe | Select-Object -First 1
        if (-not $desktopProc) {
            Start-Sleep -Milliseconds 400
        }
    }
    if (-not $desktopProc) {
        throw "hive-desktop did not start from $launcher"
    }

    while ((Get-Date) -lt $deadline) {
        $desktopProc.Refresh()
        if ($desktopProc.MainWindowHandle -ne 0 -and $desktopProc.MainWindowTitle) {
            break
        }
        Start-Sleep -Milliseconds 400
    }
    if ($desktopProc.MainWindowTitle -ne 'Hive Desktop') {
        throw "unexpected window title: '$($desktopProc.MainWindowTitle)'"
    }
    Write-Host "PASS window title: $($desktopProc.MainWindowTitle)" -ForegroundColor Green

    $serverProc = $null
    while ((Get-Date) -lt $deadline -and -not $serverProc) {
        $serverProc = Get-PortableProcess -Name 'hive-server' -Executable $serverExe | Select-Object -First 1
        if (-not $serverProc) {
            Start-Sleep -Milliseconds 400
        }
    }
    if (-not $serverProc) {
        throw "hive-server sidecar did not start next to the desktop executable"
    }
    Write-Host "PASS sidecar pid: $($serverProc.Id)" -ForegroundColor Green

    $port = $null
    for ($attempt = 0; $attempt -lt 40 -and -not $port; $attempt++) {
        $listener = Get-NetTCPConnection -State Listen -OwningProcess $serverProc.Id -ErrorAction SilentlyContinue |
            Where-Object { $_.LocalAddress -in @('127.0.0.1', '::1') } |
            Select-Object -First 1
        if ($listener) {
            $port = $listener.LocalPort
        }
        else {
            Start-Sleep -Milliseconds 250
        }
    }
    if (-not $port) {
        throw "could not find the loopback listener owned by hive-server pid $($serverProc.Id)"
    }
    Write-Host "PASS loopback port: $port" -ForegroundColor Green

    $base = "http://127.0.0.1:$port"
    $live = Invoke-WebRequest -Uri "$base/api/health/live" -SkipHttpErrorCheck -TimeoutSec 10
    if ($live.StatusCode -ne 200) {
        throw "/api/health/live returned $($live.StatusCode)"
    }
    Write-Host "PASS /api/health/live -> 200 $($live.Content)" -ForegroundColor Green

    $unauthenticated = Invoke-WebRequest -Uri "$base/api/health" -SkipHttpErrorCheck -TimeoutSec 10
    if ($unauthenticated.StatusCode -ne 401) {
        throw "/api/health without token returned $($unauthenticated.StatusCode), expected 401"
    }
    Write-Host 'PASS /api/health without token -> 401' -ForegroundColor Green

    $bogus = Invoke-WebRequest -Uri "$base/api/health" -SkipHttpErrorCheck -TimeoutSec 10 `
        -Headers @{ Authorization = 'Bearer not-the-session-token' }
    if ($bogus.StatusCode -ne 401) {
        throw "/api/health with a bogus token returned $($bogus.StatusCode), expected 401"
    }
    Write-Host 'PASS /api/health with bogus token -> 401' -ForegroundColor Green

    $forbidden = @(Get-ChildItem -LiteralPath $appDir -Recurse -Force | Where-Object {
        $_.Name -match '(?i)\.(db|db-wal|db-shm|log|token)$' -or
        $_.Name -in @('node_modules', 'dist', 'work', 'target', 'data', '.env')
    })
    if ($forbidden.Count -gt 0) {
        throw "package folder contains runtime state after launch: $($forbidden.FullName -join ', ')"
    }
    Write-Host 'PASS package folder has no database/token/log/user data' -ForegroundColor Green

    $dataDir = Join-Path $env:LOCALAPPDATA 'HiveDesktop\data'
    $dbPath = Join-Path $dataDir 'hive.db'
    if (-not (Test-Path -LiteralPath $dbPath -PathType Leaf)) {
        throw "default data directory did not receive hive.db: $dbPath"
    }
    Write-Host "PASS default data dir: $dataDir (hive.db $((Get-Item -LiteralPath $dbPath).Length) bytes)" -ForegroundColor Green

    Write-Host '==> close the window' -ForegroundColor Cyan
    if (-not $desktopProc.CloseMainWindow()) {
        throw "CloseMainWindow failed for pid $($desktopProc.Id)"
    }
    if (-not $desktopProc.WaitForExit($TimeoutSeconds * 1000)) {
        throw "hive-desktop pid $($desktopProc.Id) did not exit after the window closed"
    }
    Write-Host 'PASS desktop exited after window close' -ForegroundColor Green

    $serverGone = $false
    for ($attempt = 0; $attempt -lt 40 -and -not $serverGone; $attempt++) {
        if (-not (Get-Process -Id $serverProc.Id -ErrorAction SilentlyContinue)) {
            $serverGone = $true
        }
        else {
            Start-Sleep -Milliseconds 250
        }
    }
    if (-not $serverGone) {
        throw "hive-server pid $($serverProc.Id) is still running after the desktop exited"
    }
    Write-Host 'PASS sidecar exited with the desktop' -ForegroundColor Green

    $leftovers = @(Get-Process -Name hive-desktop, hive-server -ErrorAction SilentlyContinue | Where-Object {
        $path = $null
        try { $path = $_.Path } catch { }
        $path -and ($path.Equals($desktopExe, [StringComparison]::OrdinalIgnoreCase) -or
            $path.Equals($serverExe, [StringComparison]::OrdinalIgnoreCase))
    })
    if ($leftovers.Count -gt 0) {
        throw "portable processes still running: $($leftovers.Id -join ', ')"
    }
    Write-Host 'PASS no portable processes left behind' -ForegroundColor Green

    Write-Host ''
    Write-Host 'PORTABLE QA PASS' -ForegroundColor Green
}
finally {
    if ($KeepExtract) {
        Write-Host "extracted package kept at: $tempRoot"
    }
    elseif (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
}
