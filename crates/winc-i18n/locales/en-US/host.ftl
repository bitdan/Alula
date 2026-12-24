## Command line and log of the alula-host background service.

host-usage =
    Usage:
      alula-host run [--port <port>] [--loopback]
          Run the service until Ctrl+C or SIGTERM.
          --port       Use this port instead of the one in settings; 0 picks any free port
          --loopback   Only accept connections from this machine
      alula-host pair [--access read|operate|full-auto]
          Show a QR code and link for pairing. Access defaults to operate
      alula-host devices
          List paired devices
      alula-host access <device> read|operate|full-auto
          Change what a device may do, effective immediately
      alula-host revoke <device>
          Revoke a device by name or ID
      alula-host status
          Check the service and whether each agent is ready
      alula-host service install|uninstall
          Install or remove the system service (Linux, systemd)
      alula-host --help | --version
host-bad-arguments = Invalid arguments: { $what }
host-as-root = Running as root. Agents can read and change every file on this machine. A separate regular user is recommended.
host-no-home = Couldn’t find the home directory, so there is nowhere to keep data.
host-data-failed = Couldn’t use the data folder { $dir }: { $error }
host-data-busy = Alula or another alula-host is using { $dir }. Two programs would overwrite each other’s records. Quit the other one first.
host-config-problem = Problem in settings: { $problem }
host-control-failed = Couldn’t accept pair, devices and other commands: { $error }
host-started = Started on port { $port }. Paired devices: { $count }.
host-loopback = Only accepting connections from this machine.
host-stopping = Quitting. Telling devices first.
host-stopped = Stopped.
host-notice-hidden = There is a notice. It may contain conversation text, so it was left out of the log. Check your phone.
host-pair-started = Pairing started.
host-pair-ended = Pairing ended without a new device.
host-paired = Connected to “{ $name }”.
host-revoked = Revoked “{ $name }”.
host-not-running = The service isn’t running. Start it with alula-host run.
host-unreachable = Couldn’t reach the service: { $error }
host-unsupported = This command isn’t supported on this system yet.
host-pair-scan = Scan this with the app on your phone, or open the link below. It works once, within 5 minutes. Press Ctrl+C to cancel.
host-pair-addresses = Addresses: { $addresses }
host-no-devices = No paired devices.
host-device-online = online
host-device-offline = offline
host-device-unknown = No device “{ $name }”. Run alula-host devices to see them.
host-device-ambiguous = Several devices match “{ $name }”. Use the ID instead.
host-revoke-failed = Couldn’t revoke “{ $name }”.
host-setup-windows = The background service doesn’t run setup commands on Windows.
host-desktop-busy = Alula didn’t start because the alula-host background service is using the same data. Two programs would overwrite each other’s records. Stop the service first.
host-access-changed = Access for “{ $name }” is now “{ $access }”.
host-status-running = The service is running: version { $version }, port { $port }, { $paired } paired devices, { $online } online.
host-status-old = This program is version { $version }, but the running service is older. Restart it when convenient: { $command }
host-systemd-missing = Couldn’t run systemctl. This machine may not use systemd: { $error }
host-systemd-failed = systemd refused: { $error }
host-service-root = Don’t install as root. Sign in as a regular user and run this again.
host-service-write-failed = Couldn’t write the service file: { $error }
host-service-installed = Installed and started. It starts automatically and restarts after errors. Service file: { $path }
host-service-restart = The service was already running and wasn’t restarted. When convenient, run: { $command }
host-service-linger = For now the service starts when you sign in and stops when you sign out. To run it from boot, run: { $command }
host-service-absent = The system service isn’t installed. Install it with alula-host service install.
host-service-removed = Stopped and removed the system service. Settings, paired devices and session records are kept.
host-service-state = System service: { $active }, automatic start: { $enabled }
host-agent-ready = { $agent }: ready, { $path }
host-agent-signed-out = { $agent }: installed but not signed in, { $path }. Run: { $command }
host-agent-unknown = { $agent }: installed, sign-in unknown, { $path }. If you haven’t signed in, run: { $command }
host-agent-missing = { $agent }: not installed. To install: { $how }
host-agent-install-antigravity = follow the instructions on the Antigravity website to install agy
host-agent-gateway =
    With a gateway or API key there is no need to sign in. Set it up as below, then restart the service; the lines above may still say signed out:
      Claude       put ANTHROPIC_BASE_URL=… and ANTHROPIC_AUTH_TOKEN=… in { $file }, one per line
      Codex        set model_provider and [model_providers.…] in ~/.codex/config.toml; put its key variable in the file above
      Antigravity  set "modelProvider": "gemini" in ~/.gemini/antigravity-cli/settings.json and follow its guide for the endpoint
    Make that file readable only by you (chmod 600). If an agent is installed somewhere else, set its path in settings.
