//! 用 DPAPI 加密的文件：只有同一台电脑上的同一个用户解得开。

#![allow(unsafe_code, reason = "DPAPI 只有 C 接口")]

use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use alula_remote::Zeroizing;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};

fn file(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.bin"))
}

pub(super) fn load(dir: &Path, name: &str) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
    match std::fs::read(file(dir, name)) {
        Ok(sealed) => match unseal(name, &sealed) {
            Some(plain) => Ok(Some(plain)),
            None => Err(super::damaged("DPAPI could not decrypt it")),
        },
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub(super) fn save(dir: &Path, name: &str, plain: &[u8]) -> io::Result<()> {
    let sealed = seal(name, plain)?;
    std::fs::create_dir_all(dir)?;
    // 先写完临时文件再改名，断电时不会留下半个文件。
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(&sealed)?;
    temp.as_file().sync_all()?;
    temp.persist(file(dir, name)).map_err(|e| e.error)?;
    Ok(())
}

pub(super) fn remove(dir: &Path, name: &str) -> io::Result<()> {
    match std::fs::remove_file(file(dir, name)) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn blob(bytes: &[u8]) -> io::Result<CRYPT_INTEGER_BLOB> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).map_err(|_| ErrorKind::InvalidInput)?,
        // 只当输入用，系统不会写它。
        pbData: bytes.as_ptr().cast_mut(),
    })
}

fn empty() -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    }
}

/// 复制系统分配的 `blob`，把它清零再释放。
fn take(blob: &CRYPT_INTEGER_BLOB) -> Zeroizing<Vec<u8>> {
    if blob.pbData.is_null() {
        return Zeroizing::new(Vec::new());
    }
    // SAFETY: 调用成功时系统分配了 `cbData` 字节并写满，此后只有这里用它。
    let bytes = unsafe { std::slice::from_raw_parts_mut(blob.pbData, blob.cbData as usize) };
    let copy = Zeroizing::new(bytes.to_vec());
    for byte in bytes {
        // SAFETY: `byte` 是有效的引用；用易失写，免得清零被优化掉。
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    // SAFETY: 由 DPAPI 用 `LocalAlloc` 分配，此后不再使用。
    unsafe { LocalFree(blob.pbData.cast()) };
    copy
}

/// 加密。名字也参与，两个文件的内容对调就解不开。
fn seal(name: &str, plain: &[u8]) -> io::Result<Vec<u8>> {
    let (input, extra, mut out) = (blob(plain)?, blob(name.as_bytes())?, empty());
    // SAFETY: 输入的指针和长度描述有效的内存，`out` 是有效的输出指针，其余按文档可以为空。
    let done = unsafe {
        CryptProtectData(
            &input,
            null(),
            &extra,
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    if done == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(take(&out).to_vec())
}

/// 解密；内容坏了、换了用户或电脑时为 `None`。
fn unseal(name: &str, sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let (input, extra, mut out) = (blob(sealed).ok()?, blob(name.as_bytes()).ok()?, empty());
    // SAFETY: 同 `seal`；不要说明文字，对应的参数为空。
    let done = unsafe {
        CryptUnprotectData(
            &input,
            null_mut(),
            &extra,
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    (done != 0).then(|| take(&out))
}
