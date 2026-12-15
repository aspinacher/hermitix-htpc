# Build script (P0-09): JDK25 auto-locate or -JavaHome override -> maven full build -> assemble dist/
# 2026-12-12 hardening: pure ASCII (no BOM dependency) + Join-Path -ChildPath (positional syntax dead).
param(
    [ValidateSet('all', 'api', 'host', 'config')][string]$Target = 'all',
    [switch]$SkipTests,
    [string]$JavaHome = '',
    [string]$Maven = ''
)
$ErrorActionPreference = 'Stop'

if ($JavaHome) {
    if (-not (Test-Path (Join-Path -Path $JavaHome -ChildPath (Join-Path -Path 'bin' -ChildPath 'java.exe')))) {
        throw "-JavaHome is not a JDK directory: $JavaHome"
    }
    $env:JAVA_HOME = (Resolve-Path $JavaHome).Path
} else {
    $jdk = Get-ChildItem "$env:USERPROFILE\.jdks" -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -match 'jdk-25|graalvm-ce-25' } |
        Sort-Object Name -Descending |
        Select-Object -First 1
    if (-not $jdk) { throw "No JDK25 under ~/.jdks; pass -JavaHome" }
    $env:JAVA_HOME = $jdk.FullName
}
Write-Host "JAVA_HOME=$env:JAVA_HOME"

# Lightweight load gate: warn only, never block.
$freeGb = [math]::Round((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1MB, 1)
Write-Host "Free memory $freeGb GB"
if ($freeGb -lt 4) { Write-Warning "Below 4GB free; consider deferring" }

$mvn = $Maven
if (-not $mvn) { $mvn = 'D:\workspace\apache-maven-3.9.9\bin\mvn.cmd' }
if (-not (Test-Path $mvn)) { throw "Maven not found: $mvn (pass -Maven)" }
$modules = @{ all = $null; api = 'server-api'; host = 'server-host'; config = 'plugins/config' }[$Target]
$args = @('-B')
if ($modules) { $args += @('-pl', $modules, '-am') }
if ($SkipTests) { $args += '-DskipTests' }
$args += @('clean', 'package')  # clean 防陈旧 fat jar：server-host shade 增量重打包不可靠带入新 server-api（第265轮实证——notification-plugin 因 ServerEvent permits 陈旧 IncompatibleClassChangeError 启动失败）

# Build success is judged by exit code only (JDK Unsafe warnings land on stderr).
$ErrorActionPreference = 'Continue'
& $mvn @args
$mvnExit = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
if ($mvnExit -ne 0) { exit $mvnExit }

# Assemble dist/ (Dockerfile build context): host fat jar + per-plugin class dirs.
$root = Split-Path -Parent $PSScriptRoot
$dist = Join-Path -Path $root -ChildPath 'dist'
if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$hostJar = Join-Path -Path $root -ChildPath (Join-Path -Path 'server-host' -ChildPath (Join-Path -Path 'target' -ChildPath 'hermitix-htpc-server-host.jar'))
if (-not (Test-Path $hostJar)) { throw "host jar missing: $hostJar" }
Copy-Item $hostJar (Join-Path -Path $dist -ChildPath 'app.jar')
$pluginRoot = Join-Path -Path $dist -ChildPath 'plugins'
New-Item -ItemType Directory -Force -Path $pluginRoot | Out-Null
# Iterate plugins/ dynamically (new plugins need zero changes here).
$pluginsRoot = Join-Path -Path $root -ChildPath 'plugins'
foreach ($p in Get-ChildItem $pluginsRoot -Directory) {
    $props = Join-Path -Path $p.FullName -ChildPath (Join-Path -Path 'src' -ChildPath (Join-Path -Path 'main' -ChildPath (Join-Path -Path 'resources' -ChildPath 'plugin.properties')))
    if (-not (Test-Path $props)) { continue }
    $id = ([string](Select-String -Path $props -Pattern '^Plugin-Id=(.+)$').Matches.Groups[1].Value).Trim()
    if (-not $id) { continue }
    $classes = Join-Path -Path $p.FullName -ChildPath (Join-Path -Path 'target' -ChildPath 'classes')
    if (-not (Test-Path $classes)) { Write-Warning "skip $id (no target/classes; run package first)"; continue }
    Copy-Item $classes (Join-Path -Path $pluginRoot -ChildPath $id) -Recurse -Force
    Write-Host "plugin assembled: $id"
}
Write-Host "BUILD OK ($Target) -> $dist"
