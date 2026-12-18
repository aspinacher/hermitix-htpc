# deploy-files.ps1 - reusable deploy script (rule 14-b: idempotent/parameterized/self-check/logged)
# usage: .\deploy-files.ps1 -Plan <plan.json> [-Restart]
# plan.json = [{ src: localSrcAbs, dist: localDistAbs, remote: remoteAbs, serveUrl: optionalVerifyUrl }]
# flow per file: copy src->dist (byte check) then scp dist->remote (exit check); optional restart+health; optional serveUrl hash check
# any failure = exit 1 with failure list; all success = exit 0
[CmdletBinding()]
param(
  [Parameter(Mandatory=$true)][string]$Plan,
  [switch]$Restart,
  [string]$RemoteHost = 'root@10.110.120.10',
  [string]$Container = 'hermitix-htpc-latest',
  [string]$HealthUrl = 'http://127.0.0.1:18082/health'
)
$ErrorActionPreference = 'Stop'
$logPath = Join-Path (Split-Path $PSScriptRoot -Parent | Join-Path -ChildPath '.tmp') ('deploy-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '.log')
New-Item -ItemType Directory -Force -Path (Split-Path $logPath) | Out-Null
function Log($m) { $line = (Get-Date -Format 'HH:mm:ss') + ' ' + $m; Write-Output $line; Add-Content -Path $logPath -Value $line -Encoding UTF8 }
$entries = Get-Content $Plan -Raw -Encoding UTF8 | ConvertFrom-Json
$failures = @()
foreach ($e in $entries) {
  $name = Split-Path $e.remote -Leaf
  try {
    if (-not (Test-Path $e.src)) { throw ('src missing: ' + $e.src) }
    $srcLen = (Get-Item $e.src).Length
    $distDir = Split-Path $e.dist -Parent
    if (-not (Test-Path $distDir)) { New-Item -ItemType Directory -Force -Path $distDir | Out-Null }
    Copy-Item $e.src $e.dist -Force
    $distLen = (Get-Item $e.dist).Length
    if ($srcLen -ne $distLen) { throw ('dist byte mismatch src=' + $srcLen + ' dist=' + $distLen) }
    Log ('copy OK ' + $name + ' (' + $srcLen + 'B)')
    $null = scp -o StrictHostKeyChecking=accept-new $e.dist ($RemoteHost + ':' + $e.remote) 2>&1
    if ($LASTEXITCODE -ne 0) { throw ('scp failed exit=' + $LASTEXITCODE) }
    Log ('scp OK ' + $name)
  } catch { $failures += ($name + ': ' + $_.Exception.Message); Log ('FAIL ' + $name) }
}
if ($Restart -and $failures.Count -eq 0) {
  try {
    $remoteCmd = @'
docker restart __C__ >/dev/null && for i in $(seq 1 40); do code=$(curl -s -m 3 -o /dev/null -w "%{http_code}" __H__ || true); if [ "$code" = "200" ]; then echo HEALTH_OK; break; fi; sleep 3; done
'@
    $remoteCmd = $remoteCmd.Replace('__C__', $Container).Replace('__H__', $HealthUrl)
    $sshOut = ssh $RemoteHost $remoteCmd 2>&1
    Log ('restart/health: ' + (($sshOut | Out-String).Trim()))
    if (($sshOut | Out-String) -notmatch 'HEALTH_OK') { $failures += 'health not ok'; Log 'FAIL health' }
  } catch { $failures += 'restart error'; Log 'FAIL restart' }
}
foreach ($e in $entries) {
  if ($e.serveUrl -and $failures.Count -eq 0) {
    try {
      $tmp = Join-Path $env:TEMP ('srv-' + [System.IO.Path]::GetRandomFileName())
      $null = curl.exe -s $e.serveUrl -o $tmp
      $remoteHash = (Get-FileHash $tmp -Algorithm SHA256).Hash.ToLower()
      $localHash = (Get-FileHash $e.dist -Algorithm SHA256).Hash.ToLower()
      Remove-Item $tmp -Force -ErrorAction SilentlyContinue
      if ($remoteHash -ne $localHash) { $failures += ($e.serveUrl + ' serve hash mismatch'); Log ('FAIL serve ' + $e.serveUrl) } else { Log ('serve hash OK ' + $e.serveUrl) }
    } catch { $failures += ('serve error ' + $e.serveUrl); Log ('FAIL serve') }
  }
}
if ($failures.Count -gt 0) { Log ('DEPLOY FAILED: ' + ($failures -join '; ')); exit 1 }
Log 'DEPLOY_ALL_OK'; exit 0