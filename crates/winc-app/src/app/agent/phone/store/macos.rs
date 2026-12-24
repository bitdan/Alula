//! 钥匙串中的通用密码条目。

use std::io;
use std::path::Path;

use alula_remote::Zeroizing;
use security_framework::base::Error;
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};

/// 条目所属的服务名，用户在「钥匙串访问」里按它查找。
const SERVICE: &str = "Alula Phone Remote";
/// `errSecItemNotFound`：没有这个条目。
const NOT_FOUND: i32 = -25300;

fn failed(e: &Error) -> io::Error {
    io::Error::other(e.to_string())
}

pub(super) fn load(_dir: &Path, name: &str) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
    match get_generic_password(SERVICE, name) {
        Ok(bytes) if bytes.is_empty() => Err(super::damaged("the item is empty")),
        Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(e) => Err(failed(&e)),
    }
}

pub(super) fn save(_dir: &Path, name: &str, plain: &[u8]) -> io::Result<()> {
    set_generic_password(SERVICE, name, plain).map_err(|e| failed(&e))
}

pub(super) fn remove(_dir: &Path, name: &str) -> io::Result<()> {
    match delete_generic_password(SERVICE, name) {
        Err(e) if e.code() != NOT_FOUND => Err(failed(&e)),
        _ => Ok(()),
    }
}
