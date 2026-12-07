# learn 域真机冒烟（2026-12-07 round2 升级）：读口 + 卡片刻度往返（含 grade 边界正反）
# 幂等纪律：卡组/卡片均造-验-删自清理（learn 有删除端点）。
param([string]$Base = "http://10.110.120.10:18081", [string]$User = "regprobe", [string]$Password = "Probe#2026pass")
$ErrorActionPreference = "Stop"
$passCount = 0
$failCount = 0
function Check($name, $expect, $actual) {
    if ("$actual" -eq "$expect") { $script:passCount++; Write-Host "PASS $name ($actual)" }
    else { $script:failCount++; Write-Host "FAIL $name (expect $expect got $actual)" }
}
try {
    $login = Invoke-RestMethod -Uri "$Base/api/auth/login" -Method POST -ContentType "application/json" -Body (@{username=$User;password=$Password} | ConvertTo-Json) -TimeoutSec 15
    $token = $login.data.access
    Check "auth.login" "True" ([bool]$token)
    $H = @{ Authorization = "Bearer $token" }
    function Get0($p) { $r = Invoke-WebRequest -Uri "$Base$p" -Headers $H -UseBasicParsing -TimeoutSec 15; return ($r.Content | ConvertFrom-Json).code }
    Check "learn.decks" "ok" (Get0 "/api/learn/decks")
    Check "learn.review" "ok" (Get0 "/api/learn/review")
    Check "learn.stats" "ok" (Get0 "/api/learn/stats")
    # 卡组（造-验-删自清理）
    $dname = "__smoke_deck_" + [Guid]::NewGuid().ToString("N").Substring(0, 8)
    $created = Invoke-RestMethod -Uri "$Base/api/learn/decks" -Method POST -Headers $H -ContentType "application/json" -Body (@{name=$dname} | ConvertTo-Json) -TimeoutSec 15
    Check "learn.deck.create" "ok" $created.code
    $did = $created.data.id
    $decks = Invoke-RestMethod -Uri "$Base/api/learn/decks" -Headers $H -TimeoutSec 15
    $mine = @($decks.data) | Where-Object { $_.id -eq $did }
    Check "learn.deck.list-contains" "True" ([bool]$mine)
    # 卡片（造→列含→删→列无）
    $card = Invoke-RestMethod -Uri "$Base/api/learn/decks/$did/cards" -Method POST -Headers $H -ContentType "application/json" -Body (@{front="smoke-front";back="smoke-back"} | ConvertTo-Json) -TimeoutSec 15
    Check "learn.card.create" "ok" $card.code
    $cid = $card.data.id
    $cards = Invoke-RestMethod -Uri "$Base/api/learn/decks/$did/cards" -Headers $H -TimeoutSec 15
    $hasCard = [bool](@($cards.data) | Where-Object { $_.id -eq $cid })
    Check "learn.card.list-contains" "True" $hasCard
    # grade 刻度往返（正：0~3；反：4 与 -1 越界 400——服务端校验正确）
    $g2 = Invoke-RestMethod -Uri "$Base/api/learn/review/$cid" -Method POST -Headers $H -ContentType "application/json" -Body (@{grade=2} | ConvertTo-Json) -TimeoutSec 15
    Check "learn.review.grade2" "ok" $g2.code
    Check "learn.review.schedule-advanced" "True" ([int]$g2.data.intervalDays -ge 1)
    $g4 = "none"
    try {
        Invoke-RestMethod -Uri "$Base/api/learn/review/$cid" -Method POST -Headers $H -ContentType "application/json" -Body (@{grade=4} | ConvertTo-Json) -TimeoutSec 15 | Out-Null
    } catch {
        if ($_.Exception.Response) { $g4 = [int]$_.Exception.Response.StatusCode }
    }
    Check "learn.review.grade-overrange-400" "400" $g4
    $gn = "none"
    try {
        Invoke-RestMethod -Uri "$Base/api/learn/review/$cid" -Method POST -Headers $H -ContentType "application/json" -Body (@{grade=-1} | ConvertTo-Json) -TimeoutSec 15 | Out-Null
    } catch {
        if ($_.Exception.Response) { $gn = [int]$_.Exception.Response.StatusCode }
    }
    Check "learn.review.grade-negative-400" "400" $gn
    $gc = "none"
    try {
        Invoke-RestMethod -Uri "$Base/api/learn/review/no-such-card" -Method POST -Headers $H -ContentType "application/json" -Body (@{grade=2} | ConvertTo-Json) -TimeoutSec 15 | Out-Null
    } catch {
        if ($_.Exception.Response) { $gc = [int]$_.Exception.Response.StatusCode }
    }
    Check "learn.review.unknown-card-404" "404" $gc
    $delCard = Invoke-WebRequest -Uri "$Base/api/learn/cards/$cid" -Method DELETE -Headers $H -UseBasicParsing -TimeoutSec 15
    Check "learn.card.delete" "204" ("$($delCard.StatusCode)")
    $cards2 = Invoke-RestMethod -Uri "$Base/api/learn/decks/$did/cards" -Headers $H -TimeoutSec 15
    $stillCard = [bool](@($cards2.data) | Where-Object { $_.id -eq $cid })
    Check "learn.card.deleted-gone" "True" (-not $stillCard)
    $delDeck = Invoke-WebRequest -Uri "$Base/api/learn/decks/$did" -Method DELETE -Headers $H -UseBasicParsing -TimeoutSec 15
    Check "learn.deck.delete" "204" ("$($delDeck.StatusCode)")
    $decks2 = Invoke-RestMethod -Uri "$Base/api/learn/decks" -Headers $H -TimeoutSec 15
    $stillDeck = [bool](@($decks2.data) | Where-Object { $_.id -eq $did })
    Check "learn.deck.deleted-gone" "True" (-not $stillDeck)
} catch {
    $script:failCount++
    Write-Host "FAIL learn-smoke 异常: $_"
}
Write-Host "learn-smoke summary: PASS=$passCount FAIL=$failCount"
if ($failCount -gt 0) { exit 1 }
