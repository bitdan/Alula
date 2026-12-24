//! 命令行参数。

use alula_remote::Access;

/// 要做的事。
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// 运行服务。
    Run {
        /// 用这个端口，不用设置里的。
        port: Option<u16>,
        /// 只听回环地址。
        loopback: bool,
    },
    /// 装成系统服务。
    Install,
    /// 去掉系统服务。
    Uninstall,
    /// 服务和各家 Agent 现在怎样。
    Status,
    /// 让运行中的服务做一件事。
    Ask(Ask),
    /// 显示用法。
    Help,
    /// 显示版本。
    Version,
}

/// 交给运行中的服务做的事。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// 配对，配上以后给这个权限。
    Pair(Access),
    /// 列出设备。
    Devices,
    /// 撤销设备，写的是名字或编号。
    Revoke(String),
    /// 改设备的权限，写的是名字或编号。
    Access(String, Access),
    /// 服务的版本、端口和设备数。
    Status,
}

/// 命令行里权限的写法。
pub fn access(name: &str) -> Option<Access> {
    match name {
        "read" => Some(Access::Read),
        "operate" => Some(Access::Operate),
        "full-auto" => Some(Access::FullAuto),
        _ => None,
    }
}

/// [`access`] 的反面。
pub fn access_name(access: Access) -> &'static str {
    match access {
        Access::Read => "read",
        Access::Operate => "operate",
        Access::FullAuto => "full-auto",
    }
}

/// 解析程序名之后的参数。
///
/// # Errors
///
/// 不认识时返回不对的那一处；什么都没写时是空的。
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let name = args.next().unwrap_or_default();
    let command = match name.as_str() {
        "run" => {
            let (mut port, mut loopback) = (None, false);
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--port" => {
                        let value = args.next().ok_or(arg)?;
                        port = Some(value.parse().map_err(|_| value)?);
                    }
                    "--loopback" => loopback = true,
                    _ => return Err(arg),
                }
            }
            Command::Run { port, loopback }
        }
        "pair" => {
            let mut given = Access::Operate;
            while let Some(arg) = args.next() {
                if arg != "--access" {
                    return Err(arg);
                }
                let value = args.next().ok_or(arg)?;
                given = access(&value).ok_or(value)?;
            }
            Command::Ask(Ask::Pair(given))
        }
        "devices" => Command::Ask(Ask::Devices),
        "revoke" => {
            let device = args.next().filter(|d| !d.trim().is_empty()).ok_or(name)?;
            Command::Ask(Ask::Revoke(device))
        }
        "access" => {
            let device = args.next().filter(|d| !d.trim().is_empty()).ok_or(name)?;
            let value = args.next().ok_or_else(|| device.clone())?;
            Command::Ask(Ask::Access(device, access(&value).ok_or(value)?))
        }
        "service" => match args.next().as_deref() {
            Some("install") => Command::Install,
            Some("uninstall") => Command::Uninstall,
            other => return Err(other.unwrap_or("service").to_owned()),
        },
        "status" => Command::Status,
        "--help" | "-h" | "help" => Command::Help,
        "--version" | "-V" => Command::Version,
        _ => return Err(name),
    };
    args.next().map_or(Ok(command), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(line: &str) -> Result<Command, String> {
        parse(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn commands_are_recognised_and_mistakes_are_named() {
        let run = |port, loopback| Ok(Command::Run { port, loopback });
        assert_eq!(given("run"), run(None, false));
        assert_eq!(given("run --loopback --port 0"), run(Some(0), true));
        assert_eq!(given("pair"), Ok(Command::Ask(Ask::Pair(Access::Operate))));
        assert_eq!(
            given("pair --access full-auto"),
            Ok(Command::Ask(Ask::Pair(Access::FullAuto)))
        );
        assert_eq!(given("devices"), Ok(Command::Ask(Ask::Devices)));
        assert_eq!(
            given("revoke phone"),
            Ok(Command::Ask(Ask::Revoke("phone".into())))
        );
        assert_eq!(
            given("access phone read"),
            Ok(Command::Ask(Ask::Access("phone".into(), Access::Read)))
        );
        assert_eq!(given("service install"), Ok(Command::Install));
        assert_eq!(given("service uninstall"), Ok(Command::Uninstall));
        assert_eq!(given("status"), Ok(Command::Status));
        for (line, wrong) in [
            ("access phone", "phone"),
            ("access phone all", "all"),
            ("service", "service"),
            ("service start", "start"),
            ("", ""),
            ("start", "start"),
            ("run --port", "--port"),
            ("run --port 70000", "70000"),
            ("pair --access all", "all"),
            ("pair now", "now"),
            ("revoke", "revoke"),
            ("devices all", "all"),
        ] {
            assert_eq!(given(line), Err(wrong.to_owned()), "{line}");
        }
    }
}
