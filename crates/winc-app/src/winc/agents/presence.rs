//! System-wide input counts even when another application has focus.
use std::time::Duration;

const AWAY: Duration = Duration::from_secs(120);

#[cfg(test)]
thread_local! {
    pub(super) static SIMULATED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub(super) fn current() -> Option<bool> {
    #[cfg(test)]
    {
        SIMULATED.get()
    }
    #[cfg(not(test))]
    sample()
}

#[cfg(test)]
#[test]
fn system_probe_accepts_an_unavailable_desktop() {
    let _ = sample();
}

#[cfg(windows)]
#[allow(unsafe_code, reason = "Windows session and input APIs")]
fn sample() -> Option<bool> {
    use windows_sys::Win32::{
        System::{RemoteDesktop::*, SystemInformation::GetTickCount},
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };
    let mut input = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    let mut buf = std::ptr::null_mut();
    let mut len = 0;
    // SAFETY: WTS owns the buffer until WTSFreeMemory. Check both size and union tag.
    unsafe {
        if WTSQuerySessionInformationW(
            std::ptr::null_mut(),
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buf,
            &mut len,
        ) == 0
        {
            return None;
        }
        let info = buf.cast::<WTSINFOEXW>();
        let active =
            if !info.is_null() && len as usize >= size_of::<WTSINFOEXW>() && (*info).Level == 1 {
                let session = (*info).Data.WTSInfoExLevel1;
                Some(
                    session.SessionState == WTSActive
                        && session.SessionFlags as u32 != WTS_SESSIONSTATE_LOCK,
                )
            } else {
                None
            };
        WTSFreeMemory(buf.cast());
        if !active? {
            return Some(false);
        }
        if GetLastInputInfo(&mut input) == 0 {
            return None;
        }
        Some(Duration::from_millis(GetTickCount().wrapping_sub(input.dwTime).into()) < AWAY)
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "CoreGraphics session and input APIs")]
fn sample() -> Option<bool> {
    use std::ffi::{c_char, c_void};
    type Ref = *const c_void;
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGSessionCopyCurrentDictionary() -> Ref;
        fn CGEventSourceSecondsSinceLastEventType(source: i32, event: u32) -> f64;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithCString(allocator: Ref, text: *const c_char, encoding: u32) -> Ref;
        fn CFDictionaryGetValue(dict: Ref, key: Ref) -> Ref;
        fn CFBooleanGetValue(value: Ref) -> u8;
        fn CFRelease(value: Ref);
    }
    // SAFETY: the dictionary retains the borrowed flags. Release only owned references.
    unsafe {
        let dict = CGSessionCopyCurrentDictionary();
        if dict.is_null() {
            return Some(false);
        }
        let flag = |name: &std::ffi::CStr| {
            let key = CFStringCreateWithCString(std::ptr::null(), name.as_ptr(), 0x08000100);
            if key.is_null() {
                return None;
            }
            let value = CFDictionaryGetValue(dict, key);
            CFRelease(key);
            (!value.is_null()).then(|| CFBooleanGetValue(value) != 0)
        };
        let active = flag(c"CGSSessionScreenIsLocked") != Some(true)
            && flag(c"kCGSessionOnConsoleKey") != Some(false);
        CFRelease(dict);
        Some(active && CGEventSourceSecondsSinceLastEventType(0, u32::MAX) < AWAY.as_secs_f64())
    }
}

#[cfg(target_os = "linux")]
fn sample() -> Option<bool> {
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    };
    use std::time::Instant;
    static LAST: Mutex<Option<(Instant, Option<bool>)>> = Mutex::new(None);
    static BUSY: AtomicBool = AtomicBool::new(false);
    let last = *LAST.lock().ok()?;
    if last.is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(1))
        && !BUSY.swap(true, Ordering::Relaxed)
    {
        std::thread::spawn(|| {
            let value = linux_presence().ok();
            if let Ok(mut last) = LAST.lock() {
                *last = Some((Instant::now(), value));
            }
            BUSY.store(false, Ordering::Relaxed);
        });
    }
    last.filter(|(at, _)| at.elapsed() < Duration::from_secs(5))?
        .1
}

#[cfg(target_os = "linux")]
fn linux_presence() -> zbus::Result<bool> {
    use zbus::blocking::{Connection, Proxy};
    let system = Connection::system()?;
    let session = Proxy::new(
        &system,
        "org.freedesktop.login1",
        "/org/freedesktop/login1/session/auto",
        "org.freedesktop.login1.Session",
    )?;
    if session.get_property::<bool>("LockedHint")? || !session.get_property::<bool>("Active")? {
        return Ok(false);
    }
    let bus = Connection::session()?;
    let monitor = Proxy::new(
        &bus,
        "org.gnome.Mutter.IdleMonitor",
        "/org/gnome/Mutter/IdleMonitor/Core",
        "org.gnome.Mutter.IdleMonitor",
    )?;
    let idle: u64 = monitor.call("GetIdletime", &())?;
    Ok(Duration::from_millis(idle) < AWAY)
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn sample() -> Option<bool> {
    None
}
