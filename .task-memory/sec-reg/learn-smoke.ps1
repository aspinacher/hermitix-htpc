# learn 域真机冒烟（2026-12-06）：登录→读口（decks/review/stats）→卡组建删往返
param([string]$Base = "http://10.110.120.10:18081", [string]$User = "regprobe", [string]$Password = "Probe#2026pass")
$ErrorActionPreference = "Stop"
$passCount = 0; $failCount = 0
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
    $dname = "__smoke_deck_" + [Guid]::NewGuid().ToString("N").Substring(0, 8)
    $created = Invoke-RestMethod -Uri "$Base/api/learn/decks" -Method POST -Headers $H -ContentType "application/json" -Body (@{name=$dname} | ConvertTo-Json) -TimeoutSec 15
    Check "learn.deck.create" "ok" $created.code
    $did = $created.data.id
    $decks = Invoke-RestMethod -Uri "$Base/api/learn/decks" -Headers $H -TimeoutSec 15
    $mine = @($decks.data) | Where-Object { $_.id -eq $did }
    Check "learn.deck.list-contains" "True" ([bool]$mine)
    $del = Invoke-WebRequest -Uri "$Base/api/learn/decks/$did" -Method DELETE -Headers $H -UseBasicParsing -TimeoutSec 15
    Check "learn.deck.delete" "204" ("$($del.StatusCode)")
    $decks2 = Invoke-RestMethod -Uri "$Base/api/learn/decks" -Headers $H -TimeoutSec 15
    $gone = -not (@($decks2.data) | Where-Object { $_.id -eq $did })
    Check "learn.deck.deleted-gone" "True" $gone
} catch {
    $script:failCount++; Write-Host "FAIL learn-smoke 异常: $_"
}
Write-Host "learn-smoke summary: PASS=$passCount FAIL=$failCount"
if ($failCount -gt 0) { exit 1 }