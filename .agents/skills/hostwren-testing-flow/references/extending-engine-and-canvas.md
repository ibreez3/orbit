# Extending `plugins/com.orbit.testing` Engine & Canvas

## 1. Repository Module Map

### Rust Engine (`plugins/com.orbit.testing/engine/src/`)
| File | Responsibility |
| :--- | :--- |
| `models.rs` | `WorkspaceState`, `TestProject`, `ApiRequestSpec`, `FlowNode`, `FlowEdge`, `FunctionalFlow`, `PollingPolicy`, `StepOutput`, `FlowRunSnapshot` |
| `template.rs` | `resolve_expr`, `render_string`, `render_json_body` (`{{json:...}}`), `lookup_in_map`, `split_key_tail`, `detect_unreplaced_vars`, `extract_referenced_*`, `evaluate_assertions` |
| `js_engine.rs` | JavaScriptCore sandbox (macOS) / Node fallback, `eval_js_script`, `eval_pre_hook`, `eval_post_hook` |
| `http_exec.rs` | Shared project/folder inheritance, `SessionCookieJar`, `SentRequestSnapshot` capture, SOCKS5 egress bridge |
| `flow_runner.rs` | `validate_flow`, `validate_flow_with_project`, `compute_allowed_upstream_keys`, `prepare_initial_snapshot`, `run_flow_task`, `execute_api_step`, `execute_parallel_group`, `per_run` JS invalidation |
| `main.rs` | JSON-RPC daemon loop, `HostCallbackBroker`, `workspace_mtime` hot-reload & WebView push, `engine.tick` scheduler |
| `cli.rs` | Headless `orbit-testing-engine list\|run` runner and report export |
| `baas_suite.rs` / `baas_mock.rs` | Pre-seeded BaaS project/requests/flows/scripts and local mock server |
| `curl.rs`, `db_exec.rs`, `openapi_import.rs`, `report.rs`, `scheduler.rs`, `socks5_bridge.rs`, `webhook.rs` | cURL builder, MySQL/PG/SQLite runner, OpenAPI/Postman import, MD/HTML/JUnit reports & history archive, 5-field Cron, SSH egress tunnel, DingTalk/Feishu/Custom webhooks |

### React + `@xyflow/react` WebView (`plugins/com.orbit.testing/web/src/`)
| File | Responsibility |
| :--- | :--- |
| `types.ts` | TypeScript mirror of `models.rs` (`camelCase`) |
| `variableOptions.ts` | Auto-extracted leaf fields, builtin/env/JS/node variable suggestions for `VariableInput` |
| `bridge.ts` | JSON-RPC client wrapper talking to `orbit-testing-engine` via host WebView bridge |
| `components/FlowCanvasWorkbench.tsx` | Infinite DAG canvas, node cards, right inspector panel, parallel group auto-layout, run/resume/polling UI |
| `components/VariableInput.tsx` | Portal combobox for inserting `{{inputs.*}}` tokens |
| `components/SentRequestPanel.tsx` | Actual sent request / cURL inspector with `unreplacedVars` alert |

## 2. Checklist for Adding a New `FlowNode.kind` or Execution Policy

1. **`engine/src/models.rs`**:
   - Add config struct with `#[derive(Debug, Clone, Serialize, Deserialize, Default)]` and `#[serde(rename_all = "camelCase")]`.
   - Attach field on `FlowNode` with `#[serde(default)]` so existing `workspace.json` files stay loadable.
2. **`engine/src/template.rs`**:
   - Register any new template prefixes in `resolve_expr`.
   - Update `collect_spec_expressions`, `extract_referenced_node_keys*`, and `extract_referenced_js_keys*` for any new expression fields.
3. **`engine/src/flow_runner.rs`**:
   - Extend `validate_flow` (and `validate_flow_with_project` if referencing other flows) with `compute_allowed_upstream_keys` checks.
   - Add executor branch inside `run_flow_task`, capture `SentRequestSnapshot` (redacting `secrets`), populate `StepOutput`, and record `AttemptSnapshot`.
   - Preserve `per_run` JS cache invalidation whenever an upstream node re-runs (`snap.context.js` entries referencing `nodes.<node.key>` are evicted before re-evaluating).
4. **`engine/src/main.rs` & `engine/src/cli.rs`**:
   - Expose new JSON-RPC methods in `main.rs` if required by the UI, keeping `save_workspace` updating `self.workspace_mtime`.
   - Ensure `cli.rs` stays in parity (or gracefully reports host-only callbacks like `ssh_exec`).
5. **WebView UI**:
   - Mirror the new struct/fields in `web/src/types.ts`.
   - Add suggestions in `web/src/variableOptions.ts`.
   - Render node card badge, add-node button, and right inspector editor in `web/src/components/FlowCanvasWorkbench.tsx`.

## 3. Implemented Scheme 2 (`For-Each` Dynamic Iteration + Engine Hardening)

Implemented and active across `engine`, `web`, and `validate_flow.py`:

1. **`ForEachPolicy` on `FlowNode` (`models.rs` + `types.ts`)**:
   - Fields: `enabled: bool`, `items_expr: String`, `item_var: String` (default `"item"`), `max_concurrency: usize` (default `4`), `failure_policy: String` (default `"fail_fast"`).
   - Resolves `items_expr` (supporting `{{json:...}}`, `{{...}}`, bare `inputs.*`, or JSON array literals) into a `Value::Array` (max 500 items).
   - Fans out concurrently bounded by `Semaphore`, injects `item_var`, `item`, and `itemIndex`, aggregates `StepOutput.body = { "count", "passedCount", "failedCount", "items": [...] }`, and stores sorted per-item `AttemptSnapshot`s.
2. **Per-Script Singleflight Lock (`http_exec.rs` + `flow_runner.rs`)**:
   - `JsSingleflight` attached to `FlowMeta` and `ScriptCatalog` ensures concurrent `parallel_group` / `For-Each` callers hitting an uncached `per_run` JS script only execute it once.
   - `invalidate_dependent_js_scripts` evicts dependent `per_run` scripts (including `Object.values(inputs.nodes...)` scanners on `single`/`resume` reruns) from both `context.js` and `JsSingleflight`.
3. **`lookup_in_map` Bracket Indexing Upgrade (`template.rs`)**:
   - Upgraded `lookup_in_map` and `steps.*` lookup to use `split_key_tail`, supporting top-level bracket indexing on `step.extracted` and `ctx.inputs`.
4. **Pre-Seeded Random K8s Selector + `NodeConfig[]` Scripts (`baas_suite.rs`)**:
   - `baas_random_k8s_hosts` (`vpCount`/`nvpCount` Fisher–Yates shuffle -> `items[]`) and `baas_foreach_nodes_plan` (`per_run` -> `{ runTag, chainName, namespaceName, clusterHostId, count, nodes }`).
5. **Frontend (`FlowCanvasWorkbench.tsx` + `variableOptions.ts`)**:
   - `For-Each 动态列表遍历` inspector section, node card badge, live `attempt/maxAttempts` progress, per-item `AttemptSnapshot` labels, and `buildForEachItemVariableOptions` autocomplete.

## 4. Build, Verification & Code Style Rules

- **Zero code comments**: Never leave `//`, `/* */`, `{/* */}`, or `#` comments in source files unless explicitly requested.
- **Unit tests**:
  ```bash
  cargo test --manifest-path plugins/com.orbit.testing/engine/Cargo.toml
  ```
- **Build & install**:
  ```bash
  ./scripts/build-testing-plugin.sh --install
  "$HOME/Library/Application Support/orbit/plugins/com.orbit.testing/bin/orbit-testing-engine" list
  ```
- **Never** kill a running `Hostwren.app`. If an older `orbit-testing-engine` daemon remains blocked on stdin after rebuild, report its PID cleanly rather than terminating the host app.
