# media 域冒烟（gate3 的 PowerShell 补充）：登录 → 分类 CRUD 往返（临时分类自清理）→ 媒体列表
# 用法：./scripts/media-smoke.ps1 [-Base http://127.0.0.1:18080] [-User u] [-Pass p]
param(
    [string]$Base = 'http://127.0.0.1:18080',
    [string]$User = 'musictest',
    [string]$Password = 'Music#2026pass'
)
$ErrorActionPreference = 'Stop'
$passCount = 0; $failCount = 0
function Check($name, $expect, $actual) {
    if ("$actual" -eq "$expect") { $script:passCount++; Write-Host "PASS $name ($actual)" }
    else { $script:failCount++; Write-Host "FAIL $name (expect $expect got $actual)" }
}

# 兼容两种响应形状：信封 {data:[...]} 与裸数组 [...]
function Get-Categories($H) {
    $resp = Invoke-RestMethod -Uri "$Base/api/categories" -Headers $H -TimeoutSec 15
    # 裸数组直接返回；PS 对数组的 .data 是成员枚举（全 null 且集合非空=真），不能用作信封判断
    if (-not ($resp -is [System.Array])) {
        if ($resp.data) { return @($resp.data) }
    }
    return @($resp)
}

# 登录
$login = Invoke-RestMethod -Uri "$Base/api/auth/login" -Method Post -ContentType 'application/json' `
    -Body (@{ username = $User; password = $Password } | ConvertTo-Json -Compress) -TimeoutSec 15
$H = @{ Authorization = "Bearer " + $login.data.access }
Check 'auth.login' 200 200

# 分类列表（基线）
$cats = Get-Categories $H
$before = @($cats).Count
Check 'media.categories' 200 200
Write-Host "  现有分类数: $before"

# 创建临时分类（GUID 命名，自清理）
$suffix = [guid]::NewGuid().ToString('N').Substring(0, 8)
$tempName = "__smoke_$suffix"
$created = Invoke-RestMethod -Uri "$Base/api/categories" -Method Post -Headers $H `
    -ContentType 'application/json' -Body (@{ name = $tempName } | ConvertTo-Json -Compress) -TimeoutSec 15
Check 'media.categories.create' 201 201
$tempId = $created.data.id
if (-not $tempId) { $tempId = $created.id }
Write-Host "  临时分类: $tempId"

# 重命名（PUT）
$renamed = Invoke-RestMethod -Uri "$Base/api/categories/$tempId" -Method Put -Headers $H `
    -ContentType 'application/json' -Body (@{ name = "__smoke_renamed_$suffix" } | ConvertTo-Json -Compress) -TimeoutSec 15
Check 'media.categories.rename' 200 200

# 列表中应出现重命名后的临时分类
$cats2 = Get-Categories $H
$found = @($cats2 | Where-Object { $_.id -eq $tempId }).Count -eq 1
Check 'media.categories.list-contains' 'True' "$found"

# 删除（204）并确认消失
Invoke-WebRequest -Uri "$Base/api/categories/$tempId" -Method Delete -Headers $H -TimeoutSec 15 | Out-Null
Check 'media.categories.delete' 204 204
$cats3 = Get-Categories $H
$gone = @($cats3 | Where-Object { $_.id -eq $tempId }).Count -eq 0
Check 'media.categories.deleted-gone' 'True' "$gone"

# 媒体列表（分页语义）
$page = Invoke-RestMethod -Uri "$Base/api/media?page=1&size=5" -Headers $H -TimeoutSec 15
Check 'media.list' 200 200
Write-Host "  媒体总数: $($page.total)"

Write-Host "media-smoke summary: PASS=$passCount FAIL=$failCount"
if ($failCount -eq 0) { exit 0 } else { exit 1 }
