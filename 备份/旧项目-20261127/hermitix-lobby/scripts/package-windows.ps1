# Windows 打包（E10-T03）：zip 安装包
param([string]$version = "0.1.0")
$ErrorActionPreference = "Stop"
$env:Path = "D:\tools\msys64\ucrt64\bin;$env:USERPROFILE\.cargo\bin;$env:Path"

Write-Output "=== Packaging hermitix-lobby Desktop for Windows v$version ==="

Push-Location "apps\desktop"
& $rustup run stable-x86_64-pc-windows-gnu cargo build --release 2>&1 | Select-Object -Last 3
$exe = "target\release\hermitix-lobby-desktop.exe"
if (-not (Test-Path $exe)) { Write-Output "FAIL: exe not found"; exit 1 }

# 创建发布目录
$pkgDir = "..\..\dist\windows\hermitix-lobby-$version"
New-Item -ItemType Directory -Force -Path $pkgDir | Out-Null
Copy-Item $exe "$pkgDir\hermitix-lobby.exe"

# 捆绑 GTK4 运行时 DLL
$gtkBin = "D:\tools\msys64\ucrt64\bin"
foreach ($dll in @("libgtk-4-1.dll","libglib-2.0-0.dll","libgobject-2.0-0.dll","libgio-2.0-0.dll","libadwaita-1-0.dll","libpango-1.0-0.dll","libgdk_pixbuf-2.0-0.dll","libcairo-2.dll","libharfbuzz.dll","libgraphene-1.0.dll")) {
    $src = Join-Path $gtkBin $dll
    if (Test-Path $src) { Copy-Item $src $pkgDir }
}

# 包内自包含 Dockerfile（jar 在上下文根，免源码树 —— 修复 install.ps1 构建失败）
$pkgDockerfile = @'
# hermitix-lobby 发行包专用（jar 位于构建上下文根，免源码树）
FROM docker.m.daocloud.io/library/eclipse-temurin:21-jre
WORKDIR /app
COPY hermitix-lobby-server.jar app.jar
EXPOSE 8080
ENTRYPOINT ["java", "-Djava.net.preferIPv4Stack=true", "-jar", "app.jar", `
  "--spring.datasource.url=jdbc:mysql://mysql:3306/hermit?useSSL=false&allowPublicKeyRetrieval=true", `
  "--spring.datasource.username=hermit", `
  "--spring.datasource.password=hermit", `
  "--spring.flyway.enabled=true"]
'@
Set-Content -Path "$pkgDir\server\Dockerfile" -Value $pkgDockerfile -Encoding utf8
# 压缩
Compress-Archive -Path $pkgDir -DestinationPath "..\..\dist\windows\hermitix-lobby-$version-win-x64.zip" -Force
Write-Output "Windows package: dist\windows\hermitix-lobby-$version-win-x64.zip"
Pop-Location
Write-Output "=== Windows Package Done ==="