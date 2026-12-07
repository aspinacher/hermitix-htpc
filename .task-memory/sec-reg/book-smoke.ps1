# book 域真机冒烟（2026-12-07 升级版）：上传/复用冒烟书→进度 PUT/GET 往返→反例
# 幂等纪律：优先复用 title 前缀 __smoke_ 的既有书（book 无删除端点，禁累积造数）。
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
    Check "book.list" "ok" (Get0 "/api/books")
    $books = Invoke-RestMethod -Uri "$Base/api/books" -Headers $H -TimeoutSec 15
    $mine = @($books.data.items) | Where-Object { $_.title -like "__smoke_*" } | Select-Object -First 1
    if (-not $mine) {
        $tmp = Join-Path $env:TEMP "__smoke_book.epub"
        Set-Content -Path $tmp -Value "dummy-epub-bytes" -Encoding utf8
        $up = curl.exe --noproxy * -s -X POST -H "Authorization: Bearer $token" -H "Content-Type: application/octet-stream" --data-binary "@$tmp" "$Base/api/books/upload?title=__smoke_book&format=epub"
        Remove-Item $tmp -Force
        $upObj = $up | ConvertFrom-Json
        Check "book.upload" "ok" $upObj.code
        $bid = $upObj.data.id
    } else {
        Write-Host "SKIP book.upload（复用既有 __smoke_ 书：$($mine.id)）"
        $bid = $mine.id
    }
    Check "book.upload.has-id" "True" ([bool]$bid)

    $put = Invoke-RestMethod -Uri "$Base/api/books/$bid/progress" -Method PUT -Headers $H -ContentType "application/json" -Body (@{position="smoke-pos-01";percent=42} | ConvertTo-Json) -TimeoutSec 15
    Check "book.progress.put" "ok" $put.code
    $pg = Invoke-RestMethod -Uri "$Base/api/books/$bid/progress" -Headers $H -TimeoutSec 15
    Check "book.progress.roundtrip" "smoke-pos-01" "$($pg.data.position)"
    $code404 = "none"
    try {
        Invoke-RestMethod -Uri "$Base/api/books/no-such-book-id/progress" -Method PUT -Headers $H -ContentType "application/json" -Body (@{position="x";percent=1} | ConvertTo-Json) -TimeoutSec 15 | Out-Null
    } catch {
        if ($_.Exception.Response) { $code404 = [int]$_.Exception.Response.StatusCode }
    }
    Check "book.progress.unknown-404" "404" $code404
    # Q1 dual-state: percent=150 -> old image 200 (documented) / q1 image 422 (validation active).
    $codeSrv = "none"
    try {
        Invoke-RestMethod -Uri "$Base/api/books/$bid/progress" -Method PUT -Headers $H -ContentType "application/json" -Body (@{position="x";percent=150} | ConvertTo-Json) -TimeoutSec 15 | Out-Null
        $codeSrv = 200
    } catch {
        if ($_.Exception.Response) { $codeSrv = [int]$_.Exception.Response.StatusCode }
    }
    if ($codeSrv -eq 200) {
        Check "book.progress.server-overrange-doc (old-image documented)" "200" $codeSrv
        Write-Host "NOTE server percent validation: NOT active (old image; Q1 fix in :q1 image)"
    } elseif ($codeSrv -eq 422) {
        Check "book.progress.server-overrange-q1 (Q1 validation active)" "422" $codeSrv
        Write-Host "NOTE server percent validation: ACTIVE (Q1 fix live)"
    } else {
        Check "book.progress.server-overrange (200 or 422)" "200|422" $codeSrv
    }
} catch {
    $script:failCount++
    Write-Host "FAIL book-smoke 异常: $_"
}
Write-Host "book-smoke summary: PASS=$passCount FAIL=$failCount"
if ($failCount -gt 0) { exit 1 }
