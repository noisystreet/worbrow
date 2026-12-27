//! DuckDuckGo 适配器：URL 直访 html 端点 + HTML 解析。
//!
//! 选择器基线（DDG html 版）：结果容器 `div.result`，标题 `a.result__a`
//! （href 为 `uddg` 跳转参数，见 `extract::normalize_url`），摘要
//! `.result__snippet` / `.result-snippet`；日期优先摘要、缺失时回退容器文本。
//! 引擎改版时更新本文件并同步 `tests/fixtures/duckduckgo.html`。

use scraper::{Html, Selector};
use url::Url;

use crate::domain::{SearchQuery, SearchResult};
use crate::error::EngineFailure;
use crate::extract::{clean_text, normalize_url};
use crate::ports::SearchProvider;

/// 骨架阶段默认使用 html 端点（解析更稳定，见 design.md 开放问题 3）。
const RESULT_URL: &str = "https://html.duckduckgo.com/html/";

pub struct DuckDuckGo;

impl SearchProvider for DuckDuckGo {
    fn name(&self) -> &'static str {
        "duckduckgo"
    }

    fn result_url(&self, q: &SearchQuery) -> Url {
        let mut url = Url::parse(RESULT_URL).expect("静态 URL 应合法");
        // q 用 engine_text：原 text 追加 site:/filetype:
        url.query_pairs_mut().append_pair("q", &q.engine_text());
        // DDG 无独立语言参数：地域经 `kl`（如 zh-CN）；未指定 region 时由 lang 映射
        // 常见 DDG 地域代码（同时静态 HTTP 以 Accept-Language 传递 lang）
        let kl = q
            .region
            .clone()
            .or_else(|| q.lang.as_deref().and_then(kl_from_lang).map(str::to_owned));
        if let Some(kl) = kl {
            url.query_pairs_mut().append_pair("kl", &kl);
        }
        if let Some(freshness) = q.freshness {
            url.query_pairs_mut()
                .append_pair("df", freshness.ddg_param());
        }
        if let Some(safesearch) = q.safesearch {
            url.query_pairs_mut()
                .append_pair("kp", safesearch.ddg_param());
        }
        url
    }

    fn page_url(&self, q: &SearchQuery, page: usize) -> Url {
        let mut url = self.result_url(q);
        if page > 1 {
            // DDG html 端点每页 30 条，`s` 为起始偏移（30, 60, ...）
            url.query_pairs_mut()
                .append_pair("s", &((page - 1) * 30).to_string());
        }
        url
    }

    fn result_selector(&self) -> &'static str {
        "a.result__a"
    }

    fn parse(&self, html: &str) -> Result<Vec<SearchResult>, EngineFailure> {
        let document = Html::parse_document(html);
        let container = selector("div.result");
        let title = selector("a.result__a");
        let snippet = selector(".result__snippet, .result-snippet");

        let mut results = Vec::new();
        for (i, node) in document.select(&container).enumerate() {
            let Some(link) = node.select(&title).next() else {
                continue; // 缺少标题的结果项跳过（部分成功）
            };
            let title_text = clean_text(&link.text().collect::<String>());
            let raw_href = link.value().attr("href").unwrap_or_default().to_string();
            let snippet_text = node
                .select(&snippet)
                .map(|e| clean_text(&e.text().collect::<String>()))
                .find(|t| !t.is_empty())
                .unwrap_or_default();

            let (url, url_resolved) = normalize_url(&raw_href);
            let (domain, https) = crate::extract::url_origin(&url);
            // DDG 广告：容器 `result--ad`，或 href 为 y.js / Bing aclick（可能混在普通槽位）
            let is_ad = node.value().classes().any(|c| c.contains("--ad"))
                || crate::extract::is_serp_ad_href(&raw_href);
            let container_text = clean_text(&node.text().collect::<String>());
            let published_at = crate::extract::extract_date(&snippet_text)
                .or_else(|| crate::extract::extract_date(&container_text));
            let result_kind = crate::extract::result_kind(&url);
            results.push(SearchResult {
                rank: i + 1,
                title: title_text,
                url,
                snippet: snippet_text,
                domain,
                https,
                published_at,
                is_ad,
                url_resolved,
                result_kind,
            });
        }

        if results.is_empty() {
            return Err(EngineFailure::new(
                "no_results",
                "no results parsed (engine layout changed or anti-bot)",
            ));
        }
        Ok(results)
    }

    fn captcha_heuristics(&self) -> &[&'static str] {
        &["anomaly", "challenge", "captcha"]
    }

    fn prefer_http_html(&self) -> bool {
        true
    }
}

/// 静态选择器编译失败视为编程错误。
fn selector(s: &str) -> Selector {
    Selector::parse(s).expect("静态选择器应合法")
}

/// BCP-47 语言标签前缀 → DDG `kl` 地域代码（按顺序匹配，未知返回 `None`）。
const LANG_KL_MAP: &[(&str, &str)] = &[
    ("zh-hant", "tw-zh"),
    ("zh-tw", "tw-zh"),
    ("zh-hk", "tw-zh"),
    ("zh", "cn-zh"),
    ("en-gb", "uk-en"),
    ("en-uk", "uk-en"),
    ("en", "us-en"),
    ("ja", "jp-jp"),
    ("ko", "kr-kr"),
    ("fr", "fr-fr"),
    ("de", "de-de"),
    ("es", "es-es"),
    ("ru", "ru-ru"),
];

/// BCP-47 语言标签 → DDG `kl` 地域代码（仅覆盖常见语言，未知返回 `None`）。
fn kl_from_lang(lang: &str) -> Option<&'static str> {
    let l = lang.trim().to_ascii_lowercase();
    LANG_KL_MAP
        .iter()
        .find(|(prefix, _)| l.starts_with(prefix))
        .map(|(_, kl)| *kl)
}

#[cfg(test)]
// 测试断言序列（assert_eq 宏展开）非控制流复杂度，豁免门禁；生产代码仍严格 ≤10
#[allow(clippy::cognitive_complexity)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/duckduckgo.html");

    #[test]
    fn result_url_encodes_query() {
        let q = SearchQuery {
            text: "rust 异步".into(),
            max_results: 10,
            lang: None,
            region: Some("zh-CN".into()),
            pages: 1,
            freshness: Some(crate::domain::Freshness::Month),
            safesearch: Some(crate::domain::SafesearchLevel::Moderate),
            site: Some("github.com".into()),
            filetype: None,
        };
        let url = DuckDuckGo.result_url(&q);
        assert_eq!(url.host_str(), Some("html.duckduckgo.com"));
        assert!(
            url.as_str()
                .contains("q=rust+%E5%BC%82%E6%AD%A5+site%3Agithub.com")
        );
        assert!(url.as_str().contains("kl=zh-CN"));
        // 时间过滤 df + 安全搜索 kp
        assert!(url.as_str().contains("df=m"));
        assert!(url.as_str().contains("kp=1"));
    }

    #[test]
    fn result_url_appends_filetype_and_strict() {
        let q = SearchQuery {
            text: "rust".into(),
            max_results: 10,
            lang: None,
            region: None,
            pages: 1,
            freshness: None,
            safesearch: Some(crate::domain::SafesearchLevel::Strict),
            site: None,
            filetype: Some("md".into()),
        };
        let url = DuckDuckGo.result_url(&q);
        assert!(url.as_str().contains("q=rust+filetype%3Amd"));
        assert!(url.as_str().contains("kp=2"));
    }

    #[test]
    fn result_url_maps_lang_to_kl_when_region_missing() {
        let mut q = SearchQuery {
            text: "rust".into(),
            max_results: 10,
            lang: Some("zh-CN".into()),
            region: None,
            pages: 1,
            freshness: None,
            safesearch: None,
            site: None,
            filetype: None,
        };
        assert!(DuckDuckGo.result_url(&q).as_str().contains("kl=cn-zh"));
        q.lang = Some("en-US".into());
        assert!(DuckDuckGo.result_url(&q).as_str().contains("kl=us-en"));
        q.lang = Some("xx-unknown".into());
        assert!(!DuckDuckGo.result_url(&q).as_str().contains("kl="));
    }

    #[test]
    fn parse_accepts_result_snippet_class_variant() {
        let html = r#"<html><body>
            <div class="result"><a class="result__a" href="https://example.com/a">标题</a>
            <div class="result-snippet">变体摘要 2025年5月25日</div></div>
            </body></html>"#;
        let results = DuckDuckGo.parse(html).expect("应可解析");
        assert_eq!(results[0].snippet, "变体摘要 2025年5月25日");
        assert_eq!(results[0].published_at.as_deref(), Some("2025年5月25日"));
    }

    #[test]
    fn page_url_appends_offset() {
        let q = SearchQuery {
            text: "rust".into(),
            max_results: 10,
            lang: None,
            region: None,
            pages: 2,
            freshness: None,
            safesearch: None,
            site: None,
            filetype: None,
        };
        // 第 2 页：s=30（DDG html 每页 30 条）
        assert!(DuckDuckGo.page_url(&q, 2).as_str().contains("s=30"));
        assert!(!DuckDuckGo.page_url(&q, 1).as_str().contains("s="));
    }

    #[test]
    fn parse_fixture_yields_expected_results() {
        let results = DuckDuckGo.parse(FIXTURE).expect("fixture 应可解析");
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].rank, 1);
        assert_eq!(results[0].title, "Rust 程序设计语言（示例标题一）");
        assert_eq!(results[0].url, "https://example.com/rust");
        assert_eq!(results[0].domain, "example.com");
        assert!(results[0].https);
        assert_eq!(results[0].snippet, "这是摘要一");
        // fixture 摘要无日期、无广告；uddg 已展开 → url_resolved=true
        assert_eq!(results[0].published_at, None);
        assert!(!results[0].is_ad);
        assert!(results[0].url_resolved, "uddg 展开应标记已解跳转");
        // fixture URL 均为正常内容页 → result_kind 恒 web
        assert!(
            results
                .iter()
                .all(|r| r.result_kind == crate::domain::ResultKind::Web)
        );
        // uddg 跳转展开
        assert_eq!(results[2].url, "https://example.org/async");
    }

    #[test]
    fn parse_missing_structure_returns_engine_failure() {
        let err = DuckDuckGo
            .parse("<html><body>空</body></html>")
            .unwrap_err();
        assert_eq!(err.code, "no_results");
    }

    #[test]
    fn parse_marks_ad_results() {
        let html = r#"<html><body>
            <div class="result result--ad"><a class="result__a" href="https://ads.example.com/x">广告</a><a class="result__snippet">sponsored</a></div>
            <div class="result"><a class="result__a" href="https://example.com/normal">正常</a><a class="result__snippet">normal</a></div>
            </body></html>"#;
        let results = DuckDuckGo.parse(html).expect("应可解析");
        assert_eq!(results.len(), 2);
        assert!(results[0].is_ad, "result--ad 应标记为广告");
        assert!(!results[1].is_ad, "普通结果不应标记为广告");
    }

    #[test]
    fn parse_marks_yjs_href_as_ad_and_unwraps_target() {
        let html = r#"<html><body>
            <div class="result"><a class="result__a" href="https://duckduckgo.com/y.js?u3=https%3A%2F%2Fads.example.com%2Fx">赞助</a><a class="result__snippet">ad</a></div>
            <div class="result"><a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fok">正常</a><a class="result__snippet">ok</a></div>
            </body></html>"#;
        let results = DuckDuckGo.parse(html).expect("应可解析");
        assert!(results[0].is_ad);
        assert!(results[0].url_resolved);
        assert_eq!(results[0].url, "https://ads.example.com/x");
        assert!(!results[1].is_ad);
        assert_eq!(results[1].url, "https://example.com/ok");
    }

    #[test]
    fn captcha_heuristics_covered() {
        let heuristics = DuckDuckGo.captcha_heuristics();
        assert!(heuristics.contains(&"captcha"));
    }

    #[test]
    fn prefers_static_http_html() {
        assert!(DuckDuckGo.prefer_http_html());
    }
}
