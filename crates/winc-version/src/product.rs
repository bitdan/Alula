//! 产品的身份：名字、命令名、数据目录名和各链接。
//!
//! Alula 是 Winc 的修改版。用户看得到的名字和系统中的标识都取自这里，内部的 crate 名、`WINC_*`
//! 环境变量、项目里的 `.winc` 目录和各种协议仍沿用上游的写法，便于合并上游。安装脚本
//! （`release/windows`）另写了一份，改名时一起改。

/// 产品名称，用于界面文字。
pub const NAME: &str = "Alula";

/// 命令名，也是可执行文件名（不含扩展名）、链接的前缀和单实例通道的前缀。
pub const COMMAND: &str = "alula";

/// 用户目录中存放配置、状态和缓存的目录名。
pub const DIR: &str = COMMAND;

/// 源代码仓库。
pub const REPOSITORY: &str = "https://github.com/bitdan/Alula";

/// 上游产品的名称。
pub const UPSTREAM_NAME: &str = "Winc";

/// 上游产品的命令名，也是它的数据目录名；首次运行时从那里导入设置。
pub const UPSTREAM_DIR: &str = "winc";

/// 上游的源代码仓库。
pub const UPSTREAM_REPOSITORY: &str = "https://github.com/DEEIX-AI/Winc";
