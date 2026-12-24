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
      alula-host revoke <device>
          Revoke a device by name or ID
      alula-host --help | --version
host-bad-arguments = Invalid arguments: { $what }
host-as-root = Running as root. Agents can read and change every file on this machine. A separate regular user is recommended.
host-no-home = Couldn’t find the home directory, so there is nowhere to keep data.
host-data-failed = Couldn’t use the data folder { $dir }: { $error }
host-data-busy = Alula or another alula-host is using { $dir }. Two programs would overwrite each other’s records. Quit the other one first.
host-config-problem = Problem in settings: { $problem }
host-control-failed = Couldn’t accept the pair, devices and revoke commands: { $error }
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
