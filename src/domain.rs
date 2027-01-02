//! 领域模型：纯数据，不依赖 IO / 浏览器 / 解析框架（允许 serde + chrono 做 DTO 序列化；design.md §6.3）。

use std::fmt;

use chrono::{DateTime, Utc};
use serde::Serialize;

/// 默认引擎（**语言感知**，ADR-018）：`auto` 哨兵 = 按查询文本（与是否配置代理）推导
/// 降级链，见 [`default_engine_chain_for`]。
pub const DEFAULT_ENGINE: &str = "auto";
/// `auto` 的 CJK 查询降级链（**无代理**，ADR-018）：百度优先（CN 直连、中文长尾实测
/// 最佳），DuckDuckGo 次之，Bing 最后（CN + headless 下中文查询常返回离题结果）。
pub const DEFAULT_ENGINE_CJK: &str = "baidu,duckduckgo,bing";
/// `auto` 的 CJK 查询降级链（**有代理**，ADR-018 修订）：出口不受限时 DuckDuckGo 可用且
/// 走静态 HTTP（实测 1.9s vs 百度起浏览器 15.5s），故 DDG 优先、百度次之、Bing 最后。
pub const DEFAULT_ENGINE_CJK_PROXIED: &str = "duckduckgo,baidu,bing";
/// `auto` 的非 CJK 查询降级链（有无代理相同，ADR-018）：DuckDuckGo 优先（html 端点质量
/// 稳定），Bing 次之（英文查询尚可用），百度最后（英文查询易撞验证码）。
pub const DEFAULT_ENGINE_LATIN: &str = "duckduckgo,bing,baidu";

/// CJK 汉字判定（查询语言识别与中文 bigram 分词共用同一实现）。
pub fn is_cjk_char(c: char) -> bool {
    matches!(
        c,
        '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'
    )
}

/// `auto` 哨兵对应的默认引擎链（ADR-018 + 修订）：查询含 CJK 汉字时按「是否配置代理」
/// 选链——无代理（CN 出口直连）→ [`DEFAULT_ENGINE_CJK`]；有代理（出口不受限，DDG 可达）
/// → [`DEFAULT_ENGINE_CJK_PROXIED`]；非 CJK 查询恒为 [`DEFAULT_ENGINE_LATIN`]。
pub fn default_engine_chain_for(query: &str, proxied: bool) -> &'static str {
    match (query.chars().any(is_cjk_char), proxied) {
        (true, false) => DEFAULT_ENGINE_CJK,
        (true, true) => DEFAULT_ENGINE_CJK_PROXIED,
        (false, _) => DEFAULT_ENGINE_LATIN,
    }
}

/// 无代理场景的 [`default_engine_chain_for`] 便捷形态（等价于 `proxied = false`）。
pub fn default_engine_chain(query: &str) -> &'static str {
    default_engine_chain_for(query, false)
}

/// 默认浏览器后端。
pub const DEFAULT_BROWSER: &str = "firefox";
/// 默认返回条数上限。
pub const DEFAULT_MAX_RESULTS: usize = 10;
/// 默认全流程硬超时（秒）。
pub const DEFAULT_TIMEOUT_SECS: u64 = 60;

/// 一次搜索请求。
#[derive(Debug, Clone)]
pub struct SearchQuery {
    pub text: String,
    pub max_results: usize,
    /// 结果语言（引擎相关，如 Bing `setlang`）；`None` = 引擎默认。
    pub lang: Option<String>,
    /// 结果地域/市场（如 Bing `mkt`、DDG `kl`）；`None` = 引擎默认。
    pub region: Option<String>,
    /// 翻页聚合页数（≥1）；1 = 仅首页。
    pub pages: usize,
    /// 时间过滤窗口（引擎相关：Bing `qft`、DDG `df`）；`None` = 不限时间（引擎默认）。
    pub freshness: Option<Freshness>,
    /// 安全搜索级别（Bing `adlt`、DDG `kp`）；`None` = 引擎默认。
    pub safesearch: Option<SafesearchLevel>,
    /// 站点过滤（query 级 `site:` 语法）；`None` = 不限站点。
    pub site: Option<String>,
    /// 文件类型过滤（query 级 `filetype:` 语法）；`None` = 不限类型。
    pub filetype: Option<String>,
}

impl SearchQuery {
    /// 引擎实际发送的查询文本：原 `text` 追加 `site:`/`filetype:`（如有）。
    /// 输出契约的 `query` 字段仍保留原始 text（过滤条件由请求参数表达，
    /// 见 roadmap-search-params.md §3 site/filetype）。
    pub fn engine_text(&self) -> String {
        let mut text = self.text.trim().to_string();
        if let Some(site) = &self.site {
            text.push_str(&format!(" site:{site}"));
        }
        if let Some(filetype) = &self.filetype {
            text.push_str(&format!(" filetype:{filetype}"));
        }
        text
    }
}

/// 结果类型（质量自检信号，roadmap-result-quality.md / ADR-012）。
///
/// 解析层按 URL 特征标记，供引擎降级判定"内容型结果数"与 agent 自行过滤噪声；
/// 识别失败一律回退 `Web`（尽力语义，不因特征误判丢结果）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ResultKind {
    /// 内容页（默认；词典/翻译/枢纽之外的常规结果）
    Web,
    /// 词典释义页（如 iciba/cambridge/eudic 的 `word`/`dict` 路径）
    Dictionary,
    /// 翻译页（如 fanyi.baidu.com / fanyi.so）
    Translation,
    /// 站点/频道首页（空路径或仅通用频道段；不计入内容型条数，ADR-012）
    Hub,
}

/// 单条搜索结果（DTO，跨边界唯一传递形态，禁止泄漏 DOM 结构）。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SearchResult {
    pub rank: usize,
    pub title: String,
    pub url: String,
    pub snippet: String,
    /// 来源域名（URL host，构造时从 url 提取；供 agent 免解析判断可信度）。
    pub domain: String,
    /// 链接是否为 HTTPS（scheme 判定）。
    pub https: bool,
    /// 发布日期（从摘要尽力提取的原始字符串；`None` = 引擎未提供/不可解析，
    /// 格式随引擎变化，不承诺统一）。
    pub published_at: Option<String>,
    /// 是否为广告位结果（Bing 广告容器已被选择器排除恒 false；DDG 广告位标记 true）。
    pub is_ad: bool,
    /// URL 是否已解跳转（uddg/ck-a 展开为真实目标）；`false` = 原样返回
    /// （含 ck/a 解码失败保持链式 URL），agent 据此判断 `url` 可信度。
    pub url_resolved: bool,
    /// 结果类型（schema v1 新增字段；质量降级信号与 agent 过滤噪声用）。
    pub result_kind: ResultKind,
}

/// 引擎侧可上报的结构化异常：不为空即结果不可信（design.md §7.1）。
///
/// 与 [`crate::error::EngineFailure`] 语义不同：本类型是搜索结果元信息
/// （`meta.engine_error`，随成功包返回）；`EngineFailure` 是适配器解析失败时
/// 构造的错误（经 [`crate::error::Error::Engine`] 映射为 exit 4）。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct EngineError {
    pub code: String,
    pub message: String,
}

/// 搜索元信息。
#[derive(Debug, Clone, Serialize)]
pub struct SearchMeta {
    pub engine: &'static str,
    pub started_at: DateTime<Utc>,
    pub elapsed_ms: u64,
    pub result_count: usize,
    /// 实际聚合的页数（schema v1 新增字段，`pages` 请求参数）。
    pub pages: usize,
    /// **降级信号**：置 true 表示没有引擎通过质量门禁——`results` 是兜底候选
    /// （低产/低质/离题/验证码留存），agent 应视为不可信并考虑换引擎或改写查询
    /// （design.md §10.4；ADR-018 起语义明确为「退化」而非仅「数量少」）。
    /// 注：注入自定义 provider（`Config::with_provider`）时不走质量门禁，该字段回退为
    /// 「内容型结果 < 3」。
    pub low_yield: bool,
    pub captcha: bool,
    pub engine_error: Option<EngineError>,
    /// 引擎降级尝试链（含最终采用者；单引擎时为 `[engine]`，schema v1 新增字段）。
    pub engine_tried: Vec<String>,
    /// 历史字段（schema v1 只增不改）：缓存功能已随 ADR-017 移除，恒 false。
    pub cached: bool,
    /// 实际网络重试次数（`--retry` 触发的退避重试数；未配置或无重试为 0）。
    pub retries: usize,
}

/// 正文抓取默认截断上限（字符；`worbrow fetch` 的 `--max-chars` 默认值）。
pub const DEFAULT_MAX_CHARS: usize = 20_000;

/// 结构化字段提取 allowlist（`worbrow fetch --extract`；枚举只增不改）。
///
/// 提取发生在目标页（JSON-LD → meta → DOM 启发式，见 `extract::extract_fields`）；
/// 缺失字段缺省、绝不编造。输出键名 = [`ExtractField::as_str`]（稳定 snake_case）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtractField {
    Title,
    Author,
    PublishedAt,
    Price,
    Currency,
    Rating,
    RatingMax,
    ReviewsCount,
}

impl ExtractField {
    /// 完整字段集（allowlist；新增字段 = 追加变体 + 注册此处，向后兼容）。
    pub const ALL: [Self; 8] = [
        Self::Title,
        Self::Author,
        Self::PublishedAt,
        Self::Price,
        Self::Currency,
        Self::Rating,
        Self::RatingMax,
        Self::ReviewsCount,
    ];

    /// 输出键名（稳定 snake_case；`extracted` 对象的 key）。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Author => "author",
            Self::PublishedAt => "published_at",
            Self::Price => "price",
            Self::Currency => "currency",
            Self::Rating => "rating",
            Self::RatingMax => "rating_max",
            Self::ReviewsCount => "reviews_count",
        }
    }

    /// 从参数值解析（大小写不敏感；接受别名）。
    pub fn from_arg(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "title" => Some(Self::Title),
            "author" => Some(Self::Author),
            "published_at" | "published" | "date" => Some(Self::PublishedAt),
            "price" => Some(Self::Price),
            "currency" => Some(Self::Currency),
            "rating" => Some(Self::Rating),
            "rating_max" | "best_rating" | "bestrating" => Some(Self::RatingMax),
            "reviews_count" | "reviews" | "reviewcount" => Some(Self::ReviewsCount),
            _ => None,
        }
    }
}

/// 单次正文抓取结果（DTO，`worbrow fetch` 成功包的数据源）。
#[derive(Debug, Clone, Serialize)]
pub struct FetchedPage {
    /// 请求 URL（归一化后：补全 scheme、去 fragment）。
    pub url: String,
    pub fetched_at: DateTime<Utc>,
    /// 清洗后正文（`text=false` 时为空串）。
    pub text: String,
    /// 提取的结构化字段（键 = `ExtractField::as_str`；缺失字段不出现，值保留 JSON 原生类型）。
    pub extracted: serde_json::Map<String, serde_json::Value>,
    /// 实际耗时（ms）。
    pub elapsed_ms: u64,
    /// 正文字符数（`text=false` 时为 0）。
    pub chars: usize,
    /// 是否因 `max_chars` 截断。
    pub truncated: bool,
    /// 重定向落地页（导航后 `location.href`；与请求 URL 不同即发生了重定向）。
    pub final_url: Option<String>,
    /// 目标页 HTTP 状态码（导航后 `PerformanceNavigationTiming.responseStatus`；
    /// 尽力语义：Firefox < 105 / data: URL 等无状态场景为 `None`）。
    pub http_status: Option<u16>,
}

/// 浏览器后端标识（配置概念，供 CLI/库调用方选择驱动后端；不依赖驱动实现）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrowserKind {
    /// Chrome / Edge / Chromium（CDP）
    Chrome,
    /// Firefox（Marionette）
    Firefox,
    /// 测试用假驱动（CLI 不暴露）
    Fake,
}

impl fmt::Display for BrowserKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BrowserKind::Chrome => write!(f, "chrome"),
            BrowserKind::Firefox => write!(f, "firefox"),
            BrowserKind::Fake => write!(f, "fake"),
        }
    }
}

impl BrowserKind {
    /// 从参数值解析（大小写不敏感；`chrome`/`edge`/`chromium` 统一为 Chrome）。
    pub fn from_arg(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "chrome" | "edge" | "chromium" => Some(Self::Chrome),
            "firefox" => Some(Self::Firefox),
            "fake" => Some(Self::Fake),
            _ => None,
        }
    }
}

/// 时间过滤窗口（请求参数；`None` = 不限时间，引擎默认）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Freshness {
    Day,
    Week,
    Month,
    Year,
}

impl Freshness {
    /// Bing `qft` 时间窗（秒）：day=86400 / week=604800 / month≈2592000 / year≈31536000。
    pub fn bing_seconds(self) -> u64 {
        match self {
            Self::Day => 86_400,
            Self::Week => 604_800,
            Self::Month => 2_592_000,
            Self::Year => 31_536_000,
        }
    }

    /// DDG `df` 参数（d/w/m/y）。
    pub fn ddg_param(self) -> &'static str {
        match self {
            Self::Day => "d",
            Self::Week => "w",
            Self::Month => "m",
            Self::Year => "y",
        }
    }

    /// 从参数值解析（大小写不敏感，接受全称与单字母缩写）。
    pub fn from_arg(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "day" | "d" => Some(Self::Day),
            "week" | "w" => Some(Self::Week),
            "month" | "m" => Some(Self::Month),
            "year" | "y" => Some(Self::Year),
            _ => None,
        }
    }
}

/// 安全搜索级别（请求参数；`None` = 引擎默认）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SafesearchLevel {
    Off,
    Moderate,
    Strict,
}

impl SafesearchLevel {
    /// Bing `adlt` 参数（仅 off/strict 两级；moderate 映射 strict）。
    pub fn bing_param(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Moderate | Self::Strict => "strict",
        }
    }

    /// DDG `kp` 参数（-1=off / 1=moderate / 2=strict）。
    pub fn ddg_param(self) -> &'static str {
        match self {
            Self::Off => "-1",
            Self::Moderate => "1",
            Self::Strict => "2",
        }
    }

    /// 从参数值解析（大小写不敏感）。
    pub fn from_arg(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "moderate" | "mod" => Some(Self::Moderate),
            "strict" => Some(Self::Strict),
            _ => None,
        }
    }
}

/// fetch 正文输出格式（请求参数；ADR-014，默认 `Text` 保持现行为）。
///
/// `Markdown` 保留文档结构（标题/链接/列表/代码块），是 agent 生态的标准投喂格式；
/// `FetchedPage.text` 按所选格式输出，schema v1 零变化。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FetchTextFormat {
    /// 清洗后的纯文本（默认；`extract_main_text`）。
    Text,
    /// Markdown（`extract_markdown`）。
    Markdown,
}

impl FetchTextFormat {
    /// 从参数值解析（大小写不敏感）。
    pub fn from_arg(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "text" | "plain" => Some(Self::Text),
            "markdown" | "md" => Some(Self::Markdown),
            _ => None,
        }
    }

    /// 参数值（文档与提示用）。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Markdown => "markdown",
        }
    }
}

#[cfg(test)]
// 测试断言序列（assert_eq 宏展开）非控制流复杂度，豁免门禁；生产代码仍严格 ≤10
#[allow(clippy::cognitive_complexity)]
mod tests {
    use super::*;

    #[test]
    fn browser_kind_from_arg_normalizes_and_aliases() {
        assert_eq!(BrowserKind::from_arg("chrome"), Some(BrowserKind::Chrome));
        assert_eq!(BrowserKind::from_arg("Edge"), Some(BrowserKind::Chrome));
        assert_eq!(
            BrowserKind::from_arg(" chromium "),
            Some(BrowserKind::Chrome)
        );
        assert_eq!(BrowserKind::from_arg("firefox"), Some(BrowserKind::Firefox));
        assert_eq!(BrowserKind::from_arg("fake"), Some(BrowserKind::Fake));
        assert_eq!(BrowserKind::from_arg("lynx"), None);
        assert_eq!(BrowserKind::from_arg(""), None);
    }

    #[test]
    fn freshness_from_arg_and_mappings() {
        assert_eq!(Freshness::from_arg("day"), Some(Freshness::Day));
        assert_eq!(Freshness::from_arg("WEEK"), Some(Freshness::Week));
        assert_eq!(Freshness::from_arg("m"), Some(Freshness::Month));
        assert_eq!(Freshness::from_arg("year"), Some(Freshness::Year));
        assert_eq!(Freshness::from_arg("decade"), None);
        // Bing qft 秒数
        assert_eq!(Freshness::Day.bing_seconds(), 86_400);
        assert_eq!(Freshness::Week.bing_seconds(), 604_800);
        assert_eq!(Freshness::Month.bing_seconds(), 2_592_000);
        assert_eq!(Freshness::Year.bing_seconds(), 31_536_000);
        // DDG df 参数
        assert_eq!(Freshness::Day.ddg_param(), "d");
        assert_eq!(Freshness::Week.ddg_param(), "w");
        assert_eq!(Freshness::Month.ddg_param(), "m");
        assert_eq!(Freshness::Year.ddg_param(), "y");
    }

    #[test]
    fn safesearch_from_arg_and_mappings() {
        assert_eq!(SafesearchLevel::from_arg("off"), Some(SafesearchLevel::Off));
        assert_eq!(
            SafesearchLevel::from_arg("MODERATE"),
            Some(SafesearchLevel::Moderate)
        );
        assert_eq!(
            SafesearchLevel::from_arg("strict"),
            Some(SafesearchLevel::Strict)
        );
        assert_eq!(SafesearchLevel::from_arg("max"), None);
        // Bing adlt 仅 off/strict 两级（moderate 映射 strict）
        assert_eq!(SafesearchLevel::Off.bing_param(), "off");
        assert_eq!(SafesearchLevel::Moderate.bing_param(), "strict");
        assert_eq!(SafesearchLevel::Strict.bing_param(), "strict");
        // DDG kp 三级
        assert_eq!(SafesearchLevel::Off.ddg_param(), "-1");
        assert_eq!(SafesearchLevel::Moderate.ddg_param(), "1");
        assert_eq!(SafesearchLevel::Strict.ddg_param(), "2");
    }

    #[test]
    fn engine_text_appends_site_and_filetype() {
        let q = SearchQuery {
            text: "rust async".into(),
            max_results: 10,
            lang: None,
            region: None,
            pages: 1,
            freshness: None,
            safesearch: None,
            site: Some("doc.rust-lang.org".into()),
            filetype: Some("pdf".into()),
        };
        assert_eq!(
            q.engine_text(),
            "rust async site:doc.rust-lang.org filetype:pdf"
        );
        // 原始 text 保留（site/filetype 只在引擎发送时追加）
        assert_eq!(q.text, "rust async");
    }

    #[test]
    fn extract_field_parse_and_keys() {
        // from_arg：大小写不敏感 + 别名
        assert_eq!(ExtractField::from_arg("price"), Some(ExtractField::Price));
        assert_eq!(ExtractField::from_arg("PRICE"), Some(ExtractField::Price));
        assert_eq!(
            ExtractField::from_arg("published_at"),
            Some(ExtractField::PublishedAt)
        );
        assert_eq!(
            ExtractField::from_arg("date"),
            Some(ExtractField::PublishedAt)
        );
        assert_eq!(
            ExtractField::from_arg("rating_max"),
            Some(ExtractField::RatingMax)
        );
        assert_eq!(ExtractField::from_arg("lynx"), None);
        assert_eq!(ExtractField::from_arg(""), None);
        // 输出键名稳定（extracted 对象 key）
        assert_eq!(ExtractField::PublishedAt.as_str(), "published_at");
        assert_eq!(ExtractField::ReviewsCount.as_str(), "reviews_count");
        // allowlist 完整集与键一一对应
        for f in ExtractField::ALL {
            assert_eq!(ExtractField::from_arg(f.as_str()), Some(f));
        }
    }

    #[test]
    fn fetch_text_format_from_arg_and_as_str() {
        assert_eq!(
            FetchTextFormat::from_arg("text"),
            Some(FetchTextFormat::Text)
        );
        assert_eq!(
            FetchTextFormat::from_arg("PLAIN"),
            Some(FetchTextFormat::Text)
        );
        assert_eq!(
            FetchTextFormat::from_arg("markdown"),
            Some(FetchTextFormat::Markdown)
        );
        assert_eq!(
            FetchTextFormat::from_arg("md"),
            Some(FetchTextFormat::Markdown)
        );
        assert_eq!(FetchTextFormat::from_arg("html"), None);
        assert_eq!(FetchTextFormat::from_arg(""), None);
        assert_eq!(FetchTextFormat::Text.as_str(), "text");
        assert_eq!(FetchTextFormat::Markdown.as_str(), "markdown");
    }
}
