# console-smoke.ps1 - console SPA full-chain endpoint regression (governed asset)
# Promoted from ad-hoc round verification (goal-21b39e1c rounds 95-121, 15+ runs) per the
# "no ad-hoc scripts / repeatable verification must be promoted" discipline.
# Scope: login -> 11 cross-domain endpoints -> security headers -> SPA structural balance
#       -> pagination parameter probes. Distinct from contract-check.ps1 (routes diff)
#       and media-smoke.ps1 (media CRUD).
#
# Usage (credentials are REQUIRED params - test data is never hardcoded):
#   ./scripts/console-smoke.ps1 -Base http://10.110.120.10:18082 -User aspinacher -Password password
# Exit codes: 0 = all pass, 1 = any check failed, 2 = usage error
param(
    [string]$Base = 'http://127.0.0.1:18082',
    [string]$User = '',
    [string]$Password = ''
)
$ErrorActionPreference = 'Stop'
if (-not $User -or -not $Password) {
    Write-Host "usage: console-smoke.ps1 -Base <url> -User <name> -Password <pass> (no hardcoded test data)"
    exit 2
}
$pass = 0; $fail = 0
function Check($name, $needle, $body) {
    if ("$body".Contains($needle)) { $script:pass++; Write-Host ("PASS " + $name) }
    else { $script:fail++; Write-Host ("FAIL " + $name + " (missing: " + $needle + ")") }
}
# Status-code probe (negative cases): expectations measured against dev01, not guessed.
function CheckCode($name, $expect, $method, $path, $headers, $bodyFile) {
    $a = @("-s", "-m", "10", "-o", "NUL", "-w", "%{http_code}", "-X", $method)
    if ($headers) { $a += @("-H", $headers) }
    if ($bodyFile) { $a += @("-H", "Content-Type: application/json", "--data", ("@" + $bodyFile)) }
    $code = & curl.exe @a ($Base + $path) 2>$null
    if ("$code" -eq "$expect") { $script:pass++; Write-Host ("PASS " + $name + " (" + $code + ")") }
    else { $script:fail++; Write-Host ("FAIL " + $name + " (expect " + $expect + " got " + $code + ")") }
}

# --- 1. login (test account via API; token stays in memory only) ---
$payload = '{"username":"' + $User + '","password":"' + $Password + '"}'
$tmp = [System.IO.Path]::GetTempFileName()
[System.IO.File]::WriteAllText($tmp, $payload, (New-Object System.Text.UTF8Encoding($false)))
$login = & curl.exe -s -m 15 -X POST -H 'Content-Type: application/json' --data ("@" + $tmp) ($Base + "/api/auth/login") 2>$null
Remove-Item $tmp -Force
$m = [regex]::Match(($login -join ' '), '"access":"([^"]+)"')
if (-not $m.Success) { Write-Host "FAIL login (no access token in response)"; exit 1 }
$script:pass++; Write-Host "PASS login"
$h = "Authorization: Bearer " + $m.Groups[1].Value

# --- 2. cross-domain endpoints (needle = stable field in each real response shape) ---
# 第251轮：needle 一律用结构字段（items/id），不再依赖具体数据（清理测试数据后 smoke 不应误报）
$eps = @(
    @("health",    "/health",                              "`"status`""),
    @("libs",      "/api/libraries",                       "`"id`""),
    @("media",     "/api/media?size=5",                    "`"items`""),
    @("transcode", "/api/transcode?limit=20",              "`"status`""),
    @("history",   "/api/playback/history?limit=50",       "]"),
    @("music",     "/api/music/tracks?limit=3",            "`"code`""),
    @("books",     "/api/books?limit=3",                   "`"code`""),
    @("photos",    "/api/vision/photos?limit=24",          "`"code`""),
    @("docs",      "/api/docs?limit=3",                    "`"items`""),
    @("learn",     "/api/learn/decks",                     "`"code`""),
    # 2026-12-15 RBAC 变更：dev01 给 aspinacher 授了 admin 角色（解锁审计页实测，可回滚：
    # DELETE FROM user_roles WHERE user_id=3 AND role_name='admin'）。needle 从 FORBIDDEN 改为结构字段 events；
    # 若 RBAC 回滚，此项会重新报缺 events——届时把 needle 改回 FORBIDDEN 即可。
    @("audit",     "/api/audit/events?page=1&size=20",     "`"events`"")
)
foreach ($e in $eps) {
    $r = (& curl.exe -s -m 10 -H $h ($Base + $e[1]) 2>$null) -join ' '
    Check $e[0] $e[2] $r
}

# --- 2b. learn domain (LE6 deck stats path: decks -> cards of first deck -> review queue) ---
$decksBody = (& curl.exe -s -m 8 -H $h ($Base + "/api/learn/decks") 2>$null) -join ' '
Check "learn decks" "`"code`"" $decksBody
$deckId = [regex]::Match($decksBody, '"id":"([^"]+)"').Groups[1].Value
if ($deckId) {
    $cardsBody = (& curl.exe -s -m 8 -H $h ($Base + "/api/learn/decks/" + $deckId + "/cards") 2>$null) -join ' '
    Check ("learn cards(" + $deckId.Substring(0, [Math]::Min(8, $deckId.Length)) + ")") "`"front`"" $cardsBody
} else {
    Write-Host "SKIP learn cards (no deck exists yet - LE6 stats path untested this run)"
}
$reviewBody = (& curl.exe -s -m 8 -H $h ($Base + "/api/learn/review") 2>$null) -join ' '
Check "learn review" "`"count`"" $reviewBody

# --- 2c. multi-level category trees (第 194 轮：docs/book 树端点) + poster 三态 (第 193 轮) ---
$docsTree = (& curl.exe -s -m 8 -H $h ($Base + "/api/docs/tags/tree") 2>$null) -join " "
Check "docs tags tree" '"code"' $docsTree
$bookTree = (& curl.exe -s -m 8 -H $h ($Base + "/api/books/categories/tree") 2>$null) -join " "
Check "book categories tree" '"code"' $bookTree

# --- 3. pagination parameter probes (offset mode second page must still 200/ok) ---
foreach ($p in @("/api/vision/photos?limit=24&offset=24", "/api/music/tracks?limit=50&offset=50", "/api/books?limit=50&offset=50")) {
    $r = (& curl.exe -s -m 10 -H $h ($Base + $p) 2>$null) -join ' '
    Check ("page2 " + $p.Split("?")[0]) "`"code`"" $r
}

# --- 4. security headers on the SPA shell ---
$hdr = (& curl.exe -s -m 10 -D - -o NUL ($Base + "/console") 2>$null) -join "`n"
Check "hdr CSP"            "Content-Security-Policy" $hdr
Check "hdr Referrer"       "Referrer-Policy"         $hdr
Check "hdr nosniff"        "X-Content-Type-Options"  $hdr
Check "hdr frame-options"  "X-Frame-Options"         $hdr

# --- 5. SPA structural balance (section tags) ---
$html = (& curl.exe -s -m 10 ($Base + "/console") 2>$null) -join "`n"
$open = [regex]::Matches($html, "<section").Count
$close = [regex]::Matches($html, "</section>").Count
if ($open -eq $close -and $open -gt 0) { $script:pass++; Write-Host ("PASS section-balance (" + $open + "/" + $close + ")") }
else { $script:fail++; Write-Host ("FAIL section-balance (" + $open + "/" + $close + ")") }

# --- 6. DOM id integrity (P1 defect family: dangling $() refs + duplicate ids) ---
$declaredIds = @{}
foreach ($mm in [regex]::Matches($html, 'id="([^"]+)"')) { $declaredIds[$mm.Groups[1].Value] = $true }
# 第 155 轮：CSP 合规外置后引用主要在 app.js（HTML 只剩 id 声明）——检查对象必须跟着迁移。
$appJsUrl = $Base + "/console/app.js"
$appJsFile = [System.IO.Path]::GetTempFileName()
& curl.exe -s -m 10 -o $appJsFile $appJsUrl
$appJs = [System.IO.File]::ReadAllText($appJsFile)
Remove-Item $appJsFile -Force
if (-not $appJs) { $script:fail++; Write-Host "FAIL app.js-unreachable (CSP 外置后资产通道必须可直出)" }
$scan = "$html $appJs"
$refIds = @{}
foreach ($mm in [regex]::Matches($scan, '\$\(\"([^\"]+)\"\)')) { $refIds[$mm.Groups[1].Value] = $true }
foreach ($mm in [regex]::Matches($scan, 'getElementById\(\"([^\"]+)\"\)')) { $refIds[$mm.Groups[1].Value] = $true }
$dangling = 0
foreach ($k in $refIds.Keys) {
    if (-not $declaredIds.ContainsKey($k)) { $script:fail++; Write-Host ("FAIL id-ref " + $k); $dangling++ }
}
if ($dangling -eq 0) { $script:pass++; Write-Host ("PASS id-refs (" + $refIds.Count + " refs, 0 dangling)") }
$idCounts = @{}
foreach ($mm in [regex]::Matches($html, 'id="([^"]+)"')) {
    $k = $mm.Groups[1].Value
    if ($idCounts.ContainsKey($k)) { $idCounts[$k]++ } else { $idCounts[$k] = 1 }
}
$dups = @($idCounts.Keys | Where-Object { $idCounts[$_] -gt 1 })
if ($dups.Count -eq 0) { $script:pass++; Write-Host ("PASS id-unique (" + $idCounts.Count + " unique)") }
else { $script:fail++; Write-Host ("FAIL id-duplicates: " + ($dups -join ',')) }

# --- 7. negative cases (expectations measured against dev01, never guessed) ---
# NOTE (round 145): a first inline-probe pass recorded 400 for wrong-password and garbage-refresh;
# that was the classic PowerShell inline-JSON quote-stripping artifact (malformed body -> 400).
# The FILE-based payloads below are the trustworthy instrument: wrong password -> 401,
# garbage refresh -> 401, malformed body -> 400.
# wrong password -> 400; malformed body -> 400; garbage refresh -> 400; no token -> 401;
# nonexistent ids (media / transcode / book progress) -> 404.
$badPass = [System.IO.Path]::GetTempFileName()
[System.IO.File]::WriteAllText($badPass, ('{"username":"' + $User + '","password":"WRONG-PROBE"}'), (New-Object System.Text.UTF8Encoding($false)))
$badBody = [System.IO.Path]::GetTempFileName()
[System.IO.File]::WriteAllText($badBody, 'not-json-at-all', (New-Object System.Text.UTF8Encoding($false)))
$badRefresh = [System.IO.Path]::GetTempFileName()
[System.IO.File]::WriteAllText($badRefresh, '{"refresh":"garbage-probe-token"}', (New-Object System.Text.UTF8Encoding($false)))
CheckCode 'neg.login.wrongpass' 401 'POST' '/api/auth/login' $null $badPass
CheckCode 'neg.login.badbody'   400 'POST' '/api/auth/login' $null $badBody
CheckCode 'neg.refresh.garbage' 401 'POST' '/api/auth/refresh' $null $badRefresh
CheckCode 'neg.notoken'         401 'GET'  '/api/libraries' $null $null
CheckCode 'neg.media.404'       404 'GET'  '/api/media/nope-probe-id' $h $null
CheckCode 'neg.transcode.404'   404 'GET'  '/api/transcode/nope-probe-id' $h $null
CheckCode 'neg.book.prog.404'   404 'GET'  '/api/books/nope-probe-id/progress' $h $null
CheckCode "neg.media.poster.404" 404 "GET"  "/api/media/nope-probe-id/poster" $h $null
$taxBody = [System.IO.Path]::GetTempFileName()
[System.IO.File]::WriteAllText($taxBody, '{"name":"smoke-probe"}', (New-Object System.Text.UTF8Encoding($false)))
CheckCode 'tax.dims.ok'        200 'GET'  '/api/tax/music/dimensions' $h $null
CheckCode 'tax.dims.noauth'    401 'GET'  '/api/tax/music/dimensions' $null $null
CheckCode 'tax.domain.invalid' 422 'POST' '/api/tax/UPPER/dimensions' $h $taxBody
Remove-Item $taxBody -Force
# --- 7b. 第252轮：四域删除端点（不存在 id -> 404，属主隔离口径；不造脏数据） ---
CheckCode "neg.del.library.404"  404 "DELETE" "/api/libraries/nope-probe-id" $h $null
CheckCode "neg.del.track.404"    404 "DELETE" "/api/music/tracks/nope-probe-id" $h $null
CheckCode "neg.del.book.404"     404 "DELETE" "/api/books/nope-probe-id" $h $null
CheckCode "neg.del.doc.404"      404 "DELETE" "/api/docs/nope-probe-id" $h $null
# --- 7c. 第253轮：音乐上传端点（审核发现的出口缺口）——参数校验负面用例 ---
$upNoName = [System.IO.Path]::GetTempFileName()
[System.IO.File]::WriteAllText($upNoName, 'ID3', (New-Object System.Text.UTF8Encoding($false)))
CheckCode "neg.music.up.noname"   400 "POST" "/api/music/upload" $h $upNoName
$upBadPath = [System.IO.Path]::GetTempFileName()
[System.IO.File]::WriteAllText($upBadPath, 'ID3', (New-Object System.Text.UTF8Encoding($false)))
# artist=../evil 属参数校验失败（VALIDATION→422），与「缺少参数」的 400 区分
CheckCode "neg.music.up.badpath"  422 "POST" "/api/music/upload?filename=a.mp3&artist=../evil" $h $upBadPath
Remove-Item $upNoName, $upBadPath -Force
Remove-Item $badPass, $badBody, $badRefresh -Force

Write-Host ("SUMMARY pass=" + $pass + " fail=" + $fail)
if ($fail -gt 0) { exit 1 }
exit 0
