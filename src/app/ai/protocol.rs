//! Wire formats only. No UI state, notebook access or automatic tool execution.
use super::config::{Profile, Protocol};
use Protocol::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::path::Path;
use url::Url;

pub const MAX_IMAGE: u64 = 6 * 1024 * 1024;
pub const MAX_TEXT: usize = 128 * 1024;
pub const MAX_OUTPUT: usize = 128 * 1024;
pub const MAX_BODY: usize = 4 * 1024 * 1024;

pub fn base_url(base: &str) -> Result<Url, String> {
    let url = Url::parse(base.trim()).map_err(|_| "请填写完整的 API 基础地址")?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
    if !(url.scheme() == "https" || (local && url.scheme() == "http"))
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || base.chars().any(char::is_control)
    {
        return Err(
            "远程服务请用 HTTPS；仅本机可用 HTTP。地址中不能含密钥、查询参数或片段。".into(),
        );
    }
    if ["/chat/completions", "/responses", "/messages", "/models"]
        .iter()
        .any(|s| url.path().trim_end_matches('/').ends_with(s))
    {
        return Err("请填写 Base URL，移除末尾的具体接口路径".into());
    }
    Ok(url)
}

pub fn endpoint(profile: &Profile, model: &str, list: bool, stream: bool) -> Result<Url, String> {
    let mut url = base_url(&profile.base)?;
    let path = if list {
        "models".to_string()
    } else {
        if model.trim().is_empty() || model.len() > 300 || model.chars().any(char::is_control) {
            return Err("请检查模型 ID".into());
        }
        match profile.protocol {
            Chat => "chat/completions".into(),
            Responses => "responses".into(),
            Messages => "messages".into(),
            Gemini => {
                let model = model.strip_prefix("models/").unwrap_or(model);
                if model.is_empty()
                    || !model
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
                {
                    return Err("Gemini 原生接口需要模型 ID，例如 gemini-…".into());
                }
                let method = if stream {
                    "streamGenerateContent"
                } else {
                    "generateContent"
                };
                format!("models/{model}:{method}")
            }
        }
    };
    let prefix = url.path().trim_end_matches('/');
    url.set_path(&format!("{prefix}/{path}"));
    if stream && !list && profile.protocol == Gemini {
        url.set_query(Some("alt=sse"));
    }
    Ok(url)
}

pub fn valid_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= 2500 && key.bytes().all(|c| c.is_ascii_graphic())
}

pub fn headers(protocol: Protocol, key: &str, stream: bool) -> Result<String, String> {
    if !key.is_empty() && !valid_key(key) {
        return Err("API Key 格式无效".into());
    }
    let accept = if stream {
        "text/event-stream"
    } else {
        "application/json"
    };
    let mut result = format!("Content-Type: application/json\r\nAccept: {accept}\r\n");
    if protocol == Messages {
        result.push_str("anthropic-version: 2023-06-01\r\n");
    }
    if !key.is_empty() {
        result.push_str(match protocol {
            Chat | Responses => "Authorization: Bearer ",
            Messages => "x-api-key: ",
            Gemini => "x-goog-api-key: ",
        });
        result.push_str(key);
        result.push_str("\r\n");
    }
    Ok(result)
}

fn encode_image(path: &Path) -> Result<(&'static str, String), String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| "无法打开图片")?;
    let mut data = Vec::new();
    file.take(MAX_IMAGE + 1)
        .read_to_end(&mut data)
        .map_err(|_| "图片读取失败")?;
    if data.len() as u64 > MAX_IMAGE {
        return Err("图片过大，请选择 6 MiB 以内的图片".into());
    }
    let mime = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if data.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else {
        return Err("仅支持 PNG、JPEG 或 WebP 图片".into());
    };
    Ok((mime, STANDARD.encode(data)))
}

pub fn payload(
    proto: Protocol,
    model: &str,
    instructions: &str,
    text: &str,
    image: Option<&Path>,
    stream: bool,
) -> Result<Vec<u8>, String> {
    if text.len() + instructions.len() > MAX_TEXT {
        return Err("输入过长，请缩小选区或分段发送（上限 128 KiB）".into());
    }
    let image = image.map(encode_image).transpose()?;
    let body = match proto {
        Chat => {
            let content = match image {
                None => json!(text),
                Some((mime, b64)) => json!([{"type":"text","text":text},
                    {"type":"image_url","image_url":{"url":format!("data:{mime};base64,{b64}")}}]),
            };
            json!({"model":model,"messages":[{"role":"system","content":instructions},{"role":"user","content":content}],"stream":stream})
        }
        Responses => {
            let mut content = vec![json!({"type":"input_text","text":text})];
            if let Some((mime, b64)) = image {
                content.push(
                    json!({"type":"input_image","image_url":format!("data:{mime};base64,{b64}")}),
                );
            }
            json!({"model":model,"instructions":instructions,"input":[{"role":"user","content":content}],"stream":stream,"store":false})
        }
        Messages => {
            let mut content = vec![json!({"type":"text","text":text})];
            if let Some((mime, b64)) = image {
                content.push(
                    json!({"type":"image","source":{"type":"base64","media_type":mime,"data":b64}}),
                );
            }
            json!({"model":model,"system":instructions,"messages":[{"role":"user","content":content}],"max_tokens":4096,"stream":stream})
        }
        Gemini => {
            let mut parts = vec![json!({"text":text})];
            if let Some((mime, b64)) = image {
                parts.push(json!({"inlineData":{"mimeType":mime,"data":b64}}));
            }
            json!({"systemInstruction":{"parts":[{"text":instructions}]},"contents":[{"role":"user","parts":parts}]})
        }
    };
    serde_json::to_vec(&body).map_err(|_| "请求编码失败".into())
}

pub fn model_list(bytes: &[u8]) -> Result<Vec<String>, String> {
    let data: Value =
        serde_json::from_slice(bytes).map_err(|_| "模型列表不是 JSON，请手动填写模型 ID")?;
    let list = data
        .get("data")
        .or_else(|| data.get("models"))
        .unwrap_or(&data);
    let mut names: Vec<_> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            item.get("id")
                .or_else(|| item.get("name"))
                .unwrap_or(item)
                .as_str()
        })
        .filter(|id| !id.is_empty() && id.len() <= 300 && !id.chars().any(char::is_control))
        .take(3000)
        .map(|s| s.strip_prefix("models/").unwrap_or(s).to_string())
        .collect();
    names.sort_unstable();
    names.dedup();
    if names.is_empty() {
        Err("此接口未列出模型，请手动填写模型 ID".into())
    } else {
        Ok(names)
    }
}

fn text_parts(parts: &Value) -> String {
    parts
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| {
            p["thought"] != true
                && matches!(p["type"].as_str(), None | Some("text" | "output_text"))
        })
        .filter_map(|p| p["text"].as_str())
        .collect()
}

fn extract(p: Protocol, v: &Value, partial: bool) -> Result<String, String> {
    if !v["error"].is_null()
        || matches!(
            v["type"].as_str(),
            Some("error" | "response.failed" | "response.incomplete")
        )
        || v["status"] == "failed"
        || v["status"] == "incomplete"
    {
        return Err("服务商返回错误或结果不完整，请检查模型、额度或输入长度".into());
    }
    let result = match p {
        Chat => {
            let choice = &v["choices"][0];
            if choice["finish_reason"] == "length" {
                return Err("输出达到模型长度限制，请分段处理".into());
            }
            let content = if !choice["delta"]["content"].is_null() {
                &choice["delta"]["content"]
            } else {
                &choice["message"]["content"]
            };
            content
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| text_parts(content))
        }
        Responses => {
            if v["type"] == "response.output_text.delta" {
                v["delta"].as_str().unwrap_or_default().into()
            } else if partial {
                String::new()
            } else {
                let resp = if v["response"].is_object() {
                    &v["response"]
                } else {
                    v
                };
                resp["output_text"]
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        resp["output"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|o| text_parts(&o["content"]))
                            .collect()
                    })
            }
        }
        Messages => {
            if v["delta"]["stop_reason"] == "max_tokens" || v["stop_reason"] == "max_tokens" {
                return Err("输出达到长度限制，请分段处理".into());
            }
            v["delta"]["text"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| text_parts(&v["content"]))
        }
        Gemini => text_parts(&v["candidates"][0]["content"]["parts"]),
    };
    Ok(result)
}

// Both JSON and event streams are accepted, including providers that ignore
// stream=true. Keep incomplete UTF-8 bytes until the whole SSE line arrives.
#[derive(Default)]
pub struct Decoder {
    bytes: Vec<u8>,
    sse: bool,
    done: bool,
    size: usize,
    total: usize,
}
impl Decoder {
    pub fn feed(
        &mut self,
        proto: Protocol,
        bytes: &[u8],
        mut emit: impl FnMut(String),
    ) -> Result<(), String> {
        self.total += bytes.len();
        if self.total > MAX_BODY {
            return Err("响应过大，已停止接收".into());
        }
        self.bytes.extend_from_slice(bytes);
        let mut used = 0;
        while let Some(n) = self.bytes[used..].iter().position(|b| *b == b'\n') {
            let raw = &self.bytes[used..used + n];
            let line = std::str::from_utf8(raw)
                .map_err(|_| "服务返回非 UTF-8 数据")?
                .trim();
            if !self.sse && (line.starts_with('{') || line.starts_with('[')) {
                break;
            }
            used += n + 1;
            if line.is_empty() || line.starts_with(':') || line.starts_with("event:") {
                continue;
            }
            let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                continue;
            };
            self.sse = true;
            if data == "[DONE]" {
                self.done = true;
                continue;
            }
            if data.is_empty() {
                continue;
            }
            let v: Value =
                serde_json::from_str(data).map_err(|_| "流式响应异常，请尝试关闭流式输出")?;
            let text = extract(proto, &v, self.size > 0)?;
            self.size += text.len();
            if self.size > MAX_OUTPUT {
                return Err("输出过长，请分段处理".into());
            }
            if !text.is_empty() {
                emit(text);
            }
            self.done |= !v["choices"][0]["finish_reason"].is_null()
                || v["type"] == "response.completed"
                || v["type"] == "message_stop"
                || !v["candidates"][0]["finishReason"].is_null();
        }
        self.bytes.drain(..used);
        Ok(())
    }
    pub fn finish(mut self, p: Protocol, mut emit: impl FnMut(String)) -> Result<(), String> {
        self.feed(p, b"\n", &mut emit)?;
        if !self.sse {
            let v: Value = serde_json::from_slice(&self.bytes)
                .map_err(|_| "响应格式错误，请检查基础地址与协议")?;
            let text = extract(p, &v, false)?;
            self.size = text.len();
            if self.size > MAX_OUTPUT {
                return Err("输出过长，请分段处理".into());
            }
            if !text.trim().is_empty() {
                emit(text);
            } else {
                self.size = 0;
            }
        } else if !self.done {
            return Err("流式传输中断，请重试或关闭流式输出".into());
        }
        if self.size == 0 {
            return Err("未收到文本，请检查模型及接口协议".into());
        }
        Ok(())
    }
}
