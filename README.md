# worbrow

[![CI](https://github.com/noisystreet/worbrow/actions/workflows/ci.yml/badge.svg)](https://github.com/noisystreet/worbrow/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/worbrow.svg)](https://crates.io/crates/worbrow)
[![Rust](https://img.shields.io/badge/rust-1.97+-orange.svg)](https://github.com/noisystreet/worbrow)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![MSRV](https://img.shields.io/badge/MSRV-1.97-blue)](https://github.com/noisystreet/worbrow)

Agent search CLI: drives **local headless browsers** (Chrome/Edge via hand-written CDP, Firefox via hand-written Marionette) to search general web search engines, emitting a stable JSON contract for AI agents to invoke as a subprocess.

Architecture & decisions: [docs/design.md](docs/design.md); feature roadmap: [docs/roadmap.md](docs/roadmap.md). 简体中文版见 [README.zh-CN.md](README.zh-CN.md).

## Quick Start

Prerequisites: Chrome/Edge (>= 109) or Firefox (>= 55) installed on the system.

```bash
cargo run -- list                    # list available engines
cargo run -- doctor                  # environment self-check (browser binaries/engines/backend status)
cargo run -- "rust async runtime" --json   # default engine auto: language-aware chain (CJK → baidu first, else duckduckgo), default timeout 60s
cargo run -- "rust" --engine duckduckgo --timeout 30 --max-results 5
cargo run -- "rust" --pages 2 --max-results 15 --lang zh-hans --region zh-CN   # multi-page aggregation + language/region
cargo run -- "rust" --freshness week --safesearch strict                       # freshness filter + safe search
cargo run -- "rust" --site doc.rust-lang.org --filetype pdf                    # site/file-type filter
cargo run -- "rust" --engine bing,duckduckgo   # engine fallback chain (auto-tries the next on captcha/low-quality/low-yield)
cargo run -- "rust" --retry 2                  # backoff retry on transient network errors (exponential backoff capped at 8s)
cargo run -- "rust" --proxy http://127.0.0.1:7890  # HTTP/HTTPS proxy (ADR-013)
# body fetch + structured extraction (ADR-009): pass an explicit URL, get cleaned text and optional fields
cargo run -- fetch https://example.com/rust --json
cargo run -- fetch https://example.com --extract price,rating --json    # field extraction (allowlist)
cargo run -- fetch https://example.com --no-text --extract price        # fields only, saves tokens
cargo run -- fetch https://example.com --format markdown --json         # Markdown output (ADR-014)
```

Backend status: `firefox` (Marionette, hand-written protocol) and `chrome` (CDP, hand-written protocol) are both implemented; `fake` is for tests/smoke. Protocol implementation: [ADR-002](docs/adr/0002-browser-driver-protocols.md).

**HTTP/HTTPS proxy (ADR-013)**: `--proxy http://host:port` (or `https://host:port`) applies to the browser launch (CDP `--proxy-server`, Marionette `network.proxy.*`) and the static SERP HTTP GET (ureq). Invalid proxy URLs → exit 2, checked before the browser starts. Without `--proxy`, both paths fall back to `HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY` (browser launch args included, with `NO_PROXY` passed as the browser bypass list); invalid env values are ignored with a warning. Design: [ADR-013](docs/adr/0013-proxy-support.md).

### Installation

**Prebuilt binaries** are attached to every [GitHub Release](https://github.com/noisystreet/worbrow/releases) (`v*` tags): `worbrow-linux-x86_64.tar.gz`, `worbrow-linux-x86_64-musl.tar.gz` (statically linked, runs on any Linux), `worbrow-macos-arm64.tar.gz`, `worbrow-windows-x86_64.zip`, each with a `SHA256SUMS` checksum. Debian/Ubuntu users can also install the release `.deb`:

```bash
sudo apt install ./worbrow_*.deb
```

Or build from source (`cargo install worbrow`, or `make deb` for a local `.deb`). Runtime soft dependency on Firefox (Recommends: firefox | firefox-esr).

### Network retry (ADR-008)

`--retry <n>` (default 0) applies exponential backoff to transient network errors (capped at 8s, counted in the timeout budget); `meta.retries` records the actual retry count. `meta.cached` remains in schema v1 for compatibility and is always `false` (the MCP result cache was removed in [ADR-017](docs/adr/0017-remove-mcp.md)).

### Body fetch & structured extraction (ADR-009)

`worbrow fetch <url>` fetches an **explicitly passed** URL and returns cleaned body text, optionally extracting structured fields via the `extract` allowlist (title/author/published_at/price/currency/rating/rating_max/reviews_count; extraction priority JSON-LD → meta → DOM; missing fields are omitted, never fabricated):

```bash
worbrow fetch https://example.com --json --extract price,rating
```

- **Closing the loop**: pass `results[i].url` from search output explicitly to `worbrow fetch` — "search links → read content → compare fields" in one step; **never auto-follows search results** (fetches explicit URLs only)
- **Parameters**: `--max-chars <n>` (body truncation, default 20000, flagged by `meta.truncated`), `--no-text` (extracted fields only, saves tokens), `--extract a,b` (allowlist, invalid values exit 2), `--wait-selector <css>` (SPA: wait for this selector before extracting text, best-effort), `--format text|markdown` (body output format, ADR-014: markdown preserves headings/links/lists/code blocks, the standard agent-consumption format)
- **Known behavior**: navigation success always yields a success payload (body may be empty); `meta.http_status` reports the page HTTP status (best-effort via `PerformanceNavigationTiming.responseStatus`; `null` on Firefox < 105 / data: URLs), so 4xx/5xx/404 no longer go unnoticed; `meta.final_url` records the redirect landing page; SPA/lazy-loaded content may be missing — pass `--wait-selector <css>` to wait for the content to render
- **Safety boundary**: `http/https` only (missing scheme defaults to `https://`); navigates with a real browser, page JS runs inside the browser (equivalent to clicking the link yourself); **can reach localhost/intranet** (equivalent to your local browser — do not feed untrusted input if you want to avoid being induced to fetch intranet content); no bulk fetching; rate discipline still applies
- **Compliance**: fetch is an explicit full-page fetch by the user, a separate path from search engines' snippet-only crawling policy

## Agent Integration

worbrow is invoked as a one-shot CLI subprocess — works with any agent that can run shell commands, with no protocol or daemon dependency. Search, fetch, `doctor`, and `list` share the same output contract (schema v1).

```bash
worbrow "rust async" --engine bing --max-results 8 --timeout 60 --json
worbrow fetch https://example.com/rust --json
```

- Read **stdout** JSON (validate `schema_version`), logs on **stderr**
- On non-zero exit, stdout still carries the error JSON payload (code/message/detail)
- Each result carries `domain`/`https`, no need to parse URLs yourself to judge the source

## Output contract (agent side)

- **stdout** only emits JSON (`--json`), all logs go to stderr
- Semantic exit codes: `0` success / `2` argument error / `3` environment error / `4` search failure / `124` timeout / `1` internal error
- Versioned schema: top-level `schema_version` field; fields only grow, never change
- **Degraded results**: `meta.low_yield: true` means **no engine passed the quality gate** — `results` is a best-effort fallback and should be treated as untrusted (re-query with another `--engine` or reworded terms); `meta.engine_tried` lists the chain that was tried (ADR-018)
- No interaction; hard timeout defaults to 60s

Example success payload:

```json
{
  "schema_version": 1,
  "query": "rust",
  "results": [{ "rank": 1, "title": "…", "url": "https://…", "snippet": "…",
                "domain": "example.com", "https": true,
                "published_at": "2025年5月25日", "is_ad": false,
                "url_resolved": true, "result_kind": "web" }],
  "meta": { "engine": "bing", "started_at": "…", "elapsed_ms": 1200,
            "result_count": 3, "pages": 1, "low_yield": false,
            "captcha": false, "engine_error": null,
            "engine_tried": ["bing"], "cached": false, "retries": 0 }
}
```

## Use as a library

worbrow's public library surface is a **type-level top-level API** (ADR-006): consumers assemble everything with one `use worbrow::...`, no need to know the internal module tree.

```rust
use worbrow::{BrowserKind, Config, search};

fn main() -> Result<(), worbrow::Error> {
    let outcome = search(Config::new("rust async", "bing", BrowserKind::Firefox)
        .with_max_results(5))?;
    for r in &outcome.results {
        println!("{} - {}", r.rank, r.title);
    }
    Ok(())
}
```

Body fetch (ADR-009) is a first-class library API too:

```rust
use worbrow::{BrowserKind, ExtractField, FetchConfig, fetch};

fn main() -> Result<(), worbrow::Error> {
    let page = fetch(FetchConfig::new("https://example.com/rust", BrowserKind::Firefox)
        .with_extract(vec![ExtractField::Title, ExtractField::PublishedAt]))?;
    println!("{}: {} chars", page.url, page.chars);
    println!("title: {:?}", page.extracted.get("title"));
    Ok(())
}
```

Pick the entry point by whether you are already inside a tokio runtime, to **avoid nested-runtime panics**:

- `search` (sync): use when there is no runtime context (`main`/CLI/scripts/`spawn_blocking` closures); builds its own runtime internally, **do not call in async contexts**
- `run` (async): use when a runtime already exists (`#[tokio::main]` / `#[tokio::test]`), awaiting reuses the external runtime; to block-synchronously wait inside async, use `tokio::task::block_in_place(|| handle.block_on(run(cfg)))` (needs a multi-thread runtime)

- **Dependency surface**: `default` enables only the `tls-ring` provider; library consumers can use `default-features = false` to drop it and re-select a provider (`tls-aws-lc`/`tls-none`, see below)
- **TLS provider** (ADR-016): `ureq` is built with `rustls-no-provider`, so pick the rustls provider explicitly — `tls-ring` (default, musl static-link friendly), `tls-aws-lc` (align with a `reqwest`/`aws-lc-rs` dependency), or `tls-none` (use the process-wide `CryptoProvider::install_default`, falling back to the browser when absent). Choosing `tls-aws-lc` under `default-features = false` avoids compiling two TLS backends (`ring` + `aws-lc-sys`) and its `cmake` build dependency when you also depend on `reqwest` (issue #62)
- **Extension**: implement a custom engine via [`SearchProvider`](https://docs.rs/worbrow/latest/worbrow/trait.SearchProvider.html) and inject it with `Config::with_provider`; implement a custom browser backend via `BrowserDriver` and inject it with `Config::with_driver`
- **Contract serialization**: `SuccessPayload`/`ErrorPayload` (including `schema_version`) can be `serde_json::to_string`'d directly; runnable examples live in `examples/` (`cargo run --example basic_search`)

## Quality commands

No `just`; the unified entry point is `make`:

```bash
make check      # fmt + clippy(-D warnings, cognitive complexity <= 10) + lizard (CCN <= 15) + test
make test       # cargo test (CI needs no browser)
make complexity # lizard cyclomatic complexity (CCN <= 15)
make deny       # cargo-deny license/vulnerability check
make machete    # unused-dependency check
make doctor     # run worbrow doctor
make bench-search  # dump live search JSON for external evaluation (network; docs/benchmark.md)
```

## Search tips

- **Avoid stacking nouns separated by spaces in Chinese queries**: Bing may anchor
  the whole query to the first strong entity (e.g. a fund-data query returns China
  wiki/baike pages) — results are plentiful and well-formed but completely
  off-topic. The relevance gate falls back to DuckDuckGo/Baidu automatically, but
  it is more reliable to cut noisy terms; use double quotes for exact phrases
  (e.g. `"天天基金网 净值查询"`)
- **Engine choice**: `--engine duckduckgo` (html endpoint; HTTP GET first, ADR-011),
  `--engine baidu` (Chinese long-tail; reachable from CN networks with
  no CAPTCHA wall), `--engine bing` (English queries); the default `--engine auto`
  picks the chain by query language (CJK → `baidu,duckduckgo,bing`, otherwise
  `duckduckgo,bing,baidu`) and tries the next engine when the quality gates fail
  (ADR-018); when a proxy is in effect (`--proxy` or env), CJK queries use the
  DuckDuckGo-first chain (`duckduckgo,baidu,bing`) as well
- **Auto page fill**: with the default `--pages 1`, if the first page yields fewer
  content-type (`result_kind=web`) results than `--max-results`, worbrow fetches one
  more page automatically (at most 2 pages total, so `meta.pages` can be 2 even
  without passing `--pages`); pass `--pages <n>` to control paging explicitly
- **Query quality**: avoid piling up high-noise words such as `best`/`learn`
  (Bing tends to misclassify them as dictionary intent; see
  [docs/roadmap-result-quality.md](docs/roadmap-result-quality.md)); rephrase with
  synonyms, quotes, or `site:` constraints when results are poor

## Layout

```
src/
  main.rs    # thin entry + CLI parsing (clap, bin-private)
  lib.rs     # public library surface: top-level re-exports (Config/BrowserKind/..., ADR-006)
  app.rs domain.rs error.rs ports.rs output.rs extract.rs http_serp.rs
  drivers/   # resolve · jsonrpc · cdp · marionette · fake · discovery
  engines/   # resolve/AVAILABLE · duckduckgo · bing · baidu
tests/       # integration tests + fixtures (offline HTML golden)
```

Dependency direction: `cli → app → domain/ports ← adapters(drivers/engines)`, reverse is forbidden.

## License

MIT OR Apache-2.0 (see [LICENSE-MIT](LICENSE-MIT); Apache-2.0 text at <https://www.apache.org/licenses/LICENSE-2.0>).
