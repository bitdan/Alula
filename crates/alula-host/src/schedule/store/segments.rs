//! 每段从最早的执行起按编号划分，段内和内存一样按新到旧排列。
//! 写完所有新段才提交主索引。中途退出留下的未引用段在重试时可安全覆盖。
use super::*;
use std::path::Path;

const SIZE: usize = 10;

pub(super) fn write(path: &Path, data: &Json) -> Result<(), Error> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or(Error::Storage)?)
        .map_err(|_| Error::Storage)?;
    tmp.write_all(data.compact().as_bytes())
        .and_then(|()| tmp.as_file().sync_all())
        .map_err(|_| Error::Storage)?;
    tmp.persist(path).map_err(|_| Error::Storage)?;
    Ok(())
}

impl Store {
    fn segment(&self, id: u64, first: usize) -> PathBuf {
        self.file.with_file_name(format!("runs-{id}-{first}.json"))
    }

    pub(super) fn restore(&mut self, task: &mut Task, item: &Json) -> Option<()> {
        let sealed: usize = text(item, "sealed")?.parse().ok()?;
        if !sealed.is_multiple_of(SIZE) {
            return None;
        }
        for start in (0..sealed).step_by(SIZE).rev() {
            let first = start + 1;
            let bytes = std::fs::read_to_string(self.segment(task.id, first)).ok()?;
            let data = Json::parse(&bytes)?;
            let runs = data.get("runs")?.as_array()?;
            if text(&data, "version")? != "1"
                || text(&data, "task")?.parse::<u64>().ok()? != task.id
                || text(&data, "first")?.parse::<usize>().ok()? != first
                || runs.len() != SIZE
            {
                return None;
            }
            for value in runs {
                let run = Run::read(value)?;
                if run.outcome.active() {
                    return None;
                }
                task.runs.push(run);
            }
        }
        self.sealed.insert(task.id, sealed);
        Some(())
    }

    pub(super) fn stage(&self, task: &Task) -> Result<usize, Error> {
        let mut sealed = self.sealed.get(&task.id).copied().unwrap_or_default();
        let tail = task.runs.len().checked_sub(sealed).ok_or(Error::Storage)?;
        for block in task.runs[..tail].rchunks_exact(SIZE) {
            // 长时间等待审批时，后续的跳过记录不能使仍会更新的执行提前封存。
            if block.iter().any(|r| r.outcome.active()) {
                break;
            }
            let first = sealed + 1;
            let data = Json::object([
                ("version", string(1)),
                ("task", string(task.id)),
                ("first", string(first)),
                ("runs", Json::Array(block.iter().map(Run::json).collect())),
            ]);
            write(&self.segment(task.id, first), &data)?;
            sealed += SIZE;
        }
        Ok(sealed)
    }

    pub(super) fn commit(&mut self, sealed: std::collections::BTreeMap<u64, usize>) {
        for (id, count) in std::mem::replace(&mut self.sealed, sealed) {
            if !self.sealed.contains_key(&id) {
                for start in (0..count).step_by(SIZE) {
                    let _ = std::fs::remove_file(self.segment(id, start + 1));
                }
            }
        }
    }
}
