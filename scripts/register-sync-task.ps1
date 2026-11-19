# 注册 hermitix-htpc monorepo 每日同步计划任务（Windows 计划任务）
# 用法：powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts\register-sync-task.ps1
$ErrorActionPreference = 'Stop'
$taskName = 'Hermitix-Htpc-Sync'
$repo = Split-Path -Parent $PSScriptRoot
$script = Join-Path $PSScriptRoot 'sync-gitee.ps1'

Unregister-ScheduledTask -TaskName $taskName -Confirm:$false -ErrorAction SilentlyContinue
Unregister-ScheduledTask -TaskName 'Hermitix-Htpc-Server-Sync' -Confirm:$false -ErrorAction SilentlyContinue

$argument = '-NoProfile -ExecutionPolicy Bypass -File "' + $script + '"'
$action = New-ScheduledTaskAction -Execute 'C:\WINDOWS\System32\WindowsPowerShell\v1.0\powershell.exe' -Argument $argument -WorkingDirectory $repo
$trigger = New-ScheduledTaskTrigger -Daily -At '22:30'
$settings = New-ScheduledTaskSettingsSet -StartWhenAvailable -DontStopIfGoingOnBatteries -AllowStartIfOnBatteries
Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Settings $settings -Description 'hermitix-htpc monorepo daily sync to Gitee' -Force | Out-Null

$task = Get-ScheduledTask -TaskName $taskName
$info = Get-ScheduledTaskInfo -TaskName $taskName
"TaskName: $($task.TaskName)"
"State: $($task.State)"
"NextRunTime: $($info.NextRunTime)"
"Script: $script"
