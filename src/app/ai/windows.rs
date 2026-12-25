//! Synchronous WinHTTP runs only on a user-initiated job thread. No redirects,
//! cookies, command-line secrets or alternate certificate validation.
use super::{config::Profile, protocol::valid_key};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use url::Url;
use windows_sys::Win32::{Networking::WinHttp::*, Security::Credentials::*};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn os_error(stage: &str) -> String {
    format!("{stage}：{}", std::io::Error::last_os_error())
}

// Only our own generated, endpoint-bound target is accepted, never a path
// or credential name from the model, notebook or API response.
pub fn save(p: &Profile, key: &str) -> Result<(), String> {
    if !valid_key(key) {
        return Err("请检查 API Key".into());
    }
    let mut target = wide(&p.target());
    let mut user = wide("LineSum");
    let cred = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        UserName: user.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        CredentialBlobSize: key.len() as u32,
        CredentialBlob: key.as_ptr().cast_mut(),
        ..Default::default()
    };
    // SAFETY: target and user are terminated, the input blob is live for this call.
    if unsafe { CredWriteW(&cred, 0) } == 0 {
        Err(os_error("保存密钥失败"))
    } else {
        Ok(())
    }
}

pub fn remove(p: &Profile) -> Result<(), String> {
    // SAFETY: CredDeleteW receives a valid NUL-terminated app target.
    if unsafe { CredDeleteW(wide(&p.target()).as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() != Some(1168) {
            return Err(format!("移除密钥失败：{err}"));
        }
    }
    Ok(())
}

pub fn read(p: &Profile) -> Result<String, String> {
    let mut raw = null_mut();
    // SAFETY: a successful read owns one credential buffer until CredFree.
    unsafe {
        if CredReadW(wide(&p.target()).as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) == 0
            || raw.is_null()
        {
            return Err("系统中没有此服务的密钥，请在 AI 设置中重新填写".into());
        }
        let c = &*raw;
        let key = if !c.CredentialBlob.is_null() && (1..=2500).contains(&c.CredentialBlobSize) {
            let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
            std::str::from_utf8(bytes)
                .ok()
                .filter(|s| valid_key(s))
                .map(str::to_owned)
        } else {
            None
        };
        CredFree(raw.cast());
        key.ok_or("已保存的密钥格式无效，请重新填写".into())
    }
}

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Result<Self, String> {
        if raw.is_null() {
            Err(os_error("无法打开网络连接"))
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: one owned handle per successful WinHTTP open.
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn ok(value: i32) -> Result<(), String> {
    if value == 0 {
        Err(os_error("网络请求失败"))
    } else {
        Ok(())
    }
}

pub fn exchange(
    url: &Url,
    headers: &str,
    body: Option<&[u8]>,
    timeout: u32,
    mut receive: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let host = url
        .host_str()
        .ok_or("缺少服务域名")?
        .trim_matches(['[', ']']);
    let port = url.port_or_known_default().ok_or("端口无效")?;
    let path = wide(&url[url::Position::BeforePath..]);
    let verb = wide(if body.is_some() { "POST" } else { "GET" });
    let headers = wide(headers);
    let bytes = body.unwrap_or_default();
    let timeout = timeout.clamp(5, 300);
    let millis = (timeout * 1000) as i32;
    let start = Instant::now();
    let mut flags = WINHTTP_FLAG_REFRESH | WINHTTP_FLAG_ESCAPE_DISABLE;
    if url.scheme() == "https" {
        flags |= WINHTTP_FLAG_SECURE;
    }
    // SAFETY: synchronous handles outlive their children. All string pointers
    // are NUL-terminated. Only header length is in UTF-16 code units.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            wide("LineSum/AI").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        ok(WinHttpSetTimeouts(
            session.0,
            5000,
            millis.min(10000),
            millis.min(15000),
            millis,
        ))?;
        let conn = Handle::new(WinHttpConnect(session.0, wide(host).as_ptr(), port, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            conn.0,
            verb.as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            flags,
        ))?;
        let disable = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS;
        ok(WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&raw const disable).cast(),
            size_of_val(&disable) as u32,
        ))?;
        receive(&[])?;
        ok(WinHttpSendRequest(
            req.0,
            headers.as_ptr(),
            (headers.len() - 1) as u32,
            if bytes.is_empty() {
                null()
            } else {
                bytes.as_ptr().cast()
            },
            bytes.len() as u32,
            bytes.len() as u32,
            0,
        ))?;
        ok(WinHttpReceiveResponse(req.0, null_mut()))?;
        let mut status = 0u32;
        let mut n = size_of_val(&status) as u32;
        ok(WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut n,
            null_mut(),
        ))?;
        if !(200..300).contains(&status) {
            let msg = match status {
                300..=399 => "服务返回重定向，请直接填写最终地址",
                400 | 422 => "请检查模型 ID、协议或图片支持，或尝试关闭流式输出",
                401 | 403 => "请检查密钥、地域和访问权限",
                402 => "账户余额不足",
                404 | 405 => "请核对基础地址和模型 ID；不支持列出模型时可手动填写",
                413 => "输入或图片过大",
                429 => "请求受限，请检查额度或稍后重试",
                _ => "服务暂不可用，请稍后重试",
            };
            return Err(format!("HTTP {status} · {msg}"));
        }
        let mut buffer = [0u8; 16 * 1024];
        loop {
            if start.elapsed() > Duration::from_secs(timeout.into()) {
                return Err("请求超时".into());
            }
            let mut n = 0;
            ok(WinHttpReadData(
                req.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut n,
            ))?;
            if n == 0 {
                break;
            }
            receive(&buffer[..n as usize])?;
        }
    }
    Ok(())
}
