# hermitix-lobby 全量测试脚本（E10-T01）
Write-Output "=== hermitix-lobby Test Suite ==="
$ErrorActionPreference = "Continue"
$env:Path = "D:\tools\msys64\ucrt64\bin;$env:USERPROFILE\.cargo\bin;$env:Path"
$env:Path = [System.Environment]::GetEnvironmentVariable("Path","Machine") + ";" + [System.Environment]::GetEnvironmentVariable("Path","User")

Write-Output "--- Rust Tests ---"
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test --workspace 2>&1 | Out-File "$env:TEMP\e10-rust.txt" -Encoding utf8
$rustExit = $LASTEXITCODE
Get-Content "$env:TEMP\e10-rust.txt" | Select-String -SimpleMatch "test result" | ForEach-Object { Write-Output $_.Line }
Write-Output "Rust tests exit: $rustExit"

Write-Output "--- Java Tests ---"
$javaBin = (Get-Command java -ErrorAction SilentlyContinue).Source
$env:JAVA_HOME = Split-Path (Split-Path $javaBin)
Push-Location "server"
& "$env:USERPROFILE\.hermit-tools\apache-maven-3.9.9\bin\mvn.cmd" -B test 2>&1 | Out-File "$env:TEMP\e10-java.txt" -Encoding utf8
$javaExit = $LASTEXITCODE
Get-Content "$env:TEMP\e10-java.txt" | Select-String -SimpleMatch "Tests run:" | ForEach-Object { Write-Output $_.Line }
Write-Output "Java tests exit: $javaExit"
Pop-Location

Write-Output "=== Summary ==="
$total = 0
Get-Content "$env:TEMP\e10-rust.txt" | Select-String -SimpleMatch "test result" | ForEach-Object {
    if ($_ -match "(\d+) passed") { $total += [int]$matches[1] }
}
Write-Output "Rust tests passed: $total"
Write-Output "=== Done ==="