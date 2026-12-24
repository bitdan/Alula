//! 权限为 `0600` 的文件。内容没有加密，见上一层的说明。

use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

use alula_remote::Zeroizing;

fn file(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.bin"))
}

pub(super) fn load(dir: &Path, name: &str) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
    let mut file = match std::fs::File::open(file(dir, name)) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut bytes = Zeroizing::new(Vec::new());
    file.read_to_end(&mut bytes)?;
    // 不会存空的内容：空文件是坏了。
    if bytes.is_empty() {
        return Err(super::damaged("the file is empty"));
    }
    Ok(Some(bytes))
}

pub(super) fn save(dir: &Path, name: &str, plain: &[u8]) -> io::Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    // 先写完临时文件再改名，断电时不会留下半个文件。临时文件一创建就只有自己能读。
    let mut temp = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o600))
        .tempfile_in(dir)?;
    temp.write_all(plain)?;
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
