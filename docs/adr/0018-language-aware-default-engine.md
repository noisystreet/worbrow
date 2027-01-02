# ADR-018：默认引擎链语言感知（`--engine auto`）+ `low_yield` 明确为「退化」信号

- 状态：已接受
- 日期：2027-01-02

## 背景

实测（CN 住宅 IP + headless，2027-01-02）默认链 `duckduckgo,baidu,bing` 在中文查询上
会落到质量很差的引擎：

- **Bing**（`cn.bing.com` 市场）对中文多词查询锚定首实体、返回离题结果；同一查询两次
  结果完全不同（疑似反爬投毒）。`mkt`/`setlang` 参数、Bing RSS（`format=rss`）、
  headful（`xvfb` 下的有头 Chrome）都实测无效
- **DuckDuckGo** 在该网络下不可达（`Network is unreachable`），静态 HTTP 与直连均失败
- **百度** 在该网络直连可用，中文长尾结果与外部 API 搜索（deepseek）的顶部结果一致

旧默认链对所有查询都从 DDG 开始：DDG 不可达时第一环空转，中文查询最终可能落到 Bing 的
离题结果；而 `meta.low_yield` 只被文档描述为「结果数 < 3」，agent 无从得知「这批结果
其实是质量门禁全部未通过的兜底候选」。

## 决策

1. **默认引擎 = `auto`（语言感知）**
   - 查询含 CJK 汉字（`is_cjk_char`）→ `baidu,duckduckgo,bing`（`DEFAULT_ENGINE_CJK`）
   - 其它 → `duckduckgo,bing,baidu`（`DEFAULT_ENGINE_LATIN`）
   - `auto` 是引擎链里的**哨兵**：`--engine auto`（默认值）在 `run_with` 内按查询文本展开；
     `auto,bing` 这类混写也支持（展开 + 去重保首现）；显式引擎名保持原顺序
2. **`DEFAULT_ENGINE` 常量值改为 `"auto"`**（库消费者继续
   `Config::new(q, DEFAULT_ENGINE, ..)` 即得语言感知默认链）；新增
   `DEFAULT_ENGINE_CJK` / `DEFAULT_ENGINE_LATIN` / `default_engine_chain(query)` 顶层 re-export
3. **`meta.low_yield` 语义明确为「退化」**：不再只指「结果数 < 3」，而是「没有引擎通过
   质量门禁，`results` 是兜底候选，应视为不可信」；`meta.engine_tried` 给出尝试链；
   `--help`（after_help）、README、人读输出（`success_text` 警示文案）同步说明
4. 字段与退出码**不变**（schema v1 只增不改）

## 后果

- **得到**：中文查询首试百度（实测最好），英文查询首试 DDG；agent 可据 `low_yield` +
  `engine_tried` 判断结果是否可信
- **付出**：DDG 可达的环境下，中文查询从「DDG 静态 HTTP（快）」变为「百度（起浏览器，
  约 3.5s）」；显式 `--engine duckduckgo,baidu,bing` 可恢复旧顺序
- **测试**：`domain::default_engine_chain`（CJK/非 CJK）、`app::expand_auto_chain`
  （展开/去重/显式优先）、app 端到端（`engine_tried[0]` = `baidu` / `duckduckgo`）、
  `tests/lib_api.rs`（常量值与 `default_engine_chain`）、`tests/cli.rs`（`--help` 文案）

## 备选

- **只调 Bing 参数（`mkt`/`setlang`）/ 走 Bing RSS / 换 headful**：实测均无效（见背景），否决
- **默认链固定为 `baidu,duckduckgo,bing`**：英文查询首试百度易撞验证码，否决
- **新增 API 引擎（如 deepseek）作为高质量档**：方向可行但涉及密钥/计费/新依赖，
  单独立项评估（本 ADR 不做）

## 修订（2027-01-02）：有代理时 CJK 查询也用 DDG 优先

原决策的 CJK 链以百度优先，理由是「CN 出口直连下 DuckDuckGo 不可达（DNS 污染 + TCP 阻断）」。
有了环境代理（ADR-013 修订 / PR #80）后该前提不成立：同一中文查询在
`HTTPS_PROXY=http://127.0.0.1:8118` 下走 DDG 静态 HTTP 只需 ~1.9s（结果正常），而百度要起
浏览器 ~15.5s。

- 新增 `DEFAULT_ENGINE_CJK_PROXIED = "duckduckgo,baidu,bing"`（有代理的 CJK 链）
- 新增 `default_engine_chain_for(query, proxied)`：CJK + 有代理 → 上述链；CJK + 无代理 →
  `DEFAULT_ENGINE_CJK`（不变）；非 CJK 恒为 `DEFAULT_ENGINE_LATIN`（不变）
- 「有代理」判定：`--proxy` 或环境代理（`HTTPS_PROXY`/`HTTP_PROXY`/`ALL_PROXY`）任一存在，
  在 `app::run_with` 展开 `auto` 时计算（读取逻辑与 ADR-013 修订共用）
- `default_engine_chain(query)` 保留为 `default_engine_chain_for(query, false)` 的便捷形态

实测（`HTTPS_PROXY=http://127.0.0.1:8118`，查询 `深圳 保障性住房 申请条件`）：无代理 → `baidu`
（1.8s）；有代理 → `duckduckgo`（3.3s，前列为 bendibao / zjj.sz.gov.cn / news.qq.com）。
