# worbrow 功能路线规划

> 读者：项目维护者 / 贡献者。状态：**规划草案**，随实施更新；落地决策按 AGENTS.md 记 ADR。
> 本文只描述「往哪走」，架构权威见 [design.md](design.md)，协议决策见 [ADR 目录](adr/)。
> 注（2026-12-27）：MCP 功能（含会话池、短 TTL 缓存与 `compact`）已按 [ADR-017](adr/0017-remove-mcp.md) 移除；
> 下文中 MCP/会话池相关条目保留为历史记录，不再代表当前能力。

## 1. 背景与现状

worbrow 是驱动本机 headless 浏览器执行搜索引擎搜索的 agent CLI，输出稳定 JSON 契约。

当前已稳定：

- **引擎**：duckduckgo、bing、baidu；默认 `--engine auto` = 语言感知降级链（含中文 → `baidu,duckduckgo,bing`，有代理时亦为 `duckduckgo` 优先；否则 → `duckduckgo,bing,baidu`；ADR-018，取代 ADR-011 的固定链）；解析失败走 `EngineFailure`（exit 4）
- **浏览器后端**：Firefox（Marionette）与 Chrome/Edge（CDP）均已实现；`fake` 供 CI 冒烟
- **CLI**：搜索、`fetch`、`doctor`、`list`；MCP 形态已由 ADR-017 移除
- **契约**：schema v1、退出码语义冻结、stdout 仅 JSON

规划中的短板（CDP、搜索参数、fetch）均已落地；会话复用曾随 MCP 落地、后由 ADR-017 移除；剩余见 §3 未勾选项与 [design.md](design.md) §13 V2（`--connect`）。

## 2. 目标与非目标

### 目标（均已落地）

1. Chrome/Edge 后端可用（`--browser chrome`）
2. ~~多次搜索复用长驻浏览器会话（MCP 会话池，ADR-007）~~（随 ADR-017 移除）
3. 搜索结果更可控：语言、地域、翻页聚合、精确条数

剩余未做：跨进程 `--connect`（见 [design.md](design.md) §13 V2）。

### 非目标（明确不做）

- **Google 引擎**：对 headless 反爬强、稳定性差，收益不匹配成本
- **绕过验证码/反爬**：遵守目标站 ToS，只检测上报（现有 `captcha_heuristics`）
- **图片/视频等垂直内容搜索**：与「通用搜索 JSON 契约」定位不符
- **分布式/多实例**：单机 CLI 工具

## 3. 方向与优先级

### P0：CDP 后端（Chrome/Edge）—— ✅ 已完成（2026-08）

> 实施见提交 `feat: Chrome/Edge（CDP）后端`：`drivers/cdp.rs` WebSocket 实现、
> mock 单测 + `tests/cdp_smoke.rs` 真机冒烟。

| 项 | 内容 |
|---|---|
| 现状 | 已落地：[cdp.rs](../src/drivers/cdp.rs) WebSocket 实现 + [tests/cdp_smoke.rs](../tests/cdp_smoke.rs) 真机冒烟（[ADR-002](adr/0002-browser-driver-protocols.md)） |
| 目标 | `browser=chrome/edge/chromium` 走真实搜索 |
| 改动点 | ① [cdp.rs](../src/drivers/cdp.rs)：基于 [jsonrpc.rs](../src/drivers/jsonrpc.rs) + `tokio-tungstenite`（依赖已预留）实现 WebSocket 传输；② 命令子集 `Target.attachToTarget` / `Page.navigate` / `Runtime.evaluate`（取 HTML、`document.readyState`、验证码判定）/ `Page.captureScreenshot`；③ 生命周期：`chrome --headless=new --remote-debugging-port=<动态端口>`，`GET /json/version` 取 `webSocketDebuggerUrl`（复用 [marionette.rs](../src/drivers/marionette.rs) 的随机端口/profile/版本校验模式）；④ [drivers/mod.rs](../src/drivers/mod.rs) `resolve` 接 `BrowserKind::Chrome`，`doctor` 输出同步 |
| 验证 | jsonrpc 单测；data: URL 真机冒烟（参照 [firefox_smoke.rs](../tests/firefox_smoke.rs)）；CI 外真搜索 |
| 风险 | `attachToTarget` 的 sessionId 透传（消息需带 sessionId）；Chrome 版本差异（≥109） |
| 参考 | [ADR-002](adr/0002-browser-driver-protocols.md)；Chrome DevTools Protocol 官方文档 |

### P1：浏览器会话复用 / 池化 —— ✅ 已完成（2026-08，[ADR-007](adr/0007-mcp-session-pool.md)）

| 项 | 内容 |
|---|---|
| 现状 | 每次搜索 spawn 新 Firefox（启动 + NewSession 约 2-5s），MCP 高频调用开销显著 |
| 目标 | 长驻会话复用；空闲回收防残留；并发上限与排队；崩溃会话复活 |
| 改动点 | ① `drivers/pool.rs` `SessionPool`（空闲 LIFO + Semaphore 限并发 + TTL reaper 后台回收）；② [app.rs](../src/app.rs) 拆出 `run_with`（`run` 与 MCP 共用编排）；③ MCP `SearchServer` 持池，`mcp` 子命令新增 `--max-sessions`/`--session-ttl`（默认 1/60s）；④ 健康判定 = 命令错误驱动（Network/Timeout → 重建）；⑤ 搜索间状态隔离（navigate 覆盖，无需额外清理） |
| 验证 | 池单测（复用/TTL/健康丢弃/排队）+ app 集成（run_with 与 run 等价）+ MCP 集成（fake 回归）+ 真机冒烟（`pool_reuses_same_firefox_process` 复用同一进程 pid） |
| 风险 | 浏览器进程泄漏（TTL + Drop 双保险）、崩溃会话复活（错误驱动健康判定 → 重建）、并发 profile 冲突（池内单一类型 + Semaphore 排队） |
| 参考 | [roadmap-session-pool.md](roadmap-session-pool.md)（专项设计）；[ADR-007](adr/0007-mcp-session-pool.md) |

### P1：搜索参数增强 —— ✅ 已完成（2026-08）

| 项 | 内容 |
|---|---|
| 现状 | `SearchQuery` 仅 `query`；Bing 单页、无地域/语言控制 |
| 目标 | `hl`（语言）、`mkt`/`cc`（地域）、翻页聚合（前 N 页去重合并）、`max_results` 精确截断 |
| 改动点 | ① [domain.rs](../src/domain.rs) `SearchQuery` 扩展 `lang`/`region`/`pages`（默认保持现行为）；② [bing.rs](../src/engines/bing.rs)：`setlang`/`mkt`/`first` 翻页，[duckduckgo.rs](../src/engines/duckduckgo.rs)：`kl`/`s` 翻页；③ [app.rs](../src/app.rs) 翻页聚合循环（按 URL 去重合并、rank 重排、集满 `max_results` 提前停止）；④ CLI/MCP 新增 `--lang/--region/--pages` |
| 契约影响 | `meta.pages` 新增字段（schema v1 **只增不改**，允许）；不做破坏性变更 |
| 验证 | URL 模板单测（bing/ddg）+ 翻页聚合集成测试（去重/重排/提前停止）+ lib_api 外部视角 |

### P1：agent 契约增强（结果字段 domain/https）—— ✅ 已完成（2026-08）

| 项 | 内容 |
|---|---|
| 现状 | `SearchResult` 仅 rank/title/url/snippet；agent 需自行解析 URL 判断来源可信度 |
| 目标 | 结果条目直接携带 `domain`（URL host）与 `https`（scheme 判定），供 agent 免解析判断来源 |
| 改动点 | ① [domain.rs](../src/domain.rs) `SearchResult` 新增 `domain`/`https`（构造时从 url 提取）；② [extract.rs](../src/extract.rs) 新增 `url_origin` 辅助；③ [bing.rs](../src/engines/bing.rs)/[duckduckgo.rs](../src/engines/duckduckgo.rs) 填充 |
| 契约影响 | 结果对象新增字段（schema v1 **只增不改**，允许）；0.x 破坏性面：struct literal 构造点需同步（记录于 CONTRIBUTING） |
| 验证 | 引擎 fixture 单测断言 domain/https；集成/输出测试同步 |

> 已落地补充：`published_at`（`Option<String>`，从摘要尽力提取的原始字符串，三引擎均经
> `extract::extract_date` 填充；不做格式化/统一，引擎无稳定日期选择器，格式随引擎变化）。
> `meta.cached`/`meta.retries` 已随网络重试与缓存（ADR-008）落地（schema v1 只增不改）。

### P1：引擎可配且可降级（fallback 链）—— ✅ 已完成（2026-08）

| 项 | 内容 |
|---|---|
| 现状 | `--engine` 单引擎，验证码/解析失败/低产即终止（exit 4 或 low_yield 标志），agent 需自行换引擎重试 |
| 目标 | `--engine bing,duckduckgo`（逗号分隔 = 尝试顺序）；验证码阻止/解析失败/低产时自动尝试下一引擎；`meta.engine_tried` 记录尝试链（schema v1 只增不改） |
| 改动点 | ① [app.rs](../src/app.rs)：单引擎流程抽 `search_one`，外层降级循环（captcha 无结果/`EngineFailure` → 换下一个；低产保留候选继续，全低产用最高产候选）；② [cli.rs](../src/cli.rs)：`engine` 支持逗号分隔（`mcp.rs` 已随 ADR-017 移除）；③ [domain.rs](../src/domain.rs) `SearchMeta` 新增 `engine_tried` |
| 契约影响 | `meta.engine_tried` 新增字段（只增不改）；错误码保持稳定（`captcha`/`parse`，exit 4 冻结）；`low_yield` 保持成功包标志语义（结果可用即不降级为失败） |
| 验证 | 集成测试：ddg 解析失败→降级 bing 成功（engine_tried 断言）、首引擎成功不降级、全失败返回稳定错误码、低产候选兜底 |
| 风险 | 降级放大总耗时（全局 timeout 兜底）；同页面多引擎解析差异（fixture 按引擎分开） |

> 实施见提交 `85e6582 feat: 引擎可配且可降级（fallback 链）`：`meta.engine_tried` 记录
> 尝试链；降级判定其后扩展为内容型占比与相关性门禁（见下节「结果质量信号」）。

### P1：结果质量信号与降级链增强（`result_kind` + 质量降级）—— ✅ 已完成（2026-08，[roadmap-result-quality.md](roadmap-result-quality.md)）

| 项 | 内容 |
|---|---|
| 现状 | 降级判定只看数量（`results.len() >= LOW_YIELD_THRESHOLD`）；Bing 对含常见英文词查询（如 `best`/`learn`）返回"词典释义"结果时，10 条高产低质不触发降级（真实案例见专项文档） |
| 目标 | 引擎自检结果质量：URL 特征标记 `result_kind`（web/dictionary/translation/hub）；降级判定按"**内容型**结果数"（仅 `web`）≥ 阈值，低质自动尝试下一引擎，不依赖 agent 输入（对比 `site:` 需事先知道答案站点，不通用） |
| 改动点 | ① [extract.rs](../src/extract.rs) 新增 `result_kind(url)` 类型识别（URL 路径/主机特征，跨引擎共享，识别失败回退 `web`）；② [domain.rs](../src/domain.rs) `SearchResult` 新增 `result_kind`；③ [app.rs](../src/app.rs) 降级判定改用内容型结果数（`satisfied` 条件升级，候选兜底按内容型择优） |
| 契约影响 | 结果对象新增 `result_kind` 字段（schema v1 **只增不改**，允许）；`low_yield` 语义扩展（数量低 → 内容型结果不足），字段与错误码不变 |
| 验证 | 特征库单测（真实污染 URL 样本：iciba/剑桥/eudic/fanyi）+ 集成测试（全词典结果触发降级 engine_tried、首引擎内容型不降级回归） |
| 风险 | 特征误判（如 wordpress 路径含 word）→ 路径段精确匹配 + host 前缀匹配 + 回退 `web` 兜底；误判代价仅"多试一个引擎" |
| 参考 | 专项规划 [roadmap-result-quality.md](roadmap-result-quality.md)（真实案例、目标/非目标、开放决策） |

### P1：搜索质量收口（相关性门禁细化 + 自动补页 + 降级链修复）—— ✅ 已完成（2026-12-27，PR #74）

| 项 | 内容 |
|---|---|
| 现状 | 相关性门禁只看 1/5 命中占比、显著词按「长度 ≥3」切分且无泛词过滤（中文 2 字实词被滤掉、无空格中文查询整串切不开）；首页不足 `max_results` 就交差；DDG 静态 HTTP 遇网络层不可达仍回退浏览器硬等；结果选择器等待超时（`Error::Timeout`）直接冒泡成整次搜索超时（exit 124）而非换引擎；兜底候选只看内容型条数；`published_at` 只认绝对日期 |
| 目标 | 门禁对中文查询生效并收紧到 1/3；不可达直接降级；等待超时按验证码/引擎失败处理以触发降级；首页不足自动补页；兜底候选复合评分；日期解析支持相对时间 |
| 改动点 | ① [app.rs](../src/app.rs) `RELEVANT_HIT_RATIO` 1/5 → 1/3、`QueryTerms`（长多词查询需命中一半显著词、中文 2 字实词保留、无空格中文按 bigram 覆盖率）；② `AUTO_FILL_MAX_PAGES`（`pages=1` 且首页内容型不足时补到 2 页）；③ `is_unreachable_network_error`（DNS/路由/连接被拒不回退浏览器）；④ `wait_for_results` 超时先判验证码，否则 `EngineFailure(selector_timeout)`；⑤ `candidate_score` 复合评分；⑥ [extract.rs](../src/extract.rs) 相对日期换算；⑦ 引擎：百度 `data-tools` URL 与 `line-clamp` 摘要、DDG `result-snippet` 变体与 `lang→kl` 映射、静态 HTTP `Accept-Language` |
| 契约影响 | 无新增字段/错误码（schema v1 不变）；`--pages` 默认行为扩展：`pages=1` 时 `meta.pages` 可能为 2 |
| 验证 | app 单测（中文 / 无空格中文 / 长多词 / 半词 / 泛词各一例；自动补页；静态 HTTP 不可达降级；等待超时验证码与无验证码两路）+ 三引擎解析单测 + [tests/integration.rs](../tests/integration.rs) 降级链回归 |
| 风险 | 门禁变严 → 多试一个引擎（耗时↑，全局 timeout 兜底）；不可达判定靠 HTTP 客户端错误文案，升级客户端时需复核 |
| 参考 | [roadmap-result-quality.md](roadmap-result-quality.md)（P3 相关性门禁小节已同步） |

### P1：默认引擎链语言感知 + `low_yield` 退化语义 —— ✅ 已完成（2027-01-02，[ADR-018](adr/0018-language-aware-default-engine.md)）

| 项 | 内容 |
|---|---|
| 现状 | 默认链固定 `duckduckgo,baidu,bing`：本机 DDG 不可达（`Network is unreachable`），第一环空转；中文查询最终落到 Bing 的离题结果（实测同一查询两次结果不同）；`meta.low_yield` 文档只说「结果数 < 3」，agent 看不出这是「门禁全部未通过的兜底」 |
| 目标 | 默认链按查询语言分流；`low_yield` 明确为「退化」显式信号，并写进 `--help` / README / 人读输出 |
| 改动点 | ① [domain.rs](../src/domain.rs) `DEFAULT_ENGINE = "auto"` + `DEFAULT_ENGINE_CJK` / `DEFAULT_ENGINE_LATIN` / `default_engine_chain()` / `is_cjk_char()`（app 的中文分词复用同一实现）；② [app.rs](../src/app.rs) `expand_auto_chain`（`auto` 哨兵在 `run_with` 按查询文本展开、去重保首现），兜底分支加 `tracing::warn`；③ [cli.rs](../src/cli.rs) `--engine` 默认值 `auto` + `after_help` 说明 `low_yield`；④ [output.rs](../src/output.rs) 人读警示文案改为退化语义；⑤ [lib.rs](../src/lib.rs) 顶层 re-export 新常量/函数 |
| 契约影响 | 字段与退出码**不变**（schema v1）；`meta.low_yield` 语义明确化；`--engine` 默认值由固定链改为 `auto`（显式链仍可覆盖） |
| 验证 | `domain::default_engine_chain`、`app::expand_auto_chain`（展开/去重/显式优先）、app 端到端（`engine_tried[0]`：中文 → `baidu`、英文 → `duckduckgo`）、[tests/lib_api.rs](../tests/lib_api.rs) 常量断言、[tests/cli.rs](../tests/cli.rs) `--help` 文案 |
| 风险 | DDG 可达环境下中文查询从「DDG 静态 HTTP（快）」变成「百度（起浏览器 ~3.5s）」；显式 `--engine duckduckgo,baidu,bing` 可恢复旧顺序 |
| 参考 | [ADR-018](adr/0018-language-aware-default-engine.md) |

> 修订（2027-01-02）：**有代理时 CJK 查询也走 DDG 优先**（`DEFAULT_ENGINE_CJK_PROXIED` =
> `duckduckgo,baidu,bing`，见 ADR-018 修订节）——出口不受限时 DDG 静态 HTTP 实测 1.9s
> vs 百度起浏览器 15.5s；无代理行为不变。

### P1：中文相关性门禁的词序变体容错（`unit_matches`）—— ✅ 已完成（2027-01-02）

| 项 | 内容 |
|---|---|
| 现状 | `Any` 计划的显著词按**整词子串**匹配：中文复合词一换语序/加修饰就失配——实测 `深圳 保障性住房 申请条件` 的百度 5 条结果里 4 条只命中「深圳」（标题是「住房保障服务」「保障性租赁住房」），门禁判离题 → `low_yield=true`、auto 链白跑 ddg+bing（9.4s） |
| 目标 | 中文长词按 bigram 覆盖率判定命中，容忍词序/修饰变体，同时不放过只沾边一个显著词的离题结果 |
| 改动点 | ① [app.rs](../src/app.rs) 新增 `unit_matches`（含 CJK 且 bigram ≥ 3 → 覆盖率 ≥ 一半且 ≥ 2 个；3 字中文与 ASCII 词仍整词子串），`result_matches` 的 `Any` 分支改用它；② 修 `relevant()` 过期注释（还写着 1/5 判离题） |
| 契约影响 | 无（内部判定逻辑）；同一查询实测 9.4s / 试 3 引擎 / `low_yield=true` → 1.6s / 仅百度 / `low_yield=false` |
| 验证 | `unit_matches_uses_bigram_coverage_for_long_cjk_units`（0/4、1/4 不命中；2/4、3/4 命中）、`relevant_accepts_cjk_word_order_variants`（正例 + 「只命中深圳」反例）+ 既有离题回归用例全绿 |
| 风险 | bigram 覆盖率会放宽部分匹配（如「中国基金」被「中国…基金」两处命中满足）；门禁仍需 ≥1/3 结果命中且每条过半显著词，误判代价 = 多试一个引擎 |

### P1：网络重试与结果缓存（`--retry` / TTL 缓存）—— ✅ 已完成（2026-08，[ADR-008](adr/0008-retry-and-cache.md)）

| 项 | 内容 |
|---|---|
| 现状 | 瞬时网络/引擎错误直接失败（exit 4）；MCP 长驻进程内相同 query 重复搜索每次都重跑 |
| 目标 | `--retry <n>` 瞬时错误退避重试；MCP 进程内相同 query 短 TTL 缓存（去重） |
| 改动点 | ① [app.rs](../src/app.rs) 提取 `search_attempt`/`search_engine_chain`/`handle_engine_result`，仅 `Error::Network` 指数退避重试（2^(n-1) 秒封顶 8s，计入全局 timeout）；② `mcp.rs` `SearchCache`（LRU + TTL 60s + 容量 128 + `no_cache` 逃生阀）；③ `SearchMeta` 新增 `cached`/`retries`（schema v1 只增不改）；④ CLI `--retry`、MCP `retry`（封顶 5） |
| 契约影响 | `meta.cached`/`meta.retries` 新增字段（只增不改）；`--retry`/`retry`/`no_cache` 为请求参数（CLI/MCP schema 只增） |
| 验证 | app 单测（退避序列/瞬时失败重试成功/耗尽返回/验证码不重试）+ MCP 缓存单测（命中/key 区分/TTL/LRU）+ MCP 集成（相同 query 二次 cached=true、no_cache 绕过） |
| 风险 | 缓存时效性（TTL 60s，命中刷新；`no_cache` 逃生阀）；重试放大延迟（退避封顶 8s + 全局 timeout 兜底） |

### P1：MCP 体验完善（compact 精简模式 + 工具面）—— ✅ 已完成（2026-08）

| 项 | 内容 |
|---|---|
| 现状 | 单 `web_search` 工具；结果全量返回（完整 snippet），agent 上下文预算敏感时浪费 token |
| 目标 | `compact` 精简模式（title+url）；`list_engines`/`doctor` 工具（agent 自查环境，无需读错误码） |
| 改动点 | ① [output.rs](../src/output.rs) 新增 `success_compact`（results 仅 rank/title/url，meta 完整）；② `mcp.rs` `SearchParams` 新增 `compact: bool`（缓存命中路径同样生效）；③ 新增 `list_engines`（复用 `engines::AVAILABLE`）/`doctor`（复用 `DoctorReport`，后者加 Serialize）工具 |
| 契约影响 | 输出 schema v1 不变（compact 为请求参数，精简只读视图；结果字段减少但语义等同 max_results 截断）；新工具对既有客户端无感 |
| 验证 | output 单测（compact 仅含 rank/title/url）+ MCP 集成（compact 输出无 snippet、list_engines/doctor 出现在 tools/list 且调用成功） |
| 风险 | 低 |

### P1：正文抓取与结构化提取（fetch_page / `worbrow fetch`）—— ✅ 已完成（2026-08，[ADR-009](adr/0009-fetch-page.md)，专项规划见 [roadmap-fetch.md](roadmap-fetch.md)）

| 项 | 内容 |
|---|---|
| 现状 | agent 只能拿搜索结果列表（title/url/snippet）；"比较/筛选"类任务（找最便宜的 X）缺正文与结构化字段 |
| 目标 | ① `worbrow fetch <url>` 子命令 + MCP `fetch_page` 工具：复用浏览器会话抓取 agent **显式传入** 的 URL，返回清洗后正文；② `fetch_page(url, extract: [...])` 结构化字段提取（allowlist：title/author/published_at/price/currency/rating/rating_max/reviews_count，JSON-LD → meta → DOM，缺失缺省不编造） |
| 改动点 | ① [domain.rs](../src/domain.rs)：`DEFAULT_MAX_CHARS`/`ExtractField`/`FetchedPage`；② [extract.rs](../src/extract.rs)：`extract_main_text`/`extract_fields`；③ [app.rs](../src/app.rs)：`fetch`/`run_fetch`/`run_fetch_with`（镜像 run 三入口）+ `wait_load` + URL 校验前置；④ [output.rs](../src/output.rs)：fetch 成功包；⑤ [cli.rs](../src/cli.rs)/[main.rs](../src/main.rs)：`Fetch` 子命令（`--extract`/`--max-chars`/`--no-text`；共享 flag 标 global）；⑥ `mcp.rs`：`fetch_page` 工具（会话池复用 + 健康判定）；⑦ [lib.rs](../src/lib.rs)：re-export 新类型 |
| 契约影响 | 新 sibling fetch 成功包（schema v1 同版本）；search 成功/失败包零变化；新工具对既有客户端无感；退出码复用冻结语义 |
| 验证 | extract 单测（噪音剥离/截断/字段类型）；app 单测（URL 归一化/正文+字段+final_url/text=false）；FakeDriver 集成；MCP/CLI 集成（成功包/非法 URL/非法 extract → isError 或 exit 2） |
| 风险 | 正文提取质量依赖页面结构（尽力语义明示）；SSRF/内网可达（工具描述 + README 明示，prompt injection 缓解）；合规划界（fetch = 用户显式导航，与 snippet-only 政策分离） |

### P2：新引擎（baidu）—— ✅ 已完成（2026-08）

复用 `SearchProvider` 模板 + fixture（见 [CONTRIBUTING.md](../CONTRIBUTING.md) 常见任务）。
前置评估：反爬强度、headless 可达性；失败走 `EngineFailure`（exit 4）。若收益不足可推迟或不做。

> 实施见提交 `feat: add Baidu search engine + extend default fallback chain`：
> `engines/baidu.rs` URL 直访 `baidu.com/s?wd=`，解析 `div.result` 容器，真实目标
> URL 取自容器 `mu` 属性（href 为不可本地解码的 `baidu.com/link` 跳转链，
> `url_resolved=true`，缺失回退链式 URL）；CN 网络直连无验证码（对比 Google 实测
> 被验证码墙拦截）；当时默认引擎链扩展为 `bing,duckduckgo,baidu`（后由 ADR-011 改为
> `duckduckgo,baidu,bing`；现为语言感知 `auto`，ADR-018）。

## 4. 实施顺序

CDP 后端 → 会话复用 → 搜索参数增强 → agent 契约增强 → 引擎降级 →
结果质量信号（[roadmap-result-quality.md](roadmap-result-quality.md)）→
搜索参数补全（[roadmap-search-params.md](roadmap-search-params.md)）→
网络重试与缓存 → MCP 体验完善 → 正文抓取与结构化提取
（[roadmap-fetch.md](roadmap-fetch.md)，ADR-009）→ P2 baidu（已完成，见 §3）→
搜索质量收口（2026-12-27，PR #74，见 §3）→
默认引擎链语言感知（2027-01-02，ADR-018，见 §3）→
中文相关性门禁词序容错（2027-01-02，见 §3）

> 会话复用：已落地（ADR-007，见 §3 P1 章节）。
> 网络重试与缓存：已落地（ADR-008，见 §3 P1 章节）。
> MCP 体验完善：已落地（见 §3 P1 章节）。
> 正文抓取与结构化提取：已落地（ADR-009，见 §3 P1 章节）。
> 搜索质量收口：已落地（PR #74，见 §3 P1 章节）。
> 默认引擎链语言感知 + `low_yield` 退化语义：已落地（ADR-018，见 §3 P1 章节）。
> 中文相关性门禁词序容错：已落地（见 §3 P1 章节）。

- 每步独立可验证、可回退；完成后同步 `doctor`、README、CHANGELOG
- 不承诺时间；重要取舍（如 CDP 传输层、会话池默认策略）以 ADR 记录

## 5. 契约与约束（贯穿全程）

- `schema_version` 只增不改；破坏契约需 bump 主版本并记 ADR（[AGENTS.md](../AGENTS.md) 硬约束 3）
- 退出码语义冻结（0/2/3/4/124/1）
- 安全红线：不自动访问搜索结果中的第三方 URL（只输出）、不绕过验证码
- 新增引擎 = 新文件 + `engines/mod.rs` 注册一行（硬约束 4）

## 6. 开放决策

1. **CDP 传输层**：沿用已预留的 `tokio-tungstenite`（与 ADR-002 一致），还是评估更轻替代 → 倾向沿用
2. **会话池默认策略**：CLI 单次搜索（用完即回收）与 MCP 长驻（TTL 空闲回收）是否分策略 →
   倾向 MCP 场景默认启用；默认 `--max-sessions`/`--session-ttl` 取值见
   [roadmap-session-pool.md](roadmap-session-pool.md) §6
3. **缓存作用域与 TTL**：✅ 已定——仅 MCP 长驻场景生效（CLI 单次无状态不缓存）；
   TTL 60s（命中刷新），`no_cache` 逃生阀（ADR-008）
4. **重试触发范围**：✅ 已定——仅 `Error::Network` 重试（指数退避封顶 8s，计入全局
   timeout）；验证码/参数错误/超时/引擎解析失败（有降级链）不重试（ADR-008）
