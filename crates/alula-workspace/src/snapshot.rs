use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};
use winc_editor::{
    format::Cancel,
    git::{Git, Head},
};

/// Store only hashes of paths and contents, never file data or prompts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub root: PathBuf,
    pub branch: Option<String>,
    pub head: Option<String>,
    files: BTreeMap<String, (String, bool)>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Delta {
    pub before: usize,
    pub added: usize,
    pub modified: usize,
    pub overlap: usize,
    pub remaining: usize,
    pub head_changed: bool,
    pub branch_changed: bool,
}

fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn fingerprint(path: &Path, status: &str, index: &[u8]) -> io::Result<String> {
    let mut digest = Sha256::new();
    digest.update(status);
    digest.update(index);
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_symlink() => {
            digest.update(fs::read_link(path)?.as_os_str().as_encoded_bytes())
        }
        Ok(m) if m.is_file() => {
            io::copy(&mut fs::File::open(path)?, &mut digest)?;
        }
        Ok(_) => digest.update(b"special"),
        Err(e) if e.kind() == io::ErrorKind::NotFound => digest.update(b"missing"),
        Err(e) => return Err(e),
    }
    Ok(format!("{:x}", digest.finalize()))
}

impl Snapshot {
    pub fn still_here(&self, root: &Path) -> bool {
        let Some(admin) = winc_editor::git::task_workspace::admin(root) else {
            return false;
        };
        let Ok(current) = fs::read_to_string(admin.join("HEAD")) else {
            return false;
        };
        match &self.branch {
            Some(branch) => current.trim() == format!("ref: refs/heads/{branch}"),
            None => Some(current.trim()) == self.head.as_deref(),
        }
    }

    pub fn capture(git: &Git, root: &Path) -> Result<Self, String> {
        let status = git.status(root, &Cancel::default())?;
        let branch = match status.head {
            Some(Head::Branch(name)) => Some(name),
            _ => None,
        };
        let mut files = BTreeMap::new();
        let raw = if status.entries.iter().any(|e| e.staged.is_some()) {
            git.task_index(root)?
        } else {
            Vec::new()
        };
        let mut fields = raw.split(|b| *b == 0);
        let mut index = BTreeMap::new();
        while let (Some(meta), Some(path)) = (fields.next(), fields.next()) {
            index.insert(path, meta);
        }
        for e in status.entries {
            let relative = e.path.strip_prefix(root).map_err(|err| err.to_string())?;
            let key = relative
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/");
            let meta = index.get(key.as_bytes()).copied().unwrap_or_default();
            let kind = format!("{:?}/{:?}/{:?}", e.staged, e.unstaged, e.from);
            let stamp = fingerprint(&e.path, &kind, meta).map_err(|err| err.to_string())?;
            files.insert(
                hash(key.as_bytes()),
                (stamp, e.untracked() || meta.ends_with(b" A")),
            );
        }
        Ok(Self {
            root: root.to_owned(),
            branch,
            head: status.oid,
            files,
        })
    }

    pub fn compare(&self, now: &Self) -> Delta {
        let mut delta = Delta {
            before: self.files.len(),
            added: 0,
            modified: 0,
            overlap: 0,
            remaining: now.files.len(),
            head_changed: self.head != now.head,
            branch_changed: self.branch != now.branch,
        };
        for (path, value) in &now.files {
            match self.files.get(path) {
                Some(old) if old == value => (),
                Some(_) => delta.overlap += 1,
                None if value.1 => delta.added += 1,
                None => delta.modified += 1,
            }
        }
        delta.overlap += self
            .files
            .keys()
            .filter(|k| !now.files.contains_key(*k))
            .count();
        delta
    }

    fn file(root: &Path, branch: &str) -> Option<PathBuf> {
        let id = hash(format!("{}\0{branch}", root.display()).as_bytes());
        Some(
            winc_config::state_path()?
                .parent()?
                .join("workspaces")
                .join(format!("{id}.json")),
        )
    }

    pub fn save_session(&self, dir: &Path, backend: &str, id: &str) -> io::Result<()> {
        let key = format!("session:{backend}:{id}");
        if Self::file(dir, &key).is_some_and(|p| p.exists()) {
            return Ok(());
        }
        self.save(dir, &key)
    }

    pub fn load_session(dir: &Path, backend: &str, id: &str) -> Option<Self> {
        Self::load(dir, &format!("session:{backend}:{id}"))
    }

    pub fn save(&self, root: &Path, branch: &str) -> io::Result<()> {
        let file = Self::file(root, branch).ok_or_else(|| io::Error::other("state_path"))?;
        let dir = file.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut tmp, self)?;
        tmp.persist(file)?;
        Ok(())
    }

    pub fn load(root: &Path, branch: &str) -> Option<Self> {
        serde_json::from_reader(fs::File::open(Self::file(root, branch)?).ok()?).ok()
    }
}
