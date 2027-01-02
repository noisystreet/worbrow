# 设计文档：Agent 搜索 CLI（headless-browser-search）

> 用 Rust 编写的命令行工具：启动 headless 浏览器，在通用搜索引擎上执行搜索，
> 以稳定的机器可读契约（JSON + 退出码）把结果返回给 **AI agent**。
> 接入路径：CLI 子进程（单次任务）；MCP 支持已由 ADR-017 移除。

---

## 1. 背景与目标

### 1.1 目标

- 提供一个 **CLI 工具**：`worbrow "rust async runtime" --engine bing --json`
- 驱动 **本机 headless 浏览器**（Chrome/Edge/Firefox，协议层自研）完成真实搜索，突破纯 HTTP 抓取被反爬拦截的局限
- 输出 **结构化的搜索结果**（标题 / URL / 摘要 / 排名），schema 版本化、跨版本稳定
- 输出契约面向 **agent 程序**：默认 `--json` 全量输出，日志绝不混入 stdout
- 可插拔的**搜索引擎适配器**（已落地：Bing、DuckDuckGo、百度；Google 明确不做，见 [roadmap.md](roadmap.md) 非目标）
- 内置**超时、验证码检测、失败定位**（调试截图），保证子进程调用不挂死

### 1.2 非目标

- 不是通用网页抓取/爬虫框架（不做深度爬取、调度、分布式）
- 不做站内搜索适配（v1 聚焦通用搜索引擎；站内搜索留给演进路线）
- 不做交互式 REPL、不做 HTTP/stdio 常驻服务（CLI 为单任务；原 MCP stdio 已由 ADR-017 移除）
- 不做验证码自动破解 / 绕过（只检测并上报，由 agent 决策）
- 不保证绕过任何搜索引擎的反爬限制；反爬对抗不在本设计承诺范围内

---

## 2. 使用场景：agent 如何调用

```
$ worbrow "rust 异步运行时 对比" --engine bing --max-results 8 --timeout 60 --json
```

调用约定（对调用方是**硬契约**）：

| 约定 | 内容 |
|---|---|
| stdout | 仅输出 JSON（唯一例外：无 `--json` 时输出人读文本） |
| stderr | 所有日志 / 警告 / 调试信息（`--log-level`、`RUST_LOG`） |
| 退出码 | 语义化，见 §7.2；非 0 时 stdout 输出错误 JSON 包 |
| 无交互 | 不读 stdin、不提示输入、不等待按键 |
| 必达超时 | `--timeout` 默认 60s；超时返回 124，不留孤儿进程 |

Agent 侧典型用法：子进程执行 → 读 stdout → 按 `schema_version` 解析 → 检查退出码与
`meta` 中的 `captcha` / `engine_error` 字段 → 决定重试或换引擎。

---

## 3. 质量属性（按优先级排序）

| 优先级 | 属性 | 架构含义 |
|---|---|---|
| P0 | **契约稳定性** | JSON schema 版本化；退出码语义冻结；字段只增不删、新增可忽略 |
| P0 | **可靠性 / 不挂死** | 全流程硬超时；进程退出即回收浏览器（无常驻泄漏）；panic 兜底为错误码 |
| P0 | **可维护性** | 搜索引擎 HTML 变化频繁 → 解析逻辑集中在可替换的引擎适配器，配 golden 测试 |
| P1 | **可观测性** | stderr tracing（`--log-level`）；`--screenshot` 失败现场 |
| P1 | **可测试性** | 浏览器驱动抽象出 trait，测试用 Fake Driver + 离线 HTML fixture；默认 CI 无需浏览器 |
| P2 | **性能** | CLI 单任务浏览器冷启动可接受；静态 SERP 优先 HTTP 直抓（ADR-011） |
| P2 | **合规安全** | 遵守 robots.txt 精神、控制频率、真实 UA；搜索只访引擎 URL 模板，fetch 仅显式 http/https |

冲突取舍说明：**契约稳定性与解析灵敏度**存在张力（引擎改版会破坏解析，但输出 schema 必须不变）——
解法是解析失败归为 `engine_error` 上报而非改 schema；**性能让位于可靠性**（宁可多 1s 等待页面
加载完成，不提前返回残缺结果）。

---

## 4. 关键架构决策（ADR）

ADR 以独立文件维护在 `docs/adr/`，本节省略为索引；新决策追加
`docs/adr/NNNN-标题.md`（格式参照 docs-style 模板）。

| ADR | 标题 | 状态 |
|---|---|---|
| [ADR-001](adr/0001-program-shape.md) | 程序形态 = 单任务 CLI | 已接受 |
| [ADR-002](adr/0002-browser-driver-protocols.md) | 浏览器驱动 = 自研双协议后端（CDP + Marionette） | 已接受 |
| [ADR-003](adr/0003-search-url-direct.md) | 搜索方式 = URL 直访优先，交互原语备用 | 已接受 |
| [ADR-004](adr/0004-output-contract-json.md) | 输出契约 = JSON schema v1 + 语义化退出码 | 已接受 |
| [ADR-005](adr/0005-mcp-stdio-server.md) | MCP stdio server 支持（`worbrow mcp`，rmcp 2.2） | 被 ADR-017 取代 |
| [ADR-006](adr/0006-lib-api-surface.md) | 库 API 公开面 = 类型级顶层 re-export（外部消费者） | 已接受 |
| [ADR-007](adr/0007-mcp-session-pool.md) | MCP 会话池化（浏览器进程复用 + 空闲 TTL 回收） | 被 ADR-017 取代 |
| [ADR-008](adr/0008-retry-and-cache.md) | 网络重试与结果缓存（`--retry` / MCP 短 TTL 缓存） | 已接受（MCP 缓存部分被 ADR-017 移除） |
| [ADR-009](adr/0009-fetch-page.md) | 正文抓取与结构化提取（`worbrow fetch`） | 已接受 |
| [ADR-010](adr/0010-fetch-enhance.md) | fetch 补强（`meta.http_status` + `wait_selector` SPA 等待） | 已接受 |
| [ADR-011](adr/0011-static-html-http.md) | 静态 SERP 优先 HTTP GET；默认引擎链 DDG 优先 | 已接受（默认链部分被 ADR-018 取代） |
| [ADR-012](adr/0012-hub-result-kind.md) | 枢纽页 `result_kind=hub` 不计入内容型结果 | 已接受 |
| [ADR-013](adr/0013-proxy-support.md) | HTTP/HTTPS 代理支持（`--proxy`，三处生效） | 已接受 |
| [ADR-014](adr/0014-fetch-markdown.md) | fetch 正文 Markdown 输出（`--format markdown`） | 已接受 |
| [ADR-015](adr/0015-replace-reqwest-with-ureq.md) | 静态 SERP HTTP 客户端 reqwest → ureq | 已接受 |
| [ADR-016](adr/0016-tls-provider-selection.md) | rustls TLS provider 由下游 feature 选择（issue #62） | 已接受 |
| [ADR-017](adr/0017-remove-mcp.md) | 移除 MCP 功能（删除 `worbrow mcp`、会话池与 `rmcp` 依赖，仅保留 CLI/库） | 已接受 |
| [ADR-018](adr/0018-language-aware-default-engine.md) | 默认引擎链语言感知（`--engine auto`）+ `low_yield` 明确为「退化」信号 | 已接受 |

---

## 5. 架构风格与模块边界

风格：**分层 + 轻量端口-适配器（ports & adapters）**。

理由：核心领域（"执行一次搜索"用例 + 结果模型）小而稳定；易变点全部在外围——浏览器
驱动、搜索引擎 HTML 解析。这正好是 ports-adapters 的适用面：领域稳定、适配器多变。
刻意不做 use-case 对象、Repository 等完整 DDD 样板（该程序业务体量不支撑，属于"样板多于业务"）。

### 5.1 依赖方向（唯一允许的依赖方向，禁止反向）

```
┌────────────────────────────────────────────────────────┐
│ cli  (src/cli.rs, src/main.rs)                          │
│   参数解析 · 日志初始化 · 退出码映射 · stdout 输出        │
├────────────────────────────────────────────────────────┤
│ app  (src/app.rs)                                       │
│   用例编排：解析 query → 选引擎 → 驱动浏览器 → 抽取 → 输出 │
├────────────────────────────────────────────────────────┤
│ domain (src/domain.rs, src/error.rs)                    │
│   SearchQuery · SearchResult · Error · 纯数据（serde + chrono） │
│ ports  (src/ports.rs)                                   │
│   SearchProvider trait · BrowserDriver trait             │
├───────────────▲────────────────────────────────────────┤
│               │ 实现 ports（依赖方向指向内层）            │
│ adapters                                              │
│   engines/bing.rs · engines/duckduckgo.rs · engines/baidu.rs │
│   engines/mod.rs（resolve 注册表）                      │
│   drivers/cdp.rs · drivers/marionette.rs · drivers/fake.rs │
│   extract.rs（scraper 解析公共逻辑）                     │
└────────────────────────────────────────────────────────┘
```

> 注：引擎（Bing / DuckDuckGo / 百度）与双协议后端（Marionette / CDP）及 `fake` 均已落地。

规则：
1. `domain` 不依赖 IO / 浏览器 / 解析框架（允许 `serde` 与 `chrono` 做 DTO 序列化；禁止 scraper、tokio、协议客户端）；
2. `app` 只面向 `ports` 中的 trait 编程，不感知 CDP / Marionette / scraper；
3. `adapters` 之间的同名 crate 使用限制在自身模块内，不跨适配器共享可变内部结构；
4. 引擎适配器只通过 `SearchResult` 这个 DTO 向外传数据，不允许泄漏内部 DOM 结构；
5. 循环依赖视为设计失败。

### 5.2 crate / 目录结构

```
Cargo.toml            # 单 crate：lib + bin
src/
  main.rs             # 薄入口 + CLI 参数解析（clap，bin 私有，ADR-006）
  lib.rs              # 公开面：顶层 re-export（Config/BrowserKind/...，ADR-006）
  app.rs              # 用例编排（见 §6.2）
  domain.rs           # SearchQuery / SearchResult（serde + chrono）
  error.rs            # Error 枚举 → 退出码映射
  ports.rs            # SearchProvider / BrowserDriver trait 定义
  output.rs           # 结果 JSON 序列化（schema v1）
  extract.rs          # 链接归一化、正文/字段提取、result_kind
  drivers/
    mod.rs            # 后端注册表：--browser chrome|firefox → Box<dyn BrowserDriver>
    jsonrpc.rs        # 共用的 JSON-RPC 消息框架（编解码、id↔响应匹配、事件路由）
    cdp.rs            # 自研 CDP 客户端（HTTP 发现端点 + WebSocket JSON-RPC）→ Chrome/Edge
    marionette.rs     # 自研 Marionette 客户端（TCP 帧 + JSON-RPC）→ Firefox
    discovery.rs      # 浏览器二进制发现
    fake.rs           # 测试用 FakeDriver（返回 fixture HTML）
  http_serp.rs        # 静态 SERP HTTP GET（ADR-011/015，ureq，DDG html 端点）
  engines/
    mod.rs            # 引擎注册表：name → Box<dyn SearchProvider>
    bing.rs
    duckduckgo.rs
    baidu.rs
tests/
  fixtures/           # 各引擎离线 HTML golden 文件
  integration.rs      # 走 FakeDriver 的端到端测试
```

单 crate、内部强模块边界（模块化单体）。不拆多 crate workspace：无独立编译/发布需求，
拆分只会增加认知负荷。

---

## 6. 模块设计

### 6.1 CLI 层（`cli.rs` / `main.rs`）

clap derive 定义参数（示意）：

| 参数 | 类型 | 默认 | 说明 |
|---|---|---|---|
| `<query>` | string | 有子命令时省略 | 搜索词 |
| `--engine` | string | `auto` | 引擎名/降级链；逗号分隔 = 降级尝试顺序（如 `duckduckgo,bing`；可用：`worbrow list` 查看）。`auto` = 语言感知默认链：含 CJK 汉字 → `baidu,duckduckgo,bing`（**有代理时**改为 `duckduckgo,baidu,bing`，ADR-018 修订），否则 → `duckduckgo,bing,baidu`（ADR-018） |
| `--browser` | enum | `firefox` | 浏览器后端：`firefox`（Marionette，已实现）或 `chrome`（CDP，已实现） |
| `--max-results` | usize | 10 | 返回条数上限 |
| `--pages` | usize | 1 | 翻页聚合页数（`>1` 跨页去重合并）；默认 1 时若首页内容型结果不足 `max_results` 自动补抓下一页（最多 2 页，`meta.pages` 可能为 2，§6.2 步骤 8） |
| `--lang` | string | 无 | 结果语言（如 `zh-hans`，Bing setlang；DDG 未指定 `--region` 时由其映射 `kl`；静态 HTTP 直抓同时发 `Accept-Language`） |
| `--region` | string | 无 | 结果地域/市场（如 `zh-CN`，Bing mkt / DDG kl） |
| `--freshness` | enum | 无 | 时间过滤，可选 `day`/`week`/`month`/`year`（Bing qft / DDG df）；缺省不限时间 |
| `--safesearch` | enum | 无 | 安全搜索，可选 `off`/`moderate`/`strict`（Bing adlt / DDG kp）；缺省引擎默认 |
| `--site` | string | 无 | 站点过滤（query 级 `site:` 语法）；启用时关闭同域去重上限（用户意图即同域） |
| `--filetype` | string | 无 | 文件类型过滤（query 级 `filetype:` 语法，如 `pdf`） |
| `--timeout` | secs | 60 | 全流程硬超时 |
| `--json` | flag | 否 | JSON 输出（agent 调用必带） |
| `--log-level` | enum | off | stderr 日志级别（error/warn/info/debug/trace） |
| `--screenshot <path>` | path | 无 | 失败或成功时保存页面截图（调试） |
| `--dump-html <path>` | path | 无 | 失败或 low_yield 时保存原始 HTML（调试） |
| `--retry` | usize | 0 | 瞬时网络错误重试次数（指数退避封顶 8s，计入 timeout；ADR-008） |
| `--proxy` | url | 无 | HTTP/HTTPS 代理（`http://host:port`/`https://host:port`，ADR-013）；CDP `--proxy-server`、Marionette `network.proxy.*`、HTTP 直抓 ureq 三处生效。缺省回落环境变量 `HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`（浏览器与 ureq 一致），`NO_PROXY` 传给浏览器豁免表（CDP `--proxy-bypass-list` / Marionette `network.proxy.no_proxies_on`，ADR-013 修订） |

子命令：`worbrow doctor`（环境自检，§10）、`worbrow list`（列出引擎）、
`worbrow fetch <url>`（正文抓取 + 结构化提取，ADR-009，§7.1 fetch 包；
`--format text|markdown` 选正文输出格式，ADR-014）。

`main.rs` 职责：初始化 tracing（仅 stderr）→ 子命令分发 → `app::run`（搜索）或
`app::fetch`（抓取）→ 输出 JSON 包并映射退出码。任何 panic 由顶层 `catch_unwind`
兜底转成 `exit(1)` 并输出错误 JSON。

### 6.2 用例编排层（`app.rs`）

```
run(config) -> Outcome            # CLI/库：resolve → run_with → Drop 回收
run_with(&mut driver, config)     # 外部注入驱动的编排（run 复用）
 1. 解析并校验 query（非空、≤512 字）
 2. 引擎顺序解析：config.engine 逗号分隔 = 尝试链；`auto` 哨兵按查询文本 + 是否配置代理展开
    （无代理：含 CJK 汉字 → `baidu,duckduckgo,bing`，否则 → `duckduckgo,bing,baidu`；
    有代理：CJK 亦为 `duckduckgo,baidu,bing`，ADR-018 + 修订）
 3. 取 driver：driver_registry.resolve(browser)（config 可注入 driver）
 4. 包整体 timeout(→ 124)，内部为引擎降级循环：
    a. 按序 resolve 引擎 → search_one（5-8 步）
    b. 满意则采用并停止：内容型（`ResultKind::Web`）结果集满 max_results 或 ≥3 条，
       且 web 占比 ≥ 50%，且查询词重叠门禁通过（显著词命中占比 ≥ 1/3、多词查询
       单条结果需命中至少一半显著词，中文长显著词（bigram ≥ 3）按 bigram 覆盖率判定命中以
       容忍词序变体（`unit_matches`），支持中文/无空格中文 bigram），且未命中验证码；
       `Hub`/`Dictionary`/`Translation` 不计入内容型（ADR-012）
    c. 低产/低质/离题/验证码 → 保留更优候选（按内容型数、相关性命中、非验证码、
       摘要完整度复合评分），继续下一引擎
    d. 验证码阻止（captcha 且无结果）、解析失败（EngineFailure）或网络错误
       （含静态 HTTP 不可达）→ 继续下一引擎
    e. 全部尝试完：有候选 → 成功包（low_yield=true）；否则返回最后错误（captcha 优先）
 5. search_one：静态 HTML 引擎（DDG）可 HTTP GET 结果 URL（ADR-011；解析/一般失败
    回退浏览器，网络层不可达不回退直接降级）；否则驱动 navigate(provider.result_url(query))
    + 翻页聚合
 6. wait_for(结果选择器)，二级超时（预算上限 WAIT_BUDGET=10s；HTTP 命中则跳过）；
    等待超时先检测验证码页（Captcha），否则转 EngineFailure(selector_timeout) 以触发降级
 7. captcha_heuristics 启发式检测 → 标记 captcha=true（不中止，见 §9）
 8. provider.parse(html) → Vec<SearchResult>（跨页 URL 去重、同域最多 2 条、截断到 max_results；
    默认 pages=1 且首页不足 max_results 时自动补页，最多 2 页）
 9. 可选 screenshot；driver 生命周期：Drop 即回收（杀浏览器子进程，§8）
10. 组装 Outcome{results, meta（engine=最终引擎，engine_tried=尝试链）} → output 序列化
```

**fetch 用例（ADR-009，`app::fetch`/`run_fetch`/`run_fetch_with`，镜像 run 三入口）**：

```
 1. URL 校验前置（非法 URL → Error::Cli/exit 2，不启动浏览器；scheme 白名单 http/https，
    缺 scheme 自动补 https://，去 fragment）
 2. 全局 timeout 包裹（默认 60s）+ 仅 Error::Network 退避重试（--retry，同 search 语义）
 3. 导航 → wait_load（eval 轮询 document.readyState == "complete"，尽力语义：预算耗尽/
    eval 失败不报错，导航成功即成功包）→（可选 wait_selector 就绪等待，ADR-010：显式
    选择器出现后再继续，尽力语义）→ html() → eval("location.href") 取 final_url →
    eval(responseStatus) 取 http_status（ADR-010：PerformanceNavigationTiming，尽力语义）
 4. 提取：extract_main_text（article/main 回退 body，剥噪音容器，max_chars 截断，
    text=false 跳过）+ extract_fields（JSON-LD → meta → DOM，allowlist，缺失缺省）
 5. 组装 FetchedPage{url, fetched_at, text, extracted, elapsed_ms, chars, truncated,
    final_url, http_status} → output::fetch_success 序列化（fetch 包，schema v1 sibling）
```

### 6.3 领域模型（`domain.rs`）

```rust
pub struct SearchQuery {
    pub text: String,
    pub max_results: usize,
    pub lang: Option<String>,   // 结果语言（如 zh-hans，Bing setlang）
    pub region: Option<String>, // 结果地域/市场（如 zh-CN，Bing mkt / DDG kl）
    pub pages: usize,           // 翻页聚合页数（≥1；1 = 仅首页）
    pub freshness: Option<Freshness>,   // 时间过滤（Bing qft / DDG df）；None = 不限时间
    pub safesearch: Option<SafesearchLevel>, // 安全搜索（Bing adlt / DDG kp）；None = 引擎默认
    pub site: Option<String>,   // 站点过滤（query 级 site: 语法）；None = 不限
    pub filetype: Option<String>, // 文件类型过滤（query 级 filetype: 语法）；None = 不限
}
// engine_text()：引擎发送的查询文本 = 原 text 追加 site:/filetype:（输出 query 字段保留原始 text）
```
#[derive(Serialize)]
pub struct SearchResult {
    pub rank: usize,
    pub title: String,
    pub url: String,          // 已解析为最终跳转目标（尽力去重/归一化）
    pub snippet: String,      // 摘要，可为空
    pub domain: String,       // URL host（来源域，供 agent 免解析判断可信度）
    pub https: bool,          // scheme 是否为 https
    pub published_at: Option<String>, // 发布日期（摘要尽力提取；格式随引擎变化）
    pub is_ad: bool,          // 广告位结果（Bing 选择器已排除恒 false；DDG 标记）
    pub url_resolved: bool,   // 是否已解跳转（uddg / y.js / ck-a / aclick）
    pub result_kind: ResultKind, // web/dictionary/translation/hub（URL 特征，质量降级）
}

#[derive(Serialize)]
pub struct SearchMeta {
    pub engine: &'static str,
    pub started_at: DateTime<Utc>,
    pub elapsed_ms: u64,
    pub result_count: usize,
    pub pages: usize,                       // 实际聚合页数
    pub low_yield: bool,                    // 退化：无引擎通过质量门禁（兜底候选，agent 应视为不可信；ADR-018）
    pub captcha: bool,
    pub engine_error: Option<EngineError>,  // 解析/页结构异常时上报，不为空即结果不可信
    pub engine_tried: Vec<String>,          // 引擎降级尝试链（含最终采用者）
    pub cached: bool,                       // schema v1 兼容字段；恒 false（ADR-017 移除缓存）
    pub retries: usize,                     // 实际网络重试次数
}
```

### 6.4 端口（`ports.rs`）

```rust
#[async_trait]
pub trait BrowserDriver: Send + Sync {
    async fn navigate(&mut self, url: Url) -> Result<()>;            // 导航 + 等待首屏
    async fn wait_for(&mut self, selector: &str, timeout: Duration)
        -> Result<()>;                                               // 结果元素出现
    async fn html(&self) -> Result<String>;
    async fn eval(&mut self, js: &str) -> Result<serde_json::Value>; // 备用：读结构化数据
    async fn screenshot(&mut self, path: &Path) -> Result<()>;
}

pub trait SearchProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn result_url(&self, q: &SearchQuery) -> Url;      // URL 直访模板
    fn result_selector(&self) -> &'static str;         // 结果容器选择器（wait_for 用）
    fn parse(&self, html: &str) -> Result<Vec<SearchResult>>;   // HTML → DTO
    fn captcha_heuristics(&self) -> &[&'static str];   // 验证码特征词/选择器
}
```

- `SearchProvider::parse` 内部用 `scraper` 的 CSS 选择器抽取标题/链接/摘要；
- 链接归一化（去重、去跳转参数、协议补齐）收敛在 `extract.rs` 公共工具，供各引擎复用；
- `BrowserDriver` 是**唯一**的浏览器接触面，测试/CI 换 `FakeDriver`，生产按 `--browser`
  换 CDP 或 Marionette 实现；两个后端的协议差异全部封在各自文件内。

### 6.5 适配器

**drivers/cdp.rs**（Chrome/Edge，自研 CDP 客户端）：
- 启动：`chrome --headless=new --remote-debugging-port=<动态端口> --user-data-dir=<临时目录> --no-sandbox`
- 发现端点：`GET http://127.0.0.1:<port>/json/version` → `webSocketDebuggerUrl`
- 消息框架：tokio-tungstenite + JSON-RPC（`{id,method,params}` / 事件通道），tokio 超时轮询
- 命令子集：`Target.createTarget` / `Target.attachToTarget` / `Page.navigate` / `Runtime.evaluate`
  （取 HTML、轮询 `document.readyState`）/ `Page.captureScreenshot`
- 协议命令与版本在模块内集中登记；`worbrow doctor` 检查二进制路径与主版本（不做协议握手）

**drivers/marionette.rs**（Firefox）：
- 启动：`firefox -marionette -headless -profile <temp>`；独立 profile 的 `user.js` 写入随机 `marionette.port`（规避默认 2828 冲突）
- 传输：TCP + `<ASCII长度>:` 文本帧 + JSON 数组消息；握手后走 `WebDriver:*` 命令
- 命令子集：`WebDriver:NewSession` / `WebDriver:Navigate` / `WebDriver:ExecuteScript`
  （等待与取 HTML 均走此命令）/ `WebDriver:GetPageSource` / `WebDriver:TakeScreenshot`
- 等待加载：Marionette 无原生 load 事件，统一用 ExecuteScript 轮询 `document.readyState`，
  与 cdp.rs 在 trait 内对齐为同一语义
- 与 CDP 共用 `drivers/jsonrpc.rs` 的 id 分配与消息类型，传输层各自实现

**drivers/fake.rs**：读 `tests/fixtures/<engine>.html` 返回固定 HTML，CI 无浏览器也能跑端到端。

两个后端共用的 JSON-RPC 消息框架（约 100 行：消息编解码、id↔响应匹配、事件路由）收敛在
`drivers/jsonrpc.rs`，协议差异仅剩命令参数与端点发现。

**engines/**：每个引擎两个关注点——URL 模板 + 解析选择器。引擎 HTML 改版是常态，
所以：解析失败 → `engine_error` 上报（不改 schema），并作为 P1 告警被观测；选择器版本
信息（如 `data-selector-rev`）随代码注释记录。

**engines/mod.rs**：`fn resolve(name: &str) -> Result<Box<dyn SearchProvider>>`，
`worbrow list` 复用同一注册表。新增引擎 = 新增一个文件 + 注册一行。

---

## 7. 输出契约细节

### 7.1 JSON schema v1（`--json`，stdout）

成功：

```json
{
  "schema_version": 1,
  "query": "rust 异步运行时 对比",
  "results": [
    { "rank": 1, "title": "…", "url": "https://…", "snippet": "…",
      "domain": "example.com", "https": true,
      "published_at": "2025年5月25日", "is_ad": false, "url_resolved": true }
  ],
  "meta": {
    "engine": "bing",
    "started_at": "2026-07-31T08:00:00Z",
    "elapsed_ms": 1842,
    "result_count": 8,
    "pages": 2,
    "low_yield": false,
    "captcha": false,
    "engine_error": null,
    "engine_tried": ["bing"],
    "cached": false,
    "retries": 0
  }
}
```

失败（非 0 退出码时同样输出到 stdout，供 agent 结构化处理）：

```json
{ "schema_version": 1, "error": { "code": "timeout", "message": "…", "detail": "…" } }
```

**fetch 成功包（`worbrow fetch`，ADR-009）**：新 sibling 契约，
与 search 包同 `schema_version`；对既有客户端无感（agent 按子命令/工具区分包形状）：

```json
{
  "schema_version": 1,
  "url": "https://example.com/…",
  "fetched_at": "2026-08-01T08:00:00Z",
  "text": "清洗后的正文…",
  "extracted": { "price": "1299.00", "rating": 4.6, "currency": "CNY" },
  "meta": { "elapsed_ms": 1200, "chars": 18423, "truncated": false, "final_url": "https://example.com/…", "http_status": 200 }
}
```

- `text`：清洗后正文（`--no-text`/`text=false` 时为空串）；`meta.truncated` 由 `max_chars` 截断触发
- `--format markdown`（ADR-014）：`text` 按 Markdown 输出（标题/链接/列表/代码块结构，
  `extract_markdown`；schema v1 零变化，`format` 为请求参数）
- `extracted`：allowlist 字段（title/author/published_at/price/currency/rating/rating_max/
  reviews_count），缺失字段缺省、绝不编造；值保留 JSON 原生类型
- `meta.final_url`：重定向落地页（`eval("location.href")`）
- `meta.http_status`：目标页 HTTP 状态码（ADR-010，尽力语义：`PerformanceNavigationTiming
  .responseStatus`，Firefox < 105 / data: URL 为 null；4xx/5xx/404 仍为成功包，agent 判定）
- 已知行为：HTTP 4xx/5xx/验证码/404 页导航成功即成功包（正文可能为空或错误页文本，状态码
  见 `meta.http_status`）；SPA/懒加载内容可能缺失（可传 `wait_selector` 等待内容渲染，
  ADR-010，尽力语义）

版本策略：`schema_version` 主版本号，字段**只增不改**；破坏性变更 bump 主版本（agent 端
显式校验并告警）。新增字段对旧 agent 无感。

### 7.2 退出码

| 码 | 含义 | agent 端建议动作 |
|---|---|---|
| 0 | 成功（含 captcha=true 但出了部分结果） | 正常解析 |
| 2 | 参数错误（未知引擎 / query 为空等） | 修正调用，不重试 |
| 3 | 环境错误（浏览器未安装 / CDP 启动失败） | 检查环境，`worbrow doctor` 自检 |
| 4 | 搜索失败（网络 / 解析 / 验证码阻止） | 可换引擎重试（读 `error.detail`） |
| 124 | 超时（对齐 GNU timeout 语义） | 可选重试 |
| 1 | 未知内部错误 / panic | 上报，不重试 |

---

## 8. 错误处理、超时与重试

- **硬超时**：`--timeout` 用 `tokio::time::timeout` 包整个用例；超时 → 关闭浏览器 → exit 124。
  进程级兜底：调用方（agent）可再套一层 OS 级 timeout kill，两者语义一致（124）。
- **资源回收（超时/取消/Drop 三路径统一）**：浏览器为子进程；`app::run` 将 driver
  **移入超时闭包**——超时取消、错误提前返回或显式 abort 时闭包 drop → driver drop →
  杀浏览器子进程（CDP 另加 `wait()` 收割防 zombie；Marionette 由 tokio reaper 收割）；
  随函数返回 Drop。无常驻句柄、无残留进程。
- **重试策略**：`--retry <n>`——仅 `Error::Network` 指数退避重试（2^(n-1) 秒封顶 8s），
  计入全局 timeout 预算；验证码/参数错/超时/引擎解析失败（有降级链）不重试。
  `meta.retries` 记录实际重试次数（ADR-008）。MCP 短 TTL 缓存已随 ADR-017 移除，
  `meta.cached` 作为 schema v1 兼容字段保留、恒 false。
- **错误分类**：`Error` 枚举区分 `Cli / Env / Network / Parse(engine) / Captcha / Timeout`，
  与退出码一一映射（§7.2）。

---

## 9. 反爬、验证码与合规

- **验证码检测**：启发式（页面含常见验证码特征词/选择器）。检测到 → `meta.captcha=true`，
  结果若为空 → exit 4 + `error.code="captcha"`。**不做自动破解**，由 agent 换引擎/降频/人工介入。
- **频率纪律**：工具默认单次任务；多任务频率由调用方自律。文档明示建议间隔（≥2s/请求）。
- **UA 与指纹**：设置与真实 Chrome/Firefox 一致的用户代理；自研客户端**不注入** automation 标记
  （CDP 侧由我们控制启动参数，Firefox 侧同理），尽量贴近真人，同时 README 说明这是灰色地带，
  目标站点风控可能仍拦截。
- **搜索导航范围**：搜索路径只 `navigate` 到各引擎 `result_url` / `page_url` 模板（Bing / DDG / 百度）；
  无运行时域名白名单，也不截断引擎站外重定向。**fetch** 只抓调用方显式传入的 http/https URL
  （可含本机/内网，见 ADR-009）。搜索结果里的第三方 URL **只输出、不自动访问**。
- **合规提醒**：遵守目标引擎 ToS 与 robots.txt；搜索路径仅抓取摘要（snippet），不盗用
  整页正文；本工具定位是"搜索辅助"，不是规避风控的爬虫。此提醒写入 README 与 `--help`
  中 `--engine list` 说明。
- **fetch 合规划界（ADR-009）**：`worbrow fetch` 是**用户显式发起**的
  整页抓取（等价用户自己点开链接），与搜索爬虫的 snippet-only 政策是**两条独立路径**；
  只抓 agent 显式传入的 URL、scheme 白名单 http/https、不做批量抓取；频率纪律
  （≥2s/请求）仍适用；可访问本机/内网（等价本机浏览器），工具描述与 README 明示。

---

## 10. 运行约束与安全细节

### 10.1 并发与资源

- 每个实例 = 1 个浏览器进程（Chrome 约 200MB、Firefox 略低）；agent 并发调用时内存线性增长，
  文档明示建议并发上限（如 ≤4），并建议调用方自行限流
- **CDP 端口**：用动态端口（`--remote-debugging-port=0`，从 `/json/version` 读回实际端口），
  规避并发实例端口冲突
- **Marionette 端口**：默认固定 2828，多实例会冲突 → 每实例使用独立临时 profile
  （`-profile <temp>` + `user.js` 写入随机 `marionette.port`）；若实现受阻则退化为调用方串行化
- 进程回收：Drop + 进程退出即回收（见 §8）；并发下由 `worbrow doctor` 检查无残留进程

### 10.2 浏览器版本矩阵与发现

- **兼容矩阵**（登记在 `drivers/` 内，`worbrow doctor` 对照检查）：
  Chrome/Edge ≥ 109（`--headless=new`）；Firefox ≥ 55（`-marionette`）
- **发现顺序**：`CHROME_PATH` / `FIREFOX_PATH` 环境变量 → PATH 搜索（`google-chrome` /
  `chromium` / `firefox` 等）→ 平台默认位置（Windows 注册表 / macOS `/Applications` / Linux 常见路径）
- 版本不符时：`worbrow doctor` 给出明确安装指引；运行时报 `error.code="env"`（exit 3）

### 10.3 安全细节

- 搜索结果 URL 来自第三方，工具**只输出不访问**；README 提醒 agent 侧勿自动 follow 结果链接
  （防钓鱼/恶意跳转）
- 标题/摘要清洗：HTML 实体反转义 + 剥离控制字符，防注入与乱码（收敛在 `extract.rs`）
- 临时目录：profile 与截图写入 `temp_dir()/worbrow-<pid>/`，退出清理（见 §8）
- 导航范围与合规边界见 §9

### 10.4 输出信号增强

- `meta.low_yield`：**退化信号**——没有引擎通过质量门禁（内容型不足 / 离题 / 验证码 /
  低质）时置 `true`，此时 `results` 是兜底候选，agent 应视为不可信（换引擎 / 改写查询 /
  人工介入）；配合 `meta.engine_tried` 看尝试链（ADR-018 明确语义；旧口径「内容型结果数
  < 3」（枢纽/词典/翻译不计入，ADR-012）是其特例）；注入自定义 provider 时不走门禁，
  该字段回退为「内容型 < 3」
- `--dump-html <path>`：失败或 low_yield 时保存原始 HTML，供离线诊断与更新 fixture
- stderr 日志：`--log-level` 控制级别（默认 off）；结构化 JSON 日志（`--log-format json`）尚未实现

---

## 11. 可观测性与调试

- tracing 输出到 **stderr**：`--log-level` 时打印 `navigate → wait_for → parse` 各步骤耗时；
- 失败现场：`--screenshot <path>` 保存捕获时的页面截图（验证码、空白结果页均有用）；
- `worbrow doctor` 子命令：列出引擎注册表，并检查各浏览器后端的二进制路径与主版本
  （Chrome ≥109 / Firefox ≥55），环境类问题定位从"试一次"变成"查一次"。

---

## 12. 测试策略

| 层 | 手段 | 环境要求 |
|---|---|---|
| 解析单元测试 | 引擎 `parse(fixture_html)` 断言结果字段 | 无浏览器 |
| 端到端（集成） | FakeDriver + fixture → app::run → 校验 JSON/退出码 | 无浏览器 |
| golden 回归 | `tests/fixtures/<engine>.html` 提交入库，解析输出快照对比 | 无浏览器 |
| 真机冒烟 | `tests/firefox_smoke.rs` / `cdp_smoke.rs`（`#[ignore]`）：协议回归，仅访问 about:/127.0.0.1（Chrome 仍可用 data:；Firefox Marionette 已拒绝 data: 导航） | CI smoke job 预装浏览器；不依赖外网 |
| 实搜导出 | `examples/search_benchmark.rs`：按查询列表跑搜索，写出 schema v1 JSON + manifest；**不打分**（评价外包） | 需外网；不进默认 `cargo test` / CI |

fixture 更新纪律：引擎改版导致解析失败时，`engine_error` 上报 + 人更新 fixture（记录抓取日期）。
默认 `cargo test` 不依赖真实浏览器；CI 另有 smoke job 跑 ignored 真机冒烟。

---

## 13. 演进路线

- **V1（已完成，当前 0.2.5）**：DuckDuckGo / Bing / 百度引擎；Marionette
  （Firefox）与 CDP（Chrome/Edge）；`--json`/超时/验证码检测/截图/`worbrow doctor`；
  重试（ADR-008）；库公开面（ADR-006）；
  正文抓取与结构化提取（ADR-009 / ADR-010）+ Markdown 输出（ADR-014）；
  引擎降级链与质量门禁（内容型占比 + 相关性）；
  默认引擎 DDG 优先 + 静态 SERP HTTP 直抓（ADR-011 / ADR-015）；HTTP/HTTPS 代理（ADR-013）
- **V2（未做）**：`--connect` 连接已运行浏览器（跨进程会话复用，ADR-007 明确拒绝本次范围）；
  若需网络拦截等深度控制，再评估引入 chromiumoxide 作第二 CDP 实现（AGENTS.md 硬约束 2 的例外）。
  Google 引擎明确不做（见 [roadmap.md](roadmap.md) 非目标）
- **V3（待需求驱动）**：站内搜索适配（届时扩展 `BrowserDriver` trait 增加交互原语，
  见 ADR-003）；若出现多语言/非 Rust 消费者且会话复用成为刚需 → 包 HTTP 常驻服务
  （届时新记 ADR，扩展而非重写：内核是同一 lib）

---

## 14. 风险与开放问题

| 风险 | 影响 | 缓解 |
|---|---|---|
| 搜索引擎 HTML 频繁改版 | 解析失败、结果空洞 | 适配器集中 + golden 测试 + `engine_error` 上报不破坏契约 |
| 风控升级（验证码/封禁 IP） | 搜索不可用 | 多引擎冗余、频率纪律、诚实上报 captcha |
| 浏览器协议演进（CDP/Marionette 改版） | 驱动失效 | 命令子集集中登记 + `worbrow doctor` 二进制/版本自检 + fixture / 真机冒烟 |
| 自研维护成本 | 开发/排障时间上升 | 功能面窄（仅搜索），协议命令少；两个后端共用 JSON-RPC 框架 |
| 头less 指纹被识别 | 引擎返回异常结果 | 真实 UA、文档化限制、保留 headful 调试模式 |
| 合规争议 | 目标站 ToS 纠纷 | 只取摘要、限目标域、README 明示边界 |

开放问题：
1. 二进制命名（已定为 `worbrow`）。
2. 是否提供 `--proxy`（✅ 已定——已落地，见 [ADR-013](adr/0013-proxy-support.md)；
   仅 http/https，socks 留作后续需求驱动）。
3. DuckDuckGo 的 html 版作为默认端点（已落地：`html.duckduckgo.com/html/` + ADR-011 HTTP 直抓）。

---

## 15. 参考

- [Chrome DevTools Protocol](https://chromedevtools.github.io/devtools-protocol/) — CDP 协议参考
- [Marionette Protocol (MDN)](https://firefox-source-docs.mozilla.org/testing/marionette/) — Firefox 自动化协议参考
- [chromiumoxide (crates.io)](https://crates.io/crates/chromiumoxide) — 备用 CDP 实现（深度控制时引入）
- [fantoccini (crates.io)](https://crates.io/crates/fantoccini) — WebDriver 客户端（Firefox 对比参照）
- [rpage (docs.rs)](https://docs.rs/crate/rpage/1.0.0) — 2026 新项目，DrissionPage 风格（观望）
- [oxibrowser (crates.io)](https://crates.io/crates/oxibrowser-cdp/0.17.0) — 纯 Rust 浏览器引擎，AI-agent 向（观望）
