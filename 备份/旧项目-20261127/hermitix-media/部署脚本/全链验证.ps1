# Hermit Media 服务端最小可交付端到端验证
#
# 覆盖链路：依赖启动 -> 服务端启动 -> 健康检查 -> 鉴权拦截 -> 扫码配对拿 token
#           -> 媒体库扫描入库 -> 媒体列表 -> 预签名播放直链 -> Range 代理(206)
#           -> HEAD 探测 -> 播放进度续播 -> 分类归属与过滤 -> 删除媒体
#
# 用法（Windows PowerShell 5.1 / PowerShell 7）：
#   & 部署脚本/全链验证.ps1                 # 全自动，跑完清理容器
#   & 部署脚本/全链验证.ps1 -KeepContainers # 保留容器便于排查
#   & 部署脚本/全链验证.ps1 -SkipContainers # 复用已存在的容器

param(
    [string]$Jar = "server/target/hermitix-media-server.jar",
    [string]$JavaHome = "$env:USERPROFILE\.jdks\jdk-25.0.5+8",
    [int]$ServerPort = 18080,
    [int]$MysqlPort = 13306,
    [int]$RedisPort = 16379,
    [int]$S3Port = 19010,
    [switch]$SkipContainers,
    [switch]$KeepContainers
)

# 外部命令（java/docker）写 stderr 时不要中断脚本，校验交给 AssertThat
$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent $PSScriptRoot
$jarPath = if ([System.IO.Path]::IsPathRooted($Jar)) { $Jar } else { Join-Path $root $Jar }
$base = "http://127.0.0.1:$ServerPort"
$javaExe = Join-Path $JavaHome 'bin/java.exe'

# 内存守护：任何 JVM 启动前先做内存预算；不足则等待/跳过，绝不致命崩溃
. (Join-Path $PSScriptRoot '内存守护.ps1')
$crashLogDir = Get-CrashLogDir -Root $root

$prefix = 'hermitix-media-verify'
$mysqlName = "$prefix-mysql"
$redisName = "$prefix-redis"
$s3Name = "$prefix-rustfs"

$pass = 0
$fail = 0
$skip = 0
$serverProcess = $null

function Step([string]$name, [scriptblock]$body) {
    Write-Host ""
    Write-Host ">> $name" -ForegroundColor Cyan
    try {
        & $body
        $script:pass++
        Write-Host "  [PASS]" -ForegroundColor Green
    } catch {
        if (Test-MemSkipError $_) {
            $script:skip++
            Write-Host "  [SKIP] $($_.Exception.Message)" -ForegroundColor Yellow
        } else {
            $script:fail++
            Write-Host "  [FAIL] $($_.Exception.Message)" -ForegroundColor Red
        }
    }
}

function AssertThat([bool]$condition, [string]$message) {
    if (-not $condition) { throw $message }
}

function Wait-Until([scriptblock]$probe, [int]$timeoutSec, [string]$what) {
    $deadline = (Get-Date).AddSeconds($timeoutSec)
    while ((Get-Date) -lt $deadline) {
        try { if (& $probe) { return $true } } catch { }
        Start-Sleep -Milliseconds 1000
    }
    throw "等待超时（${timeoutSec}s）：$what"
}

# ---------------- HTTP 帮手（兼容 PowerShell 5.1：无 SkipHttpErrorCheck） ----------------

# 统一请求层：System.Net.HttpWebRequest
# - PS 5.1 没有 SkipHttpErrorCheck，4xx/5xx 走 WebException
# - Range 是受限标头，必须用 AddRange 设置
function Invoke-Api {
    param(
        [string]$Method,
        [string]$Path,
        [string]$Token,
        $Body,
        [hashtable]$ExtraHeaders
    )
    $req = [System.Net.HttpWebRequest]::Create("$base$Path")
    $req.Method = $Method
    $req.Timeout = 60000
    $req.ContentType = 'application/json'

    if ($ExtraHeaders) {
        foreach ($k in $ExtraHeaders.Keys) {
            if ($k -ieq 'Range') {
                $spec = $ExtraHeaders[$k]
                if ($spec -match '^bytes=(\d+)-(\d+)$') { $req.AddRange([int64]$Matches[1], [int64]$Matches[2]) }
                elseif ($spec -match '^bytes=(\d+)-$') { $req.AddRange([int64]$Matches[1], [int64]::MaxValue) }
            } else { $req.Headers.Add($k, $ExtraHeaders[$k]) }
        }
    }
    if ($Token) { $req.Headers.Add('Authorization', "Bearer $Token") }

    if ($null -ne $Body) {
        $payload = ($Body | ConvertTo-Json -Depth 6 -Compress)
        $bytes = [System.Text.Encoding]::UTF8.GetBytes($payload)
        $req.ContentLength = $bytes.Length
        $stream = $req.GetRequestStream()
        $stream.Write($bytes, 0, $bytes.Length)
        $stream.Close()
    }

    $status = 0
    $respHeaders = @{}
    $content = ''
    try {
        $resp = $req.GetResponse()
        $status = [int]$resp.StatusCode
        foreach ($k in $resp.Headers.AllKeys) { $respHeaders[$k] = $resp.Headers[$k] }
        $reader = New-Object System.IO.StreamReader($resp.GetResponseStream(), [System.Text.Encoding]::UTF8)
        $content = $reader.ReadToEnd()
        $reader.Close()
        $resp.Close()
    } catch [System.Net.WebException] {
        $errResp = $_.Exception.Response
        if ($null -eq $errResp) { throw }
        $status = [int]$errResp.StatusCode
        foreach ($k in $errResp.Headers.AllKeys) { $respHeaders[$k] = $errResp.Headers[$k] }
        $reader = New-Object System.IO.StreamReader($errResp.GetResponseStream(), [System.Text.Encoding]::UTF8)
        $content = $reader.ReadToEnd()
        $reader.Close()
        $errResp.Close()
    }

    $json = $null
    if (-not [string]::IsNullOrWhiteSpace($content)) {
        # 响应体不一定是 JSON（如内置 Web 播放页的 HTML），解析失败时保持 null
        try { $json = $content | ConvertFrom-Json } catch { $json = $null }
    }
    return [pscustomobject]@{
        Status  = $status
        Body    = $content
        Json    = $json
        Headers = $respHeaders
    }
}

# 二进制响应（Range 校验用）：.NET HttpWebRequest，绕开 PS5.1 对 Range 标头的限制
function Invoke-Binary {
    param([string]$Method, [string]$Path, [hashtable]$Headers, [string]$OutFile)
    $req = [System.Net.HttpWebRequest]::Create("$base$Path")
    $req.Method = $Method
    $req.Timeout = 120000
    $req.AllowReadStreamBuffering = $false
    # Range 是受限标头：HttpWebRequest 必须用 AddRange 设置，Headers.Add 会抛异常
    if ($Headers) {
        foreach ($k in $Headers.Keys) {
            if ($k -ieq 'Range') {
                $spec = $Headers[$k]
                if ($spec -match '^bytes=(\d+)-(\d+)$') {
                    $req.AddRange([int64]$Matches[1], [int64]$Matches[2])
                } elseif ($spec -match '^bytes=(\d+)-$') {
                    $req.AddRange([int64]$Matches[1], [int64]::MaxValue)
                } else { $req.AddRange($spec) }
            } else {
                $req.Headers.Add($k, $Headers[$k])
            }
        }
    }
    $status = 0
    $respHeaders = @{}
    $written = 0
    try {
        $resp = $req.GetResponse()
        $status = [int]$resp.StatusCode
        foreach ($h in $resp.Headers.AllKeys) { $respHeaders[$h] = $resp.Headers[$h] }
        if ($OutFile) {
            $fs = [System.IO.File]::Create($OutFile)
            try { $resp.GetResponseStream().CopyTo($fs) } finally { $fs.Close() }
            $written = (New-Object System.IO.FileInfo($OutFile)).Length
        }
        $resp.Close()
    } catch [System.Net.WebException] {
        if ($_.Exception.Response) {
            $r = $_.Exception.Response
            $status = [int]$r.StatusCode
            foreach ($h in $r.Headers.AllKeys) { $respHeaders[$h] = $r.Headers[$h] }
            if ($OutFile -and $r.GetResponseStream()) {
                $fs = [System.IO.File]::Create($OutFile)
                try { $r.GetResponseStream().CopyTo($fs) } finally { $fs.Close() }
                $written = (New-Object System.IO.FileInfo($OutFile)).Length
            }
            $r.Close()
        } else { throw }
    }
    return [pscustomobject]@{
        Status  = $status
        Headers = $respHeaders
        File    = $OutFile
        Length  = $written
    }
}

# 等待宿主端口可建立 TCP 连接：docker exec 成功不代表 -p 映射可用，
# Docker Desktop 的 WSL 端口转发偶有延迟/失效，服务端必须从宿主访问
function Wait-Tcp([int]$Port, [int]$TimeoutSec, [string]$What) {
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    while ((Get-Date) -lt $deadline) {
        try {
            $client = New-Object System.Net.Sockets.TcpClient
            $client.Connect('127.0.0.1', $Port)
            $client.Close()
            return $true
        } catch {
            Start-Sleep -Milliseconds 1000
        }
    }
    throw "等待超时（${TimeoutSec}s）：$What 端口 $Port 不可连接"
}

function Docker-Run([string]$name, [string[]]$dockerArgs) {
    docker rm -f $name 2>&1 | Out-Null
    # 注意：不能把容器 id 接进管道，管道会让 $LASTEXITCODE 永远是 Out-Null 的 0，
    # 从而掩盖"端口被占用/镜像拉取失败"等真实启动失败。
    $containerId = docker run -d --name $name @dockerArgs 2>&1
    if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($containerId)) {
        throw "启动容器失败：$name · $($containerId | Out-String)"
    }
    $state = docker inspect -f '{{.State.Running}}' $name 2>&1
    if ($state -ne 'true') {
        throw "容器已退出：$name"
    }
}

# MySQL 门禁：TCP 通不代表 mysqld 就绪，用 DbCheck 做真实 JDBC 连接探测
function Wait-Db([int]$TimeoutSec) {
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    $last = ''
    while ((Get-Date) -lt $deadline) {
        $errFile = Join-Path $env:TEMP 'hermitix-dbcheck.err'
        # 内存不足在此仅算“未就绪”，继续等待重试——不再启动必然崩溃的小堆 JVM
        try {
            $dbRun = Invoke-JavaGuarded -JavaExe $javaExe -Label 'DbCheck' `
                -JavaArgs @('-cp', $jarPath, (Join-Path $PSScriptRoot 'DbCheck.java'), $script:dbUrl, 'hermitix', 'hermitix') `
                -HeapMB 512 -MinHeapMB (Get-MemGuardConfig).ToolMinHeapMB `
                -CrashLogDir $crashLogDir -StdErrFile $errFile -MemTimeoutSec 20
            if ($dbRun.ExitCode -eq 0 -and $dbRun.Output.Trim().EndsWith('DB_OK')) {
                return $true
            }
            $dbLines = $dbRun.Output.Split([char[]]@(13, 10)) | Where-Object { $_.Trim().Length -gt 0 }
            $last = ($dbLines | Select-Object -First 1)
        } catch {
            $last = '内存守护/探测异常：' + $_.Exception.Message
        }
        Start-Sleep -Seconds 3
    }
    throw "等待超时（${TimeoutSec}s）：MySQL 不可连接（最后错误: $last）"
}

# ---------------- 1. 依赖容器 ----------------

if (-not $SkipContainers) {
    Step "启动依赖容器（MySQL / Redis / RustFS）" {
        Docker-Run $mysqlName @(
            '-p', "${MysqlPort}:3306",
            '-e', 'MYSQL_ROOT_PASSWORD=hermitix',
            '-e', 'MYSQL_DATABASE=hermitix_media',
            '-e', 'MYSQL_USER=hermitix',
            '-e', 'MYSQL_PASSWORD=hermitix',
            'mysql:8.4'
        )
        Docker-Run $redisName @('-p', "${RedisPort}:6379", 'redis:7-alpine')
        Docker-Run $s3Name @(
            '-p', "${S3Port}:9000",
            '-p', "$($S3Port + 1):9001",
            '-e', 'RUSTFS_ACCESS_KEY=minioadmin',
            '-e', 'RUSTFS_SECRET_KEY=minioadmin',
            '-e', 'RUSTFS_VOLUMES=/data',
            '-e', 'RUSTFS_CONSOLE_ENABLE=false',
            'rustfs/rustfs:latest', 'rustfs', 'server', '/data'
        )

        Wait-Until {
            $ping = docker exec $mysqlName mysqladmin ping -h localhost -uroot -phermitix --silent 2>&1
            ($LASTEXITCODE -eq 0) -or (($ping | Out-String) -match 'mysqld is alive')
        } 180 'MySQL 进程就绪'
        Wait-Tcp $MysqlPort 180 'MySQL 端口'
        $script:dbUrl = "jdbc:mysql://127.0.0.1:${MysqlPort}/hermitix_media?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai&sslMode=PREFERRED&allowPublicKeyRetrieval=true"
        Wait-Db 180
        Wait-Until { (docker exec $redisName redis-cli ping 2>&1 | Out-String).Trim() -eq 'PONG' } 60 'Redis 进程就绪'
        Wait-Tcp $RedisPort 60 'Redis'
        Wait-Tcp $S3Port 120 'RustFS'
        Wait-Until {
            try { [int](Invoke-WebRequest "http://127.0.0.1:$S3Port/health/live" -TimeoutSec 5 -UseBasicParsing).StatusCode -eq 200 } catch { $false }
        } 120 'RustFS 健康检查'
    }
}

if (-not (Test-Path $jarPath)) { throw "服务端 jar 不存在：$jarPath（先执行 mvn -f server/pom.xml package）" }
if (-not (Test-Path $javaExe)) { throw "找不到 java：$javaExe" }

# ---------------- 2. 启动服务端 ----------------

Step "启动服务端（JDK 25 + Netty + MyBatis）" {
    $env:JAVA_HOME = $JavaHome
    $mysqlHost = "127.0.0.1:$MysqlPort"
    $dbUrl = "jdbc:mysql://$mysqlHost/hermitix_media?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai&sslMode=PREFERRED&allowPublicKeyRetrieval=true"
    $env:DB_URL = $dbUrl
    $env:DB_USERNAME = 'hermitix'
    $env:DB_PASSWORD = 'hermitix'
    $env:REDIS_HOST = '127.0.0.1'
    $env:REDIS_PORT = "$RedisPort"
    $env:S3_ENDPOINT = "http://127.0.0.1:$S3Port"
    $env:S3_ACCESS_KEY = 'minioadmin'
    $env:S3_SECRET_KEY = 'minioadmin'
    $env:S3_BUCKET = 'hermitix-media'
    $env:SERVER_PORT = "$ServerPort"
    $env:DISCOVERY_ENABLED = 'false'
    $env:AUTH_REQUIRED = 'true'

    # 清掉上次运行残留的孤儿服务端：否则新进程 BindException 退出，
    # 而健康检查命中的是旧进程，造成"看似启动成功"的假象
    try {
        Get-NetTCPConnection -LocalPort $ServerPort -State Listen -ErrorAction SilentlyContinue |
            Select-Object -ExpandProperty OwningProcess -Unique |
            ForEach-Object { Stop-Process -Id $_ -Force -ErrorAction SilentlyContinue }
        Start-Sleep -Seconds 1
    } catch { }

    $logOut = Join-Path $root 'server/target/e2e-server.log'
    $logErr = Join-Path $root 'server/target/e2e-server.err.log'
    # 内存守护：启动前必须通过内存预算；不足则等待，再不足则明确报告并退出（不崩溃）
    if (-not (Wait-MemBudget -NeedMB (Get-MemGuardConfig).ServerMinHeapMB -TimeoutSec 60)) {
        $free = Get-FreeMemMB
        Write-Host ""
        Write-Host "  [SKIP] 内存不足：可用 $($free)MB 无法满足服务端 256MB 堆，本轮不启动服务端。" -ForegroundColor Yellow
        Write-Host "         按“先做别的工作”原则，本次验证未执行；稍后内存释放后重跑即可。" -ForegroundColor Yellow
        exit 2
    }
    $srvHeap = Resolve-HeapMB -Desired 256 -Min (Get-MemGuardConfig).ServerMinHeapMB
    $srvArgs = @("-Xmx$($srvHeap)m", "-XX:ErrorFile=$crashLogDir\hs_err_pid%p.log", '-jar', $jarPath)
    $serverProcess = Start-Process -FilePath $javaExe -ArgumentList $srvArgs `
        -PassThru -NoNewWindow -RedirectStandardOutput $logOut `
        -RedirectStandardError $logErr

    Wait-Until {
        try {
            $r = Invoke-WebRequest "$base/api/health" -TimeoutSec 5 -UseBasicParsing
            [int]$r.StatusCode -eq 200
        } catch { $false }
    } 120 '服务端 /api/health 就绪'
}

$script:token = $null
$script:mediaId = $null
$script:libraryId = $null
$script:totalSize = 2MB
$objectKey = 'videos/e2e-demo.mp4'
$testFile = Join-Path $root 'server/target/e2e-demo.mp4'

try {
    # ---------------- 3. 健康检查与发现 ----------------

    Step "GET /api/health 与 /api/discover（免鉴权）" {
        $health = Invoke-Api GET '/api/health'
        AssertThat ($health.Status -eq 200) "health 状态码 $($health.Status)"
        AssertThat ($health.Json.status -eq 'up') "health.status 不是 up"
        $discover = Invoke-Api GET '/api/discover'
        AssertThat ($discover.Json.service -eq 'hermitix-media') "discover.service 异常"
    }

    # ---------------- 3.5 内置 Web 播放页 ----------------

    Step "GET / 返回内置 Web 播放页（浏览器直接可用）" {
        $page = Invoke-Api GET '/'
        AssertThat ($page.Status -eq 200) "首页状态码 $($page.Status)"
        AssertThat ($page.Headers['Content-Type'] -like 'text/html*') "Content-Type 异常：$($page.Headers['Content-Type'])"
        AssertThat ($page.Body -like '*Hermit Media*') "页面缺少标题"
        AssertThat ($page.Body -like '*/api/media*') "页面未包含播放接口调用"
    }

    # ---------------- 4. 鉴权拦截 ----------------

    Step "未携带 token 访问 /api/media 返回 401" {
        $r = Invoke-Api GET '/api/media'
        AssertThat ($r.Status -eq 401) "期望 401，实际 $($r.Status) body=$($r.Body)"
        Write-Host "    401 响应体: $($r.Body)"
        $code = if ($r.Json -is [array]) { $r.Json[0].code } else { $r.Json.code }
        AssertThat ($code -eq 'unauthorized') "错误码不是 unauthorized: body=$($r.Body)"
    }

    # ---------------- 5. 扫码配对拿 token ----------------

    Step "扫码一键登录：pair -> bind -> 轮询取 token" {
        $pair = Invoke-Api POST '/api/auth/pair'
        AssertThat ($pair.Status -eq 201) "创建配对状态码 $($pair.Status)"
        $pairId = $pair.Json.pair_id
        AssertThat (-not [string]::IsNullOrWhiteSpace($pairId)) "pair_id 为空"

        $pending = Invoke-Api GET "/api/auth/pair/$pairId"
        AssertThat ($pending.Json.status -eq 'pending') "绑定前状态应为 pending"

        $bind = Invoke-Api POST "/api/auth/pair/$pairId/bind" -Body @{ user_id = 'e2e-user' }
        AssertThat ($bind.Status -eq 200) "绑定状态码 $($bind.Status)"
        $script:token = $bind.Json.access_token
        AssertThat (-not [string]::IsNullOrWhiteSpace($script:token)) "access_token 为空"

        $bound = Invoke-Api GET "/api/auth/pair/$pairId"
        AssertThat ($bound.Json.status -eq 'bound') "绑定后状态应为 bound"
        AssertThat ($bound.Json.access_token -eq $script:token) "轮询返回的 token 与绑定不一致"
    }

    # ---------------- 6. 造测试对象并扫描入库 ----------------

    Step "媒体库扫描：对象存储 -> media_item 入库" {
        # 生成 2MB 确定性测试文件（字节可校验，用于 Range 断言）
        $pattern = 'HERMITIX-MEDIA-RANGE-TEST-0123456789ABCDEF-'
        $unit = [System.Text.Encoding]::UTF8.GetBytes($pattern)
        $script:buffer = New-Object byte[] $script:totalSize
        for ($i = 0; $i -lt $script:totalSize; $i++) { $script:buffer[$i] = $unit[$i % $unit.Length] }
        [System.IO.File]::WriteAllBytes($testFile, $script:buffer)

        Push-Location $root
        try {
            $seedErr = Join-Path $env:TEMP 'hermitix-seed.err'
            $seedArgs = @('-cp', $jarPath, (Join-Path $PSScriptRoot 'SeedTestObject.java'),
                "http://127.0.0.1:$S3Port", 'hermitix-media', $objectKey, $testFile)
            $seedRun = Invoke-JavaGuarded -JavaExe $javaExe -Label 'SeedTestObject' `
                -JavaArgs $seedArgs -HeapMB 512 `
                -MinHeapMB (Get-MemGuardConfig).ToolMinHeapMB `
                -CrashLogDir $crashLogDir -StdErrFile $seedErr `
                -MemTimeoutSec 180 -AllowSkip
            Write-Host "    java exit=$($seedRun.ExitCode)"
            Write-Host "    $($seedRun.Output)"
            AssertThat ($seedRun.ExitCode -eq 0) "上传测试对象失败（exit=$($seedRun.ExitCode)）"
        } finally { Pop-Location }

        $lib = Invoke-Api POST '/api/libraries' -Token $script:token -Body @{
            name = 'E2E 验证库'; type = 'movie'; storage_path = 'videos/'
        }
        AssertThat ($lib.Status -eq 201) "创建媒体库状态码 $($lib.Status)"
        $script:libraryId = $lib.Json.id

        $scan = Invoke-Api POST "/api/libraries/$($script:libraryId)/scan" -Token $script:token
        AssertThat ($scan.Status -eq 200) "扫描状态码 $($scan.Status)，响应 $($scan.Body)"
        AssertThat ($scan.Json.added -ge 1) "扫描未新增条目：$($scan.Body)"

        # 幂等语义：无变化时不写库（added=0 refreshed=0），仅新增/变更才落写
        $again = Invoke-Api POST "/api/libraries/$($script:libraryId)/scan" -Token $script:token
        AssertThat ($again.Json.added -eq 0) "重复扫描不应新增：$($again.Body)"
        $totalAfter = Invoke-Api GET '/api/media?page=1&size=1' -Token $script:token
        AssertThat ([int64]$totalAfter.Json.total -ge 1) "重复扫描后条目丢失"

    }

    # ---------------- 7. 媒体列表 ----------------

    Step "GET /api/media 分页列表包含刚入库的条目" {
        $list = Invoke-Api GET '/api/media?page=1&size=10' -Token $script:token
        AssertThat ($list.Status -eq 200) "列表状态码 $($list.Status)"
        AssertThat ([int64]$list.Json.total -ge 1) "total 应 >= 1，实际 $($list.Json.total)"
        $item = $list.Json.items | Where-Object { $_.objectKey -eq $objectKey } | Select-Object -First 1
        AssertThat ($null -ne $item) "列表中找不到 $objectKey"
        $script:mediaId = $item.id
        AssertThat ([int64]$item.fileSize -eq $script:totalSize) "入库文件大小 $($item.fileSize) 与上传的 $($script:totalSize) 不一致"
    }

    # ---------------- 8. 播放直链 ----------------

    Step "POST /api/media/{id}/play 返回预签名直链与代理地址" {
        $play = Invoke-Api POST "/api/media/$($script:mediaId)/play" -Token $script:token
        AssertThat ($play.Status -eq 200) "play 状态码 $($play.Status)"
        AssertThat ($play.Json.url -like 'http*') "预签名直链异常：$($play.Json.url)"
        AssertThat ($play.Json.url -like '*Signature*') "直链缺少签名参数：$($play.Json.url)"
        AssertThat ($play.Json.proxy_url -eq "/api/media/$($script:mediaId)/stream") "代理地址异常：$($play.Json.proxy_url)"
    }

    # ---------------- 9. Range 代理 ----------------

    Step "GET /api/media/{id}/stream 支持 Range（206 + Content-Range + 字节一致）" {
        $rangeFile = Join-Path $env:TEMP 'hermitix-range-0-1023.bin'
        $range = Invoke-Binary GET "/api/media/$($script:mediaId)/stream" `
            @{ Authorization = "Bearer $($script:token)"; Range = 'bytes=0-1023' } $rangeFile
        AssertThat ([int]$range.Status -eq 206) "期望 206，实际 $($range.Status)"
        AssertThat ($range.Headers['Content-Range'] -eq "bytes 0-1023/$($script:totalSize)") "Content-Range 异常：$($range.Headers['Content-Range'])"
        AssertThat ([int64]$range.Headers['Content-Length'] -eq 1024) "Content-Length 应为 1024，实际 $($range.Headers['Content-Length'])"
        $actual = [System.IO.File]::ReadAllBytes($rangeFile)
        Remove-Item $rangeFile -Force -ErrorAction SilentlyContinue
        AssertThat ($actual.Length -eq 1024) "响应体长度 $($actual.Length)"
        for ($i = 0; $i -lt 1024; $i += 97) {
            AssertThat ($actual[$i] -eq $script:buffer[$i]) "第 $i 字节与源文件不一致"
        }

        $seekFile = Join-Path $env:TEMP 'hermitix-seek.bin'
        $seek = Invoke-Binary GET "/api/media/$($script:mediaId)/stream" @{ Authorization = "Bearer $($script:token)"; Range = 'bytes=1048576-1049599' } $seekFile
        Remove-Item $seekFile -Force -ErrorAction SilentlyContinue
        AssertThat ([int]$seek.Status -eq 206) "seek 请求期望 206，实际 $($seek.Status)"
        AssertThat ($seek.Headers['Content-Range'] -eq "bytes 1048576-1049599/$($script:totalSize)") "seek Content-Range 异常：$($seek.Headers['Content-Range'])"

        $beyondFile = Join-Path $env:TEMP 'hermitix-beyond.bin'
        $beyond = Invoke-Binary GET "/api/media/$($script:mediaId)/stream" @{ Authorization = "Bearer $($script:token)"; Range = "bytes=$($script:totalSize + 1)-" } $beyondFile
        Remove-Item $beyondFile -Force -ErrorAction SilentlyContinue
        AssertThat ([int]$beyond.Status -eq 416) "越界 Range 期望 416，实际 $($beyond.Status)"
        AssertThat ($beyond.Headers['Content-Range'] -eq "bytes */$($script:totalSize)") "416 应告知真实大小：$($beyond.Headers['Content-Range'])"
    }

    # ---------------- 10. HEAD 探测 ----------------

    Step "HEAD /stream 返回完整长度（播放器探测文件大小）" {
        $head = Invoke-Binary HEAD "/api/media/$($script:mediaId)/stream" @{ Authorization = "Bearer $($script:token)" } $null
        AssertThat ([int]$head.Status -eq 200) "HEAD 状态码 $($head.Status)"
        AssertThat ([int64]$head.Headers['Content-Length'] -eq $script:totalSize) "HEAD Content-Length $($head.Headers['Content-Length']) 应为 $($script:totalSize)"
        AssertThat ($head.Headers['Accept-Ranges'] -eq 'bytes') "缺少 Accept-Ranges: bytes"
    }

    # ---------------- 11. 播放进度续播 ----------------

    Step "POST /api/playback/record 续播位置只更新不重复插入" {
        $first = Invoke-Api POST '/api/playback/record' -Token $script:token -Body @{
            user_id = 'e2e-user'; item_id = $script:mediaId; position_seconds = 30; duration_seconds = 600
        }
        AssertThat ($first.Status -eq 201) "首次记录状态码 $($first.Status)"
        $second = Invoke-Api POST '/api/playback/record' -Token $script:token -Body @{
            user_id = 'e2e-user'; item_id = $script:mediaId; position_seconds = 120
        }
        AssertThat ($second.Status -eq 200) "续播状态码 $($second.Status)"
        AssertThat ([int64]$second.Json.positionSeconds -eq 120) "续播位置未更新：$($second.Body)"
        AssertThat ([int64]$second.Json.durationSeconds -eq 600) "未提供时长时不应清空原值：$($second.Body)"

        $history = Invoke-Api GET '/api/playback/history?user_id=e2e-user' -Token $script:token
        $records = @($history.Json | Where-Object { $_.itemId -eq $script:mediaId })
        AssertThat ($records.Count -eq 1) "同一用户+条目应只有 1 条记录，实际 $($records.Count)"
    }

    # ---------------- 12. 分类归属与过滤 ----------------

    Step "分类归属：PUT 设置分类后可按 category_id 过滤" {
        $cats = Invoke-Api GET '/api/categories' -Token $script:token
        AssertThat ($cats.Status -eq 200) "分类列表状态码 $($cats.Status)"
        $categoryId = ($cats.Json | Select-Object -First 1).id
        AssertThat (-not [string]::IsNullOrWhiteSpace($categoryId)) "默认分类缺失（V1 迁移未生效？）"

        $before = Invoke-Api GET "/api/media?category_id=$categoryId" -Token $script:token
        AssertThat ([int64]$before.Json.total -eq 0) "归属前该分类下不应有条目，实际 $($before.Json.total)"

        $put = Invoke-Api PUT "/api/media/$($script:mediaId)" -Token $script:token -Body @{ category_id = $categoryId }
        AssertThat ($put.Status -eq 200) "PUT 状态码 $($put.Status) body=$($put.Body)"
        AssertThat ($put.Json.categoryId -eq $categoryId) "分类未写入：$($put.Body)"

        $after = Invoke-Api GET "/api/media?category_id=$categoryId" -Token $script:token
        AssertThat ([int64]$after.Json.total -eq 1) "归属后该分类下应有 1 条，实际 $($after.Json.total)"

        $bad = Invoke-Api PUT "/api/media/$($script:mediaId)" -Token $script:token -Body @{ category_id = 'not-exist' }
        AssertThat ($bad.Status -eq 400) "不存在的分类应返回 400，实际 $($bad.Status)"
    }

    # ---------------- 13. 删除媒体 ----------------

    Step "DELETE /api/media/{id} 后条目不可再访问" {
        $del = Invoke-Api DELETE "/api/media/$($script:mediaId)" -Token $script:token
        AssertThat ($del.Status -eq 200) "删除状态码 $($del.Status)"
        AssertThat ($del.Json.status -eq 'deleted') "删除响应异常：$($del.Body)"
        $gone = Invoke-Api GET "/api/media/$($script:mediaId)" -Token $script:token
        AssertThat ($gone.Status -eq 404) "删除后应 404，实际 $($gone.Status)"
    }
}
finally {
    if ($serverProcess -and -not $serverProcess.HasExited) {
        $serverProcess.Kill()
        $serverProcess.WaitForExit(5000) | Out-Null
    }
    try {
        Get-NetTCPConnection -LocalPort $ServerPort -State Listen -ErrorAction SilentlyContinue |
            Select-Object -ExpandProperty OwningProcess -Unique |
            ForEach-Object { Stop-Process -Id $_ -Force -ErrorAction SilentlyContinue }
    } catch { }
    if (-not $KeepContainers -and -not $SkipContainers) {
        foreach ($name in @($mysqlName, $redisName, $s3Name)) {
            docker rm -f $name 2>&1 | Out-Null
        }
    }
    if (Test-Path $testFile) { Remove-Item $testFile -Force -ErrorAction SilentlyContinue }
    if ($serverProcess -and -not $serverProcess.HasExited) {
        $serverProcess.Kill()
    }
}

Write-Host ""
Write-Host "===============================" -ForegroundColor Yellow
Write-Host " 通过 $pass 项 / 失败 $fail 项 / 跳过 $skip 项" -ForegroundColor $(if ($fail -eq 0) { 'Green' } else { 'Red' })
Write-Host "===============================" -ForegroundColor Yellow
if ($skip -gt 0) { Write-Host " 提示：有 $skip 项因内存预算不足被跳过（未验证），内存释放后重跑可覆盖。" -ForegroundColor Yellow }
if ($fail -gt 0) { exit 1 }
exit 0
