# 导出 OpenAPI 契约基线到 contracts/openapi.json
$mvn = "$env:USERPROFILE\.hermit-tools\apache-maven-3.9.9\bin\mvn.cmd"
if (-not (Test-Path $mvn)) { $mvn = "mvn" }
& $mvn -B -q test "-Dtest=ContractBaselineTests" "-Dcontract.update=true" "-DfailIfNoTests=false" --file "$PSScriptRoot\..\server\pom.xml"
Write-Output 'contract baseline exported -> contracts/openapi.json'
