[CmdletBinding()]
param(
    [string] $ZipPath,
    [int] $TimeoutSeconds = 45,
    [switch] $KeepExtract,
    [switch] $FailAfterLaunch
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

function Get-PathSnapshot {
    param([Parameter(Mandatory = $true)][string] $Path)

    if (-not (Test-Path -LiteralPath $Path)) { return '<absent>' }
    $root = [IO.Path]::GetFullPath($Path)
    $entries = @(Get-ChildItem -LiteralPath $root -Recurse -Force -ErrorAction Stop | ForEach-Object {
        $relative = $_.FullName.Substring($root.Length).TrimStart('\', '/')
        if ($_.PSIsContainer) {
            "D|$relative"
        }
        else {
            "F|$relative|$($_.Length)|$($_.LastWriteTimeUtc.Ticks)"
        }
    } | Sort-Object)
    '<present>|' + ($entries -join ';')
}

$userLocalAppData = $env:LOCALAPPDATA
$userDefaultDataDir = Join-Path $userLocalAppData 'HiveDesktop\data'
$userDefaultSnapshot = Get-PathSnapshot -Path $userDefaultDataDir
$qaDataRoot = Join-Path ([IO.Path]::GetTempPath()) ("hive-desktop-qa-data-" + [guid]::NewGuid().ToString('N'))
$qaLocalAppData = Join-Path $qaDataRoot 'LocalAppData'
$qaDefaultDataDir = Join-Path $qaLocalAppData 'HiveDesktop\data'
New-Item -ItemType Directory -Force -Path $qaLocalAppData | Out-Null
$qaLocalAppData = [IO.Path]::GetFullPath($qaLocalAppData)

$trackedLauncher = $null
$trackedDesktop = $null
$trackedServer = $null
$failure = $null
$success = $false
$cleanupErrors = [System.Collections.Generic.List[string]]::new()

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

function Get-ProcessIdentity {
    param([Parameter(Mandatory = $true)][System.Diagnostics.Process] $Process)

    try {
        if ($Process.HasExited) {
            return $null
        }
        [pscustomobject]@{
            Id = $Process.Id
            Path = $Process.Path
            StartTime = $Process.StartTime
        }
    }
    catch {
        $null
    }
}

function Get-TrackedLiveProcess {
    param(
        [Parameter(Mandatory = $true)][pscustomobject] $Identity,
        [Parameter(Mandatory = $true)][string] $ExpectedPath
    )

    $current = Get-Process -Id $Identity.Id -ErrorAction SilentlyContinue
    if (-not $current) {
        return $null
    }
    try {
        if ($current.HasExited) {
            return $null
        }
        $path = $current.Path
        if (-not $path -or -not $path.Equals($ExpectedPath, [StringComparison]::OrdinalIgnoreCase)) {
            return $null
        }
        $delta = [math]::Abs(($current.StartTime - $Identity.StartTime).TotalSeconds)
        if ($delta -gt 2) {
            return $null
        }
        return $current
    }
    catch {
        throw "cannot verify identity of pid $($Identity.Id): $($_.Exception.Message)"
    }
}

function Stop-TrackedProcess {
    param(
        [pscustomobject] $Identity,
        [Parameter(Mandatory = $true)][string] $Label,
        [Parameter(Mandatory = $true)][string] $ExpectedPath,
        [switch] $CloseWindow,
        [int] $WaitSeconds = 10
    )

    $problems = @()
    if (-not $Identity) {
        return $problems
    }

    try {
        $live = Get-TrackedLiveProcess -Identity $Identity -ExpectedPath $ExpectedPath
    }
    catch {
        return @($_.Exception.Message)
    }
    if (-not $live) {
        return $problems
    }

    Write-Host "cleanup: tracked $Label pid=$($Identity.Id) is still running" -ForegroundColor Yellow
    if ($CloseWindow) {
        try {
            $null = $live.CloseMainWindow()
        }
        catch {
            $problems += "CloseMainWindow failed for $Label pid=$($Identity.Id): $($_.Exception.Message)"
        }
        if ($live.WaitForExit($WaitSeconds * 1000)) {
            Write-Host "cleanup: $Label exited after window close" -ForegroundColor Yellow
            return $problems
        }
    }

    try {
        $live = Get-TrackedLiveProcess -Identity $Identity -ExpectedPath $ExpectedPath
    }
    catch {
        $problems += $_.Exception.Message
        return $problems
    }
    if (-not $live) {
        return $problems
    }

    $stopError = $null
    try {
        Stop-Process -Id $Identity.Id -Force -ErrorAction Stop
    }
    catch {
        $stopError = "Stop-Process failed for $Label pid=$($Identity.Id): $($_.Exception.Message)"
    }

    for ($attempt = 0; $attempt -lt ($WaitSeconds * 4); $attempt++) {
        if (-not (Get-Process -Id $Identity.Id -ErrorAction SilentlyContinue)) {
            Write-Host "cleanup: $Label pid=$($Identity.Id) exited" -ForegroundColor Yellow
            return $problems
        }
        Start-Sleep -Milliseconds 250
    }

    if ($stopError) {
        $problems += $stopError
    }
    $problems += "$Label pid=$($Identity.Id) path=$ExpectedPath is still running after cleanup"
    return $problems
}

try {
    Write-Host '==> launch through the packaged launcher' -ForegroundColor Cyan
    $launch = Start-Process -FilePath $env:ComSpec -ArgumentList @('/c', "`"$launcher`"") -PassThru -WindowStyle Hidden -Environment @{ LOCALAPPDATA = $qaLocalAppData }
    $trackedLauncher = Get-ProcessIdentity -Process $launch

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
    $trackedDesktop = Get-ProcessIdentity -Process $desktopProc
    if (-not $trackedDesktop -or -not $trackedDesktop.Path) {
        throw "could not record the identity of the launched hive-desktop pid $($desktopProc.Id)"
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
    $trackedServer = Get-ProcessIdentity -Process $serverProc
    if (-not $trackedServer -or -not $trackedServer.Path) {
        throw "could not record the identity of the launched hive-server pid $($serverProc.Id)"
    }
    Write-Host "PASS sidecar pid: $($serverProc.Id)" -ForegroundColor Green

    if ($FailAfterLaunch) {
        throw 'fault injection: abort after desktop/server launch'
    }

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

    $dataDir = $qaDefaultDataDir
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
    $currentUserDefaultSnapshot = Get-PathSnapshot -Path $userDefaultDataDir
    if ($currentUserDefaultSnapshot -ne $userDefaultSnapshot) {
        throw "user default data directory was unexpectedly written: $userDefaultDataDir"
    }
    Write-Host "PASS user default data directory untouched: $userDefaultDataDir" -ForegroundColor Green
    $success = $true
}
catch {
    $failure = $_
}
finally {
    foreach ($problem in (Stop-TrackedProcess -Identity $trackedDesktop -Label 'hive-desktop' -ExpectedPath $desktopExe -CloseWindow)) {
        $cleanupErrors.Add([string]$problem)
    }
    foreach ($problem in (Stop-TrackedProcess -Identity $trackedServer -Label 'hive-server' -ExpectedPath $serverExe)) {
        $cleanupErrors.Add([string]$problem)
    }
    foreach ($problem in (Stop-TrackedProcess -Identity $trackedLauncher -Label 'launcher-cmd' -ExpectedPath $env:ComSpec)) {
        $cleanupErrors.Add([string]$problem)
    }

    if ($KeepExtract) {
        Write-Host "extracted package kept at: $tempRoot"
    }
    elseif (Test-Path -LiteralPath $tempRoot) {
        try {
            Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction Stop
        }
        catch {
            $cleanupErrors.Add("failed to remove temp root $tempRoot`: $($_.Exception.Message)")
        }
    }

    if (Test-Path -LiteralPath $qaDataRoot) {
        try {
            Remove-Item -LiteralPath $qaDataRoot -Recurse -Force -ErrorAction Stop
        }
        catch {
            $cleanupErrors.Add("failed to remove QA data root $qaDataRoot`: $($_.Exception.Message)")
        }
    }
}

if ($failure) {
    $message = if ($failure -is [System.Management.Automation.ErrorRecord]) {
        $failure.Exception.Message
    }
    else {
        [string]$failure
    }
    if ($cleanupErrors.Count -gt 0) {
        $message = "$message | cleanup errors: $($cleanupErrors -join '; ')"
    }
    throw "portable QA failed: $message"
}
if ($cleanupErrors.Count -gt 0) {
    throw "portable QA cleanup failed: $($cleanupErrors -join '; ')"
}
if (-not $success) {
    throw 'portable QA did not run to completion'
}

Write-Host ''
Write-Host 'PORTABLE QA PASS' -ForegroundColor Green
