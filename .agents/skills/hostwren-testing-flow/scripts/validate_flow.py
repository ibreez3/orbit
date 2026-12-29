import argparse
import json
import os
import re
import sys
from collections import deque

DEFAULT_WORKSPACE = os.path.expanduser(
    "~/Library/Application Support/orbit/plugins/.data/com.orbit.testing/workspace.json"
)
VALID_KINDS = {
    "api_step",
    "parallel_group",
    "webhook_notify",
    "delay",
    "sub_flow",
    "ssh_exec",
    "db_query",
}
RESERVED_NODE_KEYS = {"env", "nodes", "js"}
RESERVED_ITEM_VARS = {"env", "nodes", "js", "run", "failure"}
RESERVED_JS_PARAMS = r"\b(?:const|let|var|function)\s+(?:inputs|env|nodes|crypto|uuid|btoa|atob|console)\b"
TEMPLATE_RE = re.compile(r"\{\{(.*?)\}\}")
JS_NODES_DOT_RE = re.compile(r"(?:^|[^.\w])nodes\.([A-Za-z0-9_-]+)")
JS_INPUTS_NODES_RE = re.compile(r"inputs\.nodes\.([A-Za-z0-9_-]+)")


def split_key_tail(path):
    dot = path.find(".")
    brk = path.find("[")
    if dot != -1 and (brk == -1 or dot < brk):
        return path[:dot], path[dot + 1 :]
    if brk != -1:
        return path[:brk], path[brk:]
    return path, None


def collect_exprs(texts):
    exprs = []
    for text in texts:
        if not isinstance(text, str) or not text:
            continue
        for raw in TEMPLATE_RE.findall(text):
            cleaned = raw.strip()
            if cleaned.startswith("json:"):
                cleaned = cleaned[5:].strip()
            if cleaned:
                exprs.append(cleaned)
    return exprs


def collect_node_texts(node, req_by_id):
    kind = node.get("kind")
    if kind == "webhook_notify":
        cfg = node.get("notify") or {}
        return [cfg.get("titleTemplate", ""), cfg.get("bodyTemplate", ""), cfg.get("inlineUrl", "")]
    if kind == "ssh_exec":
        cfg = node.get("ssh") or {}
        return [cfg.get("command", "")]
    if kind == "db_query":
        cfg = node.get("db") or {}
        return [cfg.get("sql", "")]
    if kind == "delay":
        cfg = node.get("delay") or {}
        return [cfg.get("delayMs", "")]
    if kind != "api_step":
        return []
    texts = []
    fe = node.get("forEach") or {}
    if fe.get("enabled") and fe.get("itemsExpr"):
        raw_expr = str(fe.get("itemsExpr", "")).strip()
        if "{{" in raw_expr:
            texts.append(raw_expr)
        else:
            texts.append("{{" + raw_expr + "}}")
    spec = node.get("request")
    if spec is None and node.get("refRequestId"):
        spec = req_by_id.get(node["refRequestId"])
    if not isinstance(spec, dict):
        return texts
    texts.extend([spec.get("url", ""), spec.get("bodyText", "")])
    for field in ("params", "headers", "bodyForm"):
        for item in spec.get(field) or []:
            if item.get("enabled", True):
                texts.append(item.get("key", ""))
                texts.append(item.get("value", ""))
    auth = spec.get("auth") or {}
    for field in ("token", "username", "password", "apiKeyName", "apiKeyValue"):
        texts.append(auth.get(field, ""))
    return texts


def compute_allowed_upstream_keys(flow, node_id):
    nodes = flow.get("nodes") or []
    edges = flow.get("edges") or []
    by_id = {n["id"]: n for n in nodes}
    target = by_id.get(node_id)
    if not target:
        return set()
    start_top_id = target.get("parentId") or target["id"]
    allowed = set()
    visited = set()
    queue = deque()
    for edge in edges:
        if edge.get("target") == start_top_id:
            queue.append(edge.get("source"))
    while queue:
        cur_id = queue.popleft()
        if cur_id in visited:
            continue
        visited.add(cur_id)
        node = by_id.get(cur_id)
        if node:
            allowed.add(node.get("key", ""))
            if node.get("kind") == "parallel_group":
                for child in nodes:
                    if child.get("parentId") == node["id"]:
                        allowed.add(child.get("key", ""))
        for edge in edges:
            if edge.get("target") == cur_id:
                queue.append(edge.get("source"))
    return allowed


def check_sub_flow_cycles(project):
    flows = project.get("flows") or []
    by_id = {f["id"]: f for f in flows}
    errors = []
    visited = set()

    def dfs(fid, stack):
        if fid in stack:
            errors.append(f"子流程存在循环引用: {' -> '.join(stack + [fid])}")
            return
        if fid in visited or fid not in by_id:
            return
        flow = by_id[fid]
        next_stack = stack + [fid]
        for node in flow.get("nodes") or []:
            if node.get("kind") == "sub_flow":
                target_id = ((node.get("subFlow") or {}).get("flowId") or "").strip()
                if target_id:
                    dfs(target_id, next_stack)
        visited.add(fid)

    for flow in flows:
        dfs(flow["id"], [])
    return errors


def validate_flow(project, flow, global_scripts):
    errors = []
    warnings = []
    nodes = flow.get("nodes") or []
    edges = flow.get("edges") or []
    reqs = project.get("requests") or []
    req_by_id = {r["id"]: r for r in reqs}
    scripts_by_key = {}
    for s in global_scripts or []:
        if s.get("key"):
            scripts_by_key[s["key"]] = s
    for s in project.get("scripts") or []:
        if s.get("key"):
            scripts_by_key[s["key"]] = s

    by_id = {}
    seen_keys = set()
    for node in nodes:
        nid = node.get("id", "")
        key = (node.get("key") or "").strip()
        kind = node.get("kind", "")
        title = node.get("title", nid)
        by_id[nid] = node
        if not key:
            errors.append(f"节点「{title}」缺少 key")
        elif key in RESERVED_NODE_KEYS:
            errors.append(f"节点「{title}」使用了保留关键字 key: {key}")
        elif key in seen_keys:
            errors.append(f"画布存在重复节点 key: {key}")
        else:
            seen_keys.add(key)
        if kind not in VALID_KINDS:
            errors.append(f"节点「{title}」({key}) 的 kind 非法: {kind}")

    top_ids = {n["id"] for n in nodes if not n.get("parentId")}
    for node in nodes:
        pid = node.get("parentId")
        if pid:
            parent = by_id.get(pid)
            if not parent:
                errors.append(f"子节点「{node.get('key')}」的 parentId 不存在: {pid}")
            elif parent.get("kind") != "parallel_group" or parent.get("parentId"):
                errors.append(f"子节点「{node.get('key')}」的父节点必须是顶层 parallel_group: {pid}")

    indeg = {nid: 0 for nid in top_ids}
    adj = {nid: [] for nid in top_ids}
    for edge in edges:
        src = edge.get("source")
        dst = edge.get("target")
        handle = edge.get("sourceHandle", "pass")
        if handle not in ("pass", "fail"):
            errors.append(f"连线 {edge.get('id')} sourceHandle 非法: {handle}")
        if src not in top_ids or dst not in top_ids:
            errors.append(f"连线 {edge.get('id')} 必须连接两个存在的顶层节点 ({src} -> {dst})")
            continue
        indeg[dst] += 1
        adj[src].append(dst)

    q = deque([nid for nid, d in indeg.items() if d == 0])
    visited_count = 0
    while q:
        u = q.popleft()
        visited_count += 1
        for v in adj[u]:
            indeg[v] -= 1
            if indeg[v] == 0:
                q.append(v)
    if visited_count != len(top_ids):
        errors.append("功能编排图中存在循环依赖，请移除环路并改用节点内置轮询策略")

    for node in nodes:
        nid = node["id"]
        key = node.get("key", nid)
        kind = node.get("kind")
        title = node.get("title", key)
        if kind == "api_step":
            fe = node.get("forEach") or {}
            if fe.get("enabled"):
                if not str(fe.get("itemsExpr") or "").strip():
                    errors.append(f"api_step「{title}」({key}) 启用了 For-Each，但缺少 itemsExpr")
                item_var = str(fe.get("itemVar") or "item").strip()
                if item_var in RESERVED_ITEM_VARS:
                    errors.append(f"api_step「{title}」({key}) 的 For-Each itemVar 使用了保留关键字: {item_var}")
            spec = node.get("request")
            ref_id = node.get("refRequestId")
            if spec is None:
                if not ref_id or ref_id not in req_by_id:
                    errors.append(f"api_step「{title}」({key}) 既无内联 request，引用的 {ref_id} 也不在项目内")
                    continue
                spec = req_by_id[ref_id]
            body_mode = spec.get("bodyMode", "none")
            body_text = (spec.get("bodyText") or "").strip()
            if body_mode == "json" and body_text:
                try:
                    json.loads(body_text)
                except json.JSONDecodeError as exc:
                    errors.append(f"api_step「{title}」({key}) 的 JSON 请求体无法解析: {exc}")

        allowed = compute_allowed_upstream_keys(flow, nid)
        exprs = collect_exprs(collect_node_texts(node, req_by_id))
        for expr in exprs:
            ref_node_key = None
            tail = None
            if expr.startswith("inputs.nodes."):
                ref_node_key, tail = split_key_tail(expr[len("inputs.nodes.") :].strip())
            elif expr.startswith("steps."):
                rest = expr[len("steps.") :].strip()
                if "." in rest:
                    ref_node_key, tail = rest.split(".", 1)
            if ref_node_key:
                if ref_node_key not in allowed:
                    errors.append(
                        f"节点「{title}」({key}) 引用了非上游祖先节点「{ref_node_key}」(expr={expr})"
                    )
            if expr.startswith("inputs.js."):
                skey, _ = split_key_tail(expr[len("inputs.js.") :].strip())
                script = scripts_by_key.get(skey)
                if not script:
                    errors.append(f"节点「{title}」({key}) 引用的 JS 脚本不存在: {skey}")
                    continue
                code = script.get("code") or ""
                hit = re.search(RESERVED_JS_PARAMS, code)
                if hit:
                    errors.append(
                        f"JS 脚本「{skey}」声明了 JSC 沙箱保留参数名: {hit.group(0)}"
                    )
                js_refs = set(JS_INPUTS_NODES_RE.findall(code)) | set(JS_NODES_DOT_RE.findall(code))
                for ref_k in sorted(js_refs):
                    if ref_k in seen_keys and ref_k not in allowed:
                        errors.append(
                            f"节点「{title}」({key}) 引用的 JS 脚本「{skey}」访问了非上游节点「{ref_k}」"
                        )

    return errors, warnings


def match_item(item, query):
    q = query.strip()
    return item.get("id") == q or item.get("name") == q or q in (item.get("name") or "")


def main():
    parser = argparse.ArgumentParser(description="Validate Hostwren testing workbench flows.")
    parser.add_argument("--workspace", default=DEFAULT_WORKSPACE)
    parser.add_argument("--project", default="")
    parser.add_argument("--flow", default="")
    args = parser.parse_args()

    with open(args.workspace, "r", encoding="utf-8") as f:
        ws = json.load(f)

    projects = ws.get("projects") or []
    if not projects:
        print("ERROR: workspace.json 中没有任何项目", file=sys.stderr)
        sys.exit(1)

    global_scripts = ws.get("globalScripts") or []
    target_projects = [p for p in projects if not args.project or match_item(p, args.project)]
    if not target_projects:
        print(f"ERROR: 未找到项目: {args.project}", file=sys.stderr)
        sys.exit(1)

    matched_flows = 0
    total_errors = 0
    for proj in target_projects:
        sub_errs = check_sub_flow_cycles(proj)
        for err in sub_errs:
            print(f"ERROR [{proj.get('name')}]: {err}", file=sys.stderr)
            total_errors += 1
        for flow in proj.get("flows") or []:
            if args.flow and not match_item(flow, args.flow):
                continue
            matched_flows += 1
            errors, warnings = validate_flow(proj, flow, global_scripts)
            for w in warnings:
                print(f"WARN [{proj.get('name')} / {flow.get('name')}]: {w}")
            for e in errors:
                print(f"ERROR [{proj.get('name')} / {flow.get('name')}]: {e}", file=sys.stderr)
                total_errors += 1
            if not errors:
                print(
                    f"FLOW_VALIDATED_OK project={proj.get('name')} flow={flow.get('name')} "
                    f"id={flow.get('id')} nodes={len(flow.get('nodes') or [])} edges={len(flow.get('edges') or [])}"
                )

    if matched_flows == 0:
        print("ERROR: 未匹配到任何编排流程", file=sys.stderr)
        sys.exit(1)
    if total_errors > 0:
        print(f"VALIDATION_FAILED errors={total_errors}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
