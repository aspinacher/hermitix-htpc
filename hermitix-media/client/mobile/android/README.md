# Hermit Media 手机端（Android）

手机扫码配对客户端：扫描电视/电脑端二维码（内容 `hermitix://pair/{id}`）或手输配对码，
调 `POST /api/auth/pair/{id}/bind` 换 7 天 access_token，加密落盘（EncryptedSharedPreferences）
后直接浏览媒体库。

## 构建（无 wrapper，本机 Gradle 8.7 + JDK 21）

    $env:JAVA_HOME = 'C:/Program Files/Microsoft/jdk-21.0.13.21-hotspot'
    $env:ANDROID_HOME = 'D:/SoftWare/Android/Sdk'
    $env:ANDROID_SDK_ROOT = 'D:/SoftWare/Android/Sdk'
    Set-Location client/mobile/android
    & 'D:/SoftWare/gradle-8.7/bin/gradle.bat' --no-daemon :app:assembleDebug --console=plain

产物：app/build/outputs/apk/debug/app-debug.apk

## 已验证（2026-11-18，AVD poca 模拟器）

- 服务器地址 + 手输配对码 → 健康探测 → bind → token 加密存储 → 媒体库列表显示真实条目
- 绑定失败（不可达/过期/超限）均显示可读错误文案
- 相机扫码依赖 journeyapps zxing-android-embedded，模拟器无相机场景用手输兜底；真机扫码待验

## 已知边界

- 服务器地址默认占位 192.168.1.10:18080，需按部署环境手填（NSD 自动发现待接）
- 播放页未做（后续）：条目播放走 `/api/media/{id}/play` 预签名直链
