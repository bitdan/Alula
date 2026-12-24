## 后台服务 alula-host 的命令行和日志。

host-usage =
    用法：
      alula-host run [--port <端口>] [--loopback]
          运行服务，直到收到 Ctrl+C 或 SIGTERM。
          --port       使用这个端口，不用设置里的；0 是任意一个空闲的端口
          --loopback   只接受这台机器自己的连接
      alula-host pair [--access read|operate|full-auto]
          显示配对的二维码和链接。权限默认为 operate（可操作）
      alula-host devices
          列出已配对的设备
      alula-host access <设备> read|operate|full-auto
          改设备的权限，马上生效
      alula-host revoke <设备>
          撤销设备，用名字或编号指定
      alula-host status
          查看服务和各家 Agent 能不能用
      alula-host service install|uninstall
          装成系统服务，或去掉它（Linux，systemd）
      alula-host --help | --version
host-bad-arguments = 参数不对：{ $what }
host-as-root = 正在以 root 运行。Agent 能读写这台机器上的全部文件，建议改用单独的普通用户。
host-no-home = 找不到用户目录，无法确定数据放在哪里。
host-data-failed = 无法使用数据目录 { $dir }：{ $error }
host-data-busy = Alula 或另一个 alula-host 正在使用 { $dir }。两个程序同时用会互相覆盖记录，请先退出那一个。
host-config-problem = 设置有问题：{ $problem }
host-control-failed = 无法接收 pair、devices 等命令：{ $error }
host-started = 已启动，端口 { $port }，{ $count } 台已配对的设备。
host-loopback = 只接受这台机器自己的连接。
host-stopping = 正在退出，先告诉各台设备。
host-stopped = 已退出。
host-notice-hidden = 有一条提示。它可能含有对话内容，没有写进日志，请在手机上查看。
host-pair-started = 开始配对。
host-pair-ended = 配对已结束，没有连上新设备。
host-paired = 已连接「{ $name }」。
host-revoked = 已撤销「{ $name }」。
host-not-running = 服务没有运行。请先运行 alula-host run。
host-unreachable = 连不上服务：{ $error }
host-unsupported = 这个系统上暂时不支持此命令。
host-pair-scan = 用手机上的 App 扫描，或者打开下面的链接。5 分钟内有效，只能用一次。按 Ctrl+C 取消。
host-pair-addresses = 地址：{ $addresses }
host-no-devices = 没有已配对的设备。
host-device-online = 在线
host-device-offline = 离线
host-device-unknown = 没有设备「{ $name }」。用 alula-host devices 查看。
host-device-ambiguous = 有几台设备符合「{ $name }」，请用编号指定。
host-revoke-failed = 没能撤销「{ $name }」。
host-setup-windows = 后台服务在 Windows 上不运行准备命令。
host-desktop-busy = 后台服务 alula-host 正在使用同一份数据，Alula 没有启动。两个程序同时用会互相覆盖记录，请先停止后台服务。
host-access-changed = 「{ $name }」的权限已改为「{ $access }」。
host-status-running = 服务正在运行：版本 { $version }，端口 { $port }，已配对 { $paired } 台设备，{ $online } 台在线。
host-status-old = 这个程序的版本是 { $version }，运行中的还是旧的。方便时重启：{ $command }
host-systemd-missing = 无法运行 systemctl，这台机器可能没有 systemd：{ $error }
host-systemd-failed = systemd 没有接受：{ $error }
host-service-root = 不要用 root 安装。请换成普通用户登录后再运行一次。
host-service-write-failed = 无法写入服务文件：{ $error }
host-service-installed = 已安装并启动，以后会自动启动，出错时自动重启。服务文件：{ $path }
host-service-restart = 服务原来就在运行，没有重启。方便时运行：{ $command }
host-service-linger = 现在要等你登录以后服务才会启动，退出登录时会停止。想让它开机就运行，请运行：{ $command }
host-service-absent = 没有安装系统服务。用 alula-host service install 安装。
host-service-removed = 已停止并去掉系统服务。设置、已配对的设备和会话记录都还在。
host-service-state = 系统服务：{ $active }，自动启动：{ $enabled }
host-agent-ready = { $agent }：可以用，{ $path }
host-agent-signed-out = { $agent }：已安装，但没有登录，{ $path }。请运行：{ $command }
host-agent-unknown = { $agent }：已安装，无法确定有没有登录，{ $path }。没登录过的话请运行：{ $command }
host-agent-missing = { $agent }：没有安装。安装：{ $how }
host-agent-install-antigravity = 照 Antigravity 官网的说明安装 agy
host-agent-gateway =
    用网关或 API 密钥的不用登录，自己填好配置再重启服务，上面可能仍写着没有登录：
      Claude       在 { $file } 里写 ANTHROPIC_BASE_URL=… 和 ANTHROPIC_AUTH_TOKEN=…，每行一个
      Codex        在 ~/.codex/config.toml 里写 model_provider 和 [model_providers.…]，密钥的变量也写在上面那个文件里
      Antigravity  在 ~/.gemini/antigravity-cli/settings.json 里写 "modelProvider": "gemini"，照它的说明填接口
    这个文件要只有自己能读（chmod 600）。装在别处的 Agent，在设置里填程序的位置。
