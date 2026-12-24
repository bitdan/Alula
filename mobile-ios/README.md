# Alula iOS

[Alula](../README.md) 的 iOS、iPadOS 原生 App，Swift + SwiftUI。它和安卓的 [`mobile-android/`](../mobile-android/README.md) 同步写，结构和命名一一对应；两端只共用[通信约定和示例](../crates/alula-remote/protocol/README.md)，不共用代码。

**现状：未调试，不能用。** 逻辑模块写好了，界面还只有一句话。平时用的还是 [`mobile/`](../mobile/README.md)。没有 Mac，所以只靠 CI 保证能编译、逻辑测试能过。

## 结构

| 位置 | 内容 | 对应安卓的 |
| --- | --- | --- |
| `Logic/` | Swift 包，放不依赖界面和系统的模块。不能引用 UIKit、SwiftUI，要能在 Linux 上编译和测试 | |
| `Logic/Sources/AlulaProtocol` | 消息类型和解析、请求、分段、配对链接、Noise 加密 | `protocol/` |
| `Logic/Sources/AlulaConnection` | 选地址、配对、握手、心跳、重连；`Link` 让一台电脑一直连着 | `connection/` |
| `Logic/Sources/AlulaSync` | 会话和对话的副本、草稿、待发消息、多台电脑、列表的顺序 | `sync/` |
| `Logic/Sources/AlulaMarkdown` | Markdown 解析和流式更新 | `markdown/` |
| `Logic/Tests/AlulaTestSupport` | 几个模块的测试共用的：电脑那一边的握手、读行为用例 | `protocol/src/testFixtures` |
| `App/` | 应用本身，最低 iOS 17 | `app/` |
| `project.yml` | 工程的描述，由 [XcodeGen](https://github.com/yonaskolb/XcodeGen) 生成 `Alula.xcodeproj`，生成的不进 Git | `app/build.gradle.kts` |
| `tools/screenshots.sh` | 在模拟器里启动并截图，CI 用 | |

模块名前面加了 `Alula`：Objective-C 里已经有一个叫 `Protocol` 的类，同名以后没法写 `Protocol.Entry` 这样的全名。以后的模块也这样起名。

`AlulaProtocol` 里的文件和安卓的一一对应，只有两处名字不同：`JSONValue.swift` 对应 `Json.kt`，因为 Swift 没有现成的 JSON 树，要自己定义；`ProtocolError.swift` 对应 `ProtocolException.kt`。

逻辑只在一个线程上跑：不加锁，也没有 `async` 函数，进来一件事就处理完一件。这里用 `LogicActor` 让编译器检查，安卓由 `app` 保证。给界面看的是主线程上的副本 `ObservedComputer` 和 `ObservedPairing`（`@Observable`），对应安卓的 `StateFlow`。网络、存储、时钟都由外面传进去（`ConnectionTools`、`Storage`）。

两端的逻辑靠[行为用例](../crates/alula-remote/protocol/behavior/README.md)保持一致：断线、重连、重发这些规则写成一步一步的经过，两端的测试读同一份。

## 加密

只实现 `Noise_IK_25519_ChaChaPoly_SHA256` 的发起方。X25519、ChaCha20-Poly1305、SHA-256 和 HMAC 都用系统的 CryptoKit；Linux 上没有它，测试时换成苹果的 [swift-crypto](https://github.com/apple/swift-crypto)（Apache 2.0），接口相同，不会进 App。用到密码学库的只有 `Primitives.swift`。

## 编译和检查

逻辑包在 Mac 和 Linux 上都能测，不需要 Xcode：

```sh
swift test --package-path Logic
```

整个工程要 Mac、Xcode 和 XcodeGen：

```sh
xcodegen generate
open Alula.xcodeproj
```

没有 Mac 时看 CI 的 [Mobile iOS](../.github/workflows/mobile-ios.yml)：它在 Linux 上测逻辑包，在 macOS 上用系统的 CryptoKit 再测一遍，然后编译整个工程，在模拟器里启动。截图在那次运行的 Artifacts 里，名为 `mobile-ios-screenshots`。

## 约定改了的时候

约定里每条示例消息都要在测试里写明应该得到什么，多一条、少一条都会失败。先改 `crates/alula-remote/protocol/`，再同时改这里和 `mobile-android/`。改连接、重发这些规则时，先改旁边的 `behavior/`。

## 许可证

这个目录里的代码用 [MIT](LICENSE)，仓库的其他部分用 [GPL](../LICENSE)。不要把其他部分的代码复制进来；`mobile/` 和 `mobile-android/` 也是 MIT，可以参照。
