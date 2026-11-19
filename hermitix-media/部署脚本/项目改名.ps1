#requires -Version 5.1
<#
.SYNOPSIS
  一键重命名项目：目录名、Java 包、Rust crate、mDNS 服务名、二维码协议、
  数据库名、jar 名、文档标题……全部同步修改。

.DESCRIPTION
  以后要改名，只需（在项目外执行）：

      powershell -ExecutionPolicy Bypass -File 部署脚本\项目改名.ps1 -NewName 新名字

  本脚本不写死任何旧名称：旧标识统一从"项目目录名"推导，
  所以改名之后依然可以再次使用。

  推导规则（以目录名 xxx-yyy 为例）：
    显示名        Xxx Yyy
    Java 包根     com.bb_docs.xxx
    Java 子包     com.bb_docs.xxx.media
    Rust crate    xxx-desktop
    数据库名      xxx_yyy
    二维码协议    xxx://
    启动类        XxxYyyApp

.PARAMETER NewName
  新的项目名，建议全小写加连字符，如 hermitix-media

.PARAMETER JavaRoot
  新的 Java 包根，默认 com.<新名前缀>

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File 部署脚本\项目改名.ps1 -NewName hermitix-media

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File 部署脚本\项目改名.ps1 -NewName my-media -JavaRoot com.acme
#>
param(
    [Parameter(Mandatory = $true)][string]$NewName,
    [string]$JavaRoot,
    [switch]$Force
)

$ErrorActionPreference = 'Stop'

# ---------- 定位项目根 ----------
$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$root      = Split-Path -Parent $scriptDir
$oldName   = Split-Path -Leaf $root

# ---------- 由旧目录名推导旧标识 ----------
function Get-Prefix([string]$n) { ($n -split '-')[0] }
function Get-Display([string]$n) {
    $p = Get-Prefix $n
    $tail = ($n -split '-')[-1]
    $p = $p.Substring(0,1).ToUpper() + $p.Substring(1)
    return "$p $tail"
}

$oldPrefix = Get-Prefix $oldName
$oldShort  = $oldName.Replace('-', '_')
$oldCrate  = $oldName -replace '-media$', '-desktop'
$oldDisplay = Get-Display $oldName
$oldApp    = "$($oldDisplay.Replace(' ', ''))App"
$oldJavaRoot = "com.$oldPrefix"

$newPrefix = Get-Prefix $NewName
$newShort  = $NewName.Replace('-', '_')
$newCrate  = $NewName -replace '-media$', '-desktop'
$newDisplay = Get-Display $NewName
$newApp    = "$($newDisplay.Replace(' ', ''))App"
if ([string]::IsNullOrWhiteSpace($JavaRoot)) { $JavaRoot = "com.bb_docs.$newPrefix" }

if ($NewName -eq $oldName -and -not $Force) {
    Write-Host "项目名已经是 $NewName（如需强制执行请加 -Force）"
    exit 0
}

Write-Host "=============================================="
Write-Host " 旧项目名 : $oldName"
Write-Host " 新项目名 : $NewName"
Write-Host " Java 包  : $oldJavaRoot.media  ->  $JavaRoot.media"
Write-Host " crate    : $oldCrate  ->  $newCrate"
Write-Host " 数据库   : $oldShort  ->  $newShort"
Write-Host " 显示名   : $oldDisplay  ->  $newDisplay"
Write-Host "=============================================="

# ---------- 文本替换规则（按顺序，先具体后一般；最后一条用词边界防止 hermitix 被二次替换） ----------
$rules = @(
    @{ p = [regex]::Escape("$oldName-server"); n = "$NewName-server" }
    @{ p = [regex]::Escape($oldName);        n = $NewName }
    @{ p = [regex]::Escape("$oldJavaRoot.media"); n = "$JavaRoot.media" }
    @{ p = [regex]::Escape(($oldJavaRoot.Replace('.', '/') + '/media')); n = ($JavaRoot.Replace('.', '/') + '/media') }
    @{ p = [regex]::Escape($oldShort);       n = $newShort }
    @{ p = [regex]::Escape($oldCrate);       n = $newCrate }
    @{ p = [regex]::Escape("${oldPrefix}://"); n = "${newPrefix}://" }
    @{ p = [regex]::Escape($oldApp);         n = $newApp }
    @{ p = [regex]::Escape($oldDisplay);     n = $newDisplay }
    @{ p = "(?<![A-Za-z0-9])" + [regex]::Escape($oldPrefix) + "(?![A-Za-z0-9])"; n = $newPrefix }
)

# ---------- 需要跳过的目录与二进制扩展名 ----------
$skipDirs = @('target', '.git', 'node_modules', 'dist', 'backups')
$skipExt  = @('.zip', '.jar', '.class', '.db', '.sqlite', '.png', '.jpg', '.jpeg', '.ico', '.exe', '.dll', '.node')

function Test-Skip([string]$full) {
    foreach ($d in $skipDirs) { if ($full -match "\\$([regex]::Escape($d))\\") { return $true } }
    $ext = [System.IO.Path]::GetExtension($full).ToLower()
    return ($skipExt -contains $ext)
}

# ---------- 逐文件替换（保留原有 BOM） ----------
$changed = 0
$scanned = 0
$files = Get-ChildItem $root -Recurse -File
foreach ($f in $files) {
    if (Test-Skip $f.FullName) { continue }
    if ($f.FullName -eq $MyInvocation.MyCommand.Path) { continue }   # 跳过脚本自身
    $scanned++

    $bytes = [System.IO.File]::ReadAllBytes($f.FullName)
    if ($bytes.Length -gt 0) {
        $hasBom = ($bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF)
        $text = [System.Text.Encoding]::UTF8.GetString($bytes)
        $orig = $text
        foreach ($r in $rules) {
            $text = [regex]::Replace($text, $r.p, ($r.n -replace '\$', '$$$$'))
        }
        if ($text -ne $orig) {
            $enc = New-Object System.Text.UTF8Encoding($hasBom)
            [System.IO.File]::WriteAllText($f.FullName, $text, $enc)
            $changed++
            Write-Host ("  更新 {0}" -f $f.FullName.Replace("$root\", ''))
        }
    }
}

# ---------- 重命名 Java 包目录 ----------
foreach ($srcRoot in @("$root\server\src\main\java", "$root\server\src\test\java")) {
    $oldPkg = Join-Path $srcRoot ($oldJavaRoot.Replace('.', '\') + '\media')
    if (Test-Path $oldPkg) {
        $newPkg = Join-Path $srcRoot ($JavaRoot.Replace('.', '\') + '\media')
        $parent = Split-Path $newPkg -Parent
        if (-not (Test-Path $parent)) { New-Item -ItemType Directory -Force -Path $parent | Out-Null }
        if (Test-Path $newPkg) { Remove-Item $newPkg -Recurse -Force }
        Move-Item $oldPkg $newPkg
        Write-Host "  包目录重命名: $(Split-Path $newPkg -Leaf) 保留在 $(Split-Path $parent -Leaf)"

        # 清掉空的旧包目录
        $up = Split-Path $parent -Parent
        while ($up -and (Test-Path $up)) {
            $left = Get-ChildItem $up -Recurse -File
            if ($left.Count -eq 0) { Remove-Item $up -Recurse -Force; break }
            $up = Split-Path $up -Parent
        }
    }
}

# ---------- 清理会被旧名污染的构建缓存 ----------
foreach ($p in @("$root\server\target", "$root\client\desktop\pc-windows\target",
                 "$root\client\desktop\pc-windows\Cargo.lock")) {
    if (Test-Path $p) { Remove-Item $p -Recurse -Force; Write-Host "  清理构建缓存: $((Split-Path $p -Leaf))" }
}

Write-Host ""
Write-Host "内容替换: 扫描 $scanned 个文件, 更新 $changed 个"

# ---------- 最后重命名项目根目录 ----------
if ($NewName -ne $oldName) {
    $parentRoot = Split-Path -Parent $root
    $newRoot = Join-Path $parentRoot $NewName
    if (Test-Path $newRoot) { throw "目标目录已存在: $newRoot" }
    Rename-Item -Path $root -NewName $NewName
    Write-Host ""
    Write-Host "项目目录已重命名: $root"
    Write-Host "                 -> $newRoot"
    Write-Host ""
    Write-Host "请在新目录继续开发：$newRoot"
}

# ---------- 自检：报告残留的旧标识 ----------
Write-Host ""
Write-Host "-- 残留旧标识检查（应为空）--"
$leftover = Get-ChildItem $newRoot -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object {
    if (Test-Skip $_.FullName) { return }
    $c = [System.IO.File]::ReadAllText($_.FullName)
    if ($c -match "(?<![a-zA-Z])$([regex]::Escape($oldPrefix))(?![a-zA-Z])") { $_.FullName.Replace("$newRoot\", '') }
} 2>$null
if ($leftover) { $leftover | Sort-Object -Unique | ForEach-Object { Write-Host "  残留: $_" } } else { Write-Host "  未发现残留" }