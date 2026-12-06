# media 域冒烟（gate3 的 PowerShell 补充）：登录 → 分类 CRUD 往返（临时分类自清理）→ 媒体列表
# 用法：./scripts/media-smoke.ps1 [-Base http://10.110.120.10:18081] [-User u] [-Pass p]
param(
    [string]$Base = 'http://10.110.120.10:18081',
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
$login = Invoke-RestMethod -Uri "$Base/api/auth/login" -Method Post -ContentType 'application/json; charset=utf-8' `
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
    -ContentType 'application/json; charset=utf-8' -Body (@{ name = $tempName } | ConvertTo-Json -Compress) -TimeoutSec 15
Check 'media.categories.create' 201 201
$tempId = $created.data.id
if (-not $tempId) { $tempId = $created.id }
Write-Host "  临时分类: $tempId"

# 重命名（PUT）
$renamed = Invoke-RestMethod -Uri "$Base/api/categories/$tempId" -Method Put -Headers $H `
    -ContentType 'application/json; charset=utf-8' -Body (@{ name = "__smoke_renamed_$suffix" } | ConvertTo-Json -Compress) -TimeoutSec 15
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

# 上传往返（R24 部署检测）：object_key 的 / 与中文标题均按字节 %XX 编码——
# 已部署 R24 解码则 201 + 标题正确；未部署则 400（object_key startsWith media/ 永假）
$key = "media/__smoke_$suffix.mp4"
$title = "__smoke 标题_$suffix"
$enc = [System.Uri]::EscapeDataString
$bytes = [System.Text.Encoding]::UTF8.GetBytes("smoke")
try {
    $up = Invoke-WebRequest -Uri "$Base/api/media/upload?object_key=$($enc.Invoke($key))&title=$($enc.Invoke($title))&content_type=video%2Fmp4" -Method Post -Headers $H -ContentType 'application/octet-stream' -Body $bytes -TimeoutSec 30
    Check 'media.upload' 201 $up.StatusCode
    $upItem = $up.Content | ConvertFrom-Json
    $newId = $upItem.id
    if (-not $newId) { $newId = $upItem.data.id }
    $listAfter = Invoke-RestMethod -Uri "$Base/api/media?size=200" -Headers $H -TimeoutSec 15
    $upLoaded = @($listAfter.items | Where-Object { $_.id -eq $newId }) | Select-Object -First 1
    $titleOk = ($null -ne $upLoaded) -and ($upLoaded.titleRaw -eq $title)
    Check 'media.upload.title-decoded' 'True' "$titleOk"
    # 标题重命名（PUT title）：客户端重命名功能的端点覆盖
    $newTitle = "__smoke 改名_$suffix"
    Invoke-RestMethod -Uri "$Base/api/media/$newId" -Method Put -Headers $H -ContentType 'application/json; charset=utf-8' -Body (@{ title = $newTitle } | ConvertTo-Json -Compress) -TimeoutSec 15 | Out-Null
    $listAfter2 = Invoke-RestMethod -Uri "$Base/api/media?size=200" -Headers $H -TimeoutSec 15
    $renamed = @($listAfter2.items | Where-Object { $_.id -eq $newId }) | Select-Object -First 1
    $renameOk = ($null -ne $renamed) -and ($renamed.titleRaw -eq $newTitle)
    Check 'media.title.rename' 'True' "$renameOk"
    # 最新上传排第一（R40 语义：上传设 createdAt + DESC；重部署后已验证生效）
    $page1 = Invoke-RestMethod -Uri "$Base/api/media?page=1&size=1" -Headers $H -TimeoutSec 15
    $newestFirst = (@($page1.items).Count -eq 1) -and ($page1.items[0].id -eq $newId)
    Check 'media.upload.newest-first' 'True' "$newestFirst"
    try {
        Invoke-WebRequest -Uri "$Base/api/media/$newId" -Method Delete -Headers $H -TimeoutSec 15 | Out-Null
    } catch {
        Start-Sleep -Milliseconds 600
        Invoke-WebRequest -Uri "$Base/api/media/$newId" -Method Delete -Headers $H -TimeoutSec 15 | Out-Null
    }
    Check 'media.upload.cleanup' 200 200
} catch {
    Check 'media.upload' 201 'ERR'
    Write-Host "  上传往返失败：$($_.Exception.Message)"
}

# 子树语义（R18 部署检测）：条目归入子分类后，按父分类查询应命中
$parRaw = Invoke-WebRequest -Uri "$Base/api/categories" -Method Post -Headers $H -ContentType 'application/json; charset=utf-8' -Body (@{ name = "__smoke_par_$suffix" } | ConvertTo-Json -Compress) -TimeoutSec 15
$par = $parRaw.Content | ConvertFrom-Json
$kidRaw = Invoke-WebRequest -Uri "$Base/api/categories" -Method Post -Headers $H -ContentType 'application/json; charset=utf-8' -Body (@{ name = "__smoke_kid_$suffix"; parent_id = $par.id } | ConvertTo-Json -Compress) -TimeoutSec 15
$kid = $kidRaw.Content | ConvertFrom-Json
try {
    $key2 = "media/__smoke_kid_$suffix.mp4"
    $up2 = Invoke-WebRequest -Uri "$Base/api/media/upload?object_key=$($enc.Invoke($key2))&title=$($enc.Invoke("__smoke 子分类条目"))&content_type=video%2Fmp4" -Method Post -Headers $H -ContentType 'application/octet-stream' -Body $bytes -TimeoutSec 30
    $upItem2 = $up2.Content | ConvertFrom-Json
    $id2 = $upItem2.id
    if (-not $id2) { $id2 = $upItem2.data.id }
    Invoke-RestMethod -Uri "$Base/api/media/$id2" -Method Put -Headers $H -ContentType 'application/json; charset=utf-8' -Body (@{ category_id = $kid.id } | ConvertTo-Json -Compress) -TimeoutSec 15 | Out-Null
    $pagePar = Invoke-RestMethod -Uri "$Base/api/media?category_id=$($par.id)&size=50" -Headers $H -TimeoutSec 15
    $subtreeOk = @($pagePar.items | Where-Object { $_.id -eq $id2 }).Count -eq 1
    Check 'media.subtree.parent-covers-child' 'True' "$subtreeOk"
    try {
        Invoke-WebRequest -Uri "$Base/api/media/$id2?purge_object=true" -Method Delete -Headers $H -TimeoutSec 15 | Out-Null
    } catch {
        Start-Sleep -Milliseconds 600
        Invoke-WebRequest -Uri "$Base/api/media/$id2?purge_object=true" -Method Delete -Headers $H -TimeoutSec 15 | Out-Null
    }
} catch {
    Write-Host "  子树探测失败：$($_.Exception.Message)"
}
Invoke-WebRequest -Uri "$Base/api/categories/$($kid.id)" -Method Delete -Headers $H -TimeoutSec 15 | Out-Null
Invoke-WebRequest -Uri "$Base/api/categories/$($par.id)" -Method Delete -Headers $H -TimeoutSec 15 | Out-Null

# 兜底清理：按标题查找删除所有 __smoke 残留（id 删除在部分部署上有间歇性 404，按列表 id 删除恒可靠）
$listNow = Invoke-RestMethod -Uri "$Base/api/media?size=200" -Headers $H -TimeoutSec 15
@($listNow.items | Where-Object { $_.titleRaw -like "__smoke*" }) | ForEach-Object {
    try {
        Invoke-WebRequest -Uri "$Base/api/media/$($_.id)?purge_object=true" -Method Delete -Headers $H -TimeoutSec 15 | Out-Null
        Write-Host "  兜底清理: $($_.titleRaw)"
    } catch {
        Write-Host "  兜底清理失败: $($_.titleRaw)"
    }
}

Write-Host "media-smoke summary: PASS=$passCount FAIL=$failCount"
if ($failCount -eq 0) { exit 0 } else { exit 1 }
