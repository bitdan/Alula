# alula-host

没有界面的后台服务：装在没有桌面的 Linux 上，用手机上的 Alula 操作这台机器上的 Claude、Codex 和 Antigravity。

需要 x86_64 或 arm64 的 Linux，有 systemd。程序是静态链接的，不用装别的库。下面的命令都用普通用户运行，不要用 root：Agent 能做的事和运行它的用户一样多。

## 下载和核对

在 [Releases](https://github.com/bitdan/Alula/releases) 里找到要装的版本，把下面第一行换成它的标签，arm64 的机器把 `x64` 换成 `arm64`：

```sh
tag=alula-v0.0.0-1
arch=x64
version=${tag#alula-v}; version=${version%-*}
file=alula-host-$version-linux-$arch.tar.gz
curl -fLO "https://github.com/bitdan/Alula/releases/download/$tag/$file"
curl -fLO "https://github.com/bitdan/Alula/releases/download/$tag/SHA256SUMS"
sha256sum --check --ignore-missing SHA256SUMS
```

最后一行要显示 `OK`。

## 安装

```sh
tar -xzf "$file"
mkdir -p ~/.local/bin
install -m755 "${file%.tar.gz}/alula-host" ~/.local/bin/
export PATH="$HOME/.local/bin:$PATH"
alula-host service install
```

服务会自动启动，出错时自动重启。想让它开机就运行、退出登录后也不停，再运行一次：

```sh
sudo loginctl enable-linger "$USER"
```

服务用的是安装时终端里的 `PATH`。以后把 Agent 装到了别的目录，再运行一次 `alula-host service install`，然后重启服务。

同一个用户不能同时运行桌面版 Alula 和 `alula-host`：它们用同一份数据，后启动的会说明原因并退出。

## 登录 Agent

```sh
alula-host status
```

它会写出三家 Agent 各自装没装、登录没有，以及要运行什么。登录用各家自己的命令，`alula-host` 不读取也不保存账号：

| Agent | 登录 |
| --- | --- |
| Claude | `claude auth login` |
| Codex | `codex login`，没有浏览器时用 `codex login --device-auth` |
| Antigravity | `agy login` |

用网关或 API 密钥的不用登录：

- Claude：在 `~/.config/alula/host.env` 里写 `ANTHROPIC_BASE_URL=…` 和 `ANTHROPIC_AUTH_TOKEN=…`，每行一个。
- Codex：在 `~/.codex/config.toml` 里写 `model_provider` 和对应的 `[model_providers.…]`；`env_key` 指定的变量写进上面的 `host.env`。
- Antigravity：在 `~/.gemini/antigravity-cli/settings.json` 里写 `"modelProvider": "gemini"`，再照它自己的说明填接口。

`host.env` 里有密钥，用 `chmod 600 ~/.config/alula/host.env` 设成只有自己能读。改过以后要重启服务。这时 `alula-host status` 可能仍写着没有登录，以实际能不能对话为准。

Agent 装在 `PATH` 以外的地方时，在 `~/.config/alula/config.json` 里写程序的位置：

```json
{"agent": {"claudePath": "/opt/claude/claude", "codexPath": "/opt/codex/codex", "antigravityPath": "/opt/agy/agy"}}
```

## 配对手机

手机和这台机器要在同一个局域网，或者都连上 Tailscale：

```sh
alula-host pair --access operate
```

用 App 扫描二维码，或者打开显示的链接，5 分钟内有效。权限有三种：`read` 只能看，`operate` 能提问和审批，`full-auto` 还能打开全自动。

云服务器通常只有公网地址，这时会拒绝配对。这条规则不能关掉：服务只接受局域网和 Tailscale 的连接。在服务器和手机上都装好 [Tailscale](https://tailscale.com/download)，登录同一个账号，再配对一次。防火墙不用对公网开放端口。

```sh
alula-host devices                  # 已配对的设备
alula-host access <设备> read       # 改权限，马上生效
alula-host revoke <设备>            # 撤销，马上断开
```

端口默认是 27866，可以在 `config.json` 里用 `agent.phonePort` 修改；改了以后要重新配对。

用代理软件内置的 Tailscale 时，`alula-host` 找不到这台机器的 Tailscale 地址，要在 `config.json` 里用 `agent.phoneTailscaleAddress` 写上（不带端口），重启服务后再配对。

## 更新

不会自动更新。照上面下载、核对新版本，换掉程序，再在方便的时候重启。重启会中断正在进行的回答：

```sh
install -m755 "${file%.tar.gz}/alula-host" ~/.local/bin/
systemctl --user restart alula-host
```

配过的设备会自己连上，旧会话能接着问。

## 出了问题

```sh
alula-host status
journalctl --user -u alula-host -n 50
```

日志里没有密钥、配对链接和对话内容。

## 卸载

```sh
alula-host service uninstall
rm ~/.local/bin/alula-host
```

设置、配过的设备和会话记录留在 `~/.config/alula` 和 `~/.local/state/alula`，不要了再自己删除。这两个目录和桌面版共用。
