Hive Desktop __VERSION__ (Windows x64 portable)
================================================

This folder is a portable build. Nothing is installed system-wide.

Contents
--------
  hive-desktop.exe          Desktop shell (Tauri + WebView2)
  WebView2Loader.dll        WebView2 loader required by the desktop shell
  hive-server.exe           Local Hive server started as a sidecar
  start-hive-desktop.cmd    Launcher (ASCII-safe, recommended)
  README.txt                This file
  INSTALL.txt               Step-by-step first run
  SHA256SUMS.txt            SHA-256 for every runtime file

Start
-----
Double-click start-hive-desktop.cmd, or run hive-desktop.exe directly.
Keep hive-server.exe in the same folder as hive-desktop.exe. The desktop
shell discovers it next to itself and starts it on 127.0.0.1 with an
ephemeral port. A random per-launch token is passed only through the child
process environment; it is not written to disk or to this folder.
Keep WebView2Loader.dll next to hive-desktop.exe as well; without it the
shell cannot start even when the Evergreen WebView2 Runtime is installed.

Requirements
------------
  - Windows 10/11 x64
  - Microsoft Edge WebView2 Runtime (Evergreen). Windows 11 normally has it.
    If the window does not appear, install the Evergreen runtime from
    https://developer.microsoft.com/microsoft-edge/webview2/

Data directory
--------------
By default the sidecar stores state in:

  %LOCALAPPDATA%\HiveDesktop\data

That folder contains hive.db, the archive folder and any runtime data.
Closing the app stops the sidecar. You may delete or move this folder when
the app is not running; the next launch creates a fresh database.
The extracted package folder itself stays read-only apart from normal file
access; no database, token or log is written next to the executables.

Model gateway (optional)
------------------------
The portable package ships no provider configuration and no API key. The
sidecar inherits the environment of the desktop process, so to use a real
model gateway start the app from a shell where HIVE_BASE_URL, HIVE_MODEL and
HIVE_API_KEY are set. Without a reachable model catalog the window still
connects, but model execution is disabled and Settings shows an empty or
error catalog. Do not put secrets into files inside this folder.

No installer, no signature
--------------------------
This build is a zip-only portable package. It has no MSI/NSIS installer and
no code-signing certificate, so Windows SmartScreen may warn on first run.
Verify SHA256SUMS.txt before running if you received the archive from an
untrusted channel.

Uninstall
---------
Close the window, delete this extracted folder, and optionally delete
%LOCALAPPDATA%\HiveDesktop.
