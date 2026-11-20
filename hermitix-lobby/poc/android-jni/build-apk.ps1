# PoC-A v2：真实 hermit-core → APK（Rust workspace 成员交叉编译）
$ErrorActionPreference = "Continue"
$Here = $PSScriptRoot
$Sdk = $env:ANDROID_HOME; if (-not $Sdk) { $Sdk = "D:\SoftWare\Android\Sdk" }
$Bt = Join-Path $Sdk "build-tools\34.0.0"
$Aj = Join-Path $Sdk "platforms\android-34\android.jar"
$So = "D:\workspace\hermitix-lobby\target\aarch64-linux-android\release\libpoc_android_jni.so"
$Out = Join-Path $Here "out"
New-Item -ItemType Directory -Force -Path $Out | Out-Null
# 1) workspace 内交叉编译（cargo 从仓库根解析 workspace）
Push-Location (Split-Path -Parent $Here)
cargo build --release --target aarch64-linux-android -p poc-android-jni
if ($LASTEXITCODE -ne 0) { Pop-Location; throw "cargo build failed" }
Pop-Location
# 2) aapt2 + javac + d8
& (Join-Path $Bt "aapt2.exe") link --manifest (Join-Path $Here "apk\AndroidManifest.xml") -I $Aj --min-sdk-version 24 --target-sdk-version 34 --java (Join-Path $Out "gen") -o (Join-Path $Out "base.apk")
if ($LASTEXITCODE -ne 0) { throw "aapt2 failed" }
Remove-Item (Join-Path $Out "classes") -Recurse -Force -ErrorAction SilentlyContinue # d8 防陈旧 class 残留（$1$1 NPE）
New-Item -ItemType Directory -Force -Path (Join-Path $Out "classes") | Out-Null
javac --release 11 -cp $Aj -d (Join-Path $Out "classes") (Join-Path $Here "apk\java\com\bb_docs\poca\MainActivity.java")
if ($LASTEXITCODE -ne 0) { throw "javac failed" }
& (Join-Path $Bt "d8.bat") --release --min-api 24 --lib $Aj --output $Out (Get-ChildItem (Join-Path $Out "classes") -Recurse -Filter "*.class" | ForEach-Object { $_.FullName })
if ($LASTEXITCODE -ne 0) { throw "d8 failed" }
# 3) 注入
$stage = Join-Path $Out "stage"
New-Item -ItemType Directory -Force -Path (Join-Path $stage "lib\arm64-v8a") | Out-Null
Copy-Item (Join-Path $Out "classes.dex") (Join-Path $stage "classes.dex") -Force
Copy-Item $So (Join-Path $stage "lib\arm64-v8a\") -Force
Push-Location $stage; jar -uf0 (Join-Path $Out "base.apk") . 2>&1 | Out-Null; Pop-Location
# 4) 对齐 + 签名
& (Join-Path $Bt "zipalign.exe") -f -p 4 (Join-Path $Out "base.apk") (Join-Path $Out "aligned.apk")
$ks = Join-Path $Out "debug.keystore"
if (-not (Test-Path $ks)) { keytool -genkeypair -keystore $ks -storepass poca123 -keypass poca123 -alias poca -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=PoC-A" 2>&1 | Out-Null }
& (Join-Path $Bt "apksigner.bat") sign --ks $ks --ks-pass pass:poca123 --key-pass pass:poca123 --out (Join-Path $Out "poc-a.apk") (Join-Path $Out "aligned.apk")
& (Join-Path $Bt "apksigner.bat") verify (Join-Path $Out "poc-a.apk")
Write-Host ("APK ready: " + (Join-Path $Out "poc-a.apk"))