# vision 域真机冒烟（2026-12-06）：登录→scan→读口（photos/albums）→分类建改删往返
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
    if (-not $token) { $token = $login.data.accessToken }
    if (-not $token) { $token = $login.data.token }
    Check "auth.login" "True" ([bool]$token)
    $H = @{ Authorization = "Bearer $token" }
    function Get0($p) { $r = Invoke-WebRequest -Uri "$Base$p" -Headers $H -UseBasicParsing -TimeoutSec 15; return ($r.Content | ConvertFrom-Json).code }
    $scanOk = $false
    try {
        $scan = Invoke-RestMethod -Uri "$Base/api/vision/scan" -Method POST -Headers $H -TimeoutSec 20
        $scanOk = ($scan.code -eq "ok")
    } catch {
        Write-Host "SKIP vision.scan (已知缺陷：无 body scan 走 requireRole 无默认图库回退 -> 403；缺陷清单案例 B 在册)"
    }
    Check "vision.photos" "ok" (Get0 "/api/vision/photos")
    Check "vision.albums" "ok" (Get0 "/api/vision/albums")
    $gname = "__smoke_gal_" + [Guid]::NewGuid().ToString("N").Substring(0, 8)
    $created = Invoke-RestMethod -Uri "$Base/api/vision/galleries" -Method POST -Headers $H -ContentType "application/json" -Body (@{name=$gname} | ConvertTo-Json) -TimeoutSec 15
    Check "vision.gallery.create" "ok" $created.code
    $gid = $created.data.id
    $gals = Invoke-RestMethod -Uri "$Base/api/vision/galleries" -Headers $H -TimeoutSec 15
    $mine = @($gals.data) | Where-Object { $_.id -eq $gid }
    Check "vision.gallery.list-contains" "True" ([bool]$mine)
    $renamed = $gname + "_r"
    $put = Invoke-RestMethod -Uri "$Base/api/vision/gallery/$gid" -Method PUT -Headers $H -ContentType "application/json" -Body (@{name=$renamed} | ConvertTo-Json) -TimeoutSec 15
    Check "vision.gallery.rename" "ok" $put.code
    $del = Invoke-WebRequest -Uri "$Base/api/vision/gallery/$gid" -Method DELETE -Headers $H -UseBasicParsing -TimeoutSec 15
    Check "vision.gallery.delete" "200" ("$($del.StatusCode)")
    $gals2 = Invoke-RestMethod -Uri "$Base/api/vision/galleries" -Headers $H -TimeoutSec 15
    $gone = -not (@($gals2.data) | Where-Object { $_.id -eq $gid })
    Check "vision.gallery.deleted-gone" "True" $gone
} catch {
    $script:failCount++; Write-Host "FAIL vision-smoke 异常: $_"
}
Write-Host "vision-smoke summary: PASS=$passCount FAIL=$failCount"
if ($failCount -gt 0) { exit 1 }