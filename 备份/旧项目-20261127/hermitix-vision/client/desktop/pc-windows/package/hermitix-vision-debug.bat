@echo off
rem Hermitix Vision DIAGNOSTIC launcher: foreground run, records exit code to run.log
setlocal
set "GTK_DIR="
for /d %%D in ("%LOCALAPPDATA%\Microsoft\WinGet\Packages\wingtk.gvsbuild.GTK4_*") do set "GTK_DIR=%%D\bin"
if defined GTK_DIR set "PATH=%GTK_DIR%;%PATH%"
"%~dp0hermitix-vision.exe" >> "%~dp0run.log" 2>&1
echo [%DATE% %TIME%] EXIT=%ERRORLEVEL% >> "%~dp0run.log"
endlocal
