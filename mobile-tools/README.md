# 手机 App 的工具

[安卓](../mobile-android/README.md)和 [iOS](../mobile-ios/README.md) 两个原生 App 共用的工具，不会打包进 App。需要 Node 24 和 pnpm，命令都在这个目录里运行，先 `pnpm install`。

| 位置 | 内容 |
| --- | --- |
| `fakeComputer/` | 假电脑，没有桌面端时用来试 App，也给两端的测试用 |
| `protocol/` | 假电脑用的分段和 Noise 加密 |
| `release/` | 安卓的发布工具：核对版本、签更新清单、核对 APK、生成密钥库。用法见[安卓的发布](../mobile-android/README.md#发布) |

## 假电脑

```powershell
pnpm fake
```

它会打印一个配对链接，在 App 里粘贴。链接用一次就失效，重新运行会换新的。打开「试试这里」那段会话，发「命令」「提问」「断线」「重启」「撤销」这些字，可以看各种卡片和连接状态。「登录失败时重试」那段用来看改动和文件，「每种状态各一个」那段用来看计划、子代理、后台任务和 PR，「收尾」开头的几段用来开 PR、回退对话和移除工作树。「新对话」里可以从 Issue 新建。它只有假数据，不会在电脑上执行任何东西；同一个网络里的设备能连到它，用完就关掉。

在这台电脑的模拟器（如 MuMu）里连本机，先把端口转进去，再用带 `127.0.0.1:27866` 的配对链接：

```powershell
adb -s 127.0.0.1:16384 reverse tcp:27866 tcp:27866
```

想和本机的 Alula 同时开着，换个端口：先设 `$env:FAKE_PORT = 27867`，端口转发也用这个数。

## 检查

```powershell
pnpm typecheck; pnpm test
```

## 许可证

这个目录里的代码用 [MIT](LICENSE)，仓库的其他部分用 [GPL](../LICENSE)。不要把其他部分的代码复制进来。
