# hermitix-htpc-server → Gitee 同步脚本（行业最佳实践：pre-push 检查 + 幂等 + 阶段门友好）
# 用法：
#   pwsh -File scripts/sync-gitee.ps1            # 检查 + 推送当前分支
#   pwsh -File scripts/sync-gitee.ps1 -CheckOnly # 只做检查不推送
#   pwsh -File scripts/sync-gitee.ps1 -Message "..."  # 带说明推送（默认取最近提交信息）
param(
    [switch]$CheckOnly,
    [string]$Message = '',
    [string]$Remote = 'gitee'
)

$ErrorActionPreference = 'Stop'
try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch { }
$repoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $repoRoot

function Write-Step($msg) { Write-Output "[sync] $msg" }
function Write-Ok($msg) { Write-Output "[sync] OK  $msg" }
function Write-Warn2($msg) { Write-Output "[sync] WARN $msg" }
function Write-Err($msg) { Write-Output "[sync] ERR  $msg" }

Write-Step "仓库: $repoRoot"

# --- 1) 工作区洁净度（不阻断，只提示；由开发者决定是否先提交） ---
$dirty = git status --porcelain
if ($dirty) {
    Write-Warn2 "工作区有未提交改动（不会自动提交，请先自行 commit）:"
    $dirty | Select-Object -First 10 | ForEach-Object { Write-Output "        $_" }
} else {
    Write-Ok "工作区洁净"
}

# --- 2) 大文件门禁（Gitee 单文件 100MB 上限；>50MB 警告） ---
$tracked = @(git ls-files -z | ForEach-Object { $_ -split [char]0 } | Where-Object { $_ })
$large = @()
foreach ($rel in $tracked) {
    $abs = Join-Path $repoRoot $rel
    if (Test-Path -LiteralPath $abs -PathType Leaf) {
        $len = (Get-Item -LiteralPath $abs).Length
        if ($len -gt 50MB) { $large += [pscustomobject]@{ File = $rel; MB = [math]::Round($len / 1MB, 1) } }
    }
}
if ($large) {
    foreach ($f in $large) {
        if ($f.MB -gt 100) { Write-Err "超限文件 $($f.MB)MB > 100MB: $($f.File)" }
        else { Write-Warn2 "大文件 $($f.MB)MB: $($f.File)" }
    }
} else {
    Write-Ok "无大文件（>50MB）"
}

# --- 3) 机密文件门禁（常见密钥/配置模式） ---
$secretPatterns = @('*.pem', '*.key', '*.p12', '*.pfx', 'id_rsa*', '.env', '*.jks', 'credentials.json')
$secrets = @()
foreach ($pat in $secretPatterns) {
    $hits = @(git ls-files -z -- "$pat" 2>$null | ForEach-Object { $_ -split [char]0 } | Where-Object { $_ })
    $secrets += $hits
}
if ($secrets) {
    Write-Err "疑似机密文件被跟踪，请先处理:"; $secrets | Select-Object -First 10 | ForEach-Object { Write-Output "        $_" }
} else {
    Write-Ok "无私密文件被跟踪"
}

# --- 4) 远程配置检查 ---
$remotes = git remote
if (-not ($remotes -contains $Remote)) {
    Write-Err "远程 '$Remote' 未配置（当前: $($remotes -join ', ')）"
    exit 1
}
Write-Ok "远程 $Remote → $((git remote get-url $Remote))"

# --- 5) 推送 ---
if ($CheckOnly) {
    Write-Step "仅检查模式，结束（未推送）"
    exit 0
}

$branch = git rev-parse --abbrev-ref HEAD
$ahead = git rev-list --count "$Remote/$branch..HEAD" 2>$null
if ($null -eq $ahead) { $ahead = git rev-list --count "HEAD" }

if ([int]$ahead -eq 0) {
    Write-Ok "本地与 $Remote/$branch 已同步（无新提交）"
    exit 0
}

Write-Step "推送 $ahead 个提交 → $Remote/$branch"
if ($Message) {
    git push $Remote "HEAD:$branch" -m $Message
} else {
    git push $Remote "HEAD:$branch"
}
if ($LASTEXITCODE -ne 0) {
    Write-Err "推送失败（exit $LASTEXITCODE）"
    exit $LASTEXITCODE
}
Write-Ok "推送完成: $branch → $Remote"
git log --oneline -3
