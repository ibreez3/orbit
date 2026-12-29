---
name: orbit-change-verify
description: >-
  Plan and execute minimal complete build, test, and verification checks for
  Orbit (Hostwren) changes across orbit-rs, orbit-app, orbit-windows, plugins,
  and release scripts, and prepare raw diff inputs for independent read-only
  code review. Use after edits or before merging/releasing.
---

# Orbit Change Verification Skill

本 Skill 负责改动后的**最小完备构建与测试验证**及**评审前证据打包**；代码缺陷评审标准由独立共享 Skill `.agents/skills/code-review/SKILL.md` 定义，二者不重复。

## 1. 验证前范围确认（保护既有工作区）

1. 先运行只读状态采集，明确区分四类变更面：
   ```bash
   git rev-parse --abbrev-ref HEAD && git rev-parse HEAD
   git status --porcelain=v1 -uall
   git diff --cached --stat
   git diff --stat
   ```
2. 确认本次实际修改的文件集合；**严禁**对无关既有未提交变更执行 `stash`、`checkout`、`reset`、`clean` 或擅自提交。
3. 若关键验证前提未满足（例如缺少依赖工具、需要远端测试机或目标 OS 为 Windows），不得跳过说明，必须在报告中标为“未验证”。

## 2. 统一本地检查与按路径映射最小验证命令

优先使用统一只读检查入口（人与各 AI 共享，详见 `.agents/references/quality-rules.md`）：
- 快速门禁（L2 契约 + 脚本/K8s 单测 + `orbit-rs` `cbindgen` 校验、`--lib`、`--tests`、`clippy::correctness`）：`make check-fast`（等价 `python3 scripts/check.py --fast`）
- 完整适用检查（含 `com.orbit.testing`、Windows Tauri Rust 单测与前端构建）：`make check`（等价 `python3 scripts/check.py --all`，macOS 改动可追加 `--with-macos`）
- 可选本地预推钩子：`make install-hooks`

详细架构与 CI 缺口见 `.agents/references/architecture.md`。按本次实际改动路径执行对应命令：

| 变更路径 | 必跑本地验证命令 | 补充核查 |
| :--- | :--- | :--- |
| `orbit-rs/**` | `cargo test --manifest-path orbit-rs/Cargo.toml --lib`<br>`cargo test --manifest-path orbit-rs/Cargo.toml --tests` | 若改动 `ffi.rs` 导出签名，执行 `./scripts/build-rust.sh` 验证 `orbit-rs/include/orbit.h` 与 `OrbitBridge.swift` 对齐，并补跑 `make build-app`（macOS）与 `cargo check --manifest-path orbit-windows/src-tauri/Cargo.toml` |
| `orbit-app/**` | 若增删 Swift 文件或改 `project.yml`：先 `cd orbit-app && xcodegen generate && cd ..`<br>`make build-app`<br>`xcodebuild test -project orbit-app/Orbit.xcodeproj -scheme Orbit -only-testing:OrbitTests` | 核实 `Hostwren.app/Contents/MacOS/{Hostwren,orbit-mcp,orbit-cli}` 均已产出；不要手工修改 `.pbxproj` |
| `orbit-windows/src/**` | `cd orbit-windows && npm run build && npm test` | 核对 `tauri.conf.json` CSP 与前端 `invoke` 命令名 |
| `orbit-windows/src-tauri/**` | `cargo check --manifest-path orbit-windows/src-tauri/Cargo.toml`<br>Windows 宿主补跑：`cargo test --manifest-path orbit-windows/src-tauri/Cargo.toml --bins` | 在非 Windows 宿主上必须将 `#[cfg(windows)]`（Named Pipe、CredMan、DACL、NSIS）标为“未验证” |
| `plugins/com.orbit.k8s/**` | `python3 -m unittest discover -s plugins/com.orbit.k8s/tests -v` | 核查 `manifest.yaml` `policyBindings` 与 `orbit-rs/src/plugins/policy.rs` 一致性 |
| `plugins/com.orbit.testing/**` | `cargo test --manifest-path plugins/com.orbit.testing/engine/Cargo.toml`<br>`npm --prefix plugins/com.orbit.testing/web run build`<br>`npm --prefix plugins/com.orbit.testing/web test` | 涉及 DAG 编排时结合 `.agents/skills/hostwren-testing-flow/SKILL.md` 运行 `validate_flow.py` |
| `scripts/**`、`.github/workflows/**`、版本文件 | `python3 -m unittest discover -s scripts/tests -v` | 发版前用 `scripts/release_preflight.py` 校验四处版本号与密钥配置；严禁手改 `docs/appcast*.xml` 与 `docs/windows-update.json` |
| Agent 规范与配置（`AGENTS.md`、`CLAUDE.md`、`.agents/**`、`.codex/**`） | 校验文件字节数（`AGENTS.md < 24000` 字节）、YAML frontmatter 与 TOML 语法合法性，并按需执行双工具加载/只读/门禁验收 | 确认未改动任何业务代码或既有工作区文件 |

## 3. 测试隔离与安全护栏

- 复核凭据加密、导入导出、Agent 权限、插件隔离或数据库迁移时，**必须使用隔离的临时目录或 `:memory:` 测试数据**，禁止污染真实 `~/Library/Application Support/orbit/orbit.db` 或 `Hostwren/agent/`。
- 未经用户明确指令，禁止运行 `#[ignore]` 实机 SSH / Keychain 测试、`scripts/run-ui-tests.sh` 或向真实远端主机执行变更命令。

## 4. 向独立只读评审器移交原始证据

验证完成后，若需调用 `orbit-code-reviewer` 复核：
1. **禁止只传文字摘要**；必须明确指定评审基线（如 commit SHA）并区分暂存/未暂存/未追踪文件。
2. 对无法执行 shell 的只读评审器（如 Antigravity `tools: [read_file]`），必须把原始 `git status --porcelain=v1 -uall`、完整 `git diff <base>...HEAD`、`git diff --cached`、`git diff` 原样写入会话 scratch 目录或随提示完整提供，并列出全部未追踪文件路径供其直接 `read_file`。
3. 最终验证报告必须如实记录：**已执行命令 + 真实退出码与关键输出**、**回归测试覆盖情况**、**未验证项清单**、以及 **独立只读评审结论**。
