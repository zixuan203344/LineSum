use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Protocol {
    #[default]
    Chat,
    Responses,
    Messages,
    Gemini,
}
use Protocol::*;

impl Protocol {
    pub const ALL: [Self; 4] = [Chat, Responses, Messages, Gemini];
    pub fn title(self) -> &'static str {
        match self {
            Chat => "OpenAI 兼容 · Chat Completions",
            Responses => "OpenAI · Responses",
            Messages => "Anthropic · Messages",
            Gemini => "Google · Gemini 原生",
        }
    }
}

// Presets are templates only. Never contact a service to populate this list,
// or assume the same model IDs, entitlements or regions for every account.
pub struct Preset(
    pub &'static str,
    pub Protocol,
    pub &'static str,
    pub &'static str,
);
pub const PRESETS: &[Preset] = &[
    Preset(
        "DeepSeek",
        Chat,
        "https://api.deepseek.com",
        "deepseek-flash",
    ),
    Preset(
        "智谱 GLM",
        Chat,
        "https://open.bigmodel.cn/api/paas/v4",
        "glm-5.4",
    ),
    Preset(
        "Kimi · 月之暗面",
        Chat,
        "https://api.moonshot.cn/v1",
        "kimi-k3.1-pro",
    ),
    Preset(
        "OpenAI",
        Responses,
        "https://api.openai.com/v1",
        "gpt-5-mini",
    ),
    Preset(
        "Claude · Anthropic",
        Messages,
        "https://api.anthropic.com/v1",
        "",
    ),
    Preset(
        "Gemini · Google",
        Gemini,
        "https://generativelanguage.googleapis.com/v1beta",
        "",
    ),
    Preset(
        "通义千问 · 百炼",
        Chat,
        "https://dashscope.aliyuncs.com/compatible-mode/v1",
        "qwen-plus",
    ),
    Preset(
        "豆包 · 火山方舟",
        Chat,
        "https://ark.cn-beijing.volces.com/api/v3",
        "",
    ),
    Preset("MiniMax", Chat, "https://api.minimax.cn/v1", "MiniMax-M4"),
    Preset(
        "腾讯混元 · TokenHub",
        Chat,
        "https://tokenhub.tencentmaas.com/v1",
        "",
    ),
    Preset(
        "文心 · 百度千帆",
        Chat,
        "https://qianfan.baidubce.com/v2",
        "",
    ),
    Preset("Grok", Responses, "https://api.grok.com/v1", ""),
    Preset(
        "Mistral",
        Chat,
        "https://api.mistral.ai/v1",
        "mistral-small-latest",
    ),
    Preset("Cohere", Chat, "https://api.cohere.ai/compatibility/v1", ""),
    Preset(
        "硅基流动 · SiliconFlow",
        Chat,
        "https://api.siliconflow.cn/v1",
        "",
    ),
    Preset("OpenRouter", Chat, "https://openrouter.ai/api/v1", ""),
    Preset("Groq", Chat, "https://api.groq.com/openai/v1", ""),
];
pub const CUSTOM: Preset = Preset("自定义", Chat, "", "");

#[derive(Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: u64,
    pub name: String,
    pub protocol: Protocol,
    pub base: String,
    pub model: String,
    // Only a flag is serialized. The value is stored separately by Windows.
    pub saved: bool,
}

impl Profile {
    pub fn target(&self) -> String {
        use sha2::{Digest, Sha256};
        let hash = Sha256::digest(self.base.trim().trim_end_matches('/').as_bytes());
        format!("LineSum/AI/{}/{hash:x}", self.id)
    }
}

#[derive(
    Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Debug, Hash,
)]
pub enum Task {
    #[default]
    Calculate,
    Correct,
    Explain,
    Derive,
    ToTex,
    FromTex,
    Image,
    Table,
    Analyze,
    Chat,
    Custom,
}
impl Task {
    pub const ALL: [Self; 11] = [
        Self::Calculate,
        Self::Correct,
        Self::Explain,
        Self::Derive,
        Self::ToTex,
        Self::FromTex,
        Self::Image,
        Self::Table,
        Self::Analyze,
        Self::Chat,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Calculate => "文字转算式",
            Self::Correct => "算式纠错",
            Self::Explain => "解释算式",
            Self::Derive => "数学推导",
            Self::ToTex => "转为 LaTeX",
            Self::FromTex => "LaTeX 转算式",
            Self::Image => "图片识别",
            Self::Table => "表格提取",
            Self::Analyze => "文档分析",
            Self::Chat => "问答",
            Self::Custom => "自定义任务",
        }
    }

    pub fn instruction(self) -> &'static str {
        match self {
            Self::Calculate => "把描述转为可计算的行算算式，保留原始数据和单位，不代算最终值。",
            Self::Correct => "修正算式语法或明显量纲错误，保持原意与变量名。",
            Self::Explain => "用简洁中文逐行解释算式、单位和依赖关系。",
            Self::Derive => "用中文给出数学推导、关键假设和可核对的结果。",
            Self::ToTex => "仅输出可直接嵌入行算的 LaTeX 公式，使用一对美元符号包裹每个公式。",
            Self::FromTex => "把 LaTeX 公式转换为可计算的行算算式。",
            Self::Image => {
                "识别图片或手写公式，按原顺序输出可计算的行算算式，无法辨认处用注释标记，禁止编造数字。"
            }
            Self::Table => {
                "从表格中按行提取可计算的数据，保留单位，说明文字放在方括号中，缺失值不要当作零。"
            }
            Self::Analyze => {
                "分析提供的文档摘录，提炼数值、单位、计算关系与异常，明确缺失的上下文。"
            }
            Self::Chat => "用简明中文回答用户的问题，必要时给出算式。",
            Self::Custom => "按用户指定的任务处理输入。",
        }
    }

    pub fn produces_expression(self) -> bool {
        matches!(
            self,
            Self::Calculate | Self::Correct | Self::FromTex | Self::Image | Self::Table
        )
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Route {
    pub profile: u64,
    pub model: String,
    pub prompt: String,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub profiles: Vec<Profile>,
    pub default_id: u64,
    pub routes: BTreeMap<Task, Route>,
    pub stream: bool,
    pub timeout: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            profiles: Vec::new(),
            default_id: 0,
            routes: BTreeMap::new(),
            stream: true,
            timeout: 60,
        }
    }
}

impl Settings {
    pub fn add(&mut self, preset: &Preset) -> u64 {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_micros() as u64;
        let id = now.max(1 + self.profiles.iter().map(|p| p.id).max().unwrap_or(0));
        let name = if self.profiles.iter().any(|p| p.name == preset.0) {
            format!("{} #{}", preset.0, self.profiles.len() + 1)
        } else {
            preset.0.into()
        };
        self.profiles.push(Profile {
            id,
            name,
            protocol: preset.1,
            base: preset.2.into(),
            model: preset.3.into(),
            saved: false,
        });
        if self.default_id == 0 {
            self.default_id = id;
        }
        id
    }

    pub fn profile(&self, id: u64) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn resolve(&self, task: Task) -> Result<(&Profile, &str), String> {
        if !self.enabled {
            return Err("AI 服务尚未开启".into());
        }
        let route = self.routes.get(&task);
        let id = route.map_or(0, |r| r.profile);
        let p = self
            .profile(if id == 0 { self.default_id } else { id })
            .ok_or("请在设置 → AI 服务中为这项功能指定服务商")?;
        let model = route
            .map(|r| r.model.trim())
            .filter(|m| !m.is_empty())
            .unwrap_or(p.model.trim());
        if model.is_empty() {
            return Err("请先填写模型 ID，或从服务商获取模型列表".into());
        }
        Ok((p, model))
    }

    pub fn prompt(&self, task: Task) -> String {
        let mut prompt = format!("你是行算计算笔记助手。{}", task.instruction());
        if task.produces_expression() {
            prompt.push_str("只输出纯文本，每行一条算式，不写 Markdown 围栏。支持中文变量、= 赋值、+ - * / ^、sqrt(数字)、多参数函数用分号分隔、数值后加单位、用 转 换算单位。百分数写成小数。说明用 // 注释。若条件不足，用 // 标出待确认内容。");
        }
        if let Some(r) = self.routes.get(&task)
            && !r.prompt.trim().is_empty()
        {
            prompt.push('\n');
            prompt.push_str(r.prompt.trim());
        }
        prompt
    }
}
