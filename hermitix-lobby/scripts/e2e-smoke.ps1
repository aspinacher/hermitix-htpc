# E2E smoke (E10-T02) — 全端点验证
param([string]$Port = "8082")
# C4b 探活甄别：127.0.0.1 可能被 WSL wslrelay 劫持指向旧版服务端。
# 判据：未认证 GET /api/admin/games → 401 = 新版（路由存在）；404 = 旧版/非容器。
$Base = "http://localhost:$Port"
function Test-CurrentServer($url) {
    try {
        $null = Invoke-WebRequest -Uri "$url/api/admin/games" -TimeoutSec 4 -UseBasicParsing -ErrorAction Stop
        return $false
    } catch {
        $code = $null
        if ($_.Exception.Response) { $code = [int]$_.Exception.Response.StatusCode }
        return $code -eq 401
    }
}
if (-not (Test-CurrentServer $Base)) {
    $lan = (Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -like '192.168.*' -or $_.IPAddress -like '10.*' -or $_.IPAddress -like '172.*' } | Select-Object -First 1).IPAddress
    if ($lan) {
        $alt = "http://${lan}:$Port"
        if (Test-CurrentServer $alt) {
            Write-Output "  WARN: localhost:$Port 指向旧版服务端（WSL wslrelay 劫持），改用 $alt"
            $Base = $alt
        } else {
            Write-Output "  WARN: localhost:$Port 与 LAN:$Port 均非当前版本服务端（沿用 localhost 继续探测）"
        }
    }
}
Write-Output "=== hermitix-lobby E2E Smoke ==="
$ErrorActionPreference = "Continue"
$failed = 0
function Check($name, [scriptblock]$block) {
    try {
        & $block | Out-Null
        Write-Output "  PASS: $name"
    } catch {
        Write-Output "  FAIL: $name -- $_"
        $script:failed++
    }
}

# 外部依赖（Steam API，CN 网络易抖动）：重试 3 次，仍失败记 SKIP 不计入失败
function Check-Flaky($name, [scriptblock]$block, [int]$retries = 3) {
    for ($i = 1; $i -le $retries; $i++) {
        try {
            & $block | Out-Null
            Write-Output "  PASS: $name"
            return
        } catch {
            if ($i -lt $retries) { Start-Sleep -Seconds 10 }
        }
    }
    Write-Output "  SKIP: $name -- 外部服务不可达（网络问题，非产品缺陷）"
}
$mysqlOk = docker ps --filter name=hermitix-lobby-mysql --format "{{.Status}}" 2>$null
if (-not $mysqlOk) {
    Write-Output "  WARN: MySQL down, starting stack..."
    docker-compose -f "$PSScriptRoot\..\deploy\docker-compose.yml" up -d --build 2>&1 | Out-Null
    Start-Sleep -Seconds 12
    $mysqlOk = docker ps --filter name=hermitix-lobby-mysql --format "{{.Status}}" 2>$null
    if (-not $mysqlOk) { Write-Output "FAIL: MySQL still down"; exit 1 }
}
Write-Output "  PASS: MySQL running"

try {
    $h = Invoke-WebRequest -Uri "$Base/healthz" -TimeoutSec 5 -UseBasicParsing
    Write-Output "  PASS: Server healthz 200"
    $v = Invoke-RestMethod -Uri "$Base/api/meta/version" -TimeoutSec 5
    if ($v.service -ne "hermitix-lobby-server") { throw "unexpected service: $($v.service)" }
    Write-Output "  INFO: server version = $($v.version)"
} catch {
    Write-Output "  WARN: Server down, starting..."
    docker-compose -f "$PSScriptRoot\..\deploy\docker-compose.yml" up -d --build 2>&1 | Out-Null
    Start-Sleep -Seconds 12
    try {
        $h = Invoke-WebRequest -Uri "$Base/healthz" -TimeoutSec 5 -UseBasicParsing
        Write-Output "  PASS: Server up"
    } catch { Write-Output "  FAIL: Server down"; exit 1 }
}

# ---- auth ----
$uname = "e2e" + [int][double]::Parse((Get-Date -UFormat %s))
$regBody = @{ username = $uname; password = "pass-123456" } | ConvertTo-Json
Check "Register" {
    $r = Invoke-RestMethod -Uri "$Base/api/auth/register" -Method Post -ContentType "application/json" -Body $regBody
    $script:tok = $r.tokenPair.accessToken
    $script:role = $r.user.role
    if (-not $script:tok) { throw "no accessToken" }
}
$tok = $script:tok
$auth = @{ Authorization = "Bearer $tok" }

# 首个/后续用户角色（e2e 环境中此用户应为 admin 或 user，两者都合法）
Write-Output ("  INFO: registered role = " + $script:role)

# ---- devices ----
Check "Devices list" {
    $r = Invoke-RestMethod -Uri "$Base/api/devices" -Headers $auth
    if ($r.devices.Count -lt 1) { throw "no devices" }
}

# ---- sync ----
$gid = [guid]::NewGuid().ToString()
$payloadJson = "{ `"id`": `"$gid`", `"title`": `"E2E Game`", `"normalizedTitle`": `"e2e`", `"version`": 1 }"
$changeJson = "{ `"entity`": `"games`", `"id`": `"$gid`", `"op`": `"upsert`", `"version`": 1, `"updatedAt`": `"2026-01-01T00:00:00Z`", `"payload`": $payloadJson }"
$pushBody = "{ `"deviceId`": `"e2e`", `"changes`": [ $changeJson ] }"
Check "Sync push" {
    $r = Invoke-RestMethod -Uri "$Base/api/sync/push" -Method Post -Headers $auth -ContentType "application/json" -Body $pushBody
    if ($r.accepted.Count -lt 1) { throw "nothing accepted" }
}
Check "Sync pull" {
    $r = Invoke-RestMethod -Uri "$Base/api/sync/pull?cursor=0&limit=100" -Headers $auth
    if ($r.changes.Count -lt 1) { throw "no changes" }
}

# ---- tags sync（策略 B：标签字典多端一致；journal payload + applyTags 落库 + pull 带回）----
Check "Tags sync" {
    $script:tid = [guid]::NewGuid().ToString()
    $tpayload = "{ `"id`": `"$tid`", `"name`": `"smoke-tag`", `"color`": `"#ff0000`" }"
    $tchange = "{ `"entity`": `"tags`", `"id`": `"$tid`", `"op`": `"upsert`", `"version`": 1, `"payload`": $tpayload }"
    $tbody = "{ `"deviceId`": `"e2e`", `"changes`": [ $tchange ] }"
    $r = Invoke-RestMethod -Uri "$Base/api/sync/push" -Method Post -Headers $auth -ContentType "application/json" -Body $tbody
    if ($r.accepted.Count -lt 1) { throw "tags push not accepted" }
    $row = docker exec hermitix-lobby-mysql mysql -uroot -proot hermit -e "SELECT name FROM tags WHERE id='$tid'" 2>$null
    if ("$row" -notmatch "smoke-tag") { throw "tags row not persisted (applyTags not landing)" }
    $p = Invoke-RestMethod -Uri "$Base/api/sync/pull?cursor=1&limit=500" -Headers $auth
    $hit = $p.changes | Where-Object { $_.entity -eq "tags" -and $_.id -eq $tid } | Select-Object -First 1
    if (-not $hit) { throw "tags change missing in pull" }
    if ("$($hit.payload)" -notmatch "smoke-tag") { throw "pull payload empty (journal payload fix missing)" }
}

# ---- 目录中心 C2 同步：game_tags 关联（服务端单调版本 + 墓碑复活；payload 定位复合键）----
Check "Sync game_tags (link/unlink round-trip)" {
    $gtId = [guid]::NewGuid().ToString()
    $gtPayload = "{ `"gameId`": `"$gid`", `"tagId`": `"$tid`" }"
    $gtChange = "{ `"entity`": `"game_tags`", `"id`": `"$gtId`", `"op`": `"upsert`", `"version`": 1, `"payload`": $gtPayload }"
    $gtBody = "{ `"deviceId`": `"e2e`", `"changes`": [ $gtChange ] }"
    $r = Invoke-RestMethod -Uri "$Base/api/sync/push" -Method Post -Headers $auth -ContentType "application/json" -Body $gtBody
    if ($r.accepted.Count -lt 1) { throw "game_tags push not accepted" }
    $row = docker exec hermitix-lobby-mysql mysql -uroot -proot hermit -e "SELECT deleted FROM game_tags WHERE game_id='$gid' AND tag_id='$script:tid'" 2>$null
    if ("$row" -notmatch "0") { throw "game_tags row not linked" }
    $unlink = "{ `"entity`": `"game_tags`", `"id`": `"$gtId`", `"op`": `"delete`", `"version`": 1, `"payload`": $gtPayload }"
    $ub = "{ `"deviceId`": `"e2e`", `"changes`": [ $unlink ] }"
    $null = Invoke-RestMethod -Uri "$Base/api/sync/push" -Method Post -Headers $auth -ContentType "application/json" -Body $ub
    $row2 = docker exec hermitix-lobby-mysql mysql -uroot -proot hermit -e "SELECT deleted FROM game_tags WHERE game_id='$gid' AND tag_id='$script:tid'" 2>$null
    if ("$row2" -notmatch "1") { throw "game_tags tombstone missing" }
}

# ---- 目录中心 C2 同步：emulator_profiles（LWW + 平台列落库 + pull 带回）----
Check "Sync emulator_profiles (upsert + mysql persist + pull)" {
    $epId = [guid]::NewGuid().ToString()
    $epPayload = "{ `"name`": `"SmokeRA`", `"systemName`": `"smoke-system`", `"os`": `"windows`", `"arch`": `"x64`", `"executablePath`": `"C:/smoke/ra.exe`", `"argsTemplate`": `"-L {core} {rom}`", `"romExtensions`": `"nes`", `"launchMode`": `"standalone`" }"
    $epChange = "{ `"entity`": `"emulator_profiles`", `"id`": `"$epId`", `"op`": `"upsert`", `"version`": 2, `"payload`": $epPayload }"
    $epBody = "{ `"deviceId`": `"e2e`", `"changes`": [ $epChange ] }"
    $r = Invoke-RestMethod -Uri "$Base/api/sync/push" -Method Post -Headers $auth -ContentType "application/json" -Body $epBody
    if ($r.accepted.Count -lt 1) { throw "emulator_profiles push not accepted" }
    $row = docker exec hermitix-lobby-mysql mysql -uroot -proot hermit -e "SELECT name, os, arch FROM emulator_profiles WHERE id='$epId'" 2>$null
    if ("$row" -notmatch "SmokeRA") { throw "emulator_profiles row not persisted" }
    $p = Invoke-RestMethod -Uri "$Base/api/sync/pull?cursor=1&limit=500" -Headers $auth
    $hit = $p.changes | Where-Object { $_.entity -eq "emulator_profiles" -and $_.id -eq $epId } | Select-Object -First 1
    if (-not $hit) { throw "emulator_profiles change missing in pull" }
    if ("$($hit.payload)" -notmatch "SmokeRA") { throw "pull payload missing profile fields" }
}

# ---- WS 广播（push 触发 /ws/sync 帧下发，多设备同步核心链路）----
Check "WS broadcast on push" {
    $ws = [System.Net.WebSockets.ClientWebSocket]::new()
    $ct = [System.Threading.CancellationToken]::None
    $ws.ConnectAsync([Uri](($Base -replace '^http', 'ws') + "/ws/sync"), $ct).Wait(8000) | Out-Null
    if (-not $ws.State -eq [System.Net.WebSockets.WebSocketState]::Open) { throw "ws not open" }
    # 触发一次 push（服务端应向所有 WS 客户端广播 sync.pull 帧）
    $gid2 = [guid]::NewGuid().ToString()
    $body2 = "{ `"deviceId`": `"e2e`", `"changes`": [ { `"entity`": `"games`", `"id`": `"$gid2`", `"op`": `"upsert`", `"version`": 1, `"payload`": `{}` } ] }"
    $null = Invoke-RestMethod -Uri "$Base/api/sync/push" -Method Post -Headers $auth -ContentType "application/json" -Body $body2
    # 接收帧（5s 超时）
    $buf = New-Object byte[] 4096
    $seg = [ArraySegment[byte]]::new($buf)
    $task = $ws.ReceiveAsync($seg, $ct)
    if (-not $task.Wait(5000)) { $ws.Dispose(); throw "no ws frame within 5s" }
    $text = [System.Text.Encoding]::UTF8.GetString($buf, 0, $task.Result.Count)
    $ws.Dispose()
    if ($text -notlike "*sync.pull*") { throw "unexpected frame: $text" }
}

# ---- catalog ----
Check "Catalog packages (os=windows&arch=x64)" {
    $r = Invoke-RestMethod -Uri "$Base/api/catalog/packages?os=windows&arch=x64" -Headers $auth
    $script:templates = $r.releases
}
Check "Catalog packages (os=linux&arch=x64)" {
    $r = Invoke-RestMethod -Uri "$Base/api/catalog/packages?os=linux&arch=x64" -Headers $auth
}

# ---- emulator registry (per-OS/arch) ----
Check "Emulator templates (os=windows&arch=x64)" {
    $r = Invoke-RestMethod -Uri "$Base/api/emulators/templates?os=windows&arch=x64" -Headers $auth
    Write-Output ("    INFO: " + $r.templates.Count + " templates")
}
Check "Emulator templates (os=macos&arch=arm64)" {
    $r = Invoke-RestMethod -Uri "$Base/api/emulators/templates?os=macos&arch=arm64" -Headers $auth
}

# ---- steam proxy ----
Check-Flaky "Steam appdetails proxy (620)" {
    $r = Invoke-RestMethod -Uri "$Base/api/steam/appdetails/620" -Headers $auth
    if (-not $r.data) { throw "no data" }
}

# ---- admin 引导（模拟首用户：SQL 提权本 run 用户 → 确定性覆盖 admin 链路）----
if ($script:role -ne "admin") {
    docker exec hermitix-lobby-mysql mysql -uroot -proot hermit -e "UPDATE users SET role='admin' WHERE username='$uname'" 2>$null | Out-Null
    $script:role = "admin"
    Write-Output "  INFO: promoted to admin (first-user bootstrap simulation)"
}
# ---- admin（role=admin 时完整验证开关往返）----
if ($script:role -eq "admin") {
    Check "Admin: users list" {
        $r = Invoke-RestMethod -Uri "$Base/api/admin/users" -Headers $auth
        if ($r.users.Count -lt 1) { throw "no users" }
    }
    Check "Admin: reset-password" {
        $me = Invoke-RestMethod -Uri "$Base/api/admin/users" -Headers $auth
        $meUser = $me.users | Where-Object { $_.username -eq $uname } | Select-Object -First 1
        $rp = Invoke-RestMethod -Uri ("$Base/api/admin/users/" + $meUser.id + "/reset-password") -Method Post -Headers $auth
        if (-not $rp.tempPassword) { throw "no tempPassword" }
    }
    Check "Admin: registration toggle round-trip" {
        $s = Invoke-RestMethod -Uri "$Base/api/admin/settings" -Headers $auth
        $orig = $s.registrationOpen
        $body = @{ registrationOpen = (-not $orig) } | ConvertTo-Json
        $r = Invoke-RestMethod -Uri "$Base/api/admin/settings" -Method Put -Headers $auth -ContentType "application/json" -Body $body
        if ($r.registrationOpen -ne (-not $orig)) { throw "toggle did not apply" }
        # 还原
        $back = @{ registrationOpen = $orig } | ConvertTo-Json
        $null = Invoke-RestMethod -Uri "$Base/api/admin/settings" -Method Put -Headers $auth -ContentType "application/json" -Body $back
    }
    Check "Admin: registration closed rejects new user" {
        $off = @{ registrationOpen = $false } | ConvertTo-Json
        $null = Invoke-RestMethod -Uri "$Base/api/admin/settings" -Method Put -Headers $auth -ContentType "application/json" -Body $off
        $u2 = "e2eclosed" + [int][double]::Parse((Get-Date -UFormat %s))
        $body2 = @{ username = $u2; password = "pass-123456" } | ConvertTo-Json
        try {
            $null = Invoke-RestMethod -Uri "$Base/api/auth/register" -Method Post -ContentType "application/json" -Body $body2
            throw "register succeeded while closed (should be 403)"
        } catch {
            if ($_.Exception.Response.StatusCode -ne 403) { throw "expected 403" }
        }
        # 恢复开放
        $on = @{ registrationOpen = $true } | ConvertTo-Json
        $null = Invoke-RestMethod -Uri "$Base/api/admin/settings" -Method Put -Headers $auth -ContentType "application/json" -Body $on
    }
    # ---- 目录中心 C1d：管理员目录 API + 批量导入 ----
    Check "Catalog admin: games list" {
        $r = Invoke-RestMethod -Uri "$Base/api/admin/games?limit=50" -Headers $auth
        if ($null -eq $r.games) { throw "no games array" }
    }
    Check "Catalog admin: create + edit round-trip" {
        $body = @{ title = "Smoke Cat Game"; summary = "smoke"; releaseDate = "2020-02-29"; coverUrl = ""; rating = 7.5 } | ConvertTo-Json
        $g = Invoke-RestMethod -Uri "$Base/api/admin/games" -Method Post -Headers $auth -ContentType "application/json" -Body $body
        if (-not $g.id) { throw "no id" }
        $eb = @{ title = "Smoke Cat Game II"; summary = "smoke2"; releaseDate = "2020-02-29"; coverUrl = ""; rating = 8 } | ConvertTo-Json
        $e = Invoke-RestMethod -Uri ("$Base/api/admin/games/" + $g.id) -Method Put -Headers $auth -ContentType "application/json" -Body $eb
        if ($e.version -ne ($g.version + 1)) { throw "version not bumped" }
    }
    Check "Catalog admin: batch import (dup/blank/invalid-date skip)" {
        $rows = @(
            @{ title = "Smoke Import A"; summary = ""; releaseDate = "2020-01-01"; coverUrl = ""; rating = $null },
            @{ title = "smoke import a"; summary = ""; releaseDate = ""; coverUrl = ""; rating = $null },
            @{ title = "   "; summary = ""; releaseDate = ""; coverUrl = ""; rating = $null },
            @{ title = "Smoke Import B"; summary = ""; releaseDate = "2020-13-40"; coverUrl = ""; rating = $null }
        )
        $body = @{ games = $rows } | ConvertTo-Json -Depth 3
        $r = Invoke-RestMethod -Uri "$Base/api/admin/games:batch" -Method Post -Headers $auth -ContentType "application/json" -Body $body
        if ($r.imported -lt 1) { throw "imported=$($r.imported) (expect >=1)" }
        if ($r.skipped -lt 2) { throw "skipped=$($r.skipped) (dup/blank/invalid should skip)" }
    }

    # ---- 包目录（T-E7-01/03/04）：publish → catalog → download+sha256 ----
    Check "Package: publish → catalog → download (sha256 verified)" {
        $u3 = "pkgsmoke" + [int][double]::Parse((Get-Date -UFormat %s))
        $b3 = @{ username = $u3; password = "pass-123456" } | ConvertTo-Json
        Invoke-RestMethod -Uri "$Base/api/auth/register" -Method Post -ContentType "application/json" -Body $b3 | Out-Null
        docker exec hermitix-lobby-mysql mysql -uroot -proot hermit -e "UPDATE users SET role='admin' WHERE username='$u3'" 2>$null | Out-Null
        $login3 = Invoke-RestMethod -Uri "$Base/api/auth/login" -Method Post -ContentType "application/json" -Body $b3
        $tok3 = $login3.tokenPair.accessToken
        $auth3 = @{ Authorization = "Bearer $tok3" }
        $content = "smoke pkg $(Get-Date -UFormat %s)"
        $tmp = New-TemporaryFile
        Set-Content -Path $tmp -Value $content -NoNewline
        $sha = (Get-FileHash $tmp -Algorithm SHA256).Hash.ToLower()
        $null = Invoke-RestMethod -Uri "$Base/api/admin/packages" -Method Post -Headers $auth3 -ContentType "application/json" -Body (@{ name = "SmokePkg$u3"; kind = "emulator"; license = "MIT" } | ConvertTo-Json)
        $plist = Invoke-RestMethod -Uri "$Base/api/admin/packages" -Headers $auth3
        $pkg = $plist.packages | Where-Object { $_.name -eq "SmokePkg$u3" } | Select-Object -First 1
        $null = Invoke-RestMethod -Uri "$Base/api/admin/packages/$($pkg.id)/releases" -Method Post -Headers $auth3 -ContentType "application/json" -Body (@{ version = "1.0.0"; channel = "stable"; os = "windows"; arch = "x64"; format = "zip" } | ConvertTo-Json)
        # releaseId 从 catalog url 提取
        $cat = Invoke-RestMethod -Uri "$Base/api/catalog/packages?os=windows&arch=x64&channel=stable" -Headers $auth3
        $pk = $cat.packages | Where-Object { $_.name -eq "SmokePkg$u3" } | Select-Object -First 1
        $rel = $cat.releases | Where-Object { $_.packageId -eq $pk.id } | Select-Object -First 1
        $relId = $rel.url -replace '.*/download/', ''
        $bytes = [System.IO.File]::ReadAllBytes($tmp)
        $upUri = "$Base/api/admin/packages/releases/$relId/artifact" + "?sha256=$sha&filename=pkg.zip"
        $null = Invoke-RestMethod -Uri $upUri -Method Put -Headers $auth3 -ContentType "application/octet-stream" -Body $bytes
        $cat2 = Invoke-RestMethod -Uri "$Base/api/catalog/packages?os=windows&arch=x64&channel=stable" -Headers $auth3
        $rel2 = $cat2.releases | Where-Object { $_.packageId -eq $pk.id } | Select-Object -First 1
        if ($rel2.sha256 -ne $sha) { throw "catalog sha256 mismatch" }
        $dl = Invoke-WebRequest -Uri ("$Base" + $rel2.url) -Headers $auth3 -UseBasicParsing
        $tmp2 = New-TemporaryFile
        [System.IO.File]::WriteAllBytes($tmp2, $dl.Content)
        $sha2 = (Get-FileHash $tmp2 -Algorithm SHA256).Hash.ToLower()
        if ($sha2 -ne $sha) { throw "download sha256 mismatch" }
        Remove-Item $tmp, $tmp2 -Force -ErrorAction SilentlyContinue
    }
} else {
    Write-Output "  SKIP: admin checks (role != admin)"
}

if ($failed -gt 0) {
    Write-Output "=== E2E Smoke: $failed FAILED ==="
    exit 1
}
Write-Output "=== E2E Smoke: ALL PASS ==="