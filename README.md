# Alula Mobile

[Alula](https://github.com/bitdan/Alula) 的移动端：离开电脑时，用安卓手机或 iPad 查看 Agent 会话、新建对话、换模型和 Agent、答审批、继续提问。

代码、Agent 和账号都留在你的电脑上，这里只是遥控器，不是编辑器。

**现状**：第一期做完，在安卓模拟器上和真实的 Alula 联调过：配对、看会话、发消息、答审批和断线重连。还没在真手机和 iPad 上试。安卓的后台连接和通知在模拟器上试过。新建对话、换模型、换 Agent 和改权限也在模拟器上和真实的 Alula 试过。推送、看差异页、终端和发图片还没做。

## 启动

需要 Node 24 和 pnpm。手机或 iPad 装 [Expo Go](https://expo.dev/go)，和电脑连同一个 Wi-Fi。

```powershell
pnpm install
```

```powershell
pnpm start:fast
```

- **安卓**：打开 Expo Go，点 Scan QR code 扫终端里的二维码。不用登录。
- **iPad**：Expo Go 要求电脑和 iPad 登录同一个免费的 Expo 账号，不需要苹果开发者账号。先在电脑运行 `pnpm expo login`，在 Expo Go 右上角登录，再用系统相机扫码。
- 扫码后连不上：检查 Windows 防火墙是否允许 Node.js 访问专用网络。

`start:fast` 用压缩后的正式代码，判断卡不卡以它为准；`pnpm start` 是开发模式，改代码会自动刷新，但明显更慢。

安卓的 Expo Go 会一直用 `start:fast` 第一次下载的包，改了代码也不换。要看改动用 `pnpm start`；要用新代码判断卡不卡，先在系统设置里清掉 Expo Go 的数据（配对也会清掉）。

使用 Expo SDK 58。商店里的 Expo Go 只支持一个 SDK 版本，升级 SDK 前先确认商店版本。

## 开发版和正式版

- **开发版（Alula Dev）**：日常在模拟器里调试用。装一次，之后改界面和 TypeScript 代码保存就更新，不用重新打包，后台连接和通知也能试。包名是 `io.github.bitdan.alula.dev`，和正式版并存，配对各算各的。
- **正式版（Alula）**：只在发版时打。

设置 `APP_VARIANT=dev` 后运行 `expo prebuild`，再打 `assembleDebug`，得到的就是开发版。它从电脑的 8081 端口读代码，模拟器要先把端口转进去：

```powershell
adb -s 127.0.0.1:16384 reverse tcp:8081 tcp:8081
```

```powershell
pnpm start --localhost
```

只有改了 `modules`、`app.json`、`app.config.ts` 或带原生代码的依赖，才要重新打开发版。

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
| `protocol` | 和桌面端共用的通信约定和示例，原样复制，来源见 `protocol/SOURCE.md` |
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

## Expo Go 里做不到的

- **后台连接和通知**：用到自己的安卓模块，要自己打包。Expo Go 里不显示这一栏设置。
这几项要写原生模块，并改用自己打包的开发版（安卓可以免费云端打包，iPad 真机要苹果开发者账号）：

- **iPad 外接键盘的 `Shift+Enter` 和 `Esc`**：React Native 在 iOS 上不告诉 App 按了哪个修饰键。现在回车能发送，换行用输入框下面的切换，停止用按钮。
- **安卓外接键盘的 `Esc`**：按键事件在 React Native 里默认关闭，Expo Go 不能打开。
- **安卓选中文字直接出「引用」**：系统不把选区告诉 App。现在先点系统的「复制」，再点弹出的「引用这段文字」。
- **跨代码块选字**：代码要能横向滚动，是单独的一块。现在长按回答，用「选择文字」打开整段再选。

## 自己打包前要做的

连接用的是局域网里的 `ws://`，内容由 Noise 加密。Expo Go 允许这样连，正式包默认不允许：

- **安卓**：已在 `modules/background` 的清单里放行，正式包在模拟器上能连。
- **在 Windows 上打包**：`node_modules/.pnpm` 里的路径超过 260 个字符，C++ 会编译失败。把仓库放在很短的路径下，用 `pnpm install --config.node-linker=hoisted` 装依赖，并把 CMake 的 `CMAKE_OBJECT_PATH_MAX` 设成 240。
- **iOS**：在 `NSAppTransportSecurity` 里允许明文连接，包括 Tailscale 地址。

## 目标

不求功能最多，要最好用：打开就有内容，消息不丢不重，只在需要你时提醒，iPad 和手机一样认真做。

## 许可证

[MIT](LICENSE)
