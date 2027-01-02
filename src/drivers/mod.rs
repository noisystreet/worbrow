//! 浏览器后端：自研 CDP（Chrome/Edge）与 Marionette（Firefox）双协议（docs/adr/0002-browser-driver-protocols.md）。
//!
//! Marionette 后端（Firefox）V1 已实现（TCP 帧协议，见 marionette.rs）；CDP 后端（Chrome/Edge）
//! V1 已实现（WebSocket，复用 `jsonrpc` 消息类型，见 cdp.rs）。两个后端共用二进制发现
//! `discovery`；`fake` 供测试。
//!
//! 公开面仅 `resolve`（后端注册表）；具体驱动实现（cdp/marionette/fake）为内部细节，
//! 不属稳定 API（ADR-006）。

mod cdp;
mod discovery;
mod fake;
mod jsonrpc;
mod marionette;

use crate::domain::BrowserKind;
use crate::error::Error;
use crate::ports::BrowserDriver;
use fake::FakeDriver;

/// 二进制发现（包内自检使用，如 `DoctorReport`；不对外，ADR-006）。
pub(crate) use discovery::{browser_major_version, find_browser};

/// 后端注册表：`--browser` 参数值 → `Box<dyn BrowserDriver>`（无代理直连/系统代理）。
///
/// Firefox（Marionette）与 Chrome（CDP）V1 均已实现（design.md §6.5 / §10.2）。
pub async fn resolve(kind: BrowserKind) -> Result<Box<dyn BrowserDriver>, Error> {
    resolve_with(kind, None).await
}

/// 后端注册表 + HTTP/HTTPS 代理（ADR-013）：`proxy` 传递到浏览器启动参数
/// （CDP `--proxy-server` / Marionette `network.proxy.*`）。非法代理 URL → `Error::Cli`。
pub async fn resolve_with(
    kind: BrowserKind,
    proxy: Option<&str>,
) -> Result<Box<dyn BrowserDriver>, Error> {
    resolve_with_proxy(kind, proxy, None).await
}

/// 后端注册表 + 代理 + `NO_PROXY` 豁免表（ADR-013 修订，2027-01-02）：`no_proxy` 传给
/// CDP `--proxy-bypass-list` / Marionette `network.proxy.no_proxies_on`。
pub async fn resolve_with_proxy(
    kind: BrowserKind,
    proxy: Option<&str>,
    no_proxy: Option<&str>,
) -> Result<Box<dyn BrowserDriver>, Error> {
    if let Some(p) = proxy {
        validate_proxy(p)?;
    }
    match kind {
        // fake：冒烟/测试用，返回可解析的模拟结果页（SMOKE_HTML），非空页面
        BrowserKind::Fake => Ok(Box::new(FakeDriver::with_html(fake::SMOKE_HTML))),
        BrowserKind::Chrome => cdp::CdpDriver::spawn(proxy, no_proxy).await,
        BrowserKind::Firefox => marionette::MarionetteDriver::spawn(proxy, no_proxy).await,
    }
}

/// 环境变量代理（`--proxy` 未给出时的兜底，对齐 ureq 的 `Proxy::try_from_env`）：
/// `HTTPS_PROXY`、`HTTP_PROXY`、`ALL_PROXY`（含小写写法，按该优先级）与 `NO_PROXY`
/// 豁免表；值不合法（非 http/https、带凭据/路径）时**忽略并告警**——环境变量不该让
/// 整次搜索失败。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EnvProxy {
    pub url: String,
    /// `NO_PROXY` 归一化后的豁免表（逗号分隔）；`None` = 无豁免
    pub no_proxy: Option<String>,
}

/// 代理环境变量优先级：大写在前（常见小写写法紧随其后）。
const PROXY_ENV_VARS: [&str; 6] = [
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
    "ALL_PROXY",
    "all_proxy",
];

/// 读进程环境里的代理配置（见 [`EnvProxy`]）。
pub(crate) fn env_proxy() -> Option<EnvProxy> {
    env_proxy_from(|k| std::env::var(k).ok())
}

/// [`env_proxy`] 的可注入实现（测试用 map/闭包，不改进程环境）：按优先级取**第一个
/// 合法**的代理变量；非法值告警后继续看下一个（`HTTPS_PROXY=socks5://…` 不会让合法的
/// `HTTP_PROXY` 一起失效）。
fn env_proxy_from(get: impl Fn(&str) -> Option<String>) -> Option<EnvProxy> {
    for key in PROXY_ENV_VARS {
        let Some(raw) = get(key).filter(|v| !v.trim().is_empty()) else {
            continue;
        };
        let url = raw.trim().to_string();
        if let Err(e) = validate_proxy(&url) {
            tracing::warn!(proxy = %url, "ignoring invalid environment proxy: {e}");
            continue;
        }
        return Some(EnvProxy {
            url,
            no_proxy: no_proxy_from(&get),
        });
    }
    None
}

/// `NO_PROXY` → 浏览器豁免表（按逗号/空白切分、去空、逗号重连）。
fn no_proxy_from(get: &impl Fn(&str) -> Option<String>) -> Option<String> {
    let raw = get("NO_PROXY").or_else(|| get("no_proxy"))?;
    let list: Vec<&str> = raw
        .split([',', ' ', '\t'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    (!list.is_empty()).then(|| list.join(","))
}

/// 校验 `--proxy` 参数：http/https scheme + 非空 host，且**不含凭据/路径**（`Error::Cli`，
/// exit 2）。凭据会泄漏到浏览器进程命令行且三处行为不一致（ADR-013 评审）；path/query
/// 会被 Chrome `--proxy-server` 误解析。
pub(crate) fn validate_proxy(proxy: &str) -> Result<(), Error> {
    let url = url::Url::parse(proxy).map_err(|e| {
        Error::Cli(format!(
            "invalid proxy URL '{proxy}': {e} (expected http://host:port or https://host:port)"
        ))
    })?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::Cli(format!(
            "unsupported proxy scheme '{}' (expected http or https): {proxy}",
            url.scheme()
        )));
    }
    if url.host_str().is_none() {
        return Err(Error::Cli(format!(
            "proxy URL missing host: {proxy} (expected http://host:port)"
        )));
    }
    if !url.username().is_empty() {
        return Err(Error::Cli(format!(
            "proxy URL must not contain credentials 'user:pass@': {proxy} (configure auth in the proxy itself)"
        )));
    }
    if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
        return Err(Error::Cli(format!(
            "proxy URL must not contain a path/query/fragment: {proxy} (expected http://host:port)"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_proxy_accepts_http_and_https() {
        assert!(validate_proxy("http://127.0.0.1:7890").is_ok());
        assert!(validate_proxy("https://proxy.example.com:8443").is_ok());
        assert!(validate_proxy("http://localhost:8080").is_ok());
    }

    #[test]
    // 测试断言序列（assert! 宏展开）非控制流复杂度，豁免门禁；生产代码仍严格 ≤10
    #[allow(clippy::cognitive_complexity)]
    fn validate_proxy_rejects_bad_input() {
        assert!(matches!(
            validate_proxy("ftp://proxy.example.com"),
            Err(Error::Cli(_))
        ));
        assert!(matches!(validate_proxy("not a url"), Err(Error::Cli(_))));
        assert!(matches!(validate_proxy("http://"), Err(Error::Cli(_))));
        assert!(matches!(validate_proxy(""), Err(Error::Cli(_))));
        // 凭据/路径会泄漏到浏览器 argv 或被 Chrome 误解析 → 拒绝
        assert!(matches!(
            validate_proxy("http://user:pass@proxy.example.com:8080"),
            Err(Error::Cli(_))
        ));
        assert!(matches!(
            validate_proxy("http://proxy.example.com:8080/path"),
            Err(Error::Cli(_))
        ));
        assert!(matches!(
            validate_proxy("http://proxy.example.com:8080?x=1"),
            Err(Error::Cli(_))
        ));
    }

    #[tokio::test]
    async fn resolve_with_invalid_proxy_fails_before_browser() {
        // 非法代理 → Cli 错误（不启动浏览器；Fake 分支同样被前置校验拦截）
        // Box<dyn BrowserDriver> 非 Debug，用 match 断言而非 expect_err
        let err = match resolve_with(BrowserKind::Fake, Some("socks5://127.0.0.1:1080")).await {
            Err(e) => e,
            Ok(_) => panic!("socks scheme 应被拒绝"),
        };
        assert!(matches!(err, Error::Cli(_)));
    }

    /// 环境代理（ADR-013 修订）：优先级（HTTPS_PROXY > HTTP_PROXY > ALL_PROXY，大小写回落）、
    /// NO_PROXY 归一化、非法值忽略（不 panic、不返回）。
    #[test]
    // 测试断言序列（assert! 宏展开）非控制流复杂度，豁免门禁；生产代码仍严格 ≤10
    #[allow(clippy::cognitive_complexity)]
    fn env_proxy_priority_and_validation() {
        fn from(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
            let map: std::collections::HashMap<String, String> = pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            move |k: &str| map.get(k).cloned()
        }
        assert_eq!(
            env_proxy_from(from(&[
                ("ALL_PROXY", "http://127.0.0.1:3"),
                ("HTTP_PROXY", "http://127.0.0.1:2"),
            ]))
            .expect("HTTP_PROXY 应命中")
            .url,
            "http://127.0.0.1:2"
        );
        assert_eq!(
            env_proxy_from(from(&[("https_proxy", "http://127.0.0.1:9")]))
                .expect("小写写法应命中")
                .url,
            "http://127.0.0.1:9"
        );
        let with_bypass = env_proxy_from(from(&[
            ("HTTPS_PROXY", "http://127.0.0.1:7890"),
            ("NO_PROXY", "localhost, 127.0.0.1\t.internal"),
        ]))
        .expect("HTTPS_PROXY 应命中");
        assert_eq!(
            with_bypass.no_proxy.as_deref(),
            Some("localhost,127.0.0.1,.internal")
        );
        // 非法 HTTPS_PROXY 不拖累合法的 HTTP_PROXY（按优先级继续看下一个）
        assert_eq!(
            env_proxy_from(from(&[
                ("HTTPS_PROXY", "socks5://127.0.0.1:1080"),
                ("HTTP_PROXY", "http://127.0.0.1:8"),
            ]))
            .expect("应回落到 HTTP_PROXY")
            .url,
            "http://127.0.0.1:8"
        );
        // 非法值：忽略（不 panic、不返回）
        assert!(env_proxy_from(from(&[("HTTPS_PROXY", "socks5://127.0.0.1:1080")])).is_none());
        assert!(
            env_proxy_from(from(&[("HTTPS_PROXY", "http://user:pass@127.0.0.1:8080")])).is_none()
        );
        assert!(env_proxy_from(from(&[("HTTP_PROXY", "  ")])).is_none());
        assert!(env_proxy_from(from(&[])).is_none());
    }
}
