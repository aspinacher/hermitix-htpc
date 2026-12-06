# docs 域真机冒烟（2026-12-06 第三版）：登录→list/tags→upload(octet-stream+query)→list-contains→块 CRUD→gone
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
    Check "docs.list" "ok" (Get0 "/api/docs")
    Check "docs.tags" "ok" (Get0 "/api/docs/tags")
    $tmp = Join-Path $env:TEMP ("__smoke_" + [Guid]::NewGuid().ToString("N").Substring(0,8) + ".md")
    Set-Content -Path $tmp -Value "smoke line1" -Encoding utf8
    $up = curl.exe -s -X POST -H "Authorization: Bearer $token" --data-binary "@$tmp" "$Base/api/docs/upload?title=__smoke_doc&format=md"
    $upObj = $up | ConvertFrom-Json
    Check "docs.upload" "ok" $upObj.code
    Remove-Item $tmp -Force
    $did = $upObj.data.id
    Check "docs.upload.has-id" "True" ([bool]$did)
    $list = Invoke-RestMethod -Uri "$Base/api/docs" -Headers $H -TimeoutSec 15
    $mine = @($list.data.items) | Where-Object { $_.id -eq $did }
    Check "docs.list-contains" "True" ([bool]$mine)
    $btext = "smoke_blk_" + [Guid]::NewGuid().ToString("N").Substring(0,6)
    $bjson = @{title=$btext; blocks=@(@{type="paragraph"; text=$btext})} | ConvertTo-Json -Depth 5
    $created = Invoke-RestMethod -Uri "$Base/api/docs/block" -Method POST -Headers $H -ContentType "application/json" -Body $bjson -TimeoutSec 15
    Check "docs.block.create" "ok" $created.code
    $bid = $created.data.id
    if ($bid) {
        $pjson = @{title=($btext + "_r"); blocks=@(@{type="paragraph"; text=($btext + "_r")}); version=$created.data.version} | ConvertTo-Json -Depth 5
        $put = Invoke-RestMethod -Uri "$Base/api/docs/block/$bid" -Method PUT -Headers $H -ContentType "application/json" -Body $pjson -TimeoutSec 15
        Check "docs.block.rename" "ok" $put.code
        $del = Invoke-WebRequest -Uri "$Base/api/docs/block/$bid" -Method DELETE -Headers $H -UseBasicParsing -TimeoutSec 15
        Check "docs.block.delete" "200" ("$($del.StatusCode)")
        $goneOk = $false
        try {
            Invoke-WebRequest -Uri "$Base/api/docs/block/$bid" -Headers $H -UseBasicParsing -TimeoutSec 15 | Out-Null
        } catch {
            if ($_.Exception.Response) { $goneOk = ([int]$_.Exception.Response.StatusCode -eq 404) }
        }
        Check "docs.block.deleted-gone" "True" $goneOk
    }
} catch {
    $script:failCount++
    Write-Host "FAIL docs-smoke 异常: $_"
}
Write-Host "docs-smoke summary: PASS=$passCount FAIL=$failCount"
if ($failCount -gt 0) { exit 1 }