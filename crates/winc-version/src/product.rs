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

/// 带构建序号的版本，如 `0.3.1030.2`；用于检查更新和界面显示。
///
/// 发布时由 `WINC_BUILD_VERSION` 传入（`release/common/alula-updates.mjs`）：同一上游版本会发布
/// 多次，标签 `alula-v0.3.1030-2` 对应 `0.3.1030.2`。写成 `-2` 会被当作预发布版。没有传入时为
/// [`VERSION`](crate::VERSION)；插件兼容、服务程序的文件名和更新日志仍用后者。
pub const BUILD_VERSION: &str = build_version(option_env!("WINC_BUILD_VERSION"));

/// 传入的版本为空时也退回 [`VERSION`](crate::VERSION)。
const fn build_version(given: Option<&'static str>) -> &'static str {
    match given {
        Some(version) if !version.is_empty() => version,
        _ => crate::VERSION,
    }
}

/// 源代码仓库。
pub const REPOSITORY: &str = "https://github.com/bitdan/Alula";

/// 上游产品的名称。
pub const UPSTREAM_NAME: &str = "Winc";

/// 上游产品的命令名，也是它的数据目录名；首次运行时从那里导入设置。
pub const UPSTREAM_DIR: &str = "winc";

/// 上游的源代码仓库。
pub const UPSTREAM_REPOSITORY: &str = "https://github.com/DEEIX-AI/Winc";

#[cfg(test)]
mod tests {
    use super::*;

    /// 没有传入或传入空值时退回产品版本号，传入时原样采用。
    #[test]
    fn build_version_falls_back_to_the_product_version() {
        assert_eq!(build_version(None), crate::VERSION);
        assert_eq!(build_version(Some("")), crate::VERSION);
        assert_eq!(build_version(Some("0.3.1030.2")), "0.3.1030.2");
    }
}
