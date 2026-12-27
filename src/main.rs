//! 薄入口：解析 CLI → 初始化日志 → 执行用例 → 输出 JSON → 映射退出码（design.md §6.1）。

use std::process::ExitCode;

use clap::Parser;
use worbrow::BrowserKind;
use worbrow::app::{self, Config};
use worbrow::engines;
use worbrow::error::Error;
use worbrow::output;

use cli::{Cli, Command, LogLevelArg};

/// CLI 参数定义（bin 私有；lib 不暴露 clap 细节，公开面为库 API，见 ADR-006）。
mod cli;

fn main() -> ExitCode {
    // panic 兜底：任何 panic 转 exit 1（design.md §6.1）
    match std::panic::catch_unwind(run_cli) {
        Ok(code) => code,
        Err(_) => {
            eprintln!("internal error: panic occurred, please report");
            ExitCode::from(1)
        }
    }
}

fn run_cli() -> ExitCode {
    let cli = Cli::parse();
    init_tracing(cli.log_level);

    // 子命令优先（无需搜索词）；按引用匹配，子命令字段不整体 move（fetch 分支还需全局 flag）
    if let Some(cmd) = cli.command.as_ref() {
        return match cmd {
            Command::Doctor => doctor(),
            Command::List => list_engines(),
            Command::Fetch {
                url,
                format,
                extract,
                max_chars,
                no_text,
                wait_selector,
            } => fetch_main(
                url,
                *format,
                extract,
                *max_chars,
                *no_text,
                wait_selector,
                &cli,
            ),
        };
    }

    let json = cli.json;

    let Some(query) = cli.query else {
        return finish(
            &Err(Error::Cli(
                "missing search query (usage: worbrow \"<query>\" or worbrow doctor)".into(),
            )),
            json,
        );
    };

    let config = Config::new(query, cli.engine, cli.browser.to_kind())
        .with_max_results(cli.max_results)
        .with_timeout(std::time::Duration::from_secs(cli.timeout))
        .with_screenshot(cli.screenshot)
        .with_dump_html(cli.dump_html)
        .with_lang(cli.lang)
        .with_region(cli.region)
        .with_pages(cli.pages)
        .with_freshness(cli.freshness.map(|f| f.to_domain()))
        .with_safesearch(cli.safesearch.map(|s| s.to_domain()))
        .with_site(cli.site)
        .with_filetype(cli.filetype)
        .with_proxy(cli.proxy)
        .with_retry(cli.retry);

    // 同步入口：内部管理 tokio runtime（CLI 保持薄封装）
    finish(&app::search(config), json)
}

/// 输出收口：`--json` → 契约包；否则人读文本。退出码按 §7.2 映射。
fn finish(result: &Result<app::Outcome, Error>, json: bool) -> ExitCode {
    match result {
        Ok(outcome) => {
            let body = if json {
                output::success(&outcome.query, &outcome.results, &outcome.meta)
            } else {
                output::success_text(&outcome.query, &outcome.results, &outcome.meta)
            };
            println!("{body}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            let body = if json {
                output::failure(err)
            } else {
                output::failure_text(err)
            };
            println!("{body}");
            ExitCode::from(err.exit_code() as u8)
        }
    }
}

/// `worbrow doctor`：环境自检（design.md §10）。
fn doctor() -> ExitCode {
    println!("=== worbrow doctor ===");
    let report = app::DoctorReport::collect();
    println!("engines:");
    for name in &report.engines {
        println!("  - {name}");
    }
    println!("browser backends:");
    for backend in &report.backends {
        match backend.kind {
            BrowserKind::Fake => println!("  - fake: available (testing)"),
            BrowserKind::Chrome | BrowserKind::Firefox => {
                let label = match backend.kind {
                    BrowserKind::Chrome => "chrome (CDP)",
                    _ => "firefox (Marionette)",
                };
                match (&backend.binary, backend.major_version) {
                    (Some(p), Some(v)) => println!(
                        "  - {label}: implemented (V1), binary: {} (major version {v})",
                        p.display()
                    ),
                    (Some(p), None) => {
                        println!("  - {label}: implemented (V1), binary: {}", p.display())
                    }
                    (None, _) => println!(
                        "  - {label}: unavailable - {}",
                        backend.error.as_deref().unwrap_or("unknown reason")
                    ),
                }
            }
        }
    }
    println!("=== done ===");
    ExitCode::SUCCESS
}

/// `worbrow list`：列出可用引擎。
fn list_engines() -> ExitCode {
    for name in engines::AVAILABLE {
        println!("{name}");
    }
    ExitCode::SUCCESS
}

/// `worbrow fetch <url>`：抓取显式指定的 URL（ADR-009）。
///
/// 复用全局 `--browser`/`--timeout`/`--json`/`--retry`/`--screenshot`/`--log-level`；
/// 子命令局部参数 `--extract`/`--max-chars`/`--no-text`/`--format`。失败路径与 search 共用
/// `finish` 语义（失败包 + 冻结退出码）。
fn fetch_main(
    url: &str,
    format: cli::FetchFormatArg,
    extract: &[cli::ExtractFieldArg],
    max_chars: usize,
    no_text: bool,
    wait_selector: &Option<String>,
    cli: &Cli,
) -> ExitCode {
    let config = app::FetchConfig::new(url.to_owned(), cli.browser.to_kind())
        .with_extract(extract.iter().map(|e| e.to_domain()).collect())
        .with_max_chars(max_chars)
        .with_text(!no_text)
        .with_format(format.to_domain())
        .with_wait_selector(wait_selector.clone())
        .with_timeout(std::time::Duration::from_secs(cli.timeout))
        .with_retry(cli.retry)
        .with_proxy(cli.proxy.clone())
        .with_screenshot(cli.screenshot.clone())
        .with_dump_html(cli.dump_html.clone());
    match app::fetch(config) {
        Ok(page) => {
            let body = if cli.json {
                output::fetch_success(&page)
            } else {
                output::fetch_success_text(&page)
            };
            println!("{body}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            let body = if cli.json {
                output::failure(&err)
            } else {
                output::failure_text(&err)
            };
            println!("{body}");
            ExitCode::from(err.exit_code() as u8)
        }
    }
}

/// 初始化 stderr 日志（默认 off，避免污染 stdout 契约）。
/// 幂等：tracing 全局注册表只允许一次初始化（`try_init` 返回 AlreadySet 时静默跳过），
/// 二进制的 `init_tracing` 与外部重复调用均不 panic、不破坏已有 subscriber。
fn init_tracing(level: LogLevelArg) {
    use tracing_subscriber::filter::LevelFilter;
    let level = match level {
        LogLevelArg::Off => return,
        LogLevelArg::Error => LevelFilter::ERROR,
        LogLevelArg::Warn => LevelFilter::WARN,
        LogLevelArg::Info => LevelFilter::INFO,
        LogLevelArg::Debug => LevelFilter::DEBUG,
        LogLevelArg::Trace => LevelFilter::TRACE,
    };
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_max_level(level)
        .try_init();
}
