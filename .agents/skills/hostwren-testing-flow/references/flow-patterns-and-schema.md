# Flow Patterns, JSON Schema & JS Sandbox Reference

All JSON fields serialized by `orbit-testing-engine` use `camelCase`. Missing fields with `#[serde(default)]` fall back to safe defaults on load.

## 1. Core Workspace & Flow JSON Schema

### `WorkspaceState` & `TestProject`
```json
{
  "projects": [
    {
      "id": "proj-example",
      "name": "示例项目",
      "description": "",
      "environments": [
        {
          "id": "env-dev",
          "name": "开发环境",
          "variables": [
            { "id": "v1", "enabled": true, "key": "baseUrl", "value": "http://127.0.0.1:8080", "description": "" }
          ]
        }
      ],
      "activeEnvironmentId": "env-dev",
      "apiFolders": ["01 鉴权", "02 部署/预检查"],
      "requests": [],
      "openRequestIds": [],
      "activeRequestId": null,
      "sharedHeaders": [],
      "sharedAuth": { "kind": "none", "token": "", "username": "", "password": "", "apiKeyName": "", "apiKeyValue": "", "apiKeyIn": "header" },
      "sharedPreScript": "",
      "sharedPostScript": "",
      "folderConfigs": [],
      "openapiSource": null,
      "dbConnections": [],
      "schedules": [],
      "scripts": [],
      "flows": [],
      "activeFlowId": null
    }
  ],
  "activeProjectId": "proj-example",
  "globalScripts": [],
  "webhookChannels": []
}
```

### `JsScriptSpec`
- `cachePolicy`: `"per_run"` (recommended for shared plans across pre-check and execute) or `"always"`.
```json
{
  "id": "pjs-plan",
  "key": "baas_k8s_plan",
  "name": "K8s 随机物理节点与多项 NodeConfig 组装",
  "category": "建链参数生成",
  "description": "",
  "cachePolicy": "per_run",
  "code": "const nodeConfigs = []; return { chainName: 'demo', nodes: nodeConfigs };"
}
```

### `ApiRequestSpec` & `AuthConfig`
- `auth.kind`: `"inherit"` | `"none"` | `"bearer"` | `"basic"` | `"apikey"` (`apiKeyIn`: `"header"` | `"query"`).
- `bodyMode`: `"none"` | `"json"` | `"raw"` | `"urlencoded"` | `"formdata"`.
- `assertions[*].source`: `"status"` | `"json"` | `"body"` | `"header"` | `"duration_ms"`.
- `assertions[*].operator`: `"eq"` | `"ne"` | `"contains"` | `"not_contains"` | `"gt"` | `"lt"` | `"exists"` | `"not_empty"`.
- `extractors[*].source`: `"json"` | `"header"` | `"status"` | `"body"`.

### `FunctionalFlow` & `FlowNotifyPolicy`
```json
{
  "id": "flow-example",
  "name": "示例编排",
  "description": "",
  "defaultEgressServerId": null,
  "inputs": [],
  "nodes": [],
  "edges": [
    { "id": "e1", "source": "node-a", "sourceHandle": "pass", "target": "node-b" }
  ],
  "notifyPolicy": {
    "onFailure": false,
    "onSuccess": false,
    "skipIfNodeNotified": true,
    "channelIds": [],
    "titleTemplate": "",
    "bodyTemplate": "",
    "atAllOnFailure": false,
    "atMobiles": []
  },
  "cookieJarEnabled": true,
  "datasetFormat": "csv",
  "datasetText": ""
}
```

### All 7 `FlowNode.kind` Configs

Common envelope on every `FlowNode`:
```json
{
  "id": "node-1",
  "key": "step_1",
  "parentId": null,
  "kind": "api_step",
  "title": "标题",
  "position": { "x": 100.0, "y": 100.0 },
  "width": 250.0,
  "height": 108.0,
  "maxConcurrency": null,
  "failurePolicy": null,
  "refRequestId": null,
  "request": null,
  "notify": null,
  "delay": null,
  "subFlow": null,
  "ssh": null,
  "db": null,
  "polling": {
    "enabled": false,
    "intervalMs": 2000,
    "maxAttempts": 20,
    "maxDurationMs": 120000,
    "untilAssertions": [],
    "failFastAssertions": []
  }
}
```

Kind-specific payload field:
1. **`api_step`**: `refRequestId` (optional) + `request` (`ApiRequestSpec`) + `polling` (`PollingPolicy`).
2. **`parallel_group`**: `maxConcurrency` (e.g. `4`), `failurePolicy` (`"fail_fast"` | `"continue"`). Children set `parentId: "<group.id>"`.
3. **`webhook_notify`**:
   ```json
   {
     "channelId": null,
     "inlineProvider": "dingtalk",
     "inlineUrl": "",
     "inlineSecret": "",
     "messageFormat": "markdown",
     "level": "auto",
     "titleTemplate": "",
     "bodyTemplate": "",
     "atAll": false,
     "atMobiles": []
   }
   ```
   Supported providers: `"dingtalk"`, `"feishu"`, `"custom"` (`hostwren.webhook/v1`).
4. **`delay`**: `{ "delayMs": "1000" }` (supports template expressions referencing upstream nodes).
5. **`sub_flow`**: `{ "flowId": "flow-child" }` (must not introduce cycles across `project.flows`).
6. **`ssh_exec`**: `{ "serverId": null, "command": "echo ok", "timeoutMs": 15000, "assertions": [] }` (requires live host `host.ssh.exec` callback; unavailable in headless CLI).
7. **`db_query`**: `{ "connectionId": null, "sql": "SELECT 1", "readOnly": true, "timeoutMs": 15000, "maxRows": 100, "assertions": [] }`.

## 2. JavaScriptCore Sandbox API Cheatsheet

### JS Library Scripts (`JsScriptSpec.code`)
Wrapped in:
```js
function(inputs, env, nodes, crypto, uuid, btoa, atob, console) {
  "use strict";
  ...
}
```
- **Reserved names (never re-declare with `const`/`let`/`var`/`function`)**: `inputs`, `env`, `nodes`, `crypto`, `uuid`, `btoa`, `atob`, `console`.
- `inputs.env` / `env`: read-only map of active environment variables (plus runtime `hw.env.set` updates).
- `inputs.nodes.<key>` / `nodes.<key>`: response JSON merged with `$extracted` fields plus `$status`, `$headers`, `$extracted`, `$raw`.
- `crypto.aes128CbcHex(plain, key)`, `crypto.sha256(text)`, `crypto.hmacSha256(key, text)`, `crypto.md5(text)`.
- `uuid()`, `btoa(text)`, `atob(text)`, `console.log/info/warn/error(...)` (up to 120 entries).
- Timeout: 1500 ms.

### `preScript` (`ApiRequestSpec.preScript`)
- `hw.env.get(k)`, `hw.env.set(k, v)`, `hw.env.unset(k)` (aliased on `pm.environment` and `pm.variables`).
- `hw.request`: `{ method, url, headers, query, bodyText, setHeader(k, v), removeHeader(k), setQuery(k, v), setBody(v) }`.
- `pm.request.headers.{add, upsert, remove}`.
- Timeout: 2000 ms.

### `postScript` (`ApiRequestSpec.postScript`)
- `hw.env.get(k)`, `hw.env.set(k, v)`, `hw.env.unset(k)`.
- `hw.response`: `{ status, durationMs, headers, text, json() }`.
- `hw.extract(key, value)` — stores structured JSON value in `step.extracted[key]` (accessible via `{{inputs.nodes.<stepKey>.<key>.<field>}}` or `$extracted.<key>`).
- `hw.assert(cond, message)` / `pm.test(name, fn)` / `pm.expect(actual).to.{equal, eql, include}(expected)`.
- Timeout: 2000 ms.

## 3. Atomic Patcher Template (BaaS K8s Random 4-VP Pattern)

Pattern verified on `flow-nfxfhkxs` (`部署联盟链`):
- `step_1` (`postScript`): refresh JWT into `hw.env.set('token', tok)`.
- `step_6` (`postScript`): Fisher–Yates shuffle on `deployable !== false`, export `hw.extract('pick', { n0, n1, n2, n3, list })`.
- `grp-nf-lic` (`parallel_group`, `maxConcurrency: 4`, `failurePolicy: "fail_fast"`): 4 child steps `lic_1..lic_4` querying `GET /api/v1/host/licenses?hostId={{inputs.nodes.step_6.pick.n0..3.hostId}}&mode=deploy&nodeType=VP&pageIndex=1&pageSize=100`.
- `pjs-baas-k8s-plan` (`key: "baas_k8s_plan"`, `cachePolicy: "per_run"`): reads `inputs.nodes.step_5`, `inputs.nodes.step_6.pick.list`, and `inputs.nodes.lic_1..lic_4`; keeps parent cluster `hostId` on `nodeConfigs[i].hostId` while placing physical node `nodename`/`nodeUid` into `k8sOptions`; strips `\s*\(default\)\s*$` from `storageClasses`; deduplicates non-`none` Licenses; returns `{ chainName, nodes: nodeConfigs }`.
- `step_7` (`deploy/check`) and `step_8` (`chain/deploy`): share identical JSON body containing `"chainName": "{{inputs.js.baas_k8s_plan.chainName}}"` and `"nodes": "{{json:inputs.js.baas_k8s_plan.nodes}}"`.
- `step_9` (`polling`: `intervalMs: 5000`, `maxAttempts: 72`, `untilAssertions`: `data.status eq 0` & `data.actionStatus.status eq 2`, `failFastAssertions`: `data.actionStatus.status eq 3`) -> `step_10` -> `step_11`.

Minimal atomic write helper:
```python
import json, os, tempfile

def atomic_write_json(path, data):
    directory = os.path.dirname(path)
    fd, tmp_path = tempfile.mkstemp(prefix=".workspace-", suffix=".json", dir=directory)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(data, f, ensure_ascii=False, indent=2)
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp_path, path)
    except Exception:
        if os.path.exists(tmp_path):
            os.unlink(tmp_path)
        raise
```
