@echo off
rem Hermitix Vision launcher (VC-9): load local GTK4 runtime (gvsbuild/winget), run foreground, record exit code
setlocal
set "GTK_DIR="
for /d %%D in ("%LOCALAPPDATA%\Microsoft\WinGet\Packages\wingtk.gvsbuild.GTK4_*") do set "GTK_DIR=%%D\bin"
if defined GTK_DIR set "PATH=%GTK_DIR%;%PATH%"
"%~dp0hermitix-vision.exe" >> "%~dp0run.log" 2>&1
echo [%DATE% %TIME%] EXIT=%ERRORLEVEL% >> "%~dp0run.log"
endlocal
