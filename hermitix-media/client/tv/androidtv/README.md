# Hermit Media Android TV 客户端

Kotlin + Jetpack Compose + Media3 ExoPlayer + 系统 NsdManager（零第三方 mDNS 库）。

## 功能（与服务端 M1-M5 对齐）
- mDNS 自动发现服务端（`_hermitix-media._tcp.`，手动输入地址兜底）
- 扫码配对登录：TV 屏幕展示配对码，手机 App / Web 播放页绑定，60 秒轮询
- 媒体库列表 + 分类筛选（树形分类前 6 个快捷按钮）
- ExoPlayer 播放预签名直链；**直链失败自动回落服务端 Range 代理**（相对路径由 `proxyUrlOf` 拼基址并附带 token）；**仍失败按 1s/2s/4s 指数退避重试**（最多 3 次）并提示缓冲状态
- 退出播放自动上报续播位置（`POST /api/playback/record`）

## 构建与运行

需要 Android SDK（AGP 8.5.2 / Kotlin 2.0.20 / compileSdk 35 / minSdk 23），**Gradle 8.7+**（AGP 8.5.2 要求），JDK 17 或 21。

### 本机已验证的构建方式（2026-11-17，BUILD SUCCESSFUL in 18s，0 error）

```powershell
# 1) 装齐 SDK：platform 35 + build-tools 35（本机 sdkmanager 在 cmdline-tools\latest）
& "D:\SoftWare\Android\Sdk\cmdline-tools\latest\bin\sdkmanager.bat" --sdk_root="D:\SoftWare\Android\Sdk" "platforms;android-35" "build-tools;35.0.0"

# 2) Gradle 8.7（services.gradle.org 在本机不可达，用腾讯镜像）
Invoke-WebRequest 'https://mirrors.cloud.tencent.com/gradle/gradle-8.7-bin.zip' -OutFile D:\SoftWare\gradle-8.7-bin.zip
Expand-Archive D:\SoftWare\gradle-8.7-bin.zip -DestinationPath D:\SoftWare\

# 3) 用 JDK 21 构建 —— Gradle 8.7 不支持 JDK 25，勿用项目默认的 JDK25
$env:JAVA_HOME='C:\Program Files\Microsoft\jdk-21.0.13.21-hotspot'
$env:ANDROID_HOME='D:\SoftWare\Android\Sdk'
cd client\tv\androidtv
& 'D:\SoftWare\gradle-8.7\bin\gradle.bat' --no-daemon :app:compileDebugKotlin --console=plain
```

- `--no-daemon` 避免留下 2 GB 的常驻 Gradle 守护进程（`gradle.properties` 里 `org.gradle.jvmargs=-Xmx2048m`）。
- 仓库**不提交 Gradle wrapper**（`gradlew`/`gradlew.bat` 在 `.gitignore` 中），故需自备 Gradle；也可直接用 Android Studio 打开。
- 出 APK：把上面的 `:app:compileDebugKotlin` 换成 `:app:assembleDebug`，产物在 `app/build/outputs/apk/debug/app-debug.apk`。
- AGP 8.5.2 对 compileSdk 35 会打一条「tested up to compileSdk = 34」的警告，属预期，不影响构建。

```bash
adb install app/build/outputs/apk/debug/app-debug.apk
```

### 运行验证（2026-11-17 已完成到「安装 + 启动 + 界面渲染」）

用本机已存在的 AVD `poca`（Android 14 / API 34，google_apis x86_64）在**无窗口**模式下实跑：

```powershell
$adb = 'D:\SoftWare\Android\Sdk\platform-tools\adb.exe'
& 'D:\SoftWare\Android\Sdk\emulator\emulator.exe' -avd poca -no-window -no-audio -no-boot-anim `
    -no-snapshot-load -no-snapshot-save -gpu swiftshader_indirect   # 约 25s 完成启动
& $adb install -r app\build\outputs\apk\debug\app-debug.apk      # Success
& $adb shell am start -n 'com.bb_docs.hermitix.media.tv/.MainActivity'
& $adb shell pidof com.bb_docs.hermitix.media.tv                  # 进程存活
& $adb logcat -d | Select-String 'FATAL EXCEPTION|AndroidRuntime' # 无命中
& $adb shell screencap -p /sdcard/tv-screen.png
& $adb pull /sdcard/tv-screen.png build\tv-screen.png
& $adb emu kill
```

实测结果：

| 检查项 | 结果 |
|--------|------|
| APK 构建（`:app:assembleDebug`） | BUILD SUCCESSFUL，产物 **12.17 MB** |
| 安装 | `adb install -r` → **Success** |
| 启动 | 进程存活（`pidof` 有返回）；**无 FATAL EXCEPTION、无 ANR** |
| 界面渲染 | 截图确认显示「Hermit Media TV」标题、状态「正在通过 mDNS 发现服务端…」、手动地址输入框与「连接」按钮 |
| 截图 | `build/tv-screen.png`（该目录被 .gitignore 忽略，仅供本地查证） |

> **播放路径已在真实运行时验证（2026-11-17，见下节）**：直链失败会回落 `proxy_url` 并 1s/2s/4s 退避重试，终态显示「播放失败（已重试并回落）：…」。

### 端到端联调（2026-11-17，模拟器 + 真实服务端）

把 App 接到真实服务端跑通全流程，**仅真机运行才能暴露的两个缺陷已被发现并修复**：

| 缺陷 | 现象 | 修复 |
|------|------|------|
| **明文 HTTP 被系统拦截**（阻塞级） | 界面提示 `CLEARTEXT communication to 10.0.2.2 not permitted by network security policy`，**任何 API 都调不通** | 新增 `app/src/main/res/xml/network_security_config.xml`（`cleartextTrafficPermitted="true"`）并在 manifest 的 `<application>` 引用。本项目服务端为内网明文服务（无 TLS），而 Android 9+ 默认禁止明文；网络安全配置按域名匹配、无法表达网段，NAS 地址又由用户自填，故只能整体放行（文件内有注释与「日后支持 TLS 应收回」的说明） |
| **播放失败对用户不可见**（体验级） | 播放器界面永远停在「网络缓冲不足，缓冲中…」，看不到失败原因 | 终态分支只调 `onError` 会更新**父级** status（渲染在发现页），播放器用的是自己的局部 status —— 已改为同时更新本屏 status |

跑通链路（AVD `poca` / Android 14 / API 34，服务端填 `10.0.2.2:18080`）：

1. 手动输入地址 → 「已连接 http://10.0.2.2:18080，发起扫码配对…」
2. 服务端 Redis 出现 `pair:<id>`；外部调 `POST /api/auth/pair/{id}/bind` → **200** 并签发 7 天 token
3. App 轮询拿到 token → 「登录成功」→ 进入媒体库
4. 媒体库显示「**媒体库（5）**」、分类按钮（全部/电影/电视剧/动漫/纪录片）与 5 个真实条目
5. 点条目 → 进入播放器 → ExoPlayer **成功拉流**（字节取到了）但占位对象不是真视频，抛 `UnrecognizedInputFormatException`
6. 显示「网络缓冲不足，缓冲中…」→ 回落代理并 1s/2s/4s 重试 → 终态「**播放失败（已重试并回落）：Source error**」；**进程存活、无 FATAL/ANR**

> ⚠️ 本次触发回落与重试的是**解码失败**（测试素材是占位字节，非真实视频），不是网络中断；「直链失效 → 回落代理」的分支确实被走到（`fellBack` 置位并改用 `proxy_url`），但真实的直链过期/网络不可达场景尚未构造。**真实视频播放未验证**——本机无 ffmpeg，也无可用视频素材。

> 地址输入不做规范化：`connect(base)` 直接把它交给 OkHttp，因此**必须带 `http://` 前缀**；只输 `host:port` 会因缺少 scheme 失败。

## 已知限制（待后续迭代）
1. ~~直链过期/不可达时未自动切换 `proxy_url?token=` 代理；ExoPlayer 错误监听 + 重试逻辑待补~~ **已实现且已编译验证**：`MainActivity` 监听 `onPlayerError`，直链失败回落 `proxy_url`（仅一次、自动附 token），仍失败则指数退避重试 1s/2s/4s（最多 3 次），缓冲不足时提示状态。2026-11-17 `:app:compileDebugKotlin` BUILD SUCCESSFUL、0 error。
2. 配对码以文本展示，未渲染二维码图（TV 上输入配对码或手机扫码皆可完成绑定）
3. 转码触发 / 进度 UI 未做（API 已在 `ApiClient` 备好：`submitTranscode` / `transcodeStatus`）
4. 分类为快捷按钮（前 6 个），未做树形导航
5. ~~Kotlin 代码仍未编译验证~~ **已编译并运行验证（2026-11-17）**：`:app:compileDebugKotlin` BUILD SUCCESSFUL（18s、0 error）；`:app:assembleDebug` 产出 12.17 MB APK；在 AVD `poca` 上 `adb install` → Success、启动后进程存活、无 FATAL/ANR、界面正常渲染（见上「运行验证」）。**仍待做**：播放路径的真实行为（回落代理与退避重试）需连服务端端到端实测；「转码 UI」「分类树形导航」两项功能未实现。

## 目录
```
app/src/main/java/com/bb_docs/hermitix/media/tv/
├─ ApiClient.kt      # OkHttp + org.json：登录/列表/播放/转码/续播 API
├─ NsdDiscovery.kt   # 系统 NsdManager mDNS 发现
└─ MainActivity.kt   # Compose 状态机：Discover → Pairing → Library → Player
```
