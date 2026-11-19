# 接口核对.ps1 — 核对 HttpRouter 实际注册的端点与接口文档清单是否一致
#
# 双向比对：代码有文档无（缺失）、文档有代码无（幽灵）。
# 覆盖两种文档书写格式：Markdown 表格 | METHOD | /api/... |，以及 ### METHOD /path 小节标题。
#
# 用法： & 部署脚本/接口核对.ps1
# 退出码：0 = 一致；1 = 存在不一致；2 = 找不到源文件

param(
    [string]$Root = (Split-Path -Parent $PSScriptRoot)
)

$ErrorActionPreference = 'Stop'
$router = Join-Path $Root 'server/src/main/java/com/bb_docs/hermitix/media/net/HttpRouter.java'
$docs = @(
    (Join-Path $Root '媒体文档/接口规范/接口清单.md'),
    (Join-Path $Root '媒体文档/接口规范/接口规范.md')
)

if (-not (Test-Path $router)) { Write-Error ('找不到 HttpRouter: ' + $router); exit 2 }
$src = Get-Content -Raw -Encoding UTF8 $router

function Normalize-Path([string]$p) { return ($p -replace '\{[^}]+\}', '{id}') }

$code = New-Object System.Collections.Generic.HashSet[string]
foreach ($m in [regex]::Matches($src, 'match\("(api/[^"]+)"\s*,\s*segs\)')) {
    [void]$code.Add((Normalize-Path ('/' + $m.Groups[1].Value)))
}
$chainRe = 'segs\.length\s*==\s*(\d+)\s*&&\s*"api"\.equals\(segs\[0\]\)((?:\s*&&\s*"[^"]+"\.equals\(segs\[\d\]\))+)'
foreach ($m in [regex]::Matches($src, $chainRe)) {
    $parts = @()
    foreach ($pm in [regex]::Matches($m.Groups[2].Value, '"([^"]+)"\.equals\(segs\[(\d)\]\)')) {
        $parts += [pscustomobject]@{ Lit = $pm.Groups[1].Value; Idx = [int]$pm.Groups[2].Value }
    }
    $path = '/api/' + (($parts | Sort-Object Idx | ForEach-Object { $_.Lit }) -join '/')
    [void]$code.Add((Normalize-Path $path))
}

Write-Output ('代码侧端点路径数: ' + $code.Count)
$fail = 0

foreach ($d in $docs) {
    if (-not (Test-Path $d)) { Write-Warning ('缺少文档: ' + $d); $fail++; continue }
    $txt = Get-Content -Raw -Encoding UTF8 $d
    $paths = New-Object System.Collections.Generic.HashSet[string]
    foreach ($m in [regex]::Matches($txt, '\|\s*(GET|POST|PUT|DELETE|HEAD)\s*\|\s*(/api/[^\s|]+)\s*\|')) {
        [void]$paths.Add((Normalize-Path $m.Groups[2].Value))
    }
    foreach ($m in [regex]::Matches($txt, '(?m)^#{2,3}\s+(GET|POST|PUT|DELETE|HEAD)\s+(/\S+)')) {
        $p = $m.Groups[2].Value
        if ($p -notlike '/api*') { $p = '/api' + $p }
        [void]$paths.Add((Normalize-Path $p))
    }
    $missing = @($code | Where-Object { -not $paths.Contains($_) } | Sort-Object)
    $ghosts = @($paths | Where-Object { -not $code.Contains($_) } | Sort-Object)
    $name = Split-Path -Leaf $d
    Write-Output ('[' + $name + '] 文档路径 ' + $paths.Count + ' / 缺失 ' + $missing.Count + ' / 幽灵 ' + $ghosts.Count)
    if ($missing.Count -gt 0) { Write-Output ('  缺失(代码有、文档无): ' + ($missing -join ', ')); $fail++ }
    if ($ghosts.Count -gt 0) { Write-Output ('  幽灵(文档有、代码无): ' + ($ghosts -join ', ')); $fail++ }
}

if ($fail -gt 0) { Write-Output '接口核对：不一致'; exit 1 }
Write-Output '接口核对：一致'
exit 0
