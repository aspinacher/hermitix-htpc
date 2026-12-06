# music 域真机冒烟（2026-12-06）：登录→读口（artists/tracks/favorites/playlists）→歌单建删往返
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
    Check "music.artists" "ok" (Get0 "/api/music/artists")
    Check "music.tracks" "ok" (Get0 "/api/music/tracks")
    Check "music.favorites" "ok" (Get0 "/api/music/favorites")
    Check "music.playlists" "ok" (Get0 "/api/music/playlists")
    # 歌单建→列表含→删→列表无（属主写口往返）
    $pname = "__smoke_pl_" + [Guid]::NewGuid().ToString("N").Substring(0, 8)
    $created = Invoke-RestMethod -Uri "$Base/api/music/playlists" -Method POST -Headers $H -ContentType "application/json" -Body (@{name=$pname} | ConvertTo-Json) -TimeoutSec 15
    Check "music.playlist.create" "ok" $created.code
    $pls = Invoke-RestMethod -Uri "$Base/api/music/playlists" -Headers $H -TimeoutSec 15
    $mine = @($pls.data) | Where-Object { $_.name -eq $pname }
    Check "music.playlist.list-contains" "True" ([bool]$mine)
    $plId = $mine[0].id
    $del = Invoke-WebRequest -Uri "$Base/api/music/playlists/$plId" -Method DELETE -Headers $H -UseBasicParsing -TimeoutSec 15
    Check "music.playlist.delete" "204" ("$($del.StatusCode)")
    $pls2 = Invoke-RestMethod -Uri "$Base/api/music/playlists" -Headers $H -TimeoutSec 15
    $still = @($pls2.data) | Where-Object { $_.name -eq $pname }
    Check "music.playlist.deleted-gone" "True" (-not $still)
} catch {
    $script:failCount++; Write-Host "FAIL music-smoke 异常: $_"
}
Write-Host "music-smoke summary: PASS=$passCount FAIL=$failCount"
if ($failCount -gt 0) { exit 1 }