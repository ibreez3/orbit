# Orbit (Hostwren) 七层正确性保障规则与检查对照索引

> **索引版本**：`v1`（首次建档基线：`a8204f0b61445ba55f3ae4b8974c4b8e0d3815ad` + 当前七层保障改造）
> **单源原则**：本文件为规则 ↔ 检查 ↔ 测试 ↔ 盲区/例外 ↔ 责任角色的唯一索引；日常工程红线入口见根目录 `AGENTS.md`（`CLAUDE.md` 通过 `@AGENTS.md` 直接复用，严禁复制多套细则）。

## 1. 统一检查命令（人与 AI 共用同一入口）

| 命令 | 覆盖范围 | 典型用途 |
| :--- | :--- | :--- |
| `make check-fast`（等价 `python3 scripts/check.py --fast`） | L2 契约检查、`scripts/tests`、`com.orbit.k8s` 测试、`orbit-rs` `ORBIT_CHECK_CBINDGEN=1` + `--lib` + `--tests`（含 L4 模型测试）+ `clippy::correctness` | 日常开发快检、可选 `.githooks/pre-push` 钩子 |
| `make check`（等价 `python3 scripts/check.py --all`） | `--fast` 全部 + `com.orbit.testing`（Rust 引擎 + Web 构建与单测）+ `orbit-windows` Tauri `--bins`/Clippy + Windows 前端构建（本地有 Playwright Chromium 时自动跑 E2E，否则显式报 SKIP） | 提交前 / PR 前完整本地校验 |
| `python3 scripts/check.py --all --with-macos` | `--all` + macOS `xcodebuild test -only-testing:OrbitTests`（需先 `make build-rs`） | 改动 `orbit-app/` 或 FFI 后的 macOS 全量回归 |
| `make install-hooks` | 将本地 `core.hooksPath` 指向 `.githooks`（启用可选 `.githooks/pre-push`） | 开发者自愿启用推前快检 |

**显式单列的环境依赖项（默认跳过并打印触发命令）**：
- Playwright Chromium E2E：本地未缓存 Chromium 时跳过；CI `windows-frontend` 强制安装并运行；本地可用 `--require-e2e` 强制。
- macOS `OrbitTests`：仅 macOS + Xcode 可运行，CI 未启 macOS Runner（成本决策），改动 `orbit-app/` 或 FFI 时本地必跑。
- Windows 原生 `#[cfg(windows)]`（Named Pipe / CredMan / DACL / NSIS）：非 Windows 宿主标为未验证，CI 在 `windows-2022` 运行 `cargo test --bins`。
- `#[ignore]` 实机/环境测试（本地 `sshd`、macOS Login Keychain、远端 SSH、`scripts/run-ui-tests.sh`）：需单独授权与环境准备后显式执行。

---

## 2. 规则与检查对照表

| 规则 ID | 业务/工程约束 | 最早可靠层 | 自动化入口与测试位置 | 触发方式 | 修复方法 | 盲区与允许例外 | 责任角色 |
| :--- | :--- | :---: | :--- | :--- | :--- | :--- | :--- |
| **R1** | 敏感凭据单一权威剥离与默认无凭据导出（含 `password`/`private_key`/`key_passphrase`/`proxy_password`） | L1 + L2 + L3 | `orbit-rs/src/redact.rs` (`CREDENTIAL_JSON_FIELDS`, `strip_secret_fields`)；`scripts/check_contracts.py` (`L2.secret_field_authority`)；`desktop_config::tests`；`ffi::export_import_ffi_tests` | `make check-fast` & CI (`rust-core`, `scripts-tests`) | 新增凭据字段须同步加入 `CREDENTIAL_JSON_FIELDS` 与 `db::has_encrypted_vault_data`，所有非凭据导出/DTO 仅调用 `strip_secret_fields` | 例外：用户显式勾选 `include_secrets=true` 或 `ORBSYNC1` 加密备份。盲区：macOS SwiftUI 视图绑定需由 `OrbitTests`/人工核对 | 核心库维护者 / 双端负责人 |
| **R2** | 主密钥 `orbit.key` fail-closed（缺钥/损坏/符号链接绝不生成替代密钥覆盖原数据）与全表密文检测 | L1 + L3 + L5 | `orbit-rs/src/credential_file.rs`；`orbit-rs/src/crypto.rs`；`orbit-rs/src/db.rs` (`has_encrypted_vault_data`)；`orbit-rs/tests/credential_file.rs` | `make check-fast` & CI (`rust-core`) | 补齐新加密列到 `has_encrypted_vault_data` 与 `migrate_encrypt`；保持 `O_NOFOLLOW`/`0o600`/Windows DACL | 盲区：macOS Keychain 与 Windows CredMan 原生单向迁移用例为 `#[ignore]`，需对应 OS 实机验证 | 安全负责人 / 核心库维护者 |
| **R3** | SSH 直连/跳板机/目标机握手后认证前 fail-closed 主机指纹校验与事务 CAS 确认 | L1 + L3 + L4 + L5 | `orbit-rs/src/host_key.rs`；`orbit-rs/src/transport.rs:685,726,791`；`orbit-rs/tests/model_invariants_tests.rs` (`host_key_cas_state_machine_model_equivalence`) | `make check-fast` & CI (`rust-core`) | 任何新 SSH 握手路径必须在认证前调用 `db.host_keys.verify`；确认路径必须保留事务 CAS | 盲区：真实 `sshd` 端到端握手测为 `#[ignore]`（macOS 可按需跑）；L4 模型覆盖 200 种子×40 步有限迹 | 核心库维护者 / 安全负责人 |
| **R4** | 插件 AI 四层边界（目标 opt-in、Scope allow/deny、只读/会话写/高危指纹、资源黑名单）与结构化多文档 YAML 解析 | L1 + L3 + L4 | `orbit-rs/src/plugins/manifest.rs` (`parse_yaml_documents_strict`)；`orbit-rs/src/plugins/policy.rs`；`orbit-rs/tests/model_invariants_tests.rs` (`plugin_four_layer_policy_exhaustive_matrix`)；`plugins/com.orbit.k8s/tests/test_k8s_plugin.py` | `make check-fast` & CI (`rust-core`, `scripts-tests`) | 严禁手写正则/行扫描替代结构化 YAML 解析；策略变更必须保持 deny 优先于 allow 且解析失败 fail-closed | 盲区：极罕见 YAML 锚点/标签高级特性若触发解析失败将 fail-closed 拒绝（安全偏向） | 插件与 AI 安全负责人 |
| **R5** | 插件宿主文件边界：`openPath`/`open_local_path` 限 `plugins/.data`；`host.sftp.upload` 拉黑 Hostwren 数据目录与敏感密钥路径（含符号链接穿透） | L1 + L3 + L5 | `orbit-rs/src/plugins/mod.rs` (`openPath`, `resolve_webview_asset`)；`orbit-rs/src/plugins/rpc.rs` (`validate_plugin_upload_local_path`)；`orbit-windows/src-tauri/src/main.rs` (`validate_plugin_open_path`) | `make check` & CI (`rust-core`, `windows-tauri-check`) | 路径校验必须经 `canonicalize` 在后端强制执行，禁止仅依赖前端过滤 | 允许例外：`host.sftp.upload` 允许上传用户选定的业务文件（如 `.jmx`）及插件自身 `.data/<id>` 产物 | 插件负责人 / Windows 负责人 |
| **R6** | 终端与退出并发锁序（`session_lock -> channel`；阻塞 `join`/`disconnect`/守护进程/隧道清理须在全局锁外） | L1 + L3 + L5 | `orbit-rs/src/ssh.rs` (`DisconnectWork`, `ShutdownWork`, `take_shutdown_work`)；`orbit-rs/src/desktop.rs`；`orbit-rs/src/ffi.rs`；`orbit-windows/src-tauri/src/main.rs` (`Flow::stop`) | `make check` & CI (`rust-core`, `windows-tauri-check`) | 所有退出/断连清理先在锁内摘除状态，在锁外执行阻塞等待与网络断开 | 盲区：远端半开 TCP 连接受底层 `ssh2` 超时上限约束 | 核心库与双端负责人 |
| **R7** | SQLite 存量 Schema 迁移 fail-closed 与可重入升级 | L3 + L5 | `orbit-rs/src/db.rs` (`run_idempotent_alter_migrations`, `alter_migrations_ignore_duplicate_column_but_fail_closed_on_other_errors`, `legacy_minimal_servers_schema_upgrades_reentrantly_preserving_data`) | `make check-fast` & CI (`rust-core`) | 新增 `ALTER TABLE` 必须通过 `run_idempotent_alter_migrations`，严禁 `let _ = conn.execute_batch(...)` 吞错 | 盲区：尚未使用 `PRAGMA user_version` 编号，重大重构迁移时需评估引入显式版本迁移表 | 核心库维护者 |
| **R8** | 多端加密同步收敛、跨时区墓碑一致比较与 `server_tag_links` 墓碑传播 | L3 + L4 | `orbit-rs/src/sync/merge.rs`；`orbit-rs/src/db.rs` (`set_server_tags`, `batch_update_server_tags`)；`orbit-rs/tests/sync_merge_and_envelope_tests.rs`；`orbit-rs/tests/model_invariants_tests.rs` | `make check-fast` & CI (`rust-core`) | 时间比较必须经 RFC3339 解析并归一化为 UTC；删除关联实体须写对应 `sync_tombstones` 并在重加时取严格单调时间戳 | 盲区：L4 性质测试为 50 种子有限轨迹；超 90 天离线设备合并受 `TOMBSTONE_RETENTION_DAYS` 窗口限制 | 核心库维护者 |
| **R9** | 数据库只读 SQL 守卫（禁写 CTE、禁多语句、禁 MySQL `OUTFILE`/`/*!`）与输出脱敏 | L3 + L5 | `orbit-rs/src/database/sql.rs`；`orbit-rs/src/redact.rs`；`plugins/com.orbit.testing/engine/src/db_exec.rs` | `make check` & CI (`rust-core`, `testing-plugin`) | 扩展新 SQL 方言须先补读写边界与注入回归测试再上线 | 盲区：各数据库方言非标准扩展函数需结合数据库用户最小权限账户使用 | 数据库模块维护者 |
| **R10** | 生成物与跨端契约（`orbit.h`、四处版本号、`project.pbxproj`、插件清单权限、Updater 信任配置、禁改签名更新源） | L2 + L6 | `orbit-rs/build.rs`（`ORBIT_CHECK_CBINDGEN=1`）；`scripts/check_contracts.py`；`scripts/release_preflight.py`；`scripts/tests/` | `make check-fast` & CI (`rust-core`, `scripts-tests`) & `release.yml` | 改 FFI 跑 `./scripts/build-rust.sh`；改 Swift/project.yml 跑 `cd orbit-app && xcodegen generate`；改版本同步四处 | 例外：仅 `release.yml` 机器人允许更新 `docs/appcast*.xml` 与 `docs/windows-update.json` | 全体开发者 / 发布负责人 |
| **R11** | 跨平台与插件 CI 完整覆盖及 Clippy 正确性门禁 | L6 | `scripts/check.py`；`.github/workflows/ci.yml`；`.githooks/pre-push` | 本地 `make check` / PR & Push CI | 新增子模块或测试集时，同步注册到 `scripts/check.py` 与 `ci.yml` | 例外：macOS `OrbitTests` 暂不入 PR CI（成本考量）；`com.orbit.testing` 在目录存在时条件启用 | 工程质量负责人 |
| **R12** | 有意保留的跨端安全差异与仅人工审批项 | L7 | `AGENTS.md`；`.agents/references/architecture.md`；`.agents/skills/code-review/SKILL.md`；`orbit-code-reviewer` | PR 人工评审 + 独立只读审查器 | 改动安全/权限语义、跨端行为差异、发版/分支保护策略前，须先暂停并向负责人确认 | 已知有意差异：macOS Agent 服务器默认 opt-out + 命令黑名单子命令解析；Windows 默认 opt-in + 16 命令白名单；Windows 不暴露 `orbit_db_*` | 项目负责人（人工决策） |

---

## 3. 缺陷回流闭环（同类缺陷再出现时的标准做法）

当生产或评审中发现新缺陷时，按以下 6 步固化防护，**不得只修症状不补门禁**：

1. **最小复现**：先从真实生产入口写出必然失败的回归用例（或隔离样例），确认因目标缺陷失败。
2. **选最早可靠层**：能通过类型/单一入口（L1）或离线脚本（L2）拦截的绝不滞后到测试或文档；动态解析/并发/跨状态问题落在 L3/L4/L5。
3. **实施最小修复**：消除重复逻辑与坏样板，不扩无关范围。
4. **验证检测有效（目标失败 + 恢复 + 合法反例）**：对新增检查或高风险测试做隔离变异，确认移除/反转修复条件时检查失败，恢复后通过且合法反例零误报。
5. **接入统一入口与 CI**：确认 `scripts/check.py` 与 `.github/workflows/ci.yml` 自动选中该检查。
6. **回写索引**：更新本文件规则表（含盲区与例外）。

**真实案例示范（`R1`：`desktop_config.rs` 导出漏剥离 `proxy_password`）**：
1. 复现：在 `orbit-rs/src/desktop_config.rs` 添加单测，构造含 `proxy_password` 的服务器调用 `export(&app, path, false)`，实测 exit 101（`server export leaked field proxy_password`）。
2. 选层：根因是三处手写字段黑名单漂移 → L1 在 `redact.rs` 抽取单一权威 `CREDENTIAL_JSON_FIELDS` + `strip_secret_fields`；L2 在 `scripts/check_contracts.py` 新增 `L2.secret_field_authority` 静态检查调用点；L3 补齐 `desktop_config` 与 `ffi` 导出/导入往返测试。
3. 变异验证：临时删掉 `CREDENTIAL_JSON_FIELDS` 中的 `"proxy_password"` → L2 `check_contracts.py` 与 L3 `desktop_config::tests` 均非零失败；恢复后全绿，且 `include_secrets=true` 合法反例保留完整凭据零误报。
4. 接入与索引：`check_contracts.py` 与 `--lib` 均被 `make check-fast` 与 `ci.yml` 自动选中，并在本表 `R1` 登记。

---

## 4. 独立审查与交付核对

- **独立只读审查**：重大改动完成后，按 `.agents/skills/code-review/SKILL.md` 向 `orbit-code-reviewer` 移交完整四象限原始 diff（严禁只传摘要），分别记录自审、独立审查结论与未验证项。
- **下轮复查引用**：复查时以本文件版本号（`v1`）与 `R1`–`R12` 规则 ID 去重，核对旧用例是否仍被 `scripts/check.py` 与 `ci.yml` 选中，避免重复造轮子。
