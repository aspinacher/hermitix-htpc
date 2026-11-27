# hermitix-lobby 项目一键重命名脚本（单一事实源：根目录 .project-name）
# 用法: powershell -ExecutionPolicy Bypass -File scripts/rename.ps1 -NewName hermitix-lobby
param(
    [Parameter(Mandatory = $true)][string]$NewName,
    [string]$Root = ""
)
$ErrorActionPreference = "Stop"
if (-not $Root -or $Root -eq "") { $Root = Split-Path -Parent $PSScriptRoot }

$markerPath = Join-Path $Root ".project-name"
if (-not (Test-Path $markerPath)) { throw ".project-name not found" }
$OldName = (Get-Content $markerPath -Raw).Trim()
if ($NewName -eq $OldName) { Write-Host "already named $NewName"; exit 0 }

function ToPascal($s) {
    return ($s -split "-" | ForEach-Object { if ($_) { $_.Substring(0,1).ToUpper() + $_.Substring(1) } }) -join ""
}

# 变体矩阵：长/具体在前，避免子串误替换
$pairs = @(
    @{ old = "$OldName-desktop"; new = "$NewName-desktop" },
    @{ old = "$OldName-server"; new = "$NewName-server" },
    @{ old = "$OldName-mysql";  new = "$NewName-mysql"  },
    @{ old = $OldName;          new = $NewName         },
    @{ old = $OldName.Replace("-", "_"); new = $NewName.Replace("-", "_") },
    @{ old = (ToPascal $OldName); new = (ToPascal $NewName) },
    @{ old = $OldName.ToUpper(); new = $NewName.ToUpper() }
)

$skipParts = @(".git", "target", "dist", "node_modules")
$exts = @(".rs", ".java", ".toml", ".yml", ".yaml", ".md", ".ps1", ".txt", ".bat", ".sh", ".sql", ".xml", ".json", ".gitignore", ".project-name")
function ShouldProcess($full) {
    foreach ($d in $skipParts) { if ($full -like ("*" + $d + "*")) { return $false } }
    $leaf = Split-Path -Leaf $full
    if ($leaf -eq "Dockerfile") { return $true }
    foreach ($e in $exts) { if ($leaf.EndsWith($e)) { return $true } }
    return $false
}

$changed = 0; $scanned = 0
Get-ChildItem $Root -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object {
    $full = $_.FullName
    if (-not (ShouldProcess $full)) { return }
    $script:scanned++
    $bytes = [System.IO.File]::ReadAllBytes($full)
    $hadBom = $bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF
    $text = [System.Text.Encoding]::UTF8.GetString($bytes)
    if ($hadBom) { $text = $text.Substring(1) }
    $orig = $text
    foreach ($p in $pairs) { $text = $text.Replace($p.old, $p.new) }
    if ($text -ne $orig) {
        if ($hadBom) { [System.IO.File]::WriteAllText($full, ([string][char]0xFEFF + $text), [System.Text.Encoding]::UTF8) }
        else { [System.IO.File]::WriteAllText($full, $text, [System.Text.Encoding]::UTF8) }
        $script:changed++
        Write-Host ("  changed: " + $full.Replace(($Root + "\"), ""))
    }
}
Write-Host "scanned=$scanned changed=$changed"

Set-Content -Path $markerPath -Value $NewName -Encoding utf8
Write-Host ".project-name -> $NewName"

Write-Host ""
Write-Host "===== manual steps =====" -ForegroundColor Yellow
Write-Host "1. workspace dir rename: $OldName -> $NewName (docker compose down first)"
Write-Host "2. docker compose -f deploy/docker-compose.yml up -d --build (from new path)"
Write-Host "3. keyring account renamed: existing users must re-login once"
Write-Host '4. dist/ old packages: regenerate via scripts/release.ps1'
Write-Host '5. git remote / CI badges (if any) need manual update'