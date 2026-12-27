# ADR-017：移除 MCP 功能（仅保留 CLI 与库 API）

- 状态：已接受
- 日期：2026-12-27
- 取代：[ADR-005](0005-mcp-stdio-server.md)（MCP stdio server）、
  [ADR-007](0007-mcp-session-pool.md)（MCP 会话池）；
  [ADR-008](0008-retry-and-cache.md) 的 MCP 缓存部分，重试部分继续有效

## 背景

本项目定位是"web search 能力 + 稳定 JSON 契约"：任何能执行 shell 命令的 agent 都可以
把 `worbrow "<query>" --json` / `worbrow fetch <url> --json` 作为子进程调用。MCP 是一种
额外接入形态，其独立价值主要是长驻进程内复用浏览器（ADR-007）与短 TTL 结果缓存
（ADR-008），但带来了持续成本：

- 依赖面增加 `rmcp` 及其传递依赖（默认依赖树约多 28 个 crate）
- 约 2k 行 MCP 专属实现与测试（`mcp.rs`、`drivers/pool.rs`、`tests/mcp.rs`），以及
  会话池、缓存、空闲退出、MCP 容器镜像等状态与运维面
- 需要跟随 `rmcp` 大版本/弃用 API 调整

CLI 已完整覆盖 `web_search` / `fetch_page` / `list_engines` / `doctor` 的能力面，
且默认静态 SERP 走 HTTP 直抓（ADR-011），多数搜索无需启动浏览器。基于当前"CLI 足够"
的定位，决定移除 MCP。

## 决策

- 删除 `src/mcp.rs`、`src/drivers/pool.rs`、`tests/mcp.rs` 与 MCP 容器镜像 `Dockerfile`
- 移除 `rmcp` 依赖与 `mcp` feature；默认 feature 仅保留 `["tls-ring"]`
- CLI 删除 `worbrow mcp` 子命令；只保留搜索、`fetch`、`doctor`、`list`
- 删除 MCP 专属的 `compact` 精简输出（`CompactSuccessPayload` / `CompactResult` /
  `output::success_compact`）及 MCP `doctor` 依赖的 `Serialize` 派生
- 保留 `--retry` 与 `meta.retries`（ADR-008 重试部分仍有效）；`meta.cached` 作为
  schema v1 历史字段保留、恒为 `false`，不破坏冻结的输出契约
- 同步更新 README / README.zh-CN / `docs/design.md` / CHANGELOG；历史 roadmap 文档保留为
  设计记录

## 后果

- 收益：默认构建依赖、代码量、测试与维护面显著下降；CLI 无状态、无常驻进程与协议面；
  发布与打包不再需要区分 `mcp` feature
- 破坏性变更：`worbrow mcp` 子命令、`mcp` feature、`worbrow::mcp` 模块、
  `drivers::SessionPool` 与 compact 输出类型被移除；`DoctorReport` / `BackendStatus` /
  `BrowserKind` 不再派生 `Serialize`
- 能力取舍：失去长驻浏览器会话复用与 60s 缓存；需要高频调用的场景可由调用方自行
  复用常驻包装进程，或未来以独立适配器包装 CLI
- 兼容策略：CLI 的 JSON schema v1 字段与退出码语义不变；在 CHANGELOG `Unreleased`
  的 `Removed` 中标注破坏性变更与迁移方式

## 备选

- **保留 MCP 但改为非默认 feature**：代码与 `rmcp` 升级维护成本仍在；发布产物与 CI
  使用 `--all-features`，依赖/编译负担并未真正下降，未解决精简目标
- **保持现状**：MCP 的性能收益仅在 MCP 长驻/高频场景成立，与当前以 CLI 子进程为主的
  接入定位不匹配
