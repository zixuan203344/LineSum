//! Blocking WinHTTP is used only by background workers. Keep system proxy,
//! TLS and certificate validation, and follow only GitHub HTTPS asset hops.
use super::{Source, trusted_redirect};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::Networking::WinHttp::*;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn failed() -> String {
    format!(
        "无法连接 GitHub，请检查网络后重试。{}",
        std::io::Error::last_os_error()
    )
}

struct Handle(*mut c_void);
impl Handle {
    fn new(value: *mut c_void) -> Result<Self, String> {
        if value.is_null() {
            Err(failed())
        } else {
            Ok(Self(value))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: each successful synchronous WinHTTP call transfers one handle.
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn received(ok: i32) -> Result<(), String> {
    if ok == 0 { Err(failed()) } else { Ok(()) }
}

pub(super) fn get(
    source: Source<'_>,
    limit: usize,
    mut chunk: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let (mut host, mut path) = source.endpoint();
    let agent = wide(concat!("LineSum/", env!("CARGO_PKG_VERSION")));
    let headers = wide(if matches!(source, Source::Latest) {
        "Accept: application/vnd.github+json\r\n"
    } else {
        "Accept: application/octet-stream\r\n"
    });
    let started = Instant::now();
    let timeout = Duration::from_secs(match source {
        Source::Latest => 25,
        Source::Asset(_) => 300,
        Source::SpeechModel(_) => 1_800,
    });
    // SAFETY: no callback is installed. The session, connection and request
    // outlive all calls using them. All UTF-16 strings are NUL-terminated and
    // buffer lengths are in bytes except for the WinHttpSendRequest headers.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        received(WinHttpSetTimeouts(session.0, 5_000, 8_000, 10_000, 15_000))?;
        for _ in 0..4 {
            if matches!(source, Source::SpeechModel(_)) {
                chunk(&[])?; // Check cancellation before each redirect.
            }
            let conn = Handle::new(WinHttpConnect(session.0, wide(&host).as_ptr(), 443, 0))?;
            let request = Handle::new(WinHttpOpenRequest(
                conn.0,
                null(),
                wide(&path).as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH | WINHTTP_FLAG_ESCAPE_DISABLE_QUERY,
            ))?;
            let disable = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS;
            received(WinHttpSetOption(
                request.0,
                WINHTTP_OPTION_DISABLE_FEATURE,
                (&raw const disable).cast(),
                size_of_val(&disable) as u32,
            ))?;
            received(WinHttpSendRequest(
                request.0,
                headers.as_ptr(),
                (headers.len() - 1) as u32,
                null(),
                0,
                0,
                0,
            ))?;
            received(WinHttpReceiveResponse(request.0, null_mut()))?;
            let mut code = 0u32;
            let mut len = size_of_val(&code) as u32;
            received(WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&raw mut code).cast(),
                &mut len,
                null_mut(),
            ))?;
            match code {
                200 => {}
                301 | 302 | 303 | 307 | 308 if !matches!(source, Source::Latest) => {
                    let mut location = vec![0u16; 8192];
                    let mut n = (2 * location.len()) as u32;
                    received(WinHttpQueryHeaders(
                        request.0,
                        WINHTTP_QUERY_LOCATION,
                        null(),
                        location.as_mut_ptr().cast(),
                        &mut n,
                        null_mut(),
                    ))?;
                    let value = String::from_utf16(&location[..n as usize / 2])
                        .map_err(|_| "无效的下载地址")?;
                    (host, path) =
                        trusted_redirect(&value).ok_or("不是受信任的 GitHub 下载地址。")?;
                    continue;
                }
                403 | 429 => return Err("GitHub 暂时限制了访问，请稍后重试。".into()),
                404 if matches!(source, Source::SpeechModel(_)) => {
                    return Err("GitHub 未找到对应的语音模型文件。".into());
                }
                404 => return Err("没有找到对应的 GitHub 正式版本或安装文件。".into()),
                _ => return Err(format!("GitHub 请求失败（HTTP {code}），请稍后重试。")),
            }
            let mut buffer = vec![0u8; 64 * 1024];
            let mut count = 0;
            loop {
                if started.elapsed() > timeout {
                    return Err("请求超时，请稍后重试。".into());
                }
                let mut read = 0;
                received(WinHttpReadData(
                    request.0,
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    &mut read,
                ))?;
                if read == 0 {
                    return Ok(());
                }
                count += read as usize;
                if count > limit {
                    return Err("下载内容超过允许的大小，已停止。".into());
                }
                chunk(&buffer[..read as usize])?;
            }
        }
    }
    Err("GitHub 下载重定向次数过多。".into())
}
