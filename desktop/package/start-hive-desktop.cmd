@echo off
setlocal
cd /d "%~dp0"
if not exist "hive-desktop.exe" (
  echo hive-desktop.exe was not found next to this launcher.
  echo Extract the whole zip archive and try again.
  pause
  exit /b 1
)
start "" "hive-desktop.exe"
endlocal
