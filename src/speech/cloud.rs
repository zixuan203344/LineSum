//! One short, user-selected online transcription. The caller owns the key and
//! supplies 16 kHz mono PCM. Never log request data or relay provider errors.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use url::{Host, Url};

pub(crate) const DASH_URL: &str =
    "https://dashscope.aliyuncs.com/api/v1/services/aigc/multimodal-generation/generation";
pub(crate) const DASH_MODEL: &str = "qwen3-asr-flash";

pub(crate) fn recognize(
    dashscope: bool,
    endpoint: &str,
    model: &str,
    key: &str,
    samples: &[i16],
) -> Result<String, String> {
    if samples.is_empty() {
        return Ok(String::new());
    }
    let url = parse_endpoint(dashscope, endpoint.trim())?;
    let model = model.trim();
    let key = key.trim();
    if model.is_empty() || model.len() > 512 || model.chars().any(char::is_control) {
        return Err("请填写有效的语音识别模型名称。".into());
    }
    if dashscope && key.is_empty() {
        return Err("请填写阿里云百炼 API Key。".into());
    }
    if key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("语音识别 API Key 格式不正确。".into());
    }
    let wav = encode_wav(samples)?;
    let (content_type, data) = if dashscope {
        dash_request(model, &wav)?
    } else {
        multipart_request(model, &wav)
    };
    let mut headers = format!("Accept: application/json\r\nContent-Type: {content_type}\r\n");
    if !key.is_empty() {
        headers.push_str("Authorization: Bearer ");
        headers.push_str(key);
        headers.push_str("\r\n");
    }
    let response = post(&url, &headers, &data)?;
    transcript(dashscope, &response, key)
}

fn loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain("localhost")) => true,
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    }
}

pub(super) fn parse_endpoint(dashscope: bool, endpoint: &str) -> Result<Url, String> {
    const INVALID: &str = "请填写完整的语音识别接口地址，不要包含用户名、密码或片段。";
    if endpoint.len() > 8192
        || endpoint.contains('\\')
        || endpoint
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
        || !endpoint
            .split_once("://")
            .is_some_and(|(_, rest)| !rest.is_empty() && !rest.starts_with('/'))
    {
        return Err(INVALID.into());
    }
    let url = Url::parse(endpoint).map_err(|_| INVALID)?;
    if url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.port() == Some(0)
    {
        return Err(INVALID.into());
    }
    if url.scheme() != "https" && !(url.scheme() == "http" && loopback(&url)) {
        return Err("在线识别接口必须使用 HTTPS，只有本机回环地址允许 HTTP。".into());
    }
    if dashscope {
        let host = url.host_str().unwrap_or_default();
        if !(matches!(
            host,
            "dashscope.aliyuncs.com"
                | "dashscope-intl.aliyuncs.com"
                | "dashscope-us.aliyuncs.com"
                | "cn-hongkong.dashscope.aliyuncs.com"
        ) || host.ends_with(".maas.aliyuncs.com"))
            || url.port().is_some()
            || url.path() != "/api/v1/services/aigc/multimodal-generation/generation"
        {
            return Err("请使用阿里云百炼的 DashScope 多模态同步识别地址。".into());
        }
    }
    Ok(url)
}

// PCM words and RIFF chunk lengths are little-endian even on non-Windows test hosts.
fn encode_wav(samples: &[i16]) -> Result<Vec<u8>, String> {
    const RATE: u32 = 16_000;
    if samples.len() > 30 * RATE as usize {
        return Err("录音过长，请分段输入。".into());
    }
    let bytes = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&bytes.to_le_bytes());
    wav.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    Ok(wav)
}

// https://help.aliyun.com/zh/model-studio/qwen-asr-api-reference
fn dash_request(model: &str, wav: &[u8]) -> Result<(String, Vec<u8>), String> {
    let mut audio = String::from("data:audio/wav;base64,");
    STANDARD.encode_string(wav, &mut audio);
    let body = json!({
        "model": model,
        "input": { "messages": [{ "role": "user", "content": [{ "audio": audio }] }] },
        "parameters": { "asr_options": { "enable_itn": true } }
    });
    let data = serde_json::to_vec(&body).map_err(|_| "无法构建百炼识别请求。")?;
    Ok(("application/json".into(), data))
}

// A standard /audio/transcriptions server returns JSON by default.
fn multipart_request(model: &str, wav: &[u8]) -> (String, Vec<u8>) {
    use std::hash::{BuildHasher, RandomState};
    let boundary = format!("LineSumASR{:016x}", RandomState::new().hash_one(()));
    let mut data = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n{model}\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"input.wav\"\r\n\
         Content-Type: audio/wav\r\n\r\n"
    )
    .into_bytes();
    data.extend_from_slice(wav);
    data.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), data)
}

fn transcript(dashscope: bool, response: &[u8], key: &str) -> Result<String, String> {
    const INVALID: &str = "识别服务未返回有效的转写文本，请检查接口类型与模型。";
    let value: Value = serde_json::from_slice(response).map_err(|_| INVALID)?;
    let path = if dashscope {
        "/output/choices/0/message/content/0/text"
    } else {
        "/text"
    };
    let text = value
        .pointer(path)
        .and_then(Value::as_str)
        .ok_or(INVALID)?
        .trim();
    // Never display provider diagnostics or a reflected bearer credential.
    if !value["error"].is_null()
        || (!key.is_empty() && (key == text || key.len() >= 8 && text.contains(key)))
    {
        return Err(INVALID.into());
    }
    Ok(text.to_owned())
}

#[cfg(not(windows))]
fn post(_: &Url, _: &str, _: &[u8]) -> Result<Vec<u8>, String> {
    Err("在线语音识别暂仅支持 Windows。".into())
}

#[cfg(windows)]
use winhttp::post;

#[cfg(windows)]
mod winhttp {
    use super::{Url, loopback};
    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
        time::{Duration, Instant},
    };
    use windows_sys::Win32::Networking::WinHttp::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    const TIMEOUT: &str = "在线识别超时，请稍后重试。";

    fn failed() -> String {
        if std::io::Error::last_os_error().raw_os_error() == Some(ERROR_WINHTTP_TIMEOUT as i32) {
            TIMEOUT.into()
        } else {
            "无法连接语音识别服务，请检查网络和接口地址。".into()
        }
    }

    fn check(ok: i32) -> Result<(), String> {
        if ok == 0 { Err(failed()) } else { Ok(()) }
    }

    struct Handle(*mut c_void);
    impl Handle {
        fn new(handle: *mut c_void) -> Result<Self, String> {
            if handle.is_null() {
                Err(failed())
            } else {
                Ok(Self(handle))
            }
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: Handle owns one successful synchronous WinHTTP handle.
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }

    pub(super) fn post(url: &Url, headers: &str, data: &[u8]) -> Result<Vec<u8>, String> {
        let host = wide(url.host_str().ok_or("缺少语音识别主机名。")?);
        let port = url.port_or_known_default().ok_or("无效的语音识别端口。")?;
        let path = wide(&url[url::Position::BeforePath..]);
        let agent = wide(concat!("LineSum/", env!("CARGO_PKG_VERSION")));
        let headers = wide(headers);
        let proxy = if loopback(url) {
            WINHTTP_ACCESS_TYPE_NO_PROXY
        } else {
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
        };
        // Url already percent-encoded the path and query. Use normal TLS checks.
        let mut flags = WINHTTP_FLAG_REFRESH | WINHTTP_FLAG_ESCAPE_DISABLE;
        if url.scheme() == "https" {
            flags |= WINHTTP_FLAG_SECURE;
        }
        let start = Instant::now();
        // SAFETY: all strings are NUL-terminated UTF-16. These synchronous handles
        // close before the header and PCM buffers go out of scope. Counts are in
        // bytes, except for the header's UTF-16 code unit count.
        unsafe {
            let session = Handle::new(WinHttpOpen(agent.as_ptr(), proxy, null(), null(), 0))?;
            check(WinHttpSetTimeouts(session.0, 3_000, 5_000, 8_000, 15_000))?;
            let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), port, 0))?;
            let request = Handle::new(WinHttpOpenRequest(
                connection.0,
                wide("POST").as_ptr(),
                path.as_ptr(),
                null(),
                null(),
                null(),
                flags,
            ))?;
            let disable = WINHTTP_DISABLE_COOKIES
                | WINHTTP_DISABLE_REDIRECTS
                | WINHTTP_DISABLE_AUTHENTICATION;
            check(WinHttpSetOption(
                request.0,
                WINHTTP_OPTION_DISABLE_FEATURE,
                (&raw const disable).cast(),
                size_of_val(&disable) as u32,
            ))?;
            check(WinHttpSendRequest(
                request.0,
                headers.as_ptr(),
                (headers.len() - 1) as u32,
                data.as_ptr().cast(),
                data.len() as u32,
                data.len() as u32,
                0,
            ))?;
            check(WinHttpReceiveResponse(request.0, null_mut()))?;
            let mut code = 0u32;
            let mut len = size_of_val(&code) as u32;
            check(WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&raw mut code).cast(),
                &mut len,
                null_mut(),
            ))?;
            match code {
                200..=299 => {}
                300..=399 => return Err("识别接口发生重定向，请直接填写最终地址。".into()),
                401 | 403 => {
                    return Err("识别服务鉴权失败，请检查 API Key、地域和模型权限。".into());
                }
                404 => return Err("未找到语音识别接口或模型。".into()),
                408 | 504 => return Err(TIMEOUT.into()),
                429 => return Err("识别服务繁忙或额度不足，请稍后重试。".into()),
                _ => {
                    return Err(format!(
                        "在线语音识别失败（HTTP {code}），请检查接口与模型。"
                    ));
                }
            }
            let mut result = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                if start.elapsed() > Duration::from_secs(30) {
                    return Err(TIMEOUT.into());
                }
                let mut read = 0;
                check(WinHttpReadData(
                    request.0,
                    buf.as_mut_ptr().cast(),
                    buf.len() as u32,
                    &mut read,
                ))?;
                if read == 0 {
                    return Ok(result);
                }
                if result.len() + read as usize > 256 * 1024 {
                    return Err("语音识别服务返回的数据过大。".into());
                }
                result.extend_from_slice(&buf[..read as usize]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_endpoint_is_https_or_explicit_loopback() {
        for url in [
            "http://localhost:8080/v1/audio/transcriptions",
            "http://127.0.0.1:9000/asr",
            "http://[::1]:8000/audio/transcriptions",
            "https://my-asr.example:8443/x%20y?locale=zh",
        ] {
            assert_eq!(parse_endpoint(false, url).unwrap().as_str(), url);
        }
        for bad in [
            "localhost:8080",
            "https:///bad",
            "file:///input.wav",
            "http://localhost.example/v1",
            "http://[::2]/",
            "http://192.168.1.1/",
            "https://key@host/v1",
            "https://host/v1#secret",
            "https://host/v1\r\nX-Test: value",
            "https://host:0/v1",
        ] {
            assert!(parse_endpoint(false, bad).is_err());
        }
        assert!(parse_endpoint(true, DASH_URL).is_ok());
        let workspace = DASH_URL.replace("dashscope.", "ws-user.cn-beijing.maas.");
        assert!(parse_endpoint(true, &workspace).is_ok());
        assert!(parse_endpoint(true, &format!("{DASH_URL}/other")).is_err());
        assert!(parse_endpoint(true, &DASH_URL.replace(".com/", ".com.example/")).is_err());
    }

    #[test]
    fn speech_wav_matches_pcm16_mono_bytes() {
        let wav = encode_wav(&[-32768, 1, 32767]).unwrap();
        assert_eq!(&wav[..12], b"RIFF\x2a\0\0\0WAVE");
        assert_eq!(&wav[12..24], b"fmt \x10\0\0\0\x01\0\x01\0");
        assert_eq!(&wav[24..28], &16000u32.to_le_bytes());
        assert_eq!(&wav[28..32], &32000u32.to_le_bytes());
        assert_eq!(&wav[32..44], b"\x02\0\x10\0data\x06\0\0\0");
        assert_eq!(&wav[44..], &[0, 128, 1, 0, 255, 127]);
        assert!(encode_wav(&vec![0; 30 * 16000 + 1]).is_err());
    }

    #[test]
    fn dashscope_sends_wav_data_uri_and_reads_only_the_transcript() {
        let wav = encode_wav(&[0, -1]).unwrap();
        let (mime, bytes) = dash_request(DASH_MODEL, &wav).unwrap();
        assert_eq!(mime, "application/json");
        let data: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(data["model"], DASH_MODEL);
        assert_eq!(data["parameters"]["asr_options"]["enable_itn"], true);
        let msg = &data["input"]["messages"][0];
        assert_eq!(msg["role"], "user");
        assert_eq!(
            msg["content"][0]["audio"],
            format!("data:audio/wav;base64,{}", STANDARD.encode(&wav))
        );
        let response =
            json!({"output":{"choices":[{"message":{"content":[{"text":" 2加3 "}]} }]}} );
        assert_eq!(
            transcript(true, response.to_string().as_bytes(), "").unwrap(),
            "2加3"
        );
        let silence = br#"{"output":{"choices":[{"message":{"content":[{"text":""}]}}]}}"#;
        assert_eq!(transcript(true, silence, "").unwrap(), "");
    }

    #[test]
    fn multipart_preserves_raw_wav_and_uses_matching_delimiters() {
        let wav = encode_wav(&[0, -2]).unwrap();
        let (mime, body) = multipart_request("example-model", &wav);
        let boundary = mime.strip_prefix("multipart/form-data; boundary=").unwrap();
        let data = body.strip_prefix(format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nexample-model\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"input.wav\"\r\n\
             Content-Type: audio/wav\r\n\r\n"
        ).as_bytes()).unwrap();
        assert_eq!(
            data.strip_suffix(format!("\r\n--{boundary}--\r\n").as_bytes())
                .unwrap(),
            wav
        );
        assert_eq!(transcript(false, br#"{"text":" 42 "}"#, "").unwrap(), "42");
        assert_eq!(transcript(false, br#"{"text":"  "}"#, "").unwrap(), "");
    }

    #[test]
    fn bad_input_and_provider_errors_do_not_echo_secrets() {
        for data in [
            r#"{"error":"private-test-key"}"#,
            r#"{"text":"Bearer private-test-key"}"#,
            r#"{"text":null}"#,
            "private-test-key",
        ] {
            let error = transcript(false, data.as_bytes(), "private-test-key").unwrap_err();
            assert!(!error.contains("private-test-key"));
        }
        for (model, key) in [
            (DASH_MODEL, ""),
            ("bad\r\nmodel", "ok"),
            (DASH_MODEL, "secret\r\nHost: bad"),
        ] {
            let err = recognize(true, DASH_URL, model, key, &[1]).unwrap_err();
            assert!(!err.contains("secret"));
        }
        assert_eq!(recognize(false, "", "", "", &[]).unwrap(), "");
    }
}
