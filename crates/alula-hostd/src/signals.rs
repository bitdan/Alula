//! 退出的信号：`SIGTERM`、`SIGINT`（Ctrl+C）和 `SIGHUP`（终端关了）。

#![allow(unsafe_code, reason = "登记信号的处理函数只有系统接口")]

use std::io;

/// 收到要退出的信号时在另一个线程上调用 `quit`。只调用一次。
///
/// # Errors
///
/// 系统不让登记时返回错误。
pub fn on_quit(quit: impl FnOnce() + Send + 'static) -> io::Result<()> {
    imp::on_quit(quit)
}

/// 正在以 root 运行。
pub fn is_root() -> bool {
    imp::is_root()
}

/// 当前用户的编号；Windows 上没有，是 0。
pub fn user() -> u32 {
    imp::user()
}

#[cfg(unix)]
mod imp {
    use std::io::{self, Read};
    use std::os::fd::IntoRawFd;
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::{AtomicI32, Ordering};

    /// 处理函数往这里写一个字节，叫醒等着的线程。
    static WAKE: AtomicI32 = AtomicI32::new(-1);

    extern "C" fn handle(_: libc::c_int) {
        let fd = WAKE.load(Ordering::Relaxed);
        // SAFETY: `write` 可以在信号处理函数里调用；`fd` 一直开着，写的是一个字节的静态数据。
        unsafe { libc::write(fd, b"q".as_ptr().cast(), 1) };
    }

    pub fn on_quit(quit: impl FnOnce() + Send + 'static) -> io::Result<()> {
        let (mut woken, wake) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        WAKE.store(wake.into_raw_fd(), Ordering::Relaxed);
        for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            register(signal)?;
        }
        std::thread::Builder::new()
            .name("signals".to_owned())
            .spawn(move || {
                if woken.read_exact(&mut [0]).is_ok() {
                    quit();
                }
            })
            .map(drop)
    }

    fn register(signal: libc::c_int) -> io::Result<()> {
        // SAFETY: 全零是有效的 `sigaction`；两个指针在调用期间有效，处理函数只调用 `write`。
        let done = unsafe {
            let mut old: libc::sigaction = std::mem::zeroed();
            if libc::sigaction(signal, std::ptr::null(), &mut old) == 0
                && old.sa_sigaction == libc::SIG_IGN
            {
                // `nohup` 要求忽略 `SIGHUP`，照办。
                return Ok(());
            }
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = handle as *const () as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(signal, &action, std::ptr::null_mut())
        };
        match done {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub fn is_root() -> bool {
        user() == 0
    }

    pub fn user() -> u32 {
        // SAFETY: 没有参数，总是成功。
        unsafe { libc::geteuid() }
    }
}

#[cfg(windows)]
mod imp {
    use std::io;
    use std::sync::Mutex;

    use windows_sys::Win32::Foundation::{BOOL, TRUE};
    use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;

    type Quit = Box<dyn FnOnce() + Send>;

    static QUIT: Mutex<Option<Quit>> = Mutex::new(None);

    unsafe extern "system" fn handle(_: u32) -> BOOL {
        let quit = QUIT.lock().ok().and_then(|mut quit| quit.take());
        if let Some(quit) = quit {
            quit();
        }
        TRUE
    }

    pub fn on_quit(quit: impl FnOnce() + Send + 'static) -> io::Result<()> {
        if let Ok(mut slot) = QUIT.lock() {
            *slot = Some(Box::new(quit));
        }
        // SAFETY: `handle` 是静态的函数，签名符合要求。
        match unsafe { SetConsoleCtrlHandler(Some(handle), TRUE) } {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        }
    }

    pub fn is_root() -> bool {
        false
    }

    pub fn user() -> u32 {
        0
    }
}
