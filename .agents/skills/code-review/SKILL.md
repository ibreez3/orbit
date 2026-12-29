---
name: code-review
description: >-
  Canonical read-only code review protocol for Orbit (Hostwren) shared by
  Antigravity and Codex reviewers. Use when auditing a commit, branch diff,
  staged/unstaged working tree changes, or untracked files across orbit-rs,
  orbit-app, orbit-windows, plugins, and release scripts.
---

# Orbit Read-Only Code Review Protocol

本规范为 Antigravity 与 Codex 独立只读 Code Reviewer（`orbit-code-reviewer`）的**唯一共享审查标准**。

## 1. 强制审查铁律

1. **严格只读**：严禁修改任何仓库文件、暂存区或运行会改变状态的命令。
2. **四象限变更采集（必须明确区分）**：每次审查必须分别识别并核验以下 4 类范围，不得混为一谈：
   - **指定基线对比**：如 `git diff <base>...HEAD` 或 `git show <commit>`（需核实基线 SHA / 分支名）。
   - **已暂存变更（Staged）**：`git diff --cached`。
   - **未暂存变更（Unstaged）**：`git diff`。
   - **未追踪文件（Untracked）**：`git status --porcelain=v1 -uall` 中的 `??` 文件，必须逐一读取完整内容。
3. **完整 diff 铁律，禁止摘要替代证据**：
   - 必须审查**完整原始 diff** 并直接读取改动文件及其关联调用方/被调用方源码。
   - **严禁以开发 Agent 提供的文字摘要代替代码证据**。
   - 当评审器处于无 shell 工具的只读环境（如 Antigravity `tools: [read_file]`）时，调用方必须提供未经改写的原始 `git status` 与完整原始 diff（内联或保存至可读 scratch 文件路径）；若仅提供摘要或 diff 截断缺失，评审器必须明确拒绝给出 `APPROVE`，并将缺失范围列为未核实前提。
4. **关键前提未核实即暂停**：若目标基线、变更边界、平台范围或安全假设未核实，停止给出通过结论，先列出需核实的前提。
5. **零编造**：每条缺陷必须直接由当前仓库真实代码证实；静态审查无法确认的运行态/跨 OS 行为必须单独归入“未验证项”。

## 2. Orbit / Hostwren 专项审计维度

结合 `.agents/references/architecture.md` 逐项核对关联代码（不只看 diff 局部）：

1. **安全与信任边界**：
   - 凭据加密与密钥文件（`orbit.key` 的 `O_NOFOLLOW`/`0o600`/Windows DACL、缺钥/损坏 fail-closed、旧 Keychain/CredMan 与 `ORB1` 迁移）。
   - 凭据剥离与输出脱敏（UI 列表、`config.export(include_secrets=false)`、日志、Agent `exec`/DB/插件输出是否遗漏 `password`、`private_key`、`key_passphrase`、`proxy_password`）。
   - SSH 主机公钥校验（`direct`/`jump`/`target` 握手后、认证前 fail-closed 与 CAS 确认）。
   - 插件边界（`manifest.permissions` 校验、`data_dir` 路径收口、符号链接与归档穿越防护、`policy.rs` 四层 AI 边界与多文档 YAML 校验、WebView CSP 与 bridge 权限）。
   - MCP / CLI 边界（macOS Unix Socket `0o700`/`0o600`、Windows Named Pipe DACL + `reject_remote_clients`、令牌常量时间校验、命令分类与只读 SQL 守卫）。
2. **并发、内存与资源释放**：
   - FFI 字符串所有权（`CString::into_raw` ↔ `orbit_free_string`）、回调生命周期与 `OrbitApp.last_error` 并发竞争。
   - `SshManager` 锁序（`session_lock -> channel`）；`join()`、`disconnect()`、`shutdown_all()`、隧道/代理清理是否在互斥锁外执行。
   - macOS 终端断连序（`removeSSHHandlers` → `removeTerminalView(updateUiClosed)` → `disconnectSSHAsync`）、Delegate / `WKWebView` 强引用环。
   - Windows `Flow` 背压在断开/退出时能否唤醒阻塞线程；退出及插件停用/卸载时是否释放守护进程与 `plugin:<id>` 隧道。
3. **跨平台对等与向后兼容**：
   - `orbit-rs/src/ffi.rs`（macOS）与 `orbit-rs/src/desktop.rs`（Windows）契约是否同步；单端能力差异是否显式声明。
   - SQLite `ALTER TABLE` / 迁移可重入与事务回滚；历史 Bundle ID、数据目录、发布产物名与签名更新源（`docs/appcast*.xml`、`docs/windows-update.json`）兼容性。

## 3. 强制输出格式

按严重级别降序输出：`P0`（安全/数据损坏/凭据泄漏）、`P1`（高危功能缺陷/死锁/泄漏）、`P2`（跨端分裂/边界条件）、`P3`（低风险改进）。若无经证实缺陷，明确写 `未发现经代码证实的缺陷` 并列出残余风险。

**每条缺陷必须同时包含以下 5 项（缺一不可）**：

```markdown
### [P0/P1/P2/P3] <简明标题>
- **代码证据**：`<repo-relative-path>:<start>-<end>`（关键符号、实际语句与完整调用链）
- **触发条件**：<复现前置条件、具体输入或并发时序>
- **影响**：<安全后果、数据/凭据风险、资源泄漏、崩溃或双端行为不一致>
- **回归测试设计**：
  - 测试层级与位置：<如 `orbit-rs` 单测/集成测试、`OrbitTests`、`orbit-windows` Playwright/Rust 单测、Python `unittest`>
  - 测试夹具与断言：<隔离输入、预期成功/失败边界、必须捕获的回归信号>
- **最小修复方向**：<定位根因的最小改动思路，不扩 scope>
```

报告末尾必须附带：
1. **审查范围清单**：明确列明本次实际核验的基线对比、暂存、未暂存、未追踪文件，以及实际使用的 diff 来源。
2. **未验证项**：静态代码审查或当前宿主机无法确认的项目及原因。
3. **结论**：`APPROVE` / `APPROVE WITH NOTES` / `REQUEST CHANGES`（或前提未核实时输出 `BLOCKED: 缺少关键前提或完整 diff`）。
