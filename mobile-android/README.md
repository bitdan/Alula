# Alula Android

[Alula](../README.md) 的安卓原生 App，Kotlin + Jetpack Compose。它和 iOS 的 [`mobile-ios/`](../mobile-ios/README.md) 同步写，结构和命名一一对应；两端只共用[通信约定和示例](../crates/alula-remote/protocol/README.md)，不共用代码。

正式版在 [Releases](https://github.com/bitdan/Alula/releases) 里名为「Alula Android」的那几项，需要 Android 10 或更新版本；装上以后，新版在 App 里更新。

共用功能和权限见[在手机上继续](../README.zh-CN.md#在手机上继续)。收到的文件保存在「下载/Alula」。长按可跨消息选字、复制或引用。后台提醒见[通知和后台连接](#通知和后台连接)。

## 结构

| 位置 | 内容 | 对应 iOS 的 |
| --- | --- | --- |
| `protocol/` | 消息类型和解析、请求、分段、配对链接、Noise 加密。纯 Kotlin，不能引用 `android.*`，不开模拟器就能测 | `Logic/Sources/AlulaProtocol` |
| `connection/` | 选地址、配对、握手、心跳、重连；`Link` 让一台电脑一直连着 | `Logic/Sources/AlulaConnection` |
| `sync/` | 会话和对话的副本、草稿、待发消息和图片、卡片和选项、多台电脑、列表的顺序 | `Logic/Sources/AlulaSync` |
| `notify/` | 什么时候提醒、什么时候撤回 | `Logic/Sources/AlulaNotify` |
| `update/` | 应用内更新：核对清单、下载和安装的各个状态 | 没有 |
| `markdown/` | Markdown 解析和流式更新 | `Logic/Sources/AlulaMarkdown` |
| `app/` | 应用本身，最低 Android 10。`platform/` 接系统（网络、加密存储、线程、图片、后台服务和通知、安装更新），`ui/` 是界面 | `App/` |
| `app/src/sharedTest` | 和假电脑握手的测试代码，电脑上和设备上的测试都用它 | |
| `gradle/libs.versions.toml` | 所有依赖的版本 | |

除了 `app` 都是纯 Kotlin 模块，不能引用 `android.*`，不开模拟器就能测。网络、存储、时钟都由外面传进去（`ConnectionTools`、`Storage`）。

逻辑只在一个线程上跑：不加锁，也没有挂起函数，进来一件事就处理完一件。`app` 负责把界面的操作和网络的回调都送到这个线程；状态用 `StateFlow` 给界面看。这样写，同样的经过在测试里总是得到同样的结果。

两端的逻辑靠[行为用例](../crates/alula-remote/protocol/behavior/README.md)保持一致：断线、重连、重发这些规则写成一步一步的经过，两端的测试读同一份。

正式版的包名是 `io.github.bitdan.alula`，开发版（debug）是 `io.github.bitdan.alula.dev`，名字叫 Alula Dev，可以同时装，配对各算各的。

## 界面

Compose + Material 3，宽度到 600dp 分两栏。

- 一段回答按 Markdown 的块拆成很多项，列表只排屏幕上的；解析在后台线程。
- 正在写的时候停在底部；用户往上滚就不再跟着走，回到底部又跟上。
- 选字用一个 `SelectionContainer` 包住整个列表，App 自己的文字用 `DisableSelection` 排除。
- 实体键盘的回车发送，Shift + 回车换行，输入法还在选字时不发送；屏幕键盘的回车是换行。

## 通知和后台连接

规则在 `notify/`，和 iOS 共用 [`notices.json`](../crates/alula-remote/protocol/behavior/notices.json) 里的用例：

- 用电脑时，切到其他会话或应用也暂停任务提醒。锁屏、连续 2 分钟没有操作，或关掉所有窗口但保留后台服务后恢复。系统无法提供状态时，按 Alula 窗口焦点和最近操作判断。
- 仍待处理的请求和错误会补提醒。开启「答完也提醒」后，离开后答完的才提醒。会话静音或正在查看时不提醒。「设置 → 通知 → 通知诊断」可查看每台电脑的连接和提醒状态。
- 在任何一处处理完就撤回，断线重连不重复响。点通知直达那段会话。
- 准备命令可能带密钥，内容从不写进通知；系统设成隐藏敏感内容时，锁屏上只有「Claude 在等你处理」这样一句。

切到后台后由前台服务（`ConnectionService`）保持连接，可以在设置里关掉；划掉 App 就停。心跳和重连用系统闹钟（`Timers`），设备睡着也会醒；有 Agent 在干活时才不让处理器睡。

## 应用内更新

清单是 `mobile-latest` 这个 Release 里的 `mobile-update.json`。规则在 `update/`：每天最多查一次，下载和安装都要用户点。

1. 先用写在 App 里的公钥核对清单的 Ed25519 签名，版本号必须比装着的高。
2. 下载后核对大小、SHA-256、包名、版本号和签名证书，有一样不对就删掉，不安装。
3. 安装前再核对一次文件，存好草稿，然后交给系统；系统每次都会问用户。

公钥来自构建时的环境变量 `ALULA_UPDATE_PUBLIC_KEY`（base64）。没有它就不检查更新，平时的开发版都没有。在本机试更新时，用 `ALULA_UPDATE_URL` 换一个清单地址。

## 存在手机上的内容

都在 `noBackupFilesDir` 里，不进备份。每台电脑一把随机密钥（AES-256-GCM），密钥再用 Android Keystore 里取不出来的那把封住；解除配对先删密钥。日志不写密钥、配对码和对话内容。

要发的图片也这样加密，发到或删掉后马上删除。拍照时相机写的原图在缓存里，压缩完就删。

允许 `ws://` 明文连接：家里的地址没有人签发证书，而里面的内容已经用 Noise 加密，电脑的公钥在配对时就知道了。

## 用到的库

| 库 | 用在哪 | 授权 |
| --- | --- | --- |
| Jetpack Compose、Material 3、Activity | 界面 | Apache 2.0 |
| OkHttp | WebSocket | Apache 2.0 |
| CameraX、ZXing core | 扫码。不用 ML Kit：它要带模型，或者依赖 Google 服务 | Apache 2.0 |
| kotlinx.serialization、kotlinx.coroutines | JSON、`StateFlow` | Apache 2.0 |
| Bouncy Castle | [加密](#加密) | 类似 MIT |

`res/drawable` 里 `ic_` 开头的图标照 [Lucide](https://lucide.dev/license) 画（ISC）。

## 应用图标

和 iOS、桌面版是同一个图形：[`icon.svg`](../crates/winc-app/assets/icon.svg) 里的三片羽毛。它是 Alula 自己画的，这里按 MIT 授权。

`launcher_foreground.xml` 是前景，`launcher_background.xml` 是背景，`launcher_monochrome.xml` 给 Android 13 的主题图标用，颜色在 `res/color`。羽毛要留在中间直径 66dp 的圆里，桌面才不会切到。最低 Android 10，不需要各种密度的旧图标。改图形时，这里的前景、单色图和 [iOS 的](../mobile-ios/README.md#应用图标)一起改。

## 加密

只实现 `Noise_IK_25519_ChaChaPoly_SHA256` 的发起方。SHA-256 和 HMAC 用系统的；安卓从 13 起才自带 X25519，所以它和 ChaCha20-Poly1305 用 [Bouncy Castle](https://www.bouncycastle.org/) 的底层接口，不注册它的 Provider。这样电脑上的测试和手机上跑的是同一份代码。用到密码学库的只有 `Primitives.kt`，还有核对更新清单的 `Release.kt`（Ed25519）。

## 编译和检查

需要 JDK 17 和 Android SDK 37。`JAVA_HOME`、`ANDROID_HOME` 指向它们，然后在这个目录里运行：

```powershell
.\gradlew.bat :protocol:test :sync:test :update:test :markdown:test :app:testDebugUnitTest :app:lintDebug
```

```powershell
.\gradlew.bat :app:assembleDebug
```

APK 在 `app/build/outputs/apk/debug`，用 `adb install -r` 装上。电脑内存紧时加上 `--max-workers=3`，编译和模拟器不要同时跑。

### 边改边看

```powershell
.\gradlew.bat -t :app:dev
```

让它一直开着。每次保存代码，它就编译、装上、重新打开，停在原来的页面和滚动位置。按 Ctrl+C 结束。接着几台设备时，用环境变量 `ANDROID_SERIAL` 选一台。

页面靠开发版的 `DevActivity` 存下来再还原。从桌面图标打开的不会存，所以要用这个命令打开的那个窗口。

### 和假电脑握手

`HandshakeTest` 用真的网络连 [`mobile-tools/fakeComputer`](../mobile-tools/README.md#假电脑)：配对、加密握手、收到第一份状态。没有给链接时它会跳过。先在 `mobile-tools/` 里运行 `pnpm fake`，再把打印出的链接交给测试（链接用一次就失效，重跑要重启假电脑）：

```powershell
$env:ALULA_FAKE_LINK = '<链接>'; .\gradlew.bat :app:testDebugUnitTest
```

在模拟器或手机上跑同一个测试：先 `adb reverse tcp:27866 tcp:27866`，再运行：

```powershell
.\gradlew.bat :app:connectedDebugAndroidTest "-Pandroid.testInstrumentationRunnerArguments.link=<链接>"
```

CI 见 [Mobile Android](../.github/workflows/mobile-android.yml)，握手测试也在里面。

## 发布

### 第一次：准备密钥

密钥库在自己的电脑上生成，密码不会显示出来。`-Backup` 选离线的地方，比如 U 盘。**密钥库丢了，已经装好的 App 就再也不能覆盖更新**，所以再多备份一份。在仓库根目录运行：

```powershell
.\mobile-tools\release\new-keystore.ps1 -Backup E:\alula-android-key
```

它会设好 `ALULA_ANDROID_KEYSTORE`、`ALULA_ANDROID_KEYSTORE_PASSWORD` 两个 Secret，和证书指纹 `ALULA_ANDROID_CERT_SHA256` 这个 Variable。需要 JDK 和登录过的 `gh`。

更新清单用电脑端的更新密钥签名，也就是 `WINC_UPDATE_PRIVATE_KEY` 这个 Secret。换掉它，已经装好的 App 就不再认新的清单。

### 每次

1. 提高 [`version.txt`](version.txt) 里的版本。只改这一处：versionCode 由它算出，`1.2.3` 是 `1002003`，所以后两段都要小于 1000。
2. 在 [`release-notes.json`](release-notes.json) 里给这个版本写中英文说明，App 里会显示。
3. 合入 `main` 后，在 `main` 上手动运行 Mobile release 并勾选 release；或推送 `mobile-v<版本>` 标签：

```powershell
gh workflow run mobile-release.yml -R bitdan/Alula --ref main -f release=true
```

不勾选 release 就只打包，APK 在那次运行的 Artifacts 里。

[流程](../.github/workflows/mobile-release.yml)核对包名、版本和签名证书，先传 APK，确认能下载后再换清单。中途失败可以重新运行；清单已经换了就要提高版本号再发。这些 Release 都不设为 latest，因为电脑端从 latest 检查更新。

正式包要设 `ALULA_UPDATE_PUBLIC_KEY`、`ALULA_KEYSTORE_FILE`、`ALULA_KEYSTORE_PASSWORD`；只设公钥不设密钥库时构建报错。都不设时，`assembleRelease` 打出没有签名的包。

## 许可证

这个目录里的代码用 [MIT](LICENSE)，仓库的其他部分用 [GPL](../LICENSE)。不要把其他部分的代码复制进来；`mobile-ios/` 和 `mobile-tools/` 也是 MIT，可以参照。
