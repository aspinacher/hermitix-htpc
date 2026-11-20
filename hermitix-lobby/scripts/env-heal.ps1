# hermitix-lobby 环境自愈：确保 Docker 就绪 + 栈健康 + 输出账号清单
# 用法: powershell -ExecutionPolicy Bypass -File scripts/env-heal.ps1
$ErrorActionPreference = "Continue"
$Root = Split-Path -Parent $PSScriptRoot

# 1) Docker daemon 就绪（崩了自动拉起，最多等 8 分钟）
$v = docker version --format "{{.Server.Version}}" 2>$null
if (-not $v) {
    $dd = @("C:\Program Files\Docker\Docker\Docker Desktop.exe", "D:\Program Files\Docker\Docker\Docker Desktop.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
    if ($dd) { Start-Process $dd }
    for ($i = 1; $i -le 48; $i++) {
        Start-Sleep -Seconds 10
        $v = docker version --format "{{.Server.Version}}" 2>$null
        if ($v) { Write-Host ("docker ready (waited " + ($i*10) + "s)") ; break }
    }
    if (-not $v) { Write-Host "docker still down" -ForegroundColor Red; exit 1 }
} else { Write-Host ("docker up " + $v) }

# 2) 栈健康（healthz 不通就 up -d）
$h = $null
try { $h = Invoke-WebRequest -Uri "http://localhost:8082/healthz" -TimeoutSec 4 -UseBasicParsing } catch {}
if (-not $h) {
    Push-Location (Join-Path $Root "deploy")
    docker compose up -d 2>&1 | Out-Null
    Pop-Location
    for ($i = 1; $i -le 15; $i++) {
        Start-Sleep -Seconds 3
        try { $h = Invoke-WebRequest -Uri "http://localhost:8082/healthz" -TimeoutSec 4 -UseBasicParsing; if ($h) { break } } catch {}
    }
}
if ($h) { Write-Host ("server: " + $h.Content) } else { Write-Host "server UNREACHABLE" -ForegroundColor Red }

# 3) 账号清单（结果落盘 UTF-8，供无 shell 环境读取）
docker exec hermitix-lobby-mysql mysql --batch -uroot -proot hermit -e "SELECT email, role FROM users ORDER BY created_at" 2>&1 |
    Out-File (Join-Path $env:TEMP "hl-users.txt") -Encoding utf8
Write-Host "users list written to %TEMP%\hl-users.txt"