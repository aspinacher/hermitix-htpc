# ============================================================
#  hermitix-lobby 一键部署安装脚本 v0.1.5
#  用法: powershell -ExecutionPolicy Bypass -File install.ps1
#  可选: -action install|start|stop|status|uninstall
# ============================================================
param(
    [string]$action = "install",
    [string]$serverPort = "8082"
)
$ErrorActionPreference = "Continue"
$ROOT = $PSScriptRoot

function Write-Step($msg) { Write-Host "\n[>>] $msg" -ForegroundColor Cyan }
function Write-OK($msg)   { Write-Host "  [OK] $msg" -ForegroundColor Green }
function Write-Fail($msg) { Write-Host "  [!!] $msg" -ForegroundColor Red }
function Write-Info($msg) { Write-Host "  [i] $msg" -ForegroundColor Yellow }

function Check-Docker {
    Write-Step "检查 Docker"
    try {
        $v = docker version --format "{{.Server.Version}}" 2>$null
        if ($v) { Write-OK "Docker $v 运行中"; return $true }
    } catch {}
    Write-Fail "Docker 未运行或未安装"
    Write-Info "请安装 Docker Desktop: https://www.docker.com/products/docker-desktop"
    return $false
}

function Start-Services {
    Write-Step "启动 Docker 服务 (MySQL + Server)"
    Push-Location "$ROOT\deploy"
    docker compose down 2>$null | Out-Null
    docker compose up -d --build 2>&1 | ForEach-Object { Write-Host "  $_" }
    $exit = $LASTEXITCODE
    Pop-Location
    if ($exit -ne 0) { Write-Fail "Docker Compose 启动失败"; return $false }
    Write-Step "等待服务端就绪"
    $ok = $false
    foreach ($i in 1..30) {
        Start-Sleep -Seconds 2
        try {
            $r = Invoke-WebRequest -Uri "http://localhost:${serverPort}/healthz" -TimeoutSec 3 -UseBasicParsing
            if ($r.StatusCode -eq 200) { $ok = $true; break }
        } catch {}
    }
    if ($ok) { Write-OK "服务端就绪 (http://localhost:$serverPort)" }
    else { Write-Fail "服务端启动超时（查看日志: docker logs hermitix-lobby-server）" }
    return $ok
}

function Show-Status {
    Write-Step "服务状态"
    docker ps --filter name=hermitix-lobby --format "table {{.Names}}\t{{.Status}}\t{{.Ports}}"
    try {
        $r = Invoke-WebRequest -Uri "http://localhost:${serverPort}/healthz" -TimeoutSec 5 -UseBasicParsing
        Write-OK "服务端: $($r.Content)"
    } catch { Write-Fail "服务端不可达" }
}

switch ($action) {
    "install" {
        Write-Host ""
        Write-Host "========================================" -ForegroundColor Magenta
        Write-Host "   hermitix-lobby 一键部署 v0.1.5" -ForegroundColor Magenta
        Write-Host "========================================" -ForegroundColor Magenta
        if (-not (Check-Docker)) { exit 1 }
        if (-not (Start-Services)) { exit 1 }
        Write-Host ""
        Write-Host "========================================" -ForegroundColor Green
        Write-Host "   部署完成！" -ForegroundColor Green
        Write-Host "========================================" -ForegroundColor Green
        Write-Host "服务端: http://localhost:$serverPort" -ForegroundColor Cyan
        Write-Host "API 文档: http://localhost:$serverPort/v3/api-docs" -ForegroundColor Cyan
        Write-Host "桌面客户端: 双击 client\hermitix-lobby.bat" -ForegroundColor Cyan
        Write-Host ""
    }
    "start"    { Check-Docker; Start-Services }
    "stop"     { Write-Step "停止服务"; Push-Location "$ROOT\deploy"; docker compose down 2>$null | Out-Null; Pop-Location; Write-OK "已停止" }
    "status"   { Show-Status }
    "uninstall"{ Write-Step "卸载"; Push-Location "$ROOT\deploy"; docker compose down -v 2>$null | Out-Null; Pop-Location; Write-OK "已卸载（含数据卷）" }
    default    { Write-Host "用法: install.ps1 -action install|start|stop|status|uninstall" }
}