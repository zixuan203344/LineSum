//! Only consult the OS clock on an explicit insert or when a group is created.
//! Store the resulting text, never a live date that changes on reopening.

struct LocalTime {
    year: u16,
    month: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
}

#[cfg(windows)]
fn now() -> Option<LocalTime> {
    use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};
    let mut time = SYSTEMTIME::default();
    // SAFETY: GetLocalTime fills this writable SYSTEMTIME before returning.
    unsafe { GetLocalTime(&mut time) };
    Some(LocalTime {
        year: time.wYear,
        month: time.wMonth,
        day: time.wDay,
        hour: time.wHour,
        minute: time.wMinute,
        second: time.wSecond,
    })
}

#[cfg(unix)]
fn now() -> Option<LocalTime> {
    let mut value = std::mem::MaybeUninit::uninit();
    // SAFETY: localtime_r initializes our own tm on success (no shared state).
    let time = unsafe {
        let instant = libc::time(std::ptr::null_mut());
        if instant == -1 || libc::localtime_r(&instant, value.as_mut_ptr()).is_null() {
            return None;
        }
        value.assume_init()
    };
    Some(LocalTime {
        year: (time.tm_year + 1900) as u16,
        month: (time.tm_mon + 1) as u16,
        day: time.tm_mday as u16,
        hour: time.tm_hour as u16,
        minute: time.tm_min as u16,
        second: time.tm_sec as u16,
    })
}

#[cfg(not(any(windows, unix)))]
fn now() -> Option<LocalTime> {
    None
}

impl LocalTime {
    fn compact(self) -> String {
        format!("{:04}{:02}{:02}", self.year, self.month, self.day)
    }

    fn date(self) -> String {
        format!("{:04}年{:02}月{:02}日", self.year, self.month, self.day)
    }

    fn time(self) -> String {
        format!("{:02}时{:02}分{:02}秒", self.hour, self.minute, self.second)
    }
}

pub(super) fn default_name() -> String {
    now().map(LocalTime::compact).unwrap_or_default()
}

pub(super) fn date() -> Option<String> {
    now().map(LocalTime::date)
}

pub(super) fn time() -> Option<String> {
    now().map(LocalTime::time)
}

#[test]
fn local_components_use_fixed_width() {
    let sample = || LocalTime {
        year: 2026,
        month: 2,
        day: 4,
        hour: 0,
        minute: 7,
        second: 3,
    };
    assert_eq!(sample().compact(), "20260204");
    assert_eq!(sample().date(), "2026年02月04日");
    assert_eq!(sample().time(), "00时07分03秒");
}
