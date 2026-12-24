# Alula Android

[Alula](../README.md) 的安卓原生 App，Kotlin + Jetpack Compose。它和 iOS 的 [`mobile-ios/`](../mobile-ios/README.md) 同步写，结构和命名一一对应；两端只共用[通信约定和示例](../crates/alula-remote/protocol/README.md)，不共用代码。

**现状：骨架，还不能用。** 现在有工程、`protocol` 模块，和一个只有一句话的界面。平时用的还是 [`mobile/`](../mobile/README.md)，等原生版够用再替换它。

## 结构

| 位置 | 内容 | 对应 iOS 的 |
| --- | --- | --- |
| `protocol/` | 消息类型和解析、请求、分段、配对链接、Noise 加密。纯 Kotlin，不能引用 `android.*`，不开模拟器就能测 | `Logic/Sources/AlulaProtocol` |
| `app/` | 应用本身，最低 Android 10 | `App/` |
| `app/src/sharedTest` | 和假电脑握手的测试代码，电脑上和设备上的测试都用它 | |
| `gradle/libs.versions.toml` | 所有依赖的版本 | |

以后的 `Connection`、`Sync`、`Notify`、`Markdown` 也各是一个不依赖安卓的模块。

包名是 `io.github.bitdan.alula.dev2`，能和正式版、现在的开发版同时装。换成正式包名是替换旧 App 那一步的事。

## 加密

只实现 `Noise_IK_25519_ChaChaPoly_SHA256` 的发起方。SHA-256 和 HMAC 用系统的；安卓从 13 起才自带 X25519，最低要支持 10，所以 X25519 和 ChaCha20-Poly1305 用 [Bouncy Castle](https://www.bouncycastle.org/) 的底层接口，不注册它的 Provider。用到密码学库的只有 `Primitives.kt`。

选它之前比过（2026-12，R8 之后 `classes.dex` 比两样都不带库时多多少）：

| 做法 | 增加 | 授权 | 没选的原因 |
| --- | --- | --- | --- |
| **Bouncy Castle 1.87，两样都用它** | 33 KB | 类似 MIT | 选它：一直在更新，没有别的依赖 |
| Bouncy Castle 的 X25519，系统的 ChaCha20-Poly1305 | 13 KB | 类似 MIT | 系统的那个在安卓和电脑的 Java 上名字不同，电脑上的测试测不到手机上真正跑的代码 |
| Tink 1.24 的 X25519，系统的 ChaCha20-Poly1305 | 6 KB | Apache 2.0 | 同上；Tink 自己的 ChaCha20-Poly1305 不公开自定 nonce 的接口，Noise 用不了 |
| lazysodium、Conscrypt | 没有量 | MPL 2.0、Apache 2.0 | 带原生库，每种架构都要一份，安装包原文件就有 0.8 MB、5 MB |
| curve25519-java | 没有量 | GPL 3 | 授权不合适，2019 年后没有更新 |

## 编译和检查

需要 JDK 17 和 Android SDK 37。`JAVA_HOME`、`ANDROID_HOME` 指向它们，然后在这个目录里运行：

```powershell
.\gradlew.bat :protocol:test :app:testDebugUnitTest :app:lintDebug
```

```powershell
.\gradlew.bat :app:assembleDebug
```

APK 在 `app/build/outputs/apk/debug`，用 `adb install -r` 装上。电脑内存紧时加上 `--max-workers=3`，编译和模拟器不要同时跑。

### 和假电脑握手

`HandshakeTest` 用真的网络连 [`mobile/tools/fakeComputer`](../mobile/README.md#没有桌面端时假电脑端)：配对、加密握手、收到第一份状态。没有给链接时它会跳过。先在 `mobile/` 里运行 `pnpm fake`，再把打印出的链接交给测试（链接用一次就失效，重跑要重启假电脑）：

```powershell
$env:ALULA_FAKE_LINK = '<链接>'; .\gradlew.bat :app:testDebugUnitTest
```

在模拟器或手机上跑同一个测试：先 `adb reverse tcp:27866 tcp:27866`，再运行：

```powershell
.\gradlew.bat :app:connectedDebugAndroidTest "-Pandroid.testInstrumentationRunnerArguments.link=<链接>"
```

CI 见 [Mobile Android](../.github/workflows/mobile-android.yml)，握手测试也在里面。

## 约定改了的时候

约定里每条示例消息都要在测试里写明应该得到什么，多一条、少一条都会失败。先改 `crates/alula-remote/protocol/`，再同时改这里和 `mobile-ios/`。

## 许可证

这个目录里的代码用 [MIT](LICENSE)，仓库的其他部分用 [GPL](../LICENSE)。不要把其他部分的代码复制进来；`mobile/` 和 `mobile-ios/` 也是 MIT，可以参照。
