# verify-local.ps1 - local verification chain (no dev01 needed), promoted per the
# "repeatable verification must be promoted" discipline (round 138).
# Chains: cargo fmt/clippy/conflicts -> web-console maven test -> render-harness (both pages).
# The live gates (console-smoke.ps1 / gate3.sh) stay separate because they need a running server.
#
# Usage (from hermitix-htpc-server/):
#   ./scripts/verify-local.ps1 [-JavaHome <jdk>] [-Maven <mvn.cmd>]
# Exit: 0 = whole chain green, 1 = any step failed (first failing step is reported).
param(
    [string]$JavaHome = 'D:\SoftWare\jdk\jdk-25.0.5.1+2',
    [string]$Maven = 'D:\WorkSpace\apache-maven-3.9.9\bin\mvn.cmd'
)
$ErrorActionPreference = 'Stop'
$failed = @()
function Step($name, [scriptblock]$body) {
    Write-Host "=== $name ==="
    # build.ps1 lesson: native command (mvn/node/cargo) stderr WARNINGs are treated as
    # NativeCommandError by PS -> pass/fail is decided by EXIT CODE ONLY; the Continue
    # preference applies inside this step only, real throws (e.g. Test-Path) still reach catch.
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & $body
        $code = $LASTEXITCODE
        if ($code -ne 0) { $script:failed += $name; Write-Host ("STEP_FAIL " + $name + " (exit " + $code + ")") }
    } catch {
        Write-Host ("ERROR " + $name + ": " + $_.Exception.Message)
        $script:failed += $name
    } finally {
        $ErrorActionPreference = $prev
    }
}

# scripts/ -> hermitix-htpc-server/ -> repo root -> hermitix-htpc (Rust workspace sibling).
$repoRoot = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$rustDir = Join-Path $repoRoot 'hermitix-htpc'

Step "cargo fmt --check" {
    Push-Location $rustDir
    try { cargo fmt --all -- --check } finally { Pop-Location }
}
Step "cargo clippy -D warnings" {
    Push-Location $rustDir
    try { cargo clippy --workspace --all-targets -- -D warnings } finally { Pop-Location }
}
Step "cargo xtask conflicts" {
    Push-Location $rustDir
    try { cargo xtask conflicts } finally { Pop-Location }
}
Step "cargo xtask test --skip-gated (no-ignored-test guard)" {
    Push-Location $rustDir
    try { cargo xtask test --skip-gated } finally { Pop-Location }
}
Step "web-console maven test" {
    if (-not (Test-Path $Maven)) { throw "Maven not found: $Maven" }
    & $Maven -B -pl plugins/web-console -am test
}
Step "render-harness console" { node (Join-Path $PSScriptRoot 'render-harness.js') console }
Step "render-harness media" { node (Join-Path $PSScriptRoot 'render-harness.js') media }

if ($failed.Count -gt 0) {
    Write-Host ("VERIFY_LOCAL_FAIL: " + ($failed -join ', '))
    exit 1
}
Write-Host "VERIFY_LOCAL_OK (fmt+clippy+conflicts+skip-gated+console-tests+harness-console+harness-media)"
exit 0
