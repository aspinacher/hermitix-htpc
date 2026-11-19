# 扫描压测.ps1 — 万级对象灌入 + 媒体库扫描耗时与幂等性压测
#
# 用法：
#   & 部署脚本/扫描压测.ps1                    # 默认灌 1 万个对象
#   & 部署脚本/扫描压测.ps1 -Count 20000
#   & 部署脚本/扫描压测.ps1 -KeepAlive         # 保留容器与服务端，便于复测
#
# 说明：
#   - 自动起 MySQL / Redis / RustFS + 服务端（13306 / 16379 / 19010 / 18080），跑完自清理
#   - 服务端配置 scan.max-objects 默认只有 2000，不显式传 limit 无法压到万级，本脚本会显式传
#   - 工具类先 javac 预编译再以类模式运行（java 源文件模式在脚本环境不稳定）
#   - 退出码：0 正常；2 前置不满足（缺 jar / JDK / 内存不足）

param(
    [int]$Count = 10000,
    [string]$Prefix = 'videos/bulk/',
    [int]$SizeKb = 1,
    [switch]$KeepAlive,
    [string]$JavaHome = (Join-Path $env:USERPROFILE '.jdks\jdk-25.0.5+8')
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$jar = Join-Path $root 'server/target/hermitix-media-server.jar'
$javaExe = Join-Path $JavaHome 'bin\java.exe'
$javacExe = Join-Path $JavaHome 'bin\javac.exe'

if (-not (Test-Path $jar)) { Write-Host '[SKIP] 缺少 fat jar，请先执行 mvn -f server/pom.xml clean package' -ForegroundColor Yellow; exit 2 }
if (-not (Test-Path $javaExe)) { Write-Host ('[SKIP] 找不到 JDK：' + $JavaHome) -ForegroundColor Yellow; exit 2 }

$freeMB = [int]((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1024)
if ($freeMB -lt 3072) {
    Write-Host ('[SKIP] 可用内存仅 ' + $freeMB + 'MB，低于本压测所需的 3GB，按“先做别的工作”原则本轮不执行。') -ForegroundColor Yellow
    exit 2
}
Write-Host ('可用内存 ' + $freeMB + 'MB，开始扫描压测（对象数 ' + $Count + '）') -ForegroundColor Cyan

$ports = @{ Mysql = 13306; Redis = 16379; S3 = 19010; Server = 18080 }
$names = @{ Mysql = 'scan-load-mysql'; Redis = 'scan-load-redis'; S3 = 'scan-load-rustfs' }
$base = 'http://127.0.0.1:' + $ports.Server
$server = $null

function Api {
    param([string]$Method, [string]$Path, [string]$Token, $Body)
    $p = @{
        Method = $Method
        Uri = $base + $Path
        UseBasicParsing = $true
        TimeoutSec = 180
    }
    if ($Token) { $p['Headers'] = @{ Authorization = ('Bearer ' + $Token) } }
    if ($null -ne $Body) {
        $p['Body'] = ($Body | ConvertTo-Json -Depth 6 -Compress)
        $p['ContentType'] = 'application/json'
    }
    $r = Invoke-WebRequest @p
    $j = $null
    if ($r.Content) { try { $j = $r.Content | ConvertFrom-Json } catch { } }
    return @{ Status = [int]$r.StatusCode; Json = $j; Body = $r.Content }
}

function Stop-All {
    if (-not $KeepAlive) {
        if ($script:server -and -not $script:server.HasExited) {
            Stop-Process -Id $script:server.Id -Force -ErrorAction SilentlyContinue
            Start-Sleep -Seconds 1
        }
        foreach ($n in $names.Values) { docker rm -f $n 2>&1 | Out-Null }
        Write-Host '依赖栈与服务端已清理' -ForegroundColor DarkGray
    } else {
        # -KeepAlive：服务端与依赖栈都保留，便于接着做客户端联调
        Write-Host ('已保留依赖栈与服务端：PID ' + $script:server.Id + '，端口 ' + $ports.Server) -ForegroundColor DarkGray
    }
}

try {
    # ---------- 1. 依赖容器 ----------
    Write-Host '>> 启动依赖容器' -ForegroundColor Cyan
    foreach ($n in $names.Values) { docker rm -f $n 2>&1 | Out-Null }
    docker run -d --name $names.Mysql -p "$($ports.Mysql):3306" `
        -e MYSQL_ROOT_PASSWORD=hermitix -e MYSQL_DATABASE=hermitix_media `
        -e MYSQL_USER=hermitix -e MYSQL_PASSWORD=hermitix mysql:8.4 2>&1 | Out-Null
    docker run -d --name $names.Redis -p "$($ports.Redis):6379" redis:7-alpine 2>&1 | Out-Null
    docker run -d --name $names.S3 -p "$($ports.S3):9000" `
        -e RUSTFS_ACCESS_KEY=minioadmin -e RUSTFS_SECRET_KEY=minioadmin `
        -e RUSTFS_VOLUMES=/data rustfs/rustfs:latest rustfs server /data 2>&1 | Out-Null

    # ---------- 2. 编译工具类 ----------
    $classesDir = Join-Path $root 'server/target/scan-tools'
    New-Item -ItemType Directory -Force -Path $classesDir | Out-Null
    foreach ($t in @('DbCheck', 'BulkSeed')) {
        & $javacExe -encoding UTF-8 -cp $jar -d $classesDir (Join-Path $PSScriptRoot ($t + '.java')) 2>&1 | Out-Null
        if ($LASTEXITCODE -ne 0) { throw ('工具类编译失败：' + $t) }
    }
    $toolsCp = $jar + ';' + $classesDir

    # ---------- 3. 等 MySQL ----------
    Write-Host '>> 等待 MySQL 就绪' -ForegroundColor Cyan
    $dbUrl = 'jdbc:mysql://127.0.0.1:' + $ports.Mysql + '/hermitix_media?sslMode=PREFERRED&allowPublicKeyRetrieval=true'
    $ready = $false
    foreach ($i in 1..100) {
        & $javaExe -Xmx512m -cp $toolsCp DbCheck $dbUrl hermitix hermitix 2>&1 | Out-Null
        if ($LASTEXITCODE -eq 0) { $ready = $true; break }
        Start-Sleep -Seconds 3
    }
    if (-not $ready) { throw 'MySQL 300s 内未就绪' }

    # ---------- 4. 起服务端 ----------
    Write-Host '>> 启动服务端' -ForegroundColor Cyan
    $env:DB_URL = 'jdbc:mysql://127.0.0.1:' + $ports.Mysql + '/hermitix_media?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai&sslMode=PREFERRED&allowPublicKeyRetrieval=true'
    $env:DB_USERNAME = 'hermitix'; $env:DB_PASSWORD = 'hermitix'
    $env:REDIS_HOST = '127.0.0.1'; $env:REDIS_PORT = "$($ports.Redis)"
    $env:S3_ENDPOINT = 'http://127.0.0.1:' + $ports.S3
    $env:S3_ACCESS_KEY = 'minioadmin'; $env:S3_SECRET_KEY = 'minioadmin'
    $env:S3_BUCKET = 'hermitix-media'; $env:SERVER_PORT = "$($ports.Server)"
    $env:DISCOVERY_ENABLED = 'false'; $env:AUTH_REQUIRED = 'true'
    $env:SCAN_MAX_OBJECTS = "$Count"
    $crashDir = Join-Path $root 'server/target/crash'
    New-Item -ItemType Directory -Force -Path $crashDir | Out-Null
    $srvArgs = @('-Xmx512m', ('-XX:ErrorFile=' + $crashDir + '\hs_err_pid%p.log'), '-jar', $jar)
    $server = Start-Process -FilePath $javaExe -ArgumentList $srvArgs -PassThru -NoNewWindow `
        -RedirectStandardOutput (Join-Path $root 'server/target/scan-server.log') `
        -RedirectStandardError (Join-Path $root 'server/target/scan-server.err.log')
    $ok = $false
    foreach ($i in 1..60) {
        try { if ((Invoke-WebRequest ($base + '/api/health') -TimeoutSec 3 -UseBasicParsing).StatusCode -eq 200) { $ok = $true; break } } catch { }
        Start-Sleep -Seconds 3
    }
    if (-not $ok) { throw '服务端 180s 内未就绪（详见 server/target/scan-server.err.log）' }

    # ---------- 5. 配对取 token ----------
    $pair = Api POST '/api/auth/pair'
    $pairId = $pair.Json.pair_id
    Api POST ('/api/auth/pair/' + $pairId + '/bind') -Body @{ user_id = 'scan-user' } | Out-Null
    Start-Sleep -Seconds 1
    $polled = Api GET ('/api/auth/pair/' + $pairId)
    $token = $polled.Json.access_token
    if ([string]::IsNullOrWhiteSpace($token)) { throw ('未能取得 token：' + $polled.Body) }

    # ---------- 6. 建库 + 灌数 ----------
    $lib = Api POST '/api/libraries' -Token $token -Body @{ name = '扫描压测库'; type = 'movie'; storage_path = $Prefix }
    $libId = $lib.Json.id
    Write-Host ('>> 灌入 ' + $Count + ' 个对象到 ' + $Prefix) -ForegroundColor Cyan
    $swSeed = [System.Diagnostics.Stopwatch]::StartNew()
    $seedOut = & $javaExe -Xmx512m -cp $toolsCp BulkSeed ('http://127.0.0.1:' + $ports.S3) minioadmin minioadmin 'hermitix-media' $Prefix $Count $SizeKb 64 2>&1
    $seedCode = $LASTEXITCODE
    $swSeed.Stop()
    if ($seedCode -ne 0) { throw ('灌数失败 exit=' + $seedCode) }
    $seedSec = [math]::Round($swSeed.Elapsed.TotalSeconds, 2)
    $seedRate = [math]::Round($Count / [math]::Max($seedSec, 0.001), 1)

    # ---------- 7. 扫描（冷 / 幂等） ----------
    Write-Host '>> 扫描（冷启动，显式 limit）' -ForegroundColor Cyan
    $sw1 = [System.Diagnostics.Stopwatch]::StartNew()
    $s1 = Api POST ('/api/libraries/' + $libId + '/scan') -Token $token -Body @{ prefix = $Prefix; limit = $Count }
    $sw1.Stop()
    $scanSec = [math]::Round($sw1.Elapsed.TotalSeconds, 2)

    Write-Host '>> 扫描（幂等复扫）' -ForegroundColor Cyan
    $sw2 = [System.Diagnostics.Stopwatch]::StartNew()
    $s2 = Api POST ('/api/libraries/' + $libId + '/scan') -Token $token -Body @{ prefix = $Prefix; limit = $Count }
    $sw2.Stop()
    $againSec = [math]::Round($sw2.Elapsed.TotalSeconds, 2)

    $total = Api GET '/api/media?page=1&size=1' -Token $token

    Write-Host ''
    Write-Host '============ 扫描压测结果 ============' -ForegroundColor Green
    Write-Host ('灌数     : ' + $Count + ' 个对象，' + $seedSec + 's，' + $seedRate + ' obj/s')
    Write-Host ('冷扫描   : ' + $scanSec + 's   响应 ' + $s1.Body)
    Write-Host ('幂等复扫 : ' + $againSec + 's   响应 ' + $s2.Body)
    Write-Host ('库内总数 : ' + $total.Json.total)
    Write-Host ('服务端 scan.max-objects 已设为 ' + $Count + '；默认值为 2000')
    Write-Host '======================================'
    Write-Host ('PASS：灌数/冷扫描/幂等复扫均完成') -ForegroundColor Green
} finally {
    Stop-All
}
