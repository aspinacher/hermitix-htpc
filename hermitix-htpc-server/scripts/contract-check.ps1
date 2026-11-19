# 契约核对（P1-04(c)）：基线文件 vs 运行中宿主的 /routes 双向 diff
# 用法：.scriptscontract-check.ps1 -Baseline contracts/lobby-contract-baseline.txt -Base http://127.0.0.1:18080
param(
    [Parameter(Mandatory = $true)][string]$Baseline,
    [string]$Base = 'http://127.0.0.1:18080'
)
$ErrorActionPreference = 'Stop'

$expected = @()
foreach ($line in Get-Content $Baseline) {
    $t = $line.Trim()
    if ($t -and -not $t.StartsWith('#')) { $expected += $t }
}

$resp = Invoke-WebRequest -Uri "$Base/routes" -UseBasicParsing -TimeoutSec 10
$data = ($resp.Content | ConvertFrom-Json).data
$actual = @()
foreach ($prop in $data.PSObject.Properties) { $actual += $prop.Name }

$missing = @($expected | Where-Object { $actual -notcontains $_ })
$extra = @($actual | Where-Object { $expected -notcontains $_ })

Write-Host "基线 $($expected.Count) 条 / 实际 $($actual.Count) 条"
if ($missing.Count -gt 0) {
    Write-Host '--- 缺失（基线有、服务没有，必须修复） ---'
    $missing | ForEach-Object { Write-Host "  $_" }
}
if ($extra.Count -gt 0) {
    Write-Host '--- 多余（服务有、基线没有，宿主/其他插件路由正常，需人工确认） ---'
    $extra | ForEach-Object { Write-Host "  $_" }
}
if ($missing.Count -eq 0) {
    Write-Host '契约一致：基线全覆盖'
    exit 0
}
exit 1
