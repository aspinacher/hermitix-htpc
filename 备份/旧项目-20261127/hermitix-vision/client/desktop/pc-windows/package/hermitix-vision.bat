@echo off
rem Hermitix Vision launcher: load local GTK4 runtime (gvsbuild/winget) and start app detached
setlocal
set "GTK_DIR="
for /d %%D in ("%LOCALAPPDATA%\Microsoft\WinGet\Packages\wingtk.gvsbuild.GTK4_*") do set "GTK_DIR=%%D\bin"
if defined GTK_DIR set "PATH=%GTK_DIR%;%PATH%"
start "" "%~dp0hermitix-vision.exe"
endlocal
