# 构建脚本（P0-09，05 P0-09）：JDK25 自动定位（.jdks 最新 jdk-25*）-> maven 全量构建
param(
    [ValidateSet('all', 'api', 'host', 'config')][string]$Target = 'all',
    [switch]$SkipTests,
    # 2026-07-10: JDK/Maven 路径**可配置**（此前硬编码 D:\workspace\apache-maven-3.9.9 与 ~/.jdks
    # → 换机/换目录即失败；本次部署 dev01 前先修为可覆盖，默认值保持原行为）。
    [string]$JavaHome = '',
    [string]$Maven = ''
)
$ErrorActionPreference = 'Stop'

if ($JavaHome) {
    if (-not (Test-Path (Join-Path $JavaHome 'bin\java.exe'))) {
        throw "-JavaHome 指定的目录不是 JDK：$JavaHome"
    }
    $env:JAVA_HOME = (Resolve-Path $JavaHome).Path
} else {
    $jdk = Get-ChildItem "$env:USERPROFILE\.jdks" -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -match 'jdk-25|graalvm-ce-25' } |
        Sort-Object Name -Descending |
        Select-Object -First 1
    if (-not $jdk) { throw "未找到 JDK25（.jdks 下 jdk-25*/graalvm-ce-25*）；可用 -JavaHome 指定" }
    $env:JAVA_HOME = $jdk.FullName
}
Write-Host "JAVA_HOME=$env:JAVA_HOME"

# 轻量负载门（纪律：重任务前查内存；过低仅告警不阻断）
$freeGb = [math]::Round((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1MB, 1)
Write-Host "可用内存 $freeGb GB"
if ($freeGb -lt 4) { Write-Warning "可用内存低于 4GB，建议延后重任务（用户纪律）" }

$mvn = if ($Maven) {
    if (-not (Test-Path $Maven)) { throw "-Maven 指定的路径不存在：$Maven" }
    $Maven
} else {
    'D:\workspace\apache-maven-3.9.9\bin\mvn.cmd'
}
$modules = @{ all = $null; api = 'server-api'; host = 'server-host'; config = 'plugins/config' }[$Target]
$args = @('-B')
if ($modules) { $args += @('-pl', $modules, '-am') }
if ($SkipTests) { $args += '-DskipTests' }
$args += 'package'
# Maven 的 stderr 输出（JDK 的 Unsafe 弃用 WARNING 等）会被 PS 当 NativeCommandError；
# 构建成败**只以退出码判定**（此前误判为失败 → 实际 dist 已产出）。
$ErrorActionPreference = 'Continue'
& $mvn @args
$mvnExit = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
if ($mvnExit -ne 0) { exit $mvnExit }

# 组装 dist/（Dockerfile 的构建上下文输入）：宿主机 fat jar + 各插件 class 目录
$dist = Join-Path $PSScriptRoot '..' 'dist'
if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dist | Out-Null
Copy-Item (Join-Path $PSScriptRoot '..' 'server-host' 'target' 'hermitix-htpc-server-host.jar') (Join-Path $dist 'app.jar')
$pluginRoot = Join-Path $dist 'plugins'
New-Item -ItemType Directory -Force -Path $pluginRoot | Out-Null
# 动态遍历 plugins/ 下所有模块（新插件接入零改动；target/classes 需已由 package 生成）
foreach ($p in Get-ChildItem (Join-Path $PSScriptRoot '..' 'plugins') -Directory) {
    $props = Join-Path $p.FullName 'src' 'main' 'resources' 'plugin.properties'
    if (-not (Test-Path $props)) { continue }
    $id = ([string](Select-String -Path $props -Pattern '^Plugin-Id=(.+)$').Matches.Groups[1].Value).Trim()
    $classes = Join-Path $p.FullName 'target' 'classes'
    if (-not (Test-Path $classes)) { Write-Warning "跳过 $id（缺 target/classes，先 package）"; continue }
    Copy-Item $classes (Join-Path $pluginRoot $id) -Recurse -Force
    Write-Host "plugin assembled: $id"
}
Write-Host "BUILD OK ($Target) -> $dist"
