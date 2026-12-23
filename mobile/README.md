# Alula Mobile

[Alula](../README.md) 的移动端：离开电脑时，用安卓手机或 iPad 查看 Agent 会话、新建对话、换模型和 Agent、答审批、继续提问。

代码、Agent 和账号都留在你的电脑上，这里只是遥控器，不是编辑器。

**现状**：安卓上能用，在模拟器上和真实的 Alula 联调过：配对、看会话、新建对话、换模型和 Agent、改权限、发消息、答审批、断线重连、后台通知。真手机只试过配对和连接，iPad 还没试。推送、看差异页、终端和发图片还没做。

## 用哪个

| 场景 | 用什么 | 要装 Expo Go 吗 |
| --- | --- | --- |
| 安卓上平时用 | 正式版（Alula）：直接装 APK | 不用 |
| 安卓上开发调试 | 开发版（Alula Dev）：直接装 APK，保存代码就更新 | 不用 |
| iPad 上试用 | Expo Go | 要 |

Expo 是写和打包这个 App 的框架，只在开发的电脑上用。Expo Go 是另一回事：装在设备上的一个 App，不打包就能打开这里的代码，现在只给 iPad 用。

两个安卓版的包名不同，可以同时装，配对各算各的。还没有可以下载的 APK，要自己打包。

## 安卓：打包和安装

需要 Node 24、pnpm、JDK 和 Android SDK。下面的命令都在 `mobile` 目录里运行。

在 Windows 上，`node_modules/.pnpm` 里的路径超过 260 个字符，C++ 会编译失败。先把 `mobile` 目录复制到很短的路径下（如 `F:\a`），用下面的命令装依赖，并把 CMake 的 `CMAKE_OBJECT_PATH_MAX` 设成 240：

```powershell
pnpm install --config.node-linker=hoisted
```

### 开发版

装一次就行。之后改界面和 TypeScript 代码，保存就更新；只有改了 `modules`、`app.json`、`app.config.ts` 或带原生代码的依赖，才要重新打包。

```powershell
$env:APP_VARIANT = 'dev'
```

```powershell
pnpm expo prebuild -p android --no-install
```

```powershell
Push-Location android; .\gradlew.bat :app:assembleDebug; Pop-Location
```

APK 在 `android/app/build/outputs/apk/debug`，用 `adb install -r` 装上。它从电脑的 8081 端口读代码，每次调试先把端口转进去，再启动开发服务，然后打开 Alula Dev：

```powershell
adb reverse tcp:8081 tcp:8081
```

```powershell
pnpm start --localhost
```

### 正式版

只在发版时打。它不需要电脑上的开发服务，流畅度以它为准，开发版明显更慢。新开一个终端（不设 `APP_VARIANT`），重新运行上面的 `expo prebuild`，再运行：

```powershell
Push-Location android; .\gradlew.bat :app:assembleRelease; Pop-Location
```

APK 在 `android/app/build/outputs/apk/release`。现在用的是模板自带的调试签名，只适合自己用；公开发布前要换成自己的签名密钥。换签名后不能覆盖安装，要先卸载旧的，再重新配对。

## iPad：用 Expo Go 试

把 App 直接装到 iPad 需要苹果签名，长期用一般要付费的苹果开发者账号，所以现在先用 [Expo Go](https://expo.dev/go)：

1. 电脑和 iPad 连同一个 Wi-Fi，登录同一个免费的 Expo 账号：电脑上运行 `pnpm expo login`，iPad 上在 Expo Go 右上角登录。
2. 在电脑上运行下面的命令，再用 iPad 的系统相机扫终端里的二维码。

```powershell
pnpm start:fast
```

`start:fast` 用压缩后的代码，比较流畅；要边改边看就用 `pnpm start`。扫码后连不上，检查 Windows 防火墙是否允许 Node.js 访问专用网络。

项目使用 Expo SDK 58。商店里的 Expo Go 只支持一个 SDK 版本，升级 SDK 前先确认商店版本。

## 没有桌面端时：假电脑端

```powershell
pnpm fake
```

它会打印一个配对链接，在 App 里粘贴。链接用一次就失效，重新运行会换新的。打开「试试这里」那段会话，发「命令」「提问」「断线」「重启」「撤销」这些字，可以看各种卡片和连接状态。它只有假数据，不会在电脑上执行任何东西；同一个网络里的设备能连到它，用完就关掉。

在这台电脑的模拟器（如 MuMu）里连本机，先把端口转进去，再用带 `127.0.0.1:27866` 的配对链接：

```powershell
adb -s 127.0.0.1:16384 reverse tcp:27866 tcp:27866
```

想和本机的 Alula 同时开着，换个端口：先设 `$env:FAKE_PORT = 27867`，端口转发也用这个数。

## 检查

```powershell
pnpm typecheck
```

```powershell
pnpm lint
```

```powershell
pnpm test
```

## 结构

| 位置 | 内容 |
| --- | --- |
| [`../crates/winc-remote/protocol`](../crates/winc-remote/protocol/README.md) | 和电脑端共用的通信约定和示例，测试直接读它们。改格式先改这里 |
| `src/protocol` | 加密握手、分段、配对链接、消息解析 |
| `src/connection` | 同时试多个地址、心跳、重连、配对 |
| `src/sync` | 会话和对话的增量、待发消息、草稿、多台电脑 |
| `src/storage` | 加密的本地缓存 |
| `src/notify` | 什么时候提醒、什么时候撤回，通知上写什么 |
| `src/platform` | 用到系统能力的地方：安全存储、文件、网络、后台连接 |
| `src/i18n` | 中文和英文 |
| `src/markdown` | 解析 Markdown，流式时只重算末尾 |
| `src/selection` | 长按选字和引用，安卓、iOS 各一份 |
| `src/composer` | 输入框和回车规则 |
| `src/ui` | 布局、配对、列表、对话和卡片 |
| `modules/background` | 安卓模块：在后台保持连接、计时、弹出和撤回通知 |
| `tools/fakeComputer` | 假电脑端，测试也用它 |

`src/protocol`、`src/connection`、`src/sync`、`src/notify` 和 `src/storage` 不依赖 React Native，在 Node 里就能测。

## 数据放在哪

- 这台设备的私钥、每台电脑的缓存密钥：系统安全存储，只在解锁时能读，不进备份。
- 会话列表、每段会话最近 50 条、草稿和没发出的消息：加密后存在 App 自己的目录。
- 解除配对，或电脑移除了这台设备：密钥和缓存一起删除。

## 现在的限制

- **iPad 没有后台连接和通知**：现在只有安卓做了。
- **iPad 外接键盘的 `Shift+Enter` 和 `Esc`**：React Native 在 iOS 上不告诉 App 按了哪个修饰键。现在回车能发送，换行用输入框下面的切换，停止用按钮。
- **安卓外接键盘的 `Esc`**：按键事件在 React Native 里默认关闭，还没有打开。
- **安卓选中文字后引用**：系统不把选区告诉 App。长按回答打开「选择文字」，选中后先点系统的「复制」，再点「引用」。
- **以后打 iPad 的包**：连接用的是局域网里的 `ws://`，内容由 Noise 加密，iOS 默认不允许。要在 `NSAppTransportSecurity` 里放行，包括 Tailscale 地址。安卓已经放行。

## 目标

不求功能最多，要最好用：打开就有内容，消息不丢不重，只在需要你时提醒，iPad 和手机一样认真做。

## 许可证

这个目录里的代码用 [MIT](LICENSE)，仓库的其他部分用 [GPL](../LICENSE)。不要把其他部分的代码复制进来。
