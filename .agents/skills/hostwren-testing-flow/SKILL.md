---
name: hostwren-testing-flow
description: Build, validate, debug, and extend DAG functional test flows (功能编排), API requests, environments, and JS scripts in the Hostwren Testing Workbench plugin (com.orbit.testing). Use when creating multi-interface E2E pipelines (random candidate selection, parallel groups, per_run JS multi-item payload assembly with {{json:...}}, timed polling, gate assertions, DingTalk/Feishu/custom Webhooks) or when extending plugins/com.orbit.testing with new orchestration capabilities (such as For-Each iteration or new canvas node types).
---

# Hostwren Testing Flow Orchestration

Use this skill for two workflows:
1. **Building or debugging functional orchestration flows (`FunctionalFlow`)** inside Hostwren Testing Workbench (`com.orbit.testing`).
2. **Extending `plugins/com.orbit.testing`** (Rust engine + React/`@xyflow/react` canvas) with new orchestration features.

## 1. Runtime Paths, Hot-Reload & CLI

| Item | Path / Command |
| :--- | :--- |
| Live workspace JSON | `~/Library/Application Support/orbit/plugins/.data/com.orbit.testing/workspace.json` |
| Latest run snapshots | `~/Library/Application Support/orbit/plugins/.data/com.orbit.testing/runs/<flowId>_latest.json` |
| Archived runs (30 max) | `~/Library/Application Support/orbit/plugins/.data/com.orbit.testing/runs/history/` |
| Installed CLI binary | `"$HOME/Library/Application Support/orbit/plugins/com.orbit.testing/bin/orbit-testing-engine"` |
| Repo plugin source | `plugins/com.orbit.testing/{engine,web}` |

CLI subcommands:
```bash
ENGINE="$HOME/Library/Application Support/orbit/plugins/com.orbit.testing/bin/orbit-testing-engine"
"$ENGINE" list [--data-dir <dir>]
"$ENGINE" run --flow <id_or_name> [--project <id_or_name>] [--env <id_or_name>] \
  [--dataset <file.csv|file.json>] [--var KEY=VAL ...] \
  [--report-md <path>] [--report-html <path>] [--junit <path>] [--data-dir <dir>]
```

**Hot-reload rule**: Always patch `workspace.json` atomically (`tempfile.mkstemp(dir=...)` -> `flush` -> `os.fsync` -> `os.replace`). The running `orbit-testing-engine` daemon checks `workspace.json` `mtime` during its 3-second `engine.tick` poll and pushes `{ schedulesUpdated: true, workspace, latestRuns }` to open WebView tabs automatically. **Never** `kill` or `pkill` `Hostwren.app`.

## 2. 6-Step SOP for Building a Functional Flow

1. **Project & Asset Scoping (`TestProject`)**
   - Isolate `environments`, multi-level `apiFolders` (normalized `/`-separated paths like `"04 联盟链部署/正式部署"`), `requests`, `sharedAuth`/`sharedHeaders`/`folderConfigs`, `scripts`, and `flows` inside the target `TestProject`.
   - Keep `flow.nodes[*].refRequestId` pointing only to requests in the same project (or embed inline `request`).

2. **DAG Topology & Node Selection**
   - Pick from the 7 supported `FlowNode.kind` values: `api_step`, `parallel_group`, `webhook_notify`, `delay`, `sub_flow`, `ssh_exec`, `db_query`.
   - Connect top-level nodes (`parentId: null`) only via `FlowEdge` (`sourceHandle`: `"pass"` or `"fail"`).
   - Cycles in `flow.edges` and `sub_flow` references are rejected; use `api_step.polling` to wait for asynchronous state transitions.

3. **Scheme A Variable Wiring & Native JSON Injection**
   - Environment (including runtime `hw.env.set` overrides): `{{inputs.env.<key>}}`
   - Upstream node output: `{{inputs.nodes.<nodeKey>.<jsonPath|autoLeaf|$status|$headers.X|$extracted.X|$raw>}}`
   - Project/global JS script library output: `{{inputs.js.<scriptKey>.<jsonPath>}}`
   - `For-Each` iteration variables (on `api_step` with `forEach.enabled: true`): `{{inputs.<itemVar>.*}}` / `{{inputs.item.*}}` / `{{inputs.itemIndex}}` (shorthand `{{item.*}}` and `{{itemIndex}}` also resolve)
   - Built-in dynamic variables: `{{$timestamp}}`, `{{$timestampMs}}`, `{{$isoTimestamp}}`, `{{$date}}`, `{{$uuid}}`, `{{$shortId}}`, `{{$randomInt:min,max}}`, `{{$randomString:len}}`, `{{$randomIp}}`, `{{$randomEmail}}`, `{{aes128cbc_hex:plain,key}}`
   - **Native JSON injection** (`bodyMode == "json"`): `"nodes": "{{json:inputs.js.<scriptKey>.nodes}}"` injects the raw JSON array, object, number, or boolean directly instead of stringifying it.

4. **Apply the Four Reusable Orchestration Patterns**
   - **Auth hot-refresh**: Add `postScript` to the login step:
     ```js
     const tok = hw.response.json()?.data?.token;
     if (tok) hw.env.set('token', tok);
     ```
   - **Candidate pool random selection + `parallel_group` fan-out**: In the upstream list query's `postScript`, filter eligible candidates, run Fisher–Yates shuffle, and call `hw.extract('pick', { n0, n1, ..., list })`. Add a `parallel_group` whose child steps query per-candidate resources using `{{inputs.nodes.<poolKey>.pick.n0.<idField>}}` (keep derived item IDs distinct from parent cluster IDs).
   - **`per_run` shared multi-item payload assembly**: Store a project `JsScriptSpec` with `cachePolicy: "per_run"` that reads upstream pool and parallel-group responses (`inputs.nodes.*`), deduplicates exclusive vs shared resources, sanitizes display suffixes (e.g. stripping `" (default)"`), and returns `{ chainName, nodes: nodeConfigs }`. Bind `"nodes": "{{json:inputs.js.<planKey>.nodes}}"` identically in both pre-check (`deploy/check`) and formal execution (`chain/deploy`). Re-running an upstream node invalidates dependent `per_run` cache entries automatically.
   - **`For-Each` dynamic iteration + pre-seeded random K8s scripts (Scheme 2)**: Enable `forEach` (`itemsExpr`, `itemVar`, `maxConcurrency`, `failurePolicy`) on any `api_step` to fan out over a JSON array (up to 500 items). For BaaS K8s multi-node pipelines, reuse pre-seeded `baas_random_k8s_hosts` (`vpCount`/`nvpCount` Fisher–Yates shuffle -> `items[]`) as the `For-Each` source on `18 /api/v1/host/licenses`, then feed `lic_foreach.items[]` into `baas_foreach_nodes_plan` (`per_run` + `JsSingleflight` -> `{ chainName, namespaceName, nodes }`). Aggregated `StepOutput.body` exposes `{ count, passedCount, failedCount, items: [{ index, item, status, passed, durationMs, body, data, extracted }] }`.
   - **Timed polling -> acceptance -> Webhook alerting**: Configure `polling` (`intervalMs`, `maxAttempts`, `maxDurationMs`, `untilAssertions` for terminal success, `failFastAssertions` for immediate abort on terminal error), chain post-action verification steps, and attach `FlowNotifyPolicy` (`skipIfNodeNotified: true`) or `fail`-handle `webhook_notify` nodes (DingTalk, Feishu, or custom `hostwren.webhook/v1`).

5. **Static Validation**
   - Run [validate_flow.py](./scripts/validate_flow.py) against the live or target workspace:
     ```bash
     python3 .agents/skills/hostwren-testing-flow/scripts/validate_flow.py --flow <id_or_name>
     "$HOME/Library/Application Support/orbit/plugins/com.orbit.testing/bin/orbit-testing-engine" list
     ```

6. **Safe Execution & Diagnosis**
   - Never run mutating or deploying flows against live remote environments (such as `10.1.101.141:8888`) unless the user explicitly requests it.
   - Verify with local mock/sandbox environments or read-only steps first.
   - On failure, inspect `runs/<flowId>_latest.json` focusing on `nodeStates.<id>.attempts[-1].sentRequest.curl`, `unreplacedVars`, `assertions`, and `context.nodes.<key>.scriptLogs`.

## 3. Mandatory Pitfalls Checklist

1. **JSC reserved parameter names**: JS library scripts are wrapped in `function(inputs, env, nodes, crypto, uuid, btoa, atob, console) { "use strict"; ... }`. Never declare top-level `const`, `let`, `var`, or `function` with any of those 8 names (use `nodeConfigs`, not `nodes`).
2. **Strict upstream ancestor rule**: Every `{{inputs.nodes.<X>.*}}` (and `inputs.nodes.<X>` in referenced JS scripts when `<X>` is a key in that flow) must refer to a topological ancestor in `flow.edges` or a child of an ancestor `parallel_group`. Node `key`s must be unique and cannot be `env`, `nodes`, or `js`. `forEach.itemVar` cannot be `env`, `nodes`, `js`, `run`, or `failure`.
3. **`parallel_group` geometry & edges**: Groups have `parentId: null`; children set `parentId: "<group.id>"` with relative positions (`x: 16`, `y: 74 + idx * 112`, group `width: 276`, `height: 78 + count * 112`). `flow.edges` connect top-level nodes only.
4. **Concurrent `per_run` JS & bracket indexing**: Both are now natively supported — `JsSingleflight` guarantees concurrent `parallel_group`/`For-Each` callers evaluate an uncached `per_run` JS script only once, and `lookup_in_map` uses `split_key_tail` so top-level `extracted` arrays (e.g. `{{inputs.nodes.step_6.picked[0].hostId}}`) resolve directly.

## 4. References & Scripts

- Schema, JS sandbox API, and reusable Python atomic patcher: [flow-patterns-and-schema.md](./references/flow-patterns-and-schema.md)
- Extending `plugins/com.orbit.testing` (module map, new node checklist, Scheme 2 `For-Each` blueprint): [extending-engine-and-canvas.md](./references/extending-engine-and-canvas.md)
- Dependency-free flow/DAG/variable/JS validator: [validate_flow.py](./scripts/validate_flow.py)
