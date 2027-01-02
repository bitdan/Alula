# QUIC 接入实验

仅供回环测试，未发布。现有 `/v3`、`/v3/files`、配对码和地址格式保持不变。

一台手机到一台电脑共用一条 QUIC 连接。手机主动开双向流，第一个字节 `0` 对应 `/v3`，`1` 对应 `/v3/files`。随后双向各自连续发送 `u16` 大端长度和一条完整的 Noise 消息，长度为 1 到 65535 字节，不含长度字段。遇到未知用途、零长度、截断或解密失败就终止该流。每条流独立执行第 2 节的 Noise 握手，沿用原分段、消息上限和文件窗口。禁止 0-RTT。

运行 `cargo test -p alula-remote --features quic-probe quic`。实验只信任本次生成的测试证书。模拟文件接收方停止读取，等文件流耗尽额度后检查聊天往返，再恢复文件读取。

## 手机互通测试

测试使用 ALPN `alula-remote-probe/1`，仅传固定测试数据，不接受业务请求。运行 `cargo test -p alula-remote --features quic-probe mobile_interop -- --ignored --nocapture`，将输出的端口和临时证书分别设为 `ALULA_QUIC_PORT` 和 `ALULA_QUIC_CERT` 环境变量。在同一台机器的 `mobile-android` 目录运行 JVM 测试 `./gradlew.bat :app:testDebugUnitTest --tests '*QuicInteropTest' --rerun`，或在 macOS 的 `mobile-ios/Logic` 目录运行 `swift test --filter QuicInteropTests`。每次启动测试服务只接一个客户端，90 秒后超时。同时传入本次生成的电脑 Noise 公钥 `ALULA_QUIC_KEY`（标准 Base64）。客户端在同一连接依次打开聊天流和文件流，各自执行 Noise IK 握手。两条流使用同一个手机身份和不同的临时密钥。聊天流发送加密的 `{}` 并收到相同内容，文件流发送 65518 字节的 `1`（密文长 65535 字节），电脑解密并回复已收字节数。测试不接入业务处理器。Android 测试通过 JNI 调用独立的 MIT 授权 `mobile-android/quinn` 模块，iOS 使用 Network.framework。JNI 只负责传输，Noise、分帧与消息验证仍由 Kotlin 完成。实验接口要求同一测试线程串行调用，打开下一条流时释放上一条流，不是正式 App 的并发实现。

Windows JVM 复测前，在 `mobile-android` 目录执行以下命令，让测试进程找到宿主机动态库：

```powershell
cargo build --locked --manifest-path quinn/Cargo.toml --target-dir app/build/quinn/host
$env:PATH = "$(Resolve-Path app/build/quinn/host/debug);$env:PATH"
```

## MuMu 复测

按 `mobile-android/README.md` 设置 JDK 和 Android SDK。在 `mobile-android` 下运行下面的 PowerShell 7 命令。需要 Windows NDK 27.1.12297006（可通过 `-NdkVersion` 指定其他已安装版本）。`-PquicProbe` 让仪器测试 APK 加载 JNI 库，并将 Debug 应用和测试安装到 `io.github.bitdan.alula.dev.quic` 和它的测试包。先构建再安装，避免误用其他构建留下的 APK。

```powershell
$env:ANDROID_SERIAL = '127.0.0.1:16384'
$adb = Join-Path $env:ANDROID_HOME 'platform-tools/adb.exe'
& $adb connect $env:ANDROID_SERIAL
rustup target add x86_64-linux-android aarch64-linux-android &&
    ./quinn/build.ps1 &&
    ./gradlew.bat -PquicProbe :app:assembleDebug :app:assembleDebugAndroidTest &&
    & $adb install -r app/build/outputs/apk/debug/app-debug.apk &&
    & $adb install -r app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk &&
    ./quic-probe.ps1 -Serial $env:ANDROID_SERIAL
```

安装后可单独重复运行 `./quic-probe.ps1`。脚本启动本机 Quinn 测试服务，向设备测试传入端口、临时证书和 Noise 公钥，检查客户端和服务端结果。模拟器通过 `10.0.2.2` 访问宿主机回环地址。Quinn 使用 `localhost` 验证 TLS 服务名，信任库仅包含本次生成的测试证书。不需要关闭证书检查或修改系统信任库。
