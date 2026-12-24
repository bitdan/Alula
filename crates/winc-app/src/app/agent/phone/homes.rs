//! 手机上的会话按项目分组：子目录和链接的工作树算在主工作树下，和电脑上「会话」视图里一样。
//!
//! 目录属于哪个仓库要读盘，在后台查；查到以前先按目录分。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use alula_remote as remote;

use crate::app::agent::chat::saved::dir_key;

/// 目录，和它所在的仓库的主工作树。
type Found = (String, PathBuf);

/// 查过的目录。
#[derive(Debug, Default)]
pub(crate) struct Homes {
    known: HashMap<String, remote::Project>,
    asked: HashSet<String>,
    found: Arc<Mutex<Vec<Found>>>,
}

impl Homes {
    /// 把各会话的项目从目录换成仓库，返回还没查过的目录。
    pub(crate) fn place(&mut self, views: &mut [remote::Session]) -> Vec<String> {
        let found = std::mem::take(&mut *lock(&self.found));
        for (dir, home) in found {
            let name = winc_editor::git::repo_name(&home);
            let path = dir_key(&home);
            self.known.insert(dir, remote::Project { path, name });
        }
        let mut new = Vec::new();
        for project in views.iter_mut().filter_map(|view| view.project.as_mut()) {
            if let Some(home) = self.known.get(&project.path) {
                project.clone_from(home);
            } else if self.asked.insert(project.path.clone()) {
                new.push(project.path.clone());
            }
        }
        new
    }

    /// 在后台查 `dirs`，每查到一个就 `wake` 一次，下次 [`Homes::place`] 时用上。
    pub(crate) fn look_up(&self, dirs: Vec<String>, wake: impl Fn() + Send + 'static) {
        let found = Arc::clone(&self.found);
        winc_editor::background::spawn_blocking(move || {
            for dir in dirs {
                if let Some(home) = winc_editor::git::project_root(Path::new(&dir)) {
                    lock(&found).push((dir, home));
                    wake();
                }
            }
        });
    }
}

fn lock(found: &Mutex<Vec<Found>>) -> std::sync::MutexGuard<'_, Vec<Found>> {
    found.lock().unwrap_or_else(PoisonError::into_inner)
}
