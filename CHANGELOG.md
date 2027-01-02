# Changelog

This file records user-visible changes (Keep a Changelog style).

## [Unreleased]

## [0.2.6] - 2027-01-02

### Changed

- **有代理时中文查询也走 DuckDuckGo 优先（ADR-018 修订）**：`auto` 的 CJK 链在配置了代理
  （`--proxy` 或环境代理任一存在）时改为 `duckduckgo,baidu,bing`
  （`DEFAULT_ENGINE_CJK_PROXIED`）——出口不受限时 DDG 静态 HTTP 实测 1.9s vs 百度起浏览器
  15.5s；无代理行为不变。新增 `default_engine_chain_for(query, proxied)`
  （`default_engine_chain` 保留为 `proxied = false` 的便捷形态）。JSON schema / 退出码零变化

- **中文相关性门禁支持词序/修饰变体**：`Any` 计划的显著词命中新增 `unit_matches`——含
  CJK 且 bigram ≥ 3 的中文词按 bigram 覆盖率（命中 ≥ 一半且 ≥ 2 个）判定，容忍
  「保障性住房」≈「住房保障服务」/「保障性租赁住房」这类变体；3 字中文词与 ASCII 词仍走
  整词子串。实测 `深圳 保障性住房 申请条件` 不再被误判离题（9.4s / 试 3 引擎 /
  `low_yield=true` → 1.6s / 仅百度 / `low_yield=false`）。JSON schema / 退出码零变化

- **默认引擎链改为语言感知（`--engine auto`，ADR-018）**：`--engine` 默认值由固定链
  `duckduckgo,baidu,bing` 改为 `auto`——查询含 CJK 汉字 → `baidu,duckduckgo,bing`，
  否则 → `duckduckgo,bing,baidu`。库侧 `DEFAULT_ENGINE` 常量值改为 `"auto"`
  （`Config::new(q, DEFAULT_ENGINE, ..)` 仍可用，语义变为语言感知），新增
  `DEFAULT_ENGINE_CJK` / `DEFAULT_ENGINE_LATIN` / `default_engine_chain(query)` 顶层
  re-export。JSON schema / 退出码零变化

- **`meta.low_yield` 语义明确为「退化」信号（ADR-018）**：它表示**没有引擎通过质量门禁**
  ——`results` 是兜底候选（应视为不可信，配合 `meta.engine_tried` 看尝试链）；
  `--help`（after_help）与 README 增补说明，人读输出警示由 `warning: low yield (<3 results)`
  改为 `warning: low_yield — results are a best-effort fallback ...`；全部引擎退化时
  追加 `tracing::warn` 日志。字段与退出码不变

- **精简默认编译依赖**：关闭未使用 feature（`base64`、`clap`、`futures-util`、`scraper`、
  `tracing`），移除 `getopts`、`unicode-width`、`strsim`、`futures-macro`、
  `tracing-attributes` 5 个传递 crate；CLI 参数拼写错误不再提示相似参数。

- **搜索相关性门禁收紧（含中文查询）**：结果集命中显著词的占比阈值 1/5 → 1/3
  （`hits * 3 >= len`）；长多词查询要求单条结果命中至少一半显著词；中文 2 字实词
  （如「基金」「净值」）保留为显著词；无空格中文查询按 bigram 覆盖率判定；
  「数据/网站/查询/教程」等短泛词不计命中。单词英文查询、全泛词查询与空结果集仍
  跳过判定。JSON schema / 退出码零变化

- **不可达引擎直接降级**：静态 SERP HTTP 直抓遇网络层不可达（DNS 失败 / 路由不可达 /
  连接被拒）时不再回退浏览器硬等，直接判该引擎失败并尝试下一引擎

- **结果选择器等待超时改为引擎失败**：不再算作整次搜索超时——等待超时后先取当前 HTML
  检测验证码页（命中 → 记 captcha 并降级），否则转 `EngineFailure(selector_timeout)`
  继续降级；全局 `--timeout` 语义不变（仍 exit 124）

- **降级兜底候选改为复合评分**：全部引擎低产时按「内容型条数 + 相关性命中数 +
  非验证码 + 摘要完整度」择优（此前仅按内容型条数）；带验证码标记的结果页即使解析
  出结果也降级到下一引擎

- **默认首页不足时自动补页**：`--pages 1`（默认）且首页内容型结果不足 `--max-results`
  时自动补抓下一页（上限 2 页，`meta.pages` 可能为 2）；显式 `--pages >1` 语义不变

- **DuckDuckGo 语言/地域传递**：未指定 `--region` 时由 `--lang` 映射 DDG `kl` 地域码；
  DDG 静态 HTTP 直抓同时发送 `Accept-Language`

### Removed

- **移除 MCP 功能（ADR-017，破坏性变更）**：删除 `worbrow mcp` 子命令、`mcp` feature 与
  `rmcp` 依赖，以及 MCP 专属的会话池（`drivers::SessionPool`）、短 TTL 缓存、`compact`
  精简输出与容器镜像 `Dockerfile`；CLI 成为唯一接入形态（搜索 / `fetch` / `doctor` /
  `list`）。JSON schema v1 与退出码语义不变，`meta.cached` 兼容字段保留（恒 `false`）。
  迁移：原 MCP 工具调用改为 CLI 子进程（`worbrow "<query>" --json` /
  `worbrow fetch <url> --json`）。

### Fixed

- **无 `--proxy` 时浏览器也读环境代理（ADR-013 修订）**：此前只有静态 SERP HTTP（ureq）读
  `HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`，浏览器启动参数不读，导出代理后是「静态 HTTP 走
  代理、浏览器直连」的半生效状态；现在两者一致回落环境代理，并把 `NO_PROXY` 交给浏览器
  （CDP `--proxy-bypass-list` / Marionette `network.proxy.no_proxies_on`）。非法环境值
  忽略并告警（不让整次搜索失败）；显式 `--proxy` 仍优先且不叠加 `NO_PROXY`。新增公开入口
  `drivers::resolve_with_proxy(kind, proxy, no_proxy)`（`resolve_with` 签名不变）

- **百度结果解析**：真实目标 URL 优先容器 `mu` 属性、其次 `data-tools` JSON 的 `url`
  字段（新版结果常见），均缺失才回退 `baidu.com/link` 跳转链；摘要选择器扩到
  `content-right` / `content-space-between` / `c-span-last` / `c-color-text` 等并取
  首个非空；摘要无日期时回退容器文本提取
- **DuckDuckGo 结果解析**：摘要类名接受 `.result__snippet` / `.result-snippet` 两式并
  取首个非空；摘要无日期时回退容器文本提取
- **`published_at` 支持相对时间**：中英文相对时间（「3天前」「2 hours ago」「昨天」）
  按当前日期换算为 `YYYY-MM-DD`，并支持 `YYYY年M月` 无日格式

### Security

- **依赖安全修复**：`rustls` 0.23.45 → 0.23.49（RUSTSEC-2026-0346/0347/0348/0349）、
  `rustls-webpki` 0.103.15 → 0.103.16（RUSTSEC-2026-0382）、`url` 2.5.8 → 2.5.9
  （RUSTSEC-2026-0592）、`webpki-roots` 1.0.9 → 1.0.12（RUSTSEC-2026-0381）；
  仅锁文件升级，行为与契约不变。
- **yanked 依赖升级**：`pin-project-lite` 0.2.17 → 0.2.19（0.2.17 已从 crates.io 撤回）；
  仅锁文件升级，行为与契约不变。

## [0.2.5] - 2026-10-12

### Changed

- **rustls TLS provider 改由下游 feature 选择（ADR-016，issue #62）**：ureq 改用
  `rustls-no-provider`（不再用其 `rustls` feature——它会强制 `rustls/ring`），新增
  `tls-ring`（默认，musl 静态链接友好）/ `tls-aws-lc`（与 reqwest 的 aws-lc-rs 对齐）/
  `tls-none` 三个 feature，agent 构造时显式注入 provider。下游同时依赖 reqwest 时可用
  `default-features = false, features = ["tls-aws-lc"]` 避免双套编译 TLS backend
  （`ring` + `aws-lc-sys`）及其 `cmake` 构建依赖；默认行为与 JSON 契约 / 退出码零变化

### Fixed

- **无可用 rustls provider 时优雅回退（ADR-016）**：`tls-none` 且进程未
  `CryptoProvider::install_default` 时，静态 SERP HTTP 直抓返回 `Error::Network` 并回退
  浏览器，不再 panic

## [0.2.4] - 2026-09-21

### Changed

- **静态 SERP HTTP 客户端 reqwest → ureq（ADR-015）**：HTTP 客户端依赖闭包
  ~135 → ~30 个 crate（编译更快、二进制更小）；行为语义不变——仅 http/https、
  重定向 ≤10、响应体 2MB 上限、超时取页面等待预算、`--proxy` 与 `HTTP_PROXY`
  等环境变量代理照旧生效；JSON schema / 退出码零变化

- **依赖裁剪**：tracing-subscriber 去 `env-filter`（日志级别本就只用静态
  `LevelFilter`，省去 matchers/regex-syntax 编译大户）、clap 去 `color`
  （帮助/错误输出不再着色，stderr 日志着色不受影响）；依赖闭包 232 → 221 项

### Security

- **依赖安全修复（RUSTSEC-2026-0285）**：静态 SERP HTTP 直抓链路的 rustls
  0.23.43 → 0.23.45（TLS 1.3 握手消息可跨加密层级边界被接受）；仅锁文件升级，
  行为语义 / JSON 契约 / 退出码零变化

## [0.2.3] - 2026-08-31

### Added

- **fetch 正文 Markdown 输出（ADR-014）**：`worbrow fetch --format markdown` / MCP
  `fetch_page` `format=markdown` / lib `FetchConfig::with_format`——正文按 Markdown 输出
  （保留标题/链接/列表/引用/代码块结构，`extract_markdown` 基于 scraper 手写转换，
  无新依赖）；缺省 `text` 保持现行为，schema v1 / 退出码零变化；非法 `format` CLI
  exit 2 / MCP 工具级 isError

- **HTTP/HTTPS 代理支持（ADR-013）**：新增 `--proxy http://host:port`（CLI 全局 /
  lib `Config::with_proxy` / `worbrow mcp --proxy`，server 级）——同时作用于浏览器启动
  （CDP `--proxy-server`、Marionette `network.proxy.*`）与静态 SERP HTTP 直抓（reqwest）。
  非法代理 URL（非 http/https、缺 host、含凭据/路径）在启动浏览器前校验并返回 `exit 2`；
  不传时保持直连/系统代理（HTTP 客户端读 `HTTP_PROXY` 等环境变量）。JSON schema / 退出码不变。

### Fixed

- **MCP `web_search` tool description**：engine parameter docs now include `baidu`
  (was `duckduckgo/bing` only; baidu is a member of the default chain `duckduckgo,baidu,bing`)

## [0.2.2] - 2026-08-23

### Fixed

- **CLI `--engine` help**：available engines now include `baidu` (was `duckduckgo, bing` only)

### Changed

- **默认引擎链改为 `duckduckgo,baidu,bing`（ADR-011）**：DuckDuckGo html 端点与 curl
  同源、质量更稳；百度兜底中文长尾；Bing 在 CN + headless 下易劣化，改为最后降级。
  CLI 与 MCP 的 `DEFAULT_ENGINE` 同步；JSON schema / 退出码不变
- **相关性门禁（P3，roadmap-result-quality.md）**：降级判定叠加查询词重叠检查——当
  结果集（标题/摘要/域名）与查询显著词（长度 ≥3 的多词查询）**零词面重叠**时判为
  离题，自动尝试下一引擎。修复 Bing 对空格分隔多词中文查询锚定首强实体的场景
  （如「中国基金 数据 网站 天天基金网 蛋卷基金 净值查询」恒返回中国维基/百科，
  数量与类型均正常但完全离题），该类结果此前不会被既有数量/占比门禁拦截
- **相关性门禁阈值细化（P3）**：判定从「零词面重叠」放宽为「命中显著词的结果占比
  < 1/5（20%）」，覆盖部分重叠的弱相关离题（如 10 条中仅 1 条命中）——零重叠是强
  信号但过于严格，占比阈值给降级链更多判断空间

### Added

- **MCP 容器镜像**：根目录 `Dockerfile` 提供容器化 `worbrow mcp`（stdio）部署路径

- **lizard 圈复杂度门禁**：`scripts/check-complexity.sh`（CCN ≤ 15）接入 pre-commit、
  `make complexity` / `make check` 与 CI；与 clippy `cognitive_complexity` 互补

- **广告不计入内容型 + 展开 DDG `y.js`**：`is_ad` 或 SERP 广告 href（`y.js` / Bing
  `aclick`）不计入质量门禁；截断前广告排到最后。`normalize_url` 展开 `y.js?u3=`
  及嵌套的 Bing `aclick?u=`（与既有 `uddg` / `ck/a` 同为尽力解跳转）。

- **枢纽页质量信号（ADR-012）**：`result_kind` 新增 `hub`（站点/频道首页）；不计入
  内容型条数，高枢纽占比时降级下一引擎；截断前内容页优先重排

- **Search result dump example**：`cargo run --example search_benchmark` / `make bench-search`
  writes schema v1 JSON per query plus `manifest.json` (no scoring; see [docs/benchmark.md](docs/benchmark.md))

- **静态 SERP HTTP 直抓（ADR-011）**：DuckDuckGo 结果页优先 HTTP GET（失败或解析失败
  再回退 headless 浏览器）；FakeDriver 测试路径不打外网。新增依赖 `reqwest`（rustls）

- **百度引擎（P1，design.md §13 原规划目标）**：新增 `worbrow --engine baidu`（`worbrow list`
  可见）——URL 直访 `baidu.com/s?wd=`，解析 `div.result` 容器；真实目标 URL 取自容器
  `mu` 属性（标题 href 为 `baidu.com/link?url=` 跳转链，`url_resolved=true`），`mu` 缺失
  回退保留跳转链 URL；百度安全验证页特征词纳入验证码启发式，CN 网络直连无验证码

## [0.2.1] - 2026-08-02

### Added

- **Multi-platform release artifacts**: GitHub Releases now attach `worbrow-linux-x86_64.tar.gz`, `worbrow-linux-x86_64-musl.tar.gz` (statically linked, runs on any Linux), `worbrow-macos-arm64.tar.gz`, and `worbrow-windows-x86_64.zip` (with a `SHA256SUMS` checksum) alongside the `.deb`; CI adds a cross-platform compile job mirroring the release matrix
- **Fetch enhancement (ADR-010)**: `meta.http_status` reports the target page HTTP status (best-effort via `PerformanceNavigationTiming.responseStatus`; `null` on Firefox < 105 / data: URLs), so 4xx/5xx/404 no longer go unnoticed; `--wait-selector <css>` (CLI) / `wait_selector` (MCP) waits for SPA content to render before extracting text (best-effort; timeout still yields a success payload); schema v1 only grows

### Changed

- **Internationalization (L1/L2/L3)**: crates.io/GitHub metadata, the README (now bilingual with README.zh-CN.md), CLI/error/MCP copy, AGENTS.md, and the PR/issue templates are now in English; commit messages are English-only (enforced by a pre-commit hook); real-browser smoke tests run in CI; exit codes / JSON contract / `schema_version` unchanged

## [0.2.0] - 2026-08-01

### Added

- **正文抓取与结构化提取（P1，ADR-009）**：新增 `worbrow fetch <url>` 子命令与 MCP
  `fetch_page` 工具——抓取 **agent 显式传入** 的 URL（scheme 白名单 http/https，缺
  scheme 自动补 `https://`，非法 URL → exit 2），复用浏览器会话返回清洗后正文
  （`max-chars` 截断默认 20000，`meta.truncated`/`final_url` 标记）与可选结构化字段
  （`extract` allowlist：title/author/published_at/price/currency/rating/rating_max/
  reviews_count，JSON-LD → meta → DOM 提取，缺失缺省不编造，值保留原生类型）；
  `--no-text` 只要字段省 token；新 sibling fetch 成功包（schema v1 同版本），search
  成功/失败包零变化，新工具对既有客户端无感
- **质量信号扩展（P2）**：降级判定叠加 **web 占比阈值**（结果集中内容型占比 < 50%
  视为同质化低质，多义混入自动尝试下一引擎）；翻页聚合新增**同域名去重**（同一
  域名最多保留 2 条，rank 靠前优先，防单一来源刷屏；`site:` 过滤时用户意图为同域，
  豁免去重）；schema v1 无字段变化（内部信号）
- **结果质量信号与降级链增强（P1）**：`SearchResult` 新增 `result_kind`
  （web/dictionary/translation，URL 路径/主机特征识别，识别失败回退 `web`）；
  引擎降级判定升级为按**内容型结果数**（≥3 或集满 max_results），Bing 对
  `best`/`learn` 等查询返回全词典释义的高产低质结果不再误判满意，自动尝试
  下一引擎；`meta.low_yield` 语义扩展为"内容型结果不足"（字段与退出码不变，
  schema v1 只增不改）；agent 可自行过滤词典/翻译噪声
- **MCP 体验完善（P1）**：`web_search` 新增 `compact` 精简模式（结果仅 rank/title/url，
  省 agent 上下文 token，meta 完整；缓存命中路径同样生效）；新增 `list_engines` 工具
  （列出可用引擎）与 `doctor` 工具（环境自检：浏览器二进制/版本/引擎注册表）——
  输出 schema v1 不变，新工具对既有客户端无感
- **网络重试与结果缓存（P1，ADR-008）**：`--retry <n>`（CLI）/`retry`（MCP，封顶 5）
  对瞬时网络错误指数退避重试（2^(n-1) 秒封顶 8s，计入全局超时预算；验证码/参数错/
  超时不重试）；MCP 长驻进程内相同请求参数 60s TTL 缓存命中直接返回（`meta.cached`），
  `no_cache` 参数绕过；`meta.cached`/`meta.retries` 新增（schema v1 只增不改）；
  CLI 无状态不缓存
- **MCP 会话池化（P1，ADR-007）**：MCP 长驻进程内复用浏览器会话，消除每次搜索
  spawn 2-5s 开销；`worbrow mcp --max-sessions <n> --session-ttl <sec>`（默认
  1/60s）；空闲会话 TTL 回收、并发上限排队、崩溃会话错误驱动重建；CLI 单次行为
  不变；schema v1 / 退出码不变（对 agent 透明）
- **结果契约增强（P1）**：`SearchResult` 新增 `published_at`（发布日期，摘要尽力提取）、
  `is_ad`（广告标记，DDG 广告位标记、Bing 选择器天然排除）、`url_resolved`（是否已解
  跳转，uddg/ck-a 展开标记，agent 判断 `url` 可信度）；schema v1 只增不改
- **搜索参数补全（P1）**：`SearchQuery`/`Config` 新增 `freshness`（时间过滤，Bing `qft`
  尽力尝试/DDG `df`）、`safesearch`（安全搜索，Bing `adlt`/DDG `kp`）、`site` 与
  `filetype`（query 级 `site:`/`filetype:` 语法，零引擎适配）；CLI
  `--freshness/--safesearch/--site/--filetype` 与 MCP 参数同步（非法枚举值 →
  工具级错误）；输出 `query` 字段保留原始 text（过滤条件由请求参数表达）；schema v1
  无变化（Bing `qft` 实网验证不过滤，详见 roadmap-search-params.md §3 风险）

### Fixed

- **浏览器进程泄漏**：spawn 取消路径丢失 `tokio::process::Child`（`ChildGuard` 兜底
  kill）+ 会话池 reaper 自持强引用导致池永不 Drop（改 Weak 弱引用）
- **Marionette eval 表达式语义**：`ExecuteScript` 需显式 `return` 才返回值，裸表达式
  （`document.readyState`/`location.href`）在 Firefox 下返回 undefined，导致 fetch
  的 `wait_load` 空转满预算、`meta.final_url` 为 null；包装为 `return (expr);` 对齐
  CDP `Runtime.evaluate` 语义

## [0.1.1] - 2026-08-01

### Added

- **搜索参数增强（P1）**：`SearchQuery`/`Config` 新增 `lang`/`region`/`pages`；
  CLI `--lang/--region/--pages` 与 MCP 参数同步；Bing `setlang/mkt/first`、DDG
  `kl/s` URL 模板；app 翻页聚合（按 URL 去重合并、rank 重排、集满 `max_results`
  提前停止）；`meta.pages` 记录实际聚合页数（schema v1 只增不改）
- **agent 契约增强（P1）**：`SearchResult` 新增 `domain`（URL host）与 `https`
  （scheme 判定），agent 免解析 URL 即可判断来源可信度（schema v1 只增不改）；
  README 新增「Agent 集成」章节（Claude Code / Cursor MCP 配置 + CLI 子进程要点）
- **Bing ck/a 跳转链展开**：`www.bing.com/ck/a` 点击追踪链的 `u` 参数（base64url
  编码）解码为真实目标 URL；解码失败（无 `u`/非法 base64/非 http(s)）保持原样，
  模型侧拿到干净 URL 无需跟跳转
- **引擎可配且可降级（P1）**：`--engine bing,duckduckgo`（逗号分隔 = 尝试顺序）；
  验证码阻止/解析失败/低产时自动尝试下一引擎，全低产用最高产候选兜底；
  `meta.engine_tried` 记录尝试链（schema v1 只增不改）；最终失败错误码保持稳定
  （`captcha`/`parse`，exit 4）
- **进程回收强化**：driver 移入超时闭包，超时/取消/Drop 三路径统一回收浏览器
  子进程；CDP kill 后 `wait()` 收割防 zombie（MCP 长驻不积累残留进程）

## [0.1.0] - 2026-08-01

### Added

- **库 API 体验完善（P2，ADR-006）**：`Config` 字段私有化（builder 唯一入口，不可绕过
  clamp 不变量）；`run_sync` 移除、同步入口统一为 `search`；trait（`SearchProvider`/
  `BrowserDriver`）与契约包类型（`SuccessPayload`/`ErrorPayload`/`SCHEMA_VERSION`）顶层
  re-export；lib.rs quickstart doc-test + `examples/` 可运行示例；`EngineError` 与
  `EngineFailure` rustdoc 互链说明语义；README"作为库使用"（`default-features = false`
  去 MCP 依赖）；CONTRIBUTING 明确 0.x 公开面冻结与变更流程
- **库 API 公开面收敛为类型级顶层 API（ADR-006）**：`BrowserKind` 上移为顶层类型
  （`worbrow::BrowserKind`）；顶层 re-export `Config`/`Outcome`/`DoctorReport`/`Error`/
  `search`/`DEFAULT_*`；`Config::with_provider` 支持注入自定义引擎（外部无需复制
  `run` 编排）；CLI 参数解析（clap）移入二进制，lib 不再暴露 `cli` 模块；适配器
  实现（cdp/marionette/fake/bing 等）内部化，公开面仅 `resolve`/`AVAILABLE`；
  `Error` 底层错误经 `#[source]` 可下钻
- **库 API 完善**：`app::search`（同步搜索入口，内部管理 tokio runtime）、
  `app::DoctorReport`/`BackendStatus`（结构化环境自检）、`Config::new` + builder
  （`with_max_results`/`with_timeout`/`with_screenshot`/`with_dump_html`/`with_driver`）、
  `BrowserKind::from_arg`（浏览器参数单一解析源）、`domain::DEFAULT_*` 默认值常量
  （CLI/MCP 单源）、失败包 `detail` 填充引擎错误码；CLI 改为薄封装
  （参数解析 + 渲染，业务逻辑下沉库层）

### Changed

- **MSRV 提升至 1.97**（原 1.85）：依赖链真实要求 rustc ≥ 1.88（darling/ICU），
  1.85 无法编译；rust-version 与 CI MSRV 校验同步更新
- **MCP server 支持空闲超时**：`worbrow mcp --idle-timeout <secs>` 超过该时长无任何
  请求自动退出（默认 0 = 禁用），覆盖握手前与握手后阶段，防 agent 崩溃后残留进程
- **默认搜索引擎改为 `bing`**（CLI 与 MCP 工具一致，原 `duckduckgo`）
- **默认硬超时改为 60s**（原 20s）
- **默认启用 `mcp` feature**：普通 `cargo build` / `make build` 即含 `worbrow mcp`；
  可用 `--no-default-features` 精简构建
- **项目更名为 `worbrow`**：Cargo 包/库/二进制统一为 `worbrow`（原 `rplay-search` / `search`）；
  MCP 工具名为 `web_search`
- **MCP 工具更名为 `web_search`**（原 `search`）

### Added

- **Chrome/Edge（CDP）后端 V1**：自研 WebSocket 客户端（tokio-tungstenite + 复用
  `drivers::jsonrpc` 消息类型），`--browser chrome` / MCP `browser=chrome` 真实搜索；
  `--remote-debugging-port=0` 随机端口 + stderr 日志发现（消除端口竞态）；命令子集
  `Target.createTarget/attachToTarget`、`Page.navigate`、`Runtime.evaluate`、
  `Page.captureScreenshot`；含 mock WebSocket 单测 + 真机冒烟（`tests/cdp_smoke.rs`）
- **Bing 搜索引擎**：`worbrow --engine bing` 支持，复用 Bing 的 HTML 搜索结果页面
  （`www.bing.com/search?q=`），解析器覆盖 `li.b_algo`/`h2 a`/`.b_caption` 结构；
  含 6 个单测 + 独立 fixture
- **Debian 打包（cargo-deb）**：`make deb` 生成 `target/debian/worbrow_*.deb`
  （发布形态启用 mcp feature）；`Recommends: firefox | firefox-esr` 运行时弱依赖；
  CI 新增 deb 构建与内容校验 job
- **MCP stdio server（`worbrow mcp`）**：rmcp 2.2 官方
  SDK，stdio 传输；`web_search` 工具（query/engine/browser/max_results/timeout）复用
  `app::run`，成功/失败包 JSON 经 `tools/call` 返回；`browser=fake` 冒烟免浏览器；
  集成测试覆盖握手/tools/list/tools/call（见 docs/adr/0005-mcp-stdio-server.md）
- 项目骨架（design.md §5.2 目录结构）：domain/ports/app/cli/output 分层
- 自研 JSON-RPC 消息框架（`drivers/jsonrpc.rs`，CDP 与 Marionette 后端共用消息类型）
- DuckDuckGo 引擎适配器（html 端点，URL 直访 + scraper 解析）
- **Firefox（Marionette）后端 V1**：自研 DebuggerTransport 客户端（`<长度>:` 文本帧 +
  四元素数组消息 `[0,id,command,params]` / `[1,id,error,result]`）；随机端口 + 独立
  临时 profile 并发隔离；Drop 回收子进程；命令子集 NewSession/Navigate/ExecuteScript/
  GetPageSource/TakeScreenshot
- Firefox 后端可靠性完善：NewSession/单命令级超时（不挂死）；`WebDriver:SetTimeouts`
  收紧 pageLoad（30s）/script（10s）；spawn 时校验 Firefox ≥ 55；命令耗时 tracing 日志
- 浏览器二进制发现（`FIREFOX_PATH`/`CHROME_PATH` → PATH → 平台默认位置）+ 版本解析
- `fake` 浏览器后端 + 离线 HTML fixture，CI 无需真实浏览器
- 真机冒烟测试（`tests/firefox_smoke.rs`，`#[ignore]`，data: URL 全链路、并发端口隔离、
  无效 URL 导航不挂死，均无外网依赖）
- app 层：wait_for 二级超时（≤10s 预算）+ navigate/wait_for/html 步骤耗时日志
- CLI：`worbrow "<query>"`（`--engine/--browser/--max-results/--timeout/--json/--log-level/--screenshot/--dump-html`）、
  `worbrow list`、`worbrow doctor`（真实检测浏览器二进制）
- 输出契约 schema v1（成功包 + 错误包、语义化退出码）
- 质量基线：cargo fmt/clippy(-D warnings)/test/deny/machete、CI workflow、pre-commit
