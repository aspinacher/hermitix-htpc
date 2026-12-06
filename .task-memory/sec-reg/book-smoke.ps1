# book 域真机冒烟（2026-12-06）：登录→读口（books）→进度写读往返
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
    Check "book.list" "ok" (Get0 "/api/books")
    $books = Invoke-RestMethod -Uri "$Base/api/books" -Headers $H -TimeoutSec 15
    $mine = @($books.data) | Where-Object { $_.id }
    if ($mine.Count -gt 0) {
        $bid = $mine[0].id
        Check "book.detail" "ok" (Get0 "/api/books/$bid")
        Check "book.progress.put" "ok" ((Invoke-RestMethod -Uri "$Base/api/books/$bid/progress" -Method PUT -Headers $H -ContentType "application/json" -Body (@{position="smoke-pos";percent=42} | ConvertTo-Json) -TimeoutSec 15).code)
        $pg = Invoke-RestMethod -Uri "$Base/api/books/$bid/progress" -Headers $H -TimeoutSec 15
        Check "book.progress.roundtrip" "smoke-pos" "$($pg.data.position)"
    } else {
        Write-Host "SKIP book 读写往返（空书库，读口已验证）"
    }
} catch {
    $script:failCount++; Write-Host "FAIL book-smoke 异常: $_"
}
Write-Host "book-smoke summary: PASS=$passCount FAIL=$failCount"
if ($failCount -gt 0) { exit 1 }