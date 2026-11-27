# hermitix-lobby 全平台构建脚本（E10-T03）
param([string]$target = "all", [string]$profile = "debug")
$ErrorActionPreference = "Continue"
$rustup = "$env:USERPROFILE\.cargo\bin\rustup.exe"
Write-Output "=== hermitix-lobby Build ($target, $profile) ==="

if ($target -eq "all" -or $target -eq "desktop") {
    Write-Output "--- Desktop (Rust + GTK4) ---"
    $env:Path = "D:\tools\msys64\ucrt64\bin;$env:USERPROFILE\.cargo\bin;$env:Path"
    Push-Location "apps\desktop"
    if ($profile -eq "release") {
        & $rustup run stable-x86_64-pc-windows-gnu cargo build --release 2>&1 | Select-Object -Last 3
    } else {
        & $rustup run stable-x86_64-pc-windows-gnu cargo build 2>&1 | Select-Object -Last 3
    }
    Write-Output "Desktop build exit: $LASTEXITCODE"
    Pop-Location
}

if ($target -eq "all" -or $target -eq "server") {
    Write-Output "--- Server (Java + Spring Boot) ---"
    $env:Path = [System.Environment]::GetEnvironmentVariable("Path","Machine") + ";" + [System.Environment]::GetEnvironmentVariable("Path","User")
    $javaBin = (Get-Command java -ErrorAction SilentlyContinue).Source
    $env:JAVA_HOME = Split-Path (Split-Path $javaBin)
    $mvn = "$env:USERPROFILE\.hermit-tools\apache-maven-3.9.9\bin\mvn.cmd"
    Push-Location "server"
    if ($profile -eq "release") {
        & $mvn -B package -DskipTests 2>&1 | Select-String -SimpleMatch "BUILD" | Select-Object -Last 1
    } else {
        & $mvn -B package 2>&1 | Select-String -SimpleMatch "BUILD","Tests run:" | Select-Object -Last 3
    }
    Write-Output "Server build exit: $LASTEXITCODE"
    Pop-Location
}
Write-Output "=== Build Complete ==="