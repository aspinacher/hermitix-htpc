# 内存守护.ps1 — Hermit Media 内存守护
#
# 目的：任何 JVM / 容器启动前先做内存预算。
#       内存不足时【先做别的工作或优雅跳过】，绝不让 JVM 因堆过小而致命崩溃。
#
# 用法（点源加载，不要直接执行）：
#   . (Join-Path $PSScriptRoot '内存守护.ps1')
#
# 自检：
#   & 部署脚本/内存守护.ps1 -SelfTest
#
# 设计依据：媒体文档/任务规划/崩溃治理.md

param([switch]$SelfTest)

$script:MemGuard = @{
    ReserveMB      = 1024   # 给 OS 与其他进程保留
    SafetyRatio    = 1.6    # JVM 实际占用约为堆的 1.6 倍（元空间/线程栈/直接内存）
    MinHeapMB      = 256    # 全局硬下限：实测 128m 会让 JDK 25 致命崩溃
    ToolMinHeapMB  = 512    # source-launcher 工具类（DbCheck/SeedTestObject）下限
    ServerMinHeapMB = 256   # 打包 jar 服务端下限（E2E 实测 256m 可用）
    CeilingMB      = 2048   # 堆封顶：机器空闲也不发放超大堆，避免争抢内存
    PollSec        = 5      # 等待内存释放的轮询间隔
    StepMB         = 64     # 堆对齐粒度
}

function Get-MemInfo {
    $os = Get-CimInstance Win32_OperatingSystem
    [pscustomobject]@{
        TotalMB = [int]([double]$os.TotalVisibleMemorySize / 1024)
        FreeMB  = [int]([double]$os.FreePhysicalMemory / 1024)
    }
}

function Get-FreeMemMB { (Get-MemInfo).FreeMB }

function Get-MemGuardConfig { $script:MemGuard }

function Test-MemBudget {
    param([int]$NeedMB, [int]$ReserveMB = $script:MemGuard.ReserveMB)
    if ($NeedMB -le 0) { return $true }
    return ((Get-FreeMemMB) -ge ($NeedMB + $ReserveMB))
}

function Resolve-HeapMB {
    param(
        [int]$Desired = 512,
        [int]$Min = $script:MemGuard.MinHeapMB,
        [int]$ReserveMB = $script:MemGuard.ReserveMB
    )
    $budget = (Get-FreeMemMB) - $ReserveMB
    if ($budget -lt $Min) { return 0 }
    $heap = [Math]::Min($Desired, [int]($budget / $script:MemGuard.SafetyRatio))
    if ($heap -gt $script:MemGuard.CeilingMB) { $heap = $script:MemGuard.CeilingMB }
    if ($heap -lt $Min) { return 0 }
    return [int]([Math]::Floor($heap / $script:MemGuard.StepMB) * $script:MemGuard.StepMB)
}

function Wait-MemBudget {
    param([int]$NeedMB, [int]$TimeoutSec = 30)
    if (Test-MemBudget -NeedMB $NeedMB) { return $true }
    if ($TimeoutSec -le 0) { return $false }
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds $script:MemGuard.PollSec
        if (Test-MemBudget -NeedMB $NeedMB) { return $true }
    }
    return $false
}

# ---- 跳过语义：以 MEMSKIP: 前缀标记，供 Step 汇总区分 FAIL ----

function New-MemSkipError {
    param([string]$Reason)
    return (New-Object System.InvalidOperationException ("MEMSKIP: " + $Reason))
}

function Test-MemSkipError {
    param($ErrorRecord)
    if (-not $ErrorRecord -or -not $ErrorRecord.Exception) { return $false }
    return ($ErrorRecord.Exception.Message -like 'MEMSKIP:*')
}

# ---- 崩溃日志落点：绝不允许落到仓库根目录 ----

function Get-CrashLogDir {
    param([string]$Root)
    $d = Join-Path (Join-Path $Root 'server/target') 'crash'
    if (-not (Test-Path $d)) { New-Item -ItemType Directory -Force -Path $d | Out-Null }
    return $d
}

# ---- 受护 JVM 启动 ----
# 内存不足时：有界等待 -> 仍不足则抛 MEMSKIP（AllowSkip）或普通异常。
# 绝不把 -Xmx 设成低于运行时下限，避免 JVM 致命崩溃。
function Invoke-JavaGuarded {
    param(
        [Parameter(Mandatory)][string]$JavaExe,
        [Parameter(Mandatory)][string[]]$JavaArgs,
        [int]$HeapMB = 512,
        [int]$MinHeapMB = $script:MemGuard.MinHeapMB,
        [string]$CrashLogDir,
        [string]$StdErrFile,
        [string]$Label = 'java',
        [int]$MemTimeoutSec = 0,
        [switch]$AllowSkip,
        [switch]$HeapDumpOnOom
    )

    if ($MemTimeoutSec -gt 0 -and -not (Test-MemBudget -NeedMB $HeapMB)) {
        Write-Host ("  [内存守护] " + $Label + " 等待内存释放（上限 " + $MemTimeoutSec + "s）...") -ForegroundColor DarkYellow
        [void](Wait-MemBudget -NeedMB $HeapMB -TimeoutSec $MemTimeoutSec)
    }

    $heap = Resolve-HeapMB -Desired $HeapMB -Min $MinHeapMB
    if ($heap -le 0) {
        $free = Get-FreeMemMB
        $reason = $Label + " 需要堆 " + $HeapMB + "MB，当前可用 " + $free + "MB（保留 " + $script:MemGuard.ReserveMB + "MB）不足，按策略跳过该步骤并继续其他工作"
        Write-Warning ("[内存守护] " + $reason)
        if ($AllowSkip) { throw (New-MemSkipError $reason) }
        throw $reason
    }
    if ($heap -lt $HeapMB) {
        Write-Warning ("[内存守护] " + $Label + " 堆由 " + $HeapMB + "MB 下调至 " + $heap + "MB（可用内存偏紧）")
    }

    $argList = @("-Xmx" + $heap + "m")
    if ($CrashLogDir) {
        $argList += "-XX:ErrorFile=" + $CrashLogDir + "\hs_err_pid%p.log"
        if ($HeapDumpOnOom) {
            $argList += '-XX:+HeapDumpOnOutOfMemoryError'
            $argList += "-XX:HeapDumpPath=" + $CrashLogDir
        }
    }
    $argList += $JavaArgs

    if ($StdErrFile) {
        $out = & $JavaExe @argList 2>$StdErrFile
        $code = $LASTEXITCODE
    } else {
        $out = & $JavaExe @argList 2>&1
        $code = $LASTEXITCODE
    }

    return [pscustomobject]@{
        ExitCode = $code
        Output   = (($out | Out-String).Trim())
        HeapMB   = $heap
        Skipped  = $false
    }
}

function Show-MemGuardStatus {
    $m = Get-MemInfo
    $h512 = Resolve-HeapMB -Desired 512
    $h256 = Resolve-HeapMB -Desired 256
    Write-Host '===== 内存守护自检 =====' -ForegroundColor Cyan
    Write-Host ("总内存    : " + $m.TotalMB + " MB")
    Write-Host ("可用内存  : " + $m.FreeMB + " MB")
    Write-Host ("保留阈值  : " + $script:MemGuard.ReserveMB + " MB")
    Write-Host ("堆下限    : " + $script:MemGuard.MinHeapMB + " MB")
    Write-Host ("请求512MB -> 实际堆 " + $h512 + " MB")
    Write-Host ("请求256MB -> 实际堆 " + $h256 + " MB")
    Write-Host ("可负担  1024MB : " + (Test-MemBudget -NeedMB 1024))
    Write-Host ("可负担 99999MB : " + (Test-MemBudget -NeedMB 99999))
    Write-Host '========================' -ForegroundColor Cyan
}

if ($SelfTest) {
    Show-MemGuardStatus
    exit 0
}
