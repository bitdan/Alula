# Alula Mobile

[Alula](https://github.com/bitdan/Alula) 的移动端：离开电脑时，用安卓手机或 iPad 查看 Agent 会话、答审批、继续提问。

代码、Agent 和账号都留在你的电脑上，这里只是遥控器，不是编辑器。

**现状**：只有一个小样，用假数据验证 React Native 能不能做出足够好的对话体验，不联网，还不能连电脑。

## 启动小样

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

`start:fast` 用压缩后的正式代码，判断卡不卡以它为准；`pnpm start` 是开发模式，改代码会自动刷新，但明显更慢。`pnpm web` 在浏览器里看，滚动、选字和输入法的手感以真机为准。

使用 Expo SDK 58。商店里的 Expo Go 只支持一个 SDK 版本，升级 SDK 前先确认商店版本。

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
| `src/data` | 数据类型和假数据，以后换成电脑端的数据 |
| `src/store` | 会话状态、流式回答、排队、草稿和滚动位置 |
| `src/markdown` | 解析 Markdown，流式时只重算末尾 |
| `src/selection` | 长按选字和引用，安卓、iOS、网页各一份 |
| `src/composer` | 输入框和回车规则 |
| `src/ui` | 布局、会话列表和对话 |

## Expo Go 里做不到的

这几项要写原生模块，并改用自己打包的开发版（安卓可以免费云端打包，iPad 真机要苹果开发者账号）：

- **iPad 外接键盘的 `Shift+Enter` 和 `Esc`**：React Native 在 iOS 上不告诉 App 按了哪个修饰键。小样里回车能发送，换行用输入框下面的切换，停止用按钮。
- **安卓外接键盘的 `Esc`**：按键事件在 React Native 里默认关闭，Expo Go 不能打开。
- **安卓选中文字直接出「引用」**：系统不把选区告诉 App。小样里先点系统的「复制」，再点弹出的「引用这段文字」。
- **跨代码块选字**：代码要能横向滚动，是单独的一块。小样里用每条回答下面的「选择文字」打开整段再选。

## 目标

不求功能最多，要最好用：打开就有内容，消息不丢不重，只在需要你时提醒，iPad 和手机一样认真做。

## 许可证

[MIT](LICENSE)
