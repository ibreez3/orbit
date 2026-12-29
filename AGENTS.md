# AGENTS.md

Orbit（对外产品名 **Hostwren**）跨平台桌面终端工程根规范。本文件由 Antigravity 与 Codex 共同读取；详细架构事实与源码定位见 `.agents/references/architecture.md`。

## 1. 实现前证据门禁（Pre-Implementation Evidence Gate）

修改任何代码、脚本或配置前，必须先基于实际仓库文件完成以下门禁；**关键前提未核实时，必须暂停实现并先核实或向用户澄清**：

1. **变更面与证据基线**：明确区分并核查①指定基线（`git diff <base>...HEAD`）、②已暂存（`git diff --cached`）、③未暂存（`git diff`）、④未追踪文件（`git status --porcelain=v1 -uall`）。阅读完整 diff 与关联调用链源码，**严禁以开发 Agent 摘要代替代码证据**。
2. **跨端契约核查**：
   - 改动 `orbit-rs` 时，必须核对 macOS C ABI（`orbit-rs/src/ffi.rs` → `orbit-rs/include/orbit.h` → `orbit-app/Orbit/OrbitBridge.swift`）与 Windows 入口（`orbit-rs/src/desktop.rs` → `orbit-windows/src-tauri/src/`）。
   - 改动插件协议、权限或 AI 策略时，必须核对 `orbit-rs/src/plugins/`、macOS `AgentGateway.swift` 与 Windows `gateway.rs`。
   - 单端实现的功能必须显式记录另一端现状，禁止静默退化或隐性分叉。
3. **生命周期与并发核查**：涉及 SSH 会话、终端 PTY、代理线程、隧道或守护插件的改动，动手前须确认锁顺序、阻塞点是否在互斥锁外、以及停用/断连/退出的完整清理路径。
4. **安全与向后兼容核查**：涉及凭据、主机公钥、SQL、Shell 分类、文件路径、自动更新或 SQLite Schema 的改动，须先验证 fail-closed 边界、脱敏覆盖与旧数据迁移兼容性。
5. **严禁编造**：未执行的命令、未在目标平台（如 Windows 实机或远端 SSH）验证的行为，必须明确标注“未验证”。

## 2. 稳定工程红线

- **历史标识与路径兼容**：保持 macOS Bundle ID `com.orbit.terminal`、Windows Identifier `com.orbit.terminal.windows`、以及既有数据目录与向后迁移路径不被意外破坏（详情见 `.agents/references/architecture.md`）。
- **禁止手改生成物与签名文件**：
  - 勿手改 `orbit-app/Orbit.xcodeproj/project.pbxproj`（修改 `orbit-app/project.yml` 后执行 `xcodegen generate`）。
  - 勿手改 `orbit-rs/include/orbit.h`（由 `orbit-rs/build.rs` + `cbindgen` 自动生成）。
  - 勿手改签名更新源 `docs/appcast.xml`、`docs/appcast-preview.xml`、`docs/windows-update.json`。
  - 勿提交 `.a`、`.dylib`、`DerivedData/`、`target/` 等编译产物；禁止上传本地构建的 DMG 到 GitHub Releases。
- **凭据与安全边界**：
  - 主密钥（`orbit.key`）缺钥、锁定或损坏时必须 fail-closed，**严禁生成替代密钥覆盖原数据**。
  - SSH 直连、跳板机与目标机在握手后、认证前必须经 `HostKeyVerifier::verify` 校验。
  - 面向 UI、导出（默认 `include_secrets=false`）、日志与 Agent 输出的数据必须经 `orbit-rs/src/redact.rs::strip_secret_fields` 统一剥离或脱敏 `password`、`private_key`、`key_passphrase`、`proxy_password` 及密钥模式。
  - 插件宿主回调必须校验 `manifest.permissions`，文件落盘/打开路径须限制在插件 `data_dir` 内，`host.sftp.upload` 必须拒绝 Hostwren 数据目录与本机敏感密钥路径；插件 AI 工具必须经 `orbit-rs/src/plugins/policy.rs` 四层边界校验。
- **并发与资源释放**：
  - `SshManager` 固定锁序 `session_lock -> channel`；阻塞 `join()`、`disconnect()`、隧道与守护插件关闭必须在全局容器互斥锁外执行。
  - Rust FFI 返回字符串必须由 Swift `orbit_free_string` 释放；macOS 终端视图销毁须调用 SwiftTerm `updateUiClosed()`；Windows 终端关闭须调用 `Flow::stop()` 唤醒阻塞读取线程。
  - 应用退出或停用/卸载守护插件时，必须一并回收守护子进程与关联 `plugin:<id>` 隧道。
- **版本同步**：发布改动须保持 `orbit-app/project.yml`（`MARKETING_VERSION`、`CURRENT_PROJECT_VERSION` 严格递增）与 Windows 三处版本（`orbit-windows/src-tauri/tauri.conf.json`、`orbit-windows/package.json`、`orbit-windows/src-tauri/Cargo.toml`）一致，并经 `scripts/release_preflight.py` 校验。

## 3. 任务路由

| 任务类型 | 优先加载的文档 / Skill / Subagent |
| :--- | :--- |
| 查阅模块边界、构建入口、通信链路、双端差异、测试与打包细节 | `.agents/references/architecture.md` |
| 查阅七层质量规则索引、统一检查入口（`make check-fast` / `make check`）与缺陷回流流程 | `.agents/references/quality-rules.md` |
| 代码改动后的构建、测试、跨端与安全验证 | `.agents/skills/orbit-change-verify/SKILL.md` |
| 独立只读代码评审（含基线/暂存/未暂存/未追踪四象限完整 diff 审查） | `.agents/skills/code-review/SKILL.md` + 只读评审器 `orbit-code-reviewer`（Antigravity：`.agents/agents/orbit-code-reviewer.md`；Codex：`.codex/agents/orbit-code-reviewer.toml`） |
| `com.orbit.testing` 功能编排或测试工作台插件开发 | `.agents/skills/hostwren-testing-flow/SKILL.md` |

## 4. 分支约定与授权边界

### 4.1 分支约定
- 日常默认驻留分支为 `develop`；新需求或修复按约定从最新 `develop` 切出 `feat/<name>` 或 `fix/<name>` 开发，验证完成后合回 `develop`；发版时由 `develop` 合并至受保护的 `main` 并打 `vX.Y.Z` tag。
- 保护既有未提交工作区变更：未经用户明确指令，禁止擅自切换分支、`git stash`、`git checkout --`、`git reset`、`git clean` 或提交未要求的文件。

### 4.2 授权边界
- **`gh` CLI 授权（收紧自 commit `336eb1f` 的默认预授权）**：commit `336eb1f` 曾默认预授权直接执行日常/发版 `gh` 操作而无需再次确认；现收紧为仅在用户明确发起对应日常或发版任务时，才执行相关 `gh` 操作（创建/查看/合并 PR、发布 GitHub Release、查看/触发 Actions 工作流）。在该任务语境下，当 `main` 等受保护分支的所有必需 CI 检查通过后允许执行 `gh pr merge <PR> --merge --admin`（合并 `develop` → `main` 时禁止加 `--delete-branch`）。
- **禁止未经确认的高风险操作**：在未收到用户明确指令的任务中，禁止擅自执行 GitHub `--admin` 强合、创建/发布 Release、打 tag、`git push`、`--force` 推送，或对远端/生产主机执行变更；当关键前提未核实或操作超出当前任务明确范围时，必须暂停并向用户确认。
