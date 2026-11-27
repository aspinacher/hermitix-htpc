# 构建 server jar 并打包 Docker 镜像
param([string]$action = "jar")
$mvn = "$env:USERPROFILE\.hermit-tools\apache-maven-3.9.9\bin\mvn.cmd"
if (-not (Test-Path $mvn)) { $mvn = "mvn" }
$env:Path = [System.Environment]::GetEnvironmentVariable('Path','Machine') + ';' + [System.Environment]::GetEnvironmentVariable('Path','User'); 
$javaBin = (Get-Command java).Source; $env:JAVA_HOME = Split-Path (Split-Path $javaBin)
switch ($action) {
  "jar"   { & $mvn -B -q package -DskipTests --file "$PSScriptRoot\..\server\pom.xml" }
  "image" { & $mvn -B -q package -DskipTests --file "$PSScriptRoot\..\server\pom.xml"; 
             docker build -t hermitix-lobby-server:dev "$PSScriptRoot\..\server" }
}
