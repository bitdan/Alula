# Alula Mobile

[Alula](../README.md) 的移动端：离开电脑时，用安卓手机或 iPad 查看 Agent 会话、新建对话、换模型和 Agent、答审批、继续提问。

代码、Agent 和账号都留在你的电脑上，这里只是遥控器，不是编辑器。

**现状**：安卓上能用，在模拟器上和真实的 Alula 联调过：配对、看会话、新建对话、换模型和 Agent、改权限、发消息和图片、答审批、断线重连、后台通知。真手机只试过配对和连接，iPad 还没试。推送、看差异页和终端还没做，新建对话时也还不能带图片。

## 用哪个

| 场景 | 用什么 | 要装 Expo Go 吗 |
| --- | --- | --- |
| 安卓上平时用 | 正式版（Alula）：直接装 APK | 不用 |
| 安卓上开发调试 | 开发版（Alula Dev）：直接装 APK，保存代码就更新 | 不用 |
| iPad 上试用 | Expo Go | 要 |

Expo 是写和打包这个 App 的框架，只在开发的电脑上用。Expo Go 是另一回事：装在设备上的一个 App，不打包就能打开这里的代码，现在只给 iPad 用。

两个安卓版的包名不同，可以同时装，配对各算各的。正式发布后，APK 在 [Releases](https://github.com/bitdan/Alula/releases) 里名为「Alula Android」的那几项；装上以后，新版在 App 里更新。

## 安卓：打包和安装

需要 Node 24、pnpm、JDK 和 Android SDK。下面的命令都在 `mobile` 目录里运行。

在 Windows 上，`node_modules/.pnpm` 里的路径超过 260 个字符，C++ 会编译失败。先把 `mobile` 目录复制到很短的路径下（如 `F:\a`），用下面的命令装依赖，并把 CMake 的 `CMAKE_OBJECT_PATH_MAX` 设成 240：

```powershell
pnpm install --config.node-linker=hoisted
```

### 开发版

装一次就行。之后改界面和 TypeScript 代码，保存就更新；只有改了 `modules`、`plugins`、`app.json`、`app.config.ts` 或带原生代码的依赖，才要重新打包。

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

发给别人用的由 CI 打，见[发布](#发布)。自己也可以打一个试流畅度：它不需要电脑上的开发服务，流畅度以它为准，开发版明显更慢。新开一个终端（不设 `APP_VARIANT`），重新运行上面的 `expo prebuild`，再运行：

```powershell
Push-Location android; .\gradlew.bat :app:assembleRelease; Pop-Location
```

APK 在 `android/app/build/outputs/apk/release`。加上 `-PreactNativeArchitectures=arm64-v8a` 只打手机用的架构，体积小一半左右。

这样打的包用模板自带的调试签名，不检查更新，也不能和正式发布的版本互相覆盖安装：换过去要先卸载，再重新配对。

### 应用内更新

只有安卓的正式发布版有。App 打开或回到前台后检查，每天最多一次；设置里可以手动检查。找到新版只在会话列表上方提示，点了「更新」才下载，下载完再点「安装」，由系统确认。

| 步骤 | 做法 |
| --- | --- |
| 找新版 | 读 `mobile-latest` 这个 Release 里的 `mobile-update.json`。里面有版本、说明、APK 的地址、大小和 SHA-256 |
| 核对 | 清单用 Ed25519 签名，公钥在构建时写进 App。签名不对、版本号不更大，都不提示 |
| 下载 | 放在 App 自己的缓存目录。大小或 SHA-256 不对就删掉，不安装 |
| 安装 | `modules/updater` 交给系统的 PackageInstaller。安装前先把草稿、没提交的回答存好，因为系统会关掉 App |
| 清理 | 装完或有更新的版本后，下次打开时删掉旧的 APK |

构建时读这些环境变量，都不设就是上面的自用版：

| 变量 | 内容 |
| --- | --- |
| `ALULA_UPDATE_PUBLIC_KEY` | base64 的更新公钥。设了它就必须同时设密钥库，否则构建报错，不会退回调试签名 |
| `ALULA_KEYSTORE_FILE`、`ALULA_KEYSTORE_PASSWORD` | PKCS12 密钥库的路径和密码 |
| `ALULA_KEY_ALIAS` | 密钥库里的别名，不设就是 `alula` |
| `ALULA_UPDATE_URL` | 换一个清单地址，只用来在本机试更新 |

## 发布

### 第一次：准备密钥

密钥库在自己的电脑上生成，密码不会显示出来。`-Backup` 选离线的地方，比如 U 盘。**密钥库丢了，已经装好的 App 就再也不能覆盖更新**，所以再多备份一份。在仓库根目录运行：

```powershell
.\mobile\tools\release\new-keystore.ps1 -Backup E:\alula-android-key
```

它会设好 `ALULA_ANDROID_KEYSTORE`、`ALULA_ANDROID_KEYSTORE_PASSWORD` 两个 Secret，和证书指纹 `ALULA_ANDROID_CERT_SHA256` 这个 Variable。需要 JDK 和登录过的 `gh`。

更新清单用电脑端的更新密钥签名，也就是 `WINC_UPDATE_PRIVATE_KEY` 这个 Secret。换掉它，已经装好的 App 就不再认新的清单。

### 每次

1. 提高 [`app.json`](app.json) 里的 `version`。只改这一处：Android 的 versionCode 由它算出，`1.2.3` 是 `1002003`，所以后两段都要小于 1000。
2. 在 [`release-notes.json`](release-notes.json) 里给这个版本写中英文说明，App 里会显示。
3. 合入 `main` 后，在 `main` 上手动运行 Mobile release 并勾选 release；或推送 `mobile-v<版本>` 标签：

```powershell
gh workflow run mobile-release.yml -R bitdan/Alula --ref main -f release=true
```

不勾选 release 就只打包，APK 在那次运行的 Artifacts 里。

[流程](../.github/workflows/mobile-release.yml)只打 arm64-v8a，核对包名、版本和签名证书，先传 APK，确认能下载后再换清单。中途失败可以重新运行；清单已经换了就要提高版本号再发。这些 Release 都不设为 latest，因为电脑端从 latest 检查更新。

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
| [`../crates/alula-remote/protocol`](../crates/alula-remote/protocol/README.md) | 和电脑端共用的通信约定和示例，测试直接读它们。改格式先改这里 |
| `src/protocol` | 加密握手、分段、配对链接、消息解析 |
| `src/connection` | 同时试多个地址、心跳、重连、配对 |
| `src/sync` | 会话和对话的增量、待发消息、草稿、多台电脑 |
| `src/storage` | 加密的本地缓存 |
| `src/notify` | 什么时候提醒、什么时候撤回，通知上写什么 |
| `src/update` | 应用内更新：核对清单、下载和安装的各个状态 |
| `src/platform` | 用到系统能力的地方：安全存储、文件、网络、后台连接、更新、选照片和拍照 |
| `src/i18n` | 中文和英文 |
| `src/markdown` | 解析 Markdown，流式时只重算末尾 |
| `src/selection` | 长按选字和引用，安卓、iOS 各一份 |
| `src/composer` | 输入框、回车规则和添加图片 |
| `src/ui` | 布局、配对、列表、对话和卡片 |
| `modules/background` | 安卓模块：在后台保持连接、计时、弹出和撤回通知 |
| `modules/updater` | 安卓模块：核对下载的文件、交给系统安装 |
| `plugins` | 生成 `android/` 时接入正式签名 |
| `tools/fakeComputer` | 假电脑端，测试也用它 |
| `tools/release` | 发布用：检查版本、签更新清单、核对 APK、生成密钥库 |

`src/protocol`、`src/connection`、`src/sync`、`src/notify`、`src/storage` 和 `src/update` 不依赖 React Native，在 Node 里就能测。

## 数据放在哪

- 这台设备的私钥、每台电脑的缓存密钥：系统安全存储，只在解锁时能读，不进备份。
- 会话列表、每段会话最近 50 条、草稿、没发出的消息和里面的图片：加密后存在 App 自己的目录。
- 发图片：从系统的照片选择器里选，App 只拿得到选中的，不申请读取相册；拍照要相机权限。发送前先缩小、重新压缩，位置、时间等信息都不留。发到电脑以后，手机上的一份就删掉。
- 解除配对，或电脑移除了这台设备：密钥和缓存一起删除。

## 现在的限制

- **iPad 没有后台连接、通知和应用内更新**：现在只有安卓做了。
- **iPad 外接键盘的 `Shift+Enter` 和 `Esc`**：React Native 在 iOS 上不告诉 App 按了哪个修饰键。现在回车能发送，换行用输入框下面的切换，停止用按钮。
- **安卓外接键盘的 `Esc`**：按键事件在 React Native 里默认关闭，还没有打开。
- **安卓选中文字后引用**：系统不把选区告诉 App。长按回答打开「选择文字」，选中后先点系统的「复制」，再点「引用」。
- **以后打 iPad 的包**：连接用的是局域网里的 `ws://`，内容由 Noise 加密，iOS 默认不允许。要在 `NSAppTransportSecurity` 里放行，包括 Tailscale 地址。安卓已经放行。

- **安卓 9 和更早的系统不能在对话里拍照**：系统相机要先有读写全部文件的权限，App 不申请。从相册选不受影响。

## 目标

不求功能最多，要最好用：打开就有内容，消息不丢不重，只在需要你时提醒，iPad 和手机一样认真做。

## 许可证

这个目录里的代码用 [MIT](LICENSE)，仓库的其他部分用 [GPL](../LICENSE)。不要把其他部分的代码复制进来。
