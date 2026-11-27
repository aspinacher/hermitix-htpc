# hermitix-lobby 本地备份：git bundle（全 refs）+ 最新发行 zip
# 用法: powershell -ExecutionPolicy Bypass -File scripts/backup.ps1 [-Dest E:\hermitix-lobby-backup]
param(
    [string]$Dest = "E:\hermitix-lobby-backup"
)
$ErrorActionPreference = "Continue"  # git 把进度写 stderr；失败判定一律用 $LASTEXITCODE
$Root = Split-Path -Parent $PSScriptRoot
$Stamp = Get-Date -Format "yyyyMMdd"
New-Item -ItemType Directory -Force -Path $Dest | Out-Null

# 1) git bundle（全部 refs：branches + tags）
$bundle = Join-Path $Dest "hermitix-lobby-$Stamp.bundle"
git -C $Root bundle create $bundle --all 2>&1 | Out-Null
if ($LASTEXITCODE -ne 0) { throw "bundle create failed" }
Write-Host ("bundle: " + $bundle + " (" + [math]::Round((Get-Item $bundle).Length/1MB,1) + "MB)")

# 2) 最新发行 zip（dist 下按版本号取最大）
$zips = Get-ChildItem (Join-Path $Root "dist") -Filter "hermitix-lobby-*.zip" -ErrorAction SilentlyContinue |
    Sort-Object { [version]($_.BaseName -replace "hermitix-lobby-", "") } -ErrorAction SilentlyContinue;
if ($zips) {
    $latest = $zips[-1]
    Copy-Item $latest.FullName $Dest -Force
    Write-Host ("zip:    " + $latest.Name + " (" + [math]::Round($latest.Length/1MB,1) + "MB)")
}

# 3) 恢复自检（clone 演练，验证 bundle 可用）
$drill = Join-Path $env:TEMP ("restore-drill-" + [guid]::NewGuid().ToString("N").Substring(0,8))
git clone $bundle $drill 2>$null | Out-Null
$head = git -C $drill log --oneline -1
$tags = @(git -C $drill tag -l).Count
if (Test-Path $drill) { Remove-Item $drill -Recurse -Force }
Write-Host ("drill:  HEAD=" + $head + " | tags=" + $tags)
# 4) 轮换：保留最近 3 个 bundle
$bundles = Get-ChildItem $Dest -Filter 'hermitix-lobby-*.bundle' | Sort-Object LastWriteTime -Descending
$bundles | Select-Object -Skip 3 | ForEach-Object { Remove-Item $_.FullName -Force; Write-Host ("pruned: " + $_.Name) }
Write-Host ("backup complete -> " + $Dest)