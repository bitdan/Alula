# Alula iOS

[Alula](../README.md) 的 iOS、iPadOS 原生 App，Swift + SwiftUI。它和安卓的 [`mobile-android/`](../mobile-android/README.md) 同步写，结构和命名一一对应；两端只共用[通信约定和示例](../crates/alula-remote/protocol/README.md)，不共用代码。

**现状：未在真机上调试。** 和安卓到了同一步，见[功能](#功能)。没有 Mac，所以只靠 CI：能编译、逻辑测试能过、在模拟器里和假电脑走一遍主要流程。拿不准的见[等 Mac 时调](#等-mac-时调)。

## 功能

已写：逻辑测试通过；配对、会话列表和对话在 CI 的模拟器里看过，其余界面和真机都没试。

| 功能 | 状态 | 说明 |
| --- | --- | --- |
| 配对 | 已写 | 扫码、粘贴链接、确认地址 |
| 连接 | 已写 | 多个地址同时试、多台电脑、断线重连 |
| 会话列表 | 已写 | 按项目分组、搜索，等你处理的在前，接着是收藏的 |
| 管理会话 | 已写 | 长按一行，或在会话选项里：收藏、标为未读、重命名、分叉整段、静音、归档、删除。能做哪些由电脑按会话的状态说，只读的设备只有静音；删除前先确认，说明哪些留着。列表最下面进「已归档」，点一段取消归档或删除 |
| 对话 | 已写 | 流式回答、工具、差异、长输出点开再取 |
| 改动和文件 | 已写 | 标题右边的「改动」列出这段会话改过的文件，点一个看差异，再点「打开文件」看内容。改文件的步骤和回答里的文件名也能点开。只能看，只有会话文件夹里的；太长的只显示开头，二进制的不显示。只读的设备能看改动，不能打开文件；电脑版本旧时没有入口 |
| 会话的进度 | 已写 | 输入框上面一条列出计划、子代理、后台任务和开过的 PR，有哪样才显示哪样，点开看详细的。计划看做到哪一步；子代理和后台任务看状态和用时；后台任务点开看命令、结果和输出的末尾，运行中的每 2 秒更新一次，能停止这一个。PR 在会话列表里也有图标和数量，点开看标题和状态，再点在浏览器里打开。只读的设备能看，不能停止；电脑版本旧时没有入口 |
| 输入和发消息 | 已写 | 草稿、排队、马上追加、停止、不丢不重 |
| 卡片 | 已写 | 审批、计划、多题提问。命令完整显示、自动换行，不折叠；答过的变淡，别处答了就消失。新工作树的准备命令也在这里同意，拒绝后会话撤掉，回到列表 |
| 选项 | 已写 | 模型、思考强度、权限模式、静音。电脑上允许过全自动的设备，点一下就切，不再验证；只对那段会话生效，标题和输入框上写着「全自动」 |
| 新建和换 Agent | 已写 | 项目、文件夹、新工作树、Agent、模型、权限；换 Agent 时带上历史 |
| 图片 | 已写 | 选图、拍照，每张重新画一遍再压缩，不带位置、时间和相机信息；断线后接着传 |
| 选字 | 已写 | 长按一条消息可以复制、引用，或打开「选择文字」在整条里随意选 |
| 通知 | 已写 | 等你处理、出错、答完时提醒，点开直达那段会话，处理完就撤回。只在 App 开着时有：离开后不久 iOS 就断开连接，这里不做推送 |
| 更新 | 不做应用内 | 走 TestFlight |

## 结构

| 位置 | 内容 | 对应安卓的 |
| --- | --- | --- |
| `Logic/` | Swift 包，放不依赖界面和系统的模块。不能引用 UIKit、SwiftUI，要能在 Linux 上编译和测试 | |
| `Logic/Sources/AlulaProtocol` | 消息类型和解析、请求、分段、配对链接、Noise 加密 | `protocol/` |
| `Logic/Sources/AlulaConnection` | 选地址、配对、握手、心跳、重连；`Link` 让一台电脑一直连着 | `connection/` |
| `Logic/Sources/AlulaSync` | 会话和对话的副本、草稿、待发消息和图片、卡片和选项、多台电脑、列表的顺序 | `sync/` |
| `Logic/Sources/AlulaNotify` | 什么时候提醒、什么时候撤回 | `notify/` |
| `Logic/Sources/AlulaMarkdown` | Markdown 解析和流式更新 | `markdown/` |
| `Logic/Tests/AlulaTestSupport` | 几个模块的测试共用的：电脑那一边的握手、读行为用例 | `protocol/src/testFixtures` |
| `App/` | 应用本身，最低 iOS 17。`Platform/` 接系统（网络、钥匙串、加密存储、图片、通知），`UI/` 是界面 | `app/` |
| `UITests/` | 在模拟器里和假电脑走一遍：配对、打开会话、发消息、断线重连 | |
| `project.yml` | 工程的描述，由 [XcodeGen](https://github.com/yonaskolb/XcodeGen) 生成 `Alula.xcodeproj`，生成的不进 Git | `app/build.gradle.kts` |
| `tools/screenshots.sh` | 在模拟器里启动并截图，CI 用 | |
| `tools/icon/` | 应用图标的源文件和出图脚本 | `app/src/main/res/drawable/launcher_*.xml` |

模块名前面加了 `Alula`：Objective-C 里已经有一个叫 `Protocol` 的类，同名以后没法写 `Protocol.Entry` 这样的全名。以后的模块也这样起名。

`AlulaProtocol` 里的文件和安卓的一一对应，只有两处名字不同：`JSONValue.swift` 对应 `Json.kt`，因为 Swift 没有现成的 JSON 树，要自己定义；`ProtocolError.swift` 对应 `ProtocolException.kt`。

逻辑只在一个线程上跑：不加锁，也没有 `async` 函数，进来一件事就处理完一件。这里用 `LogicActor` 让编译器检查，安卓由 `app` 保证。给界面看的是主线程上的副本 `ObservedComputer` 和 `ObservedPairing`（`@Observable`），对应安卓的 `StateFlow`。网络、存储、时钟都由外面传进去（`ConnectionTools`、`Storage`）。

两端的逻辑靠[行为用例](../crates/alula-remote/protocol/behavior/README.md)保持一致：断线、重连、重发这些规则写成一步一步的经过，两端的测试读同一份。

## 存在手机上的内容

密钥在钥匙串里（`AfterFirstUnlockThisDeviceOnly`，不进备份，也不会到别的设备上），会话、草稿和待发消息用它们加密后写成文件。解除配对先删密钥。钥匙串在卸载 App 后还在，所以重装后第一次启动会清掉旧的。日志不写密钥、配对码和对话内容。

要发的图片也这样加密，发到或删掉后马上删除。

允许 `ws://` 明文连接：家里的地址没有人签发证书，而里面的内容已经用 Noise 加密，电脑的公钥在配对时就知道了。地址是用户自己的，也可能是 VPN 里的名字，没法事先列出来，所以用的是 `NSAllowsArbitraryLoads`；上架时要向苹果说明这个理由。

App 没有用第三方库。

## 应用图标

和安卓、桌面版是同一个图形：[`icon.svg`](../crates/winc-app/assets/icon.svg) 里的三片羽毛。它是 Alula 自己画的，这里按 MIT 授权。

`App/Assets.xcassets` 里有默认、深色、着色三张 1024 的图，由 `tools/icon/` 里的 SVG 生成。圆角由系统切，不要画进去；默认的不能带透明通道，深色的背景透明，由系统垫底色。改图形时先改 SVG，再运行下面的命令，并同时改[安卓的](../mobile-android/README.md#应用图标)：

```sh
tools/icon/render.sh "<Chrome 的路径>"
```

## 等 Mac 时调

这些在没有 Mac 时只能照文档写，要在真机上看：

- **已知问题**：回答很长、键盘开着时，列表没有停在最底部，最新的字在屏幕外面（2026-12-24 在模拟器的录屏里看到）。
- 流式回答时停在底部、往上滚以后不动、加载更早的内容时位置不变，靠的是 `scrollPosition(id:anchor:)`，在 iOS 17 和更新的系统上可能不同。
- 中文输入法选字时按回车不发送（`MessageField`），要接实体键盘试。
- 键盘出来和收起时列表和输入框的位置。
- 第一次连接时系统会问能不能访问本地网络，点「允许」之前的那几次连接会失败，要确认之后能自己连上。
- `URLSessionWebSocketTask` 关闭前还没发出去的内容会不会丢；半小时没有消息时会不会自己断开。
- 扫码，包括深色背景上的二维码。
- 拍照和选图：竖着、横着拍的方向，HEIC 和实况照片，一次选 6 张大图时的内存。
- 从会话选项里换成空白新对话时，两个弹窗前后接得上。
- 展开卡片里很长的改动以后，按钮还在屏幕里，或者有「等你处理」可以点回去。
- 拒绝准备命令或停止以后，会话没了，应该回到列表；iPad 上右边变成「选一段会话」。
- 不能选的选项变淡时，下面说明原因的字要看得清。
- 选字：「选择文字」里的引用菜单，长按菜单和链接会不会抢手势。
- 会话的进度：有计划、子代理、后台任务和 PR 时输入框上面那一条能不能左右滑，后台任务的输出更新时停的位置，会话列表里点 PR 的图标会不会误开会话。
- 改动和文件：标题栏放两个按钮时标题够不够宽，点回答里的文件名，从带行号的链接打开时停的位置，很长的文件滚动。
- 通知：第一次有事时系统会问能不能通知；App 开着时横幅会不会出来，点了能不能直达；没启动时点通知中心里剩下的那条。
- iPad 两栏、台前调度里改窗口大小。
- VoiceOver 和最大字号。
- 应用图标的深色和着色版本在主屏幕上的样子。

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

这个目录里的代码用 [MIT](LICENSE)，仓库的其他部分用 [GPL](../LICENSE)。不要把其他部分的代码复制进来；`mobile-android/` 和 `mobile-tools/` 也是 MIT，可以参照。
