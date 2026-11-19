# hermit-gm one-shot release build (reproducible)
# Usage: powershell -ExecutionPolicy Bypass -File scripts/release.ps1 -Version 0.1.4
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$Config = "release",
    [switch]$NoTag
)
$ErrorActionPreference = "Continue"
if (-not $Root -or $Root -eq "") { $Root = Split-Path -Parent $PSScriptRoot }
$pkgName = "hermitix-lobby-$Version"
$pkgDir = Join-Path (Join-Path $Root "dist") $pkgName
$gtkBin = "D:\tools\msys64\ucrt64\bin"
Write-Host "===== hermitix-lobby release v$Version ====="

Write-Host "[1/7] server jar..."
$env:Path = [System.Environment]::GetEnvironmentVariable("Path","Machine") + ";" + [System.Environment]::GetEnvironmentVariable("Path","User")
$graal = "$env:USERPROFILE\.jdks\graalvm-ce-25.0.2\bin\java.exe"
$javaBin = if (Test-Path $graal) { $graal } else { (Get-Command java -ErrorAction SilentlyContinue).Source }
if (-not $javaBin) { throw "java not found" }
$env:JAVA_HOME = Split-Path (Split-Path $javaBin)
$mvn = "$env:USERPROFILE\.hermit-tools\apache-maven-3.9.9\bin\mvn.cmd"
if (-not (Test-Path $mvn)) { $mvn = "mvn" }
# 自动同步 Java 版本常量（/api/meta/version 与 tag 一致）
$hc = Join-Path $root "server\src\main\java\com\bb_docs\hermitix\server\web\HealthController.java"
$newHc = [System.IO.File]::ReadAllText($hc, [System.Text.UTF8Encoding]::new($false)) -replace 'public static final String VERSION = "[^"]+";', ('public static final String VERSION = "' + $Version + '";') # PS5.1 Get-Content 按 GBK 读无 BOM UTF-8 会乱码+吞换行
[System.IO.File]::WriteAllText($hc, $newHc, [System.Text.UTF8Encoding]::new($false)) # 无 BOM（Java 编译要求）
Push-Location "$root\server"
& $mvn -B -q clean package -DskipTests 2>&1 | Out-Null
if ($LASTEXITCODE -ne 0) { Pop-Location; throw "server build failed" }
Pop-Location

Write-Host "[2/7] desktop client..."
$env:Path = "$gtkBin;$env:USERPROFILE\.cargo\bin;$env:Path"
Push-Location "$root\apps\desktop"
if ($Config -eq "release") { & rustup run stable-x86_64-pc-windows-gnu cargo build --release 2>&1 | Out-Null }
else { & rustup run stable-x86_64-pc-windows-gnu cargo build 2>&1 | Out-Null }
if ($LASTEXITCODE -ne 0) { Pop-Location; throw "desktop build failed" }
Pop-Location

Write-Host "[3/7] assemble package..."
if (Test-Path $pkgDir) { Remove-Item $pkgDir -Recurse -Force }
foreach ($sub in @("client","server","deploy","docs","scripts")) { New-Item -ItemType Directory -Force -Path (Join-Path $pkgDir $sub) | Out-Null }
Copy-Item "$root\server\target\hermitix-lobby-server-0.1.0.jar" "$pkgDir\server\hermitix-lobby-server.jar"
if ($Config -eq "release") { Copy-Item "$root\apps\desktop\target\release\hermitix-lobby-desktop.exe" "$pkgDir\client\hermitix-lobby.exe" }
else { Copy-Item "$root\apps\desktop\target\debug\hermitix-lobby-desktop.exe" "$pkgDir\client\hermitix-lobby.exe" }
$copied = 0
Get-ChildItem $gtkBin -Filter "*.dll" | Where-Object { $_.Name -like "lib*" -or $_.Name -eq "zlib1.dll" } | ForEach-Object { Copy-Item $_.FullName "$pkgDir\client\" -Force; $copied++ }
foreach ($h in @("gspawn-win64-helper.exe", "gspawn-win64-helper-console.exe")) { $src = Join-Path $gtkBin $h; if (Test-Path $src) { Copy-Item $src "$pkgDir\client\" -Force } }
Write-Host "  GTK dlls: $copied"
@"
@echo off
title hermitix-lobby
set PATH=%~dp0;%PATH%
start "" "%~dp0hermitix-lobby.exe"
"@ | Set-Content "$pkgDir\client\hermitix-lobby.bat" -Encoding utf8
Copy-Item "$root\deploy\docker-compose.yml" "$pkgDir\deploy\"
Copy-Item "$root\deploy\schema-init.sql" "$pkgDir\deploy\"
$dockerfile = @(
    "# hermitix-lobby package build (jar at context root)"
    "FROM docker.m.daocloud.io/library/eclipse-temurin:25-jre-alpine"
    "WORKDIR /app"
    "COPY hermitix-lobby-server.jar app.jar"
    "EXPOSE 8080"
    'ENTRYPOINT ["java", "-Djava.net.preferIPv4Stack=true", "-jar", "app.jar"]'
)
$dockerfile | Set-Content "$pkgDir\server\Dockerfile" -Encoding utf8
Copy-Item "$root\install.ps1" "$pkgDir\"
Copy-Item "$PSScriptRoot\e2e-smoke.ps1" "$pkgDir\scripts\"
Copy-Item "$PSScriptRoot\rename.ps1" "$pkgDir\scripts\"
foreach ($d in @("快速上手.md","运维手册.md","兼容说明.md","合规说明.md","决策记录.md","改名指南.md")) { $src = Join-Path "$root\docs" $d; if (-not (Test-Path $src)) { throw "release: docs/$d missing (renamed? update release.ps1)" }; Copy-Item $src "$pkgDir\docs\" }
Copy-Item "$root\CHANGELOG.md" "$pkgDir\CHANGELOG.md" | Out-Null
Copy-Item "$root\CHANGELOG.md" "$pkgDir\docs\CHANGELOG.md" | Out-Null
$readme = @(
    "hermitix-lobby v$Version"
    "==============="
    ""
    "Quick deploy (needs Docker Desktop):"
    "  1. Open PowerShell as Administrator"
    "  2. cd into this folder"
    "  3. Run: powershell -ExecutionPolicy Bypass -File install.ps1"
    ""
    "Launch desktop: double-click client\hermitix-lobby.bat"
    ""
    "Covers: put <game>.png or folder.jpg next to your ROM;"
    "Steam games fetch Grid covers automatically."
    ""
    "Server discovery: Auto-Discover in Settings (mDNS, then TCP scan)"
    "Account: first registered user becomes admin"
    ""
    "See CHANGELOG.md")
$readme | Set-Content "$pkgDir\README.txt" -Encoding utf8
Write-Host "  package dir: dist\$pkgName"

Write-Host "[4/7] smoke packaged client..."
$p = Start-Process -FilePath "$pkgDir\client\hermitix-lobby.exe" -PassThru
Start-Sleep -Seconds 5
if ($p.HasExited) { throw "packaged client failed (exit=$($p.ExitCode))" }
$p.CloseMainWindow() | Out-Null
Start-Sleep -Seconds 2
if (-not $p.HasExited) { $p.Kill() }

Write-Host "[5/7] zip..."
Compress-Archive -Path $pkgDir -DestinationPath "$root\dist\$pkgName.zip" -Force
$zip = Get-Item "$root\dist\$pkgName.zip"
Write-Host ("  zip: dist\$pkgName.zip (" + [math]::Round($zip.Length/1MB,1) + "MB)")

Write-Host "[6/7] verify package docker build..."
$null = docker build -f "$pkgDir\server\Dockerfile" -t "hermitix-lobby-pkgtest:$Version" "$pkgDir\server" 2>&1
if ($LASTEXITCODE -ne 0) { throw "package docker build failed" }
docker rmi "hermitix-lobby-pkgtest:$Version" -f 2>&1 | Out-Null

if (-not $NoTag) {
    Push-Location $root
    git add -A 2>&1 | Out-Null
    git commit -m "release: v$Version (release script)" 2>&1 | Out-Null
    git tag -a "v$Version" -m "hermitix-lobby v$Version" 2>&1 | Out-Null
    Pop-Location
    Write-Host "  git tag v$Version created"
}
Write-Host "===== release complete: dist\$pkgName.zip ====="