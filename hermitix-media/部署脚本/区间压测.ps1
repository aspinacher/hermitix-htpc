# Hermit Media Range 代理并发压测
#
# 两种用法：
#   1) 对已运行的服务端压测（自备 token）：
#        & 部署脚本/区间压测.ps1 -Token <access_token> [-BaseUrl http://127.0.0.1:8080] [-MediaId xxx]
#   2) 全自动：起 MySQL/Redis/RustFS + 服务端 + 配对登录 + 压测 + 清理：
#        & 部署脚本/区间压测.ps1 -FullStack
#
# 说明：
#   - 每次请求带不同偏移的 Range（1KB），模拟多播放器同时拖进度条
#   - 工具类（DbCheck/SeedTestObject/RangeLoad）先 javac 预编译再以类模式运行，
#     避开 java source-launcher 在脚本环境的不稳定行为
#   - 结果要求全部 206 才算通过（exit 0）

param(
    [string]$BaseUrl = 'http://127.0.0.1:8080',
    [string]$Token = '',
    [string]$MediaId = '',
    [int]$Concurrency = 16,
    [int]$Requests = 200,
    [switch]$FullStack,
    [switch]$SkipCleanup,
    [string]$JavaHome = "$env:USERPROFILE\.jdks\jdk-25.0.5+8"
)

$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent $PSScriptRoot
$jar = Join-Path $root 'server/target/hermitix-media-server.jar'

# 默认 Temurin 25（本机 JAVA_HOME 指向 GraalVM 17，缺虚拟线程 API）；可用 -JavaHome 覆盖
$jdkHome = $JavaHome
$javaExe = Join-Path $jdkHome 'bin/java.exe'
$javacExe = Join-Path $jdkHome 'bin/javac.exe'

# 内存守护：任何 JVM 启动前先做内存预算；不足则等待/跳过，绝不致命崩溃
. (Join-Path $PSScriptRoot '内存守护.ps1')
$crashLogDir = Get-CrashLogDir -Root $root
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

if (-not (Test-Path $jar)) { throw "jar 不存在：$jar（先 mvn -f server/pom.xml package）" }

# ---------- 0. 预编译工具类 ----------
$classesDir = Join-Path $root 'server/target/load-classes'
if (Test-Path $classesDir) { Remove-Item $classesDir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $classesDir | Out-Null
& $javacExe '-encoding' 'UTF-8' '-cp' $jar '-d' $classesDir `
    (Join-Path $PSScriptRoot 'DbCheck.java') (Join-Path $PSScriptRoot 'SeedTestObject.java') `
    (Join-Path $PSScriptRoot 'RangeLoad.java') 2>&1 | Out-Null
if ($LASTEXITCODE -ne 0) { throw '工具类编译失败' }
$toolsCp = "$jar;$classesDir"

$server = $null
$ports = @{ Mysql = 13306; Redis = 16379; S3 = 19010; Server = 18080 }
$names = @{ Mysql = 'range-load-mysql'; Redis = 'range-load-redis'; S3 = 'range-load-rustfs' }

function Start-Stack {
    foreach ($n in $names.Values) { docker rm -f $n 2>&1 | Out-Null }
    docker run -d --name $names.Mysql -p "$($ports.Mysql):3306" `
        -e MYSQL_ROOT_PASSWORD=hermitix -e MYSQL_DATABASE=hermitix_media `
        -e MYSQL_USER=hermitix -e MYSQL_PASSWORD=hermitix mysql:8.4 2>&1 | Out-Null
    docker run -d --name $names.Redis -p "$($ports.Redis):6379" redis:7-alpine 2>&1 | Out-Null
    docker run -d --name $names.S3 -p "$($ports.S3):9000" `
        -e RUSTFS_ACCESS_KEY=minioadmin -e RUSTFS_SECRET_KEY=minioadmin `
        -e RUSTFS_VOLUMES=/data rustfs/rustfs:latest rustfs server /data 2>&1 | Out-Null

    $dbUrl = "jdbc:mysql://127.0.0.1:$($ports.Mysql)/hermitix_media?sslMode=PREFERRED&allowPublicKeyRetrieval=true"
    $ready = $false
    foreach ($i in 1..200) {
        # 内存不足仅算“未就绪”，继续等待重试——不再启动必然崩溃的小堆 JVM
        try {
            $dbRun = Invoke-JavaGuarded -JavaExe $javaExe -Label 'DbCheck' -JavaArgs @('-cp', $toolsCp, 'DbCheck', $dbUrl, 'hermitix', 'hermitix') -HeapMB 512 -MinHeapMB (Get-MemGuardConfig).ToolMinHeapMB -CrashLogDir $crashLogDir -MemTimeoutSec 20
            if ($dbRun.ExitCode -eq 0 -and ($dbRun.Output -match 'DB_OK')) { $ready = $true; break }
            $out = $dbRun.Output
        } catch {
            $out = '内存守护/探测异常：' + $_.Exception.Message
        }
        Start-Sleep -Seconds 3
    }
    if (-not $ready) { throw "MySQL 600s 内未就绪" }

    # 只清理本脚本此前启动的服务端；不再无差别杀掉本机所有 java.exe（会误杀无关 JVM）
    if ($script:server -and -not $script:server.HasExited) {
        Stop-Process -Id $script:server.Id -Force -ErrorAction SilentlyContinue
        Start-Sleep -Seconds 1
    }
    $env:DB_URL = "jdbc:mysql://127.0.0.1:$($ports.Mysql)/hermitix_media?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai&sslMode=PREFERRED&allowPublicKeyRetrieval=true"
    $env:DB_USERNAME = 'hermitix'; $env:DB_PASSWORD = 'hermitix'
    $env:REDIS_HOST = '127.0.0.1'; $env:REDIS_PORT = "$($ports.Redis)"
    $env:S3_ENDPOINT = "http://127.0.0.1:$($ports.S3)"; $env:S3_ACCESS_KEY = 'minioadmin'; $env:S3_SECRET_KEY = 'minioadmin'
    $env:S3_BUCKET = 'hermitix-media'; $env:SERVER_PORT = "$($ports.Server)"
    $env:DISCOVERY_ENABLED = 'false'; $env:AUTH_REQUIRED = 'true'

    # 内存守护：启动前必须通过内存预算；不足则等待，再不足则明确报告并退出（不崩溃）
    if (-not (Wait-MemBudget -NeedMB (Get-MemGuardConfig).ServerMinHeapMB -TimeoutSec 60)) {
        $free = Get-FreeMemMB
        Write-Host ("  [SKIP] 内存不足：可用 " + $free + "MB 无法满足服务端 256MB 堆，本轮不启动服务端。") -ForegroundColor Yellow
        Write-Host "         按“先做别的工作”原则，本次压测未执行；稍后内存释放后重跑即可。" -ForegroundColor Yellow
        exit 2
    }
    $srvHeap = Resolve-HeapMB -Desired 256 -Min (Get-MemGuardConfig).ServerMinHeapMB
    $srvArgList = @(("-Xmx" + $srvHeap + "m"), ("-XX:ErrorFile=" + $crashLogDir + "\hs_err_pid%p.log"), '-jar', $jar)
    $script:server = Start-Process -FilePath $javaExe -ArgumentList $srvArgList -PassThru -NoNewWindow -RedirectStandardOutput (Join-Path $root 'server/target/load-server.log') -RedirectStandardError (Join-Path $root 'server/target/load-server.err.log')
    $ok = $false
    foreach ($i in 1..40) {
        try { if ((Invoke-WebRequest "$($BaseUrl.Replace($BaseUrl, "http://127.0.0.1:$($ports.Server)"))/api/health" -TimeoutSec 3 -UseBasicParsing).StatusCode -eq 200) { $ok = $true; break } } catch { }
        Start-Sleep -Seconds 3
    }
    if (-not $ok) { throw '服务端 120s 内未就绪' }
}

function Stop-Stack {
    if ($script:server -and -not $script:server.HasExited) { $script:server.Kill() }
    # 只回收本脚本启动的服务端；不误杀无关 JVM
    if ($script:server -and -not $script:server.HasExited) { Stop-Process -Id $script:server.Id -Force -ErrorAction SilentlyContinue }
    foreach ($n in $names.Values) { docker rm -f $n 2>&1 | Out-Null }
}

# ---------- 1. 准备 token / 媒体 ----------
if ($FullStack) {
    Write-Host '== 全自动模式：启动依赖栈与服务端 ==' -ForegroundColor Cyan
    Start-Stack
    $BaseUrl = "http://127.0.0.1:$($ports.Server)"

    $testFile = Join-Path $root 'server/target/load-demo.mp4'
    $fs = [System.IO.File]::Create($testFile); $fs.SetLength(64MB); $fs.Close()
    $seedArgs = @('-cp', $toolsCp, 'SeedTestObject',
        "http://127.0.0.1:$($ports.S3)", 'hermitix-media', 'videos/load-demo.mp4', $testFile)
    try {
        $seedRun = Invoke-JavaGuarded -JavaExe $javaExe -Label 'SeedTestObject' -JavaArgs $seedArgs -HeapMB 512 -MinHeapMB (Get-MemGuardConfig).ToolMinHeapMB -CrashLogDir $crashLogDir -MemTimeoutSec 180 -AllowSkip
    } catch {
        Remove-Item $testFile -Force -ErrorAction SilentlyContinue
        Stop-Stack
        Write-Host ("  [SKIP] " + $_.Exception.Message) -ForegroundColor Yellow
        exit 2
    }
    Remove-Item $testFile -Force -ErrorAction SilentlyContinue
    if ($seedRun.ExitCode -ne 0) { Stop-Stack; throw '上传测试对象失败' }

    function Invoke-Json($method, $path, $body, $tok) {
        $h = @{ 'Content-Type' = 'application/json'; Authorization = "Bearer $tok" }
        $kw = @{ Uri = "$BaseUrl$path"; Method = $method; Headers = $h; UseBasicParsing = $true }
        if ($body) { $kw.Body = $body | ConvertTo-Json -Compress }
        try { $r = Invoke-WebRequest @kw; return $r.Content | ConvertFrom-Json } catch { return $null }
    }
    $pair = Invoke-Json POST '/api/auth/pair' $null ''
    $bind = Invoke-Json POST "/api/auth/pair/$($pair.pair_id)/bind" @{ user_id = 'load' } ''
    $Token = $bind.access_token
    Invoke-Json POST '/api/media' @{ object_key = 'videos/load-demo.mp4'; file_size = 67108864 } $Token | Out-Null
    $item = Invoke-Json GET '/api/media?page=1&size=1' $null $Token
    $MediaId = $item.items[0].id
}

if (-not $Token) { throw '缺少 -Token（或改用 -FullStack 全自动模式）' }

# ---------- 2. 压测 ----------
Write-Host "== 压测：并发 $Concurrency × 请求数 $Requests ==" -ForegroundColor Cyan
$loadCoreArgs = @('-cp', $toolsCp, 'RangeLoad', $BaseUrl, $Token)
if ($MediaId) { $loadCoreArgs += $MediaId }
$loadCoreArgs += @("$Concurrency", "$Requests")
try {
    $loadRun = Invoke-JavaGuarded -JavaExe $javaExe -Label 'RangeLoad' -JavaArgs $loadCoreArgs -HeapMB 256 -MinHeapMB (Get-MemGuardConfig).MinHeapMB -CrashLogDir $crashLogDir -MemTimeoutSec 60 -AllowSkip
    Write-Host $loadRun.Output
    $loadExit = $loadRun.ExitCode
} catch {
    Write-Host ("  [SKIP] " + $_.Exception.Message) -ForegroundColor Yellow
    exit 2
}

# ---------- 3. 清理 ----------
if ($FullStack -and -not $SkipCleanup) {
    Stop-Stack
    Write-Host '依赖栈已清理' -ForegroundColor Cyan
} elseif ($FullStack) {
    Write-Host '保留容器与服务端（-SkipCleanup）' -ForegroundColor Yellow
}
exit $loadExit