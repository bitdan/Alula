//! Agent 的进程连同它启动的进程：停下时一起结束，免得它正在跑的命令留在后台、占着工作目录。
//!
//! Unix 上 Agent 自成一个进程组，向整组发信号；Windows 上放进作业对象，终止作业就结束其中的全部
//! 进程（Winc 意外退出、句柄被系统关掉时也一样）。做法同 `winc-lsp` 的 `transport`。

use std::io;
use std::process::{Child, Command};

/// 一棵进程树，释放时结束并回收。
pub(crate) struct Tree {
    child: Child,
    /// 建不成时为空，只能结束 Agent 本身。
    #[cfg(windows)]
    job: Option<std::os::windows::io::OwnedHandle>,
}

impl Tree {
    /// 启动 `command`。Windows 上启动以后才能放进作业，在那之前它启动的进程不在其中。
    pub(crate) fn spawn(command: &mut Command) -> io::Result<Self> {
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(command, 0);
        let child = command.spawn()?;
        Ok(Self {
            #[cfg(windows)]
            job: job_for(&child),
            child,
        })
    }

    /// Agent 的进程，用来取管道。
    pub(crate) fn child(&mut self) -> &mut Child {
        &mut self.child
    }

    #[allow(unsafe_code, reason = "按进程组或作业对象结束 Agent 启动的进程")]
    fn kill(&mut self) {
        let exited = matches!(self.child.try_wait(), Ok(Some(_)));
        #[cfg(unix)]
        if let Ok(group) = libc::pid_t::try_from(self.child.id())
            && may_signal(group, exited)
        {
            // SAFETY: 负的进程号指定进程组。`kill` 只发信号，不访问内存。
            unsafe { libc::kill(-group, libc::SIGKILL) };
        }
        #[cfg(windows)]
        if let Some(job) = &self.job {
            use std::os::windows::io::AsRawHandle;
            // SAFETY: 句柄由 `self` 持有，调用期间有效；只影响作业里的进程。
            unsafe {
                windows_sys::Win32::System::JobObjects::TerminateJobObject(job.as_raw_handle(), 1)
            };
        }
        if !exited {
            let _ = self.child.kill();
        }
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        self.kill();
        let _ = self.child.wait();
    }
}

/// 可以向进程组 `group` 发信号。组长已经回收时（`exited`），组号可能被别的进程复用：确认没有这个
/// 号码的进程才发。
#[cfg(unix)]
#[allow(unsafe_code, reason = "查询组长的进程号是否已被复用")]
fn may_signal(group: libc::pid_t, exited: bool) -> bool {
    // SAFETY: `getpgid` 只查询，不访问内存。
    !exited
        || (unsafe { libc::getpgid(group) } == -1
            && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH))
}

/// 新建关闭时结束其中进程的作业对象，把 `child` 放进去；不成时为 `None`。
#[cfg(windows)]
#[allow(unsafe_code, reason = "调用 Windows API 建立作业对象")]
fn job_for(child: &Child) -> Option<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    // SAFETY: 两个参数都可以为空：默认的安全属性，不命名。失败时返回空句柄。
    let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if raw.is_null() {
        return None;
    }
    // SAFETY: `raw` 是刚建立的有效句柄，此后由 `OwnedHandle` 关闭。
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    // SAFETY: 全零是这个结构的合法值，表示没有限制。
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let size = u32::try_from(std::mem::size_of_val(&limits)).ok()?;
    // SAFETY: 指针指向大小为 `size` 的有效结构。
    let set = unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            size,
        )
    };
    // SAFETY: 两个句柄分别由 `job` 和 `child` 持有，调用期间有效。
    let assigned = set != 0
        && unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } != 0;
    assigned.then_some(job)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    #[test]
    fn dropping_the_tree_also_ends_what_the_process_started() {
        // 孙进程拿着同一个管道：它还活着，管道就读不到头。
        let mut command = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", "ping -n 30 127.0.0.1 & rem"]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", "echo up; sleep 30; true"]);
            c
        };
        let mut tree = Tree::spawn(command.stdout(Stdio::piped())).unwrap();
        let mut out = tree.child().stdout.take().unwrap();
        // 等孙进程写出东西来，确定它已经启动。
        out.read_exact(&mut [0]).unwrap();
        let start = Instant::now();
        drop(tree);
        out.read_to_end(&mut Vec::new()).unwrap();
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
