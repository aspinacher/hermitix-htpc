# 门 1 验收：lobby-plugin 容器级全链路验证（6 插件 STARTED + 同步域租户隔离 + 契约 diff）
# 用法：powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts\verify-lobby-gate.ps1
$ErrorActionPreference = 'Continue'
try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch { }
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo
$base = 'http://10.110.120.10:18081'

# 验收账号（不硬编码入库）：优先环境变量，其次参数
$user = if ($env:HERMIT_TEST_USER) { $env:HERMIT_TEST_USER } else { $args[0] }
$pass = if ($env:HERMIT_TEST_PASSWORD) { $env:HERMIT_TEST_PASSWORD } else { $args[1] }
if (-not $user -or -not $pass) {
    Write-Output '用法：设置 HERMIT_TEST_USER / HERMIT_TEST_PASSWORD 环境变量，或传参 <user> <password>'
    Write-Output '（验收账号为本地测试账号，凭据不入库）'
}

function Get0($path, $token) {
    $h = @{}
    if ($token) { $h['Authorization'] = "Bearer $token" }
    try {
        $r = Invoke-WebRequest -Uri "$base$path" -Headers $h -UseBasicParsing -TimeoutSec 10
        return $r.Content
    } catch {
        return "status=$($_.Exception.Response.StatusCode.value__) body=$($_.ErrorDetails.Message)"
    }
}

function Post($path, $body, $token) {
    $h = @{}
    if ($token) { $h['Authorization'] = "Bearer $token" }
    try {
        $r = Invoke-WebRequest -Uri "$base$path" -Method POST -Body ($body | ConvertTo-Json -Depth 6) -ContentType 'application/json' -Headers $h -UseBasicParsing -TimeoutSec 10
        return $r.Content
    } catch {
        return "status=$($_.Exception.Response.StatusCode.value__) body=$($_.ErrorDetails.Message)"
    }
}

Write-Output '=== 1) 插件清单（期望 6 个全 STARTED） ==='
Get0 '/plugins'

Write-Output '=== 2) lobby 健康别名 /healthz ==='
Get0 '/healthz'

Write-Output '=== 3) lobby 版本（取插件描述符） ==='
Get0 '/api/meta/version'

Write-Output '=== 4) 模拟器模板（公开） ==='
Get0 '/api/emulators/templates'

Write-Output '=== 5) 登录取 token ==='
$login = Post '/api/auth/login' @{ username = $user; password = $pass } | ConvertFrom-Json
if (-not $login.data.access) { Write-Output '登录失败（先注册 gatefinal 用户）'; exit 1 }
$token = $login.data.access
Write-Output "token acquired: $($token.Length) chars"

Write-Output '=== 6) 同步域：push（带 user_id 的 journal） ==='
$change = @{
    entity = 'game'
    entity_id = "gate-$([guid]::NewGuid().ToString('N').Substring(0,8))"
    op = 'upsert'
    version = 1
    payload = @{ title = '门1验收游戏'; normalized_title = 'gate1' }
}
Post '/api/sync/push' @{ changes = @($change) } $token

Write-Output '=== 7) 同步域：pull（按租户过滤，只应有自己的数据） ==='
Get0 '/api/sync/pull?cursor=0&limit=50' $token

Write-Output '=== 8) 管理端：无权限用户应 403（用普通用户验证） ==='
Get0 '/api/admin/settings' $token

Write-Output '=== 9) 契约 diff（基线 vs 实际路由） ==='
& powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'contract-check.ps1') 2>&1 | Select-Object -Last 25
