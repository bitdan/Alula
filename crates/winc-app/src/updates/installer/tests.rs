//! `installer` 的测试：区分安装版与便携版的标记，校验通过的安装包保留到退出时使用。

use ed25519_dalek::{Signer, SigningKey};

use super::super::tests::{file_url, has_curl};
use super::*;

/// 验证通过后安装包留在目录中，签名不对时删除整个目录。
///
/// 没有 `curl` 时（下载命令不可用）跳过这个测试。
#[test]
fn a_verified_installer_is_kept_for_exit() {
    if !has_curl() {
        return;
    }
    let root = std::env::temp_dir().join(format!("winc-installer-{}", std::process::id()));
    let dir = root.join("update");
    std::fs::create_dir_all(&root).unwrap();
    let served = root.join("served.exe");
    let bytes = b"new installer".to_vec();
    std::fs::write(&served, &bytes).unwrap();
    let key = SigningKey::from_bytes(&[7; 32]);
    let item = Item {
        version: "9.9.9".into(),
        url: file_url(&served),
        length: bytes.len() as u64,
        signature: key.sign(&bytes).to_bytes(),
    };

    let other = SigningKey::from_bytes(&[9; 32]).verifying_key();
    assert!(prepare_in(&dir, &item, &other, Kind::Nsis, &|_| {}).is_err());
    assert!(!dir.exists());

    let setup = prepare_in(&dir, &item, &key.verifying_key(), Kind::Nsis, &|_| {}).unwrap();
    assert_eq!(std::fs::read(&setup).unwrap(), bytes);
    assert_eq!(setup.extension().unwrap(), "exe");
    let setup = prepare_in(&dir, &item, &key.verifying_key(), Kind::Msi, &|_| {}).unwrap();
    assert_eq!(setup.extension().unwrap(), "msi");
    assert_eq!(std::fs::read(&setup).unwrap(), bytes);
    // 核对过的内容的摘要记了下来，安装前由更新进程再比对。
    let verified = VERIFIED.lock().unwrap().clone();
    let sha256 = "8c2c3f289557cbc430c7b0b40c01a0a0b535fa68c1abdff3cecf6d2d8eb5a7d2";
    assert_eq!(verified, Some((setup, sha256.to_owned())));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn last_install_error_is_read_once_and_cleared() {
    let dir = std::env::temp_dir().join(format!("winc-installer-err-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("install-error.log");
    std::fs::write(
        &log,
        "\u{feff}installer failed with 1603\r\nstack trace\r\n",
    )
    .unwrap();

    assert_eq!(
        take_last_error_in(&dir).as_deref(),
        Some("installer failed with 1603")
    );
    assert!(!log.exists());
    assert_eq!(take_last_error_in(&dir), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 更新进程把失败的原因写在更新包旁边，下次启动从同一个目录读出；目录名随产品名。
#[test]
fn a_failed_install_is_reported_on_the_next_start() {
    assert_eq!(update_dir(), std::env::temp_dir().join("alula-update"));

    let root = std::env::temp_dir().join(format!("winc-installer-fail-{}", std::process::id()));
    let dir = root.join("update");
    std::fs::create_dir_all(&dir).unwrap();
    let setup = dir.join("winc-setup.exe");
    std::fs::write(&setup, b"not the verified package").unwrap();
    let exe = root.join("alula.exe");
    std::fs::write(&exe, b"installed").unwrap();
    let mut parent = Command::new("cmd").args(["/c", "exit"]).spawn().unwrap();
    parent.wait().unwrap();

    // 摘要不符：更新进程不运行更新包，也不动已安装的程序。
    let status = Command::new(system_powershell())
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(include_str!("update.ps1"))
        .env("WINC_UPDATE_PARENT", parent.id().to_string())
        .env("WINC_UPDATE_SETUP", &setup)
        .env("WINC_UPDATE_SHA256", digest(b"the verified package"))
        .env("WINC_UPDATE_EXE", &exe)
        .env("WINC_UPDATE_KIND", "nsis")
        .env("WINC_UPDATE_RELAUNCH", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(1));
    let error = take_last_error_in(&dir).unwrap();
    assert!(error.contains("changed after it was verified"), "{error}");
    assert_eq!(std::fs::read(&exe).unwrap(), b"installed");
    let _ = std::fs::remove_dir_all(&root);
}

/// 更新进程等安装目录中的程序退出，等的名字须包括本产品的主程序。
#[test]
fn the_updater_waits_for_this_product() {
    let names = include_str!("update.ps1")
        .split_once("Get-Process -Name ")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .unwrap();
    assert!(
        names
            .split(',')
            .any(|n| n == winc_version::product::COMMAND)
    );
}
