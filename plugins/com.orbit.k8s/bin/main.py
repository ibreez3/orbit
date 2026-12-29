import base64
import datetime
import json
import os
import re
import shlex
import shutil
import ssl
import subprocess
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request
import uuid

SAFE_TOKEN_RE = re.compile(r"^[A-Za-z0-9._:@/+=-]{1,128}$")
SAFE_NS_RE = re.compile(r"^[a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?$")
SAFE_NAME_RE = re.compile(r"^[A-Za-z0-9]([-A-Za-z0-9._]{0,251}[A-Za-z0-9])?$")
SAFE_SELECTOR_RE = re.compile(r"^[A-Za-z0-9._/=!,() -]{1,256}$")
SAFE_PATH_RE = re.compile(r"^[^\x00\r\n]{1,512}$")

KIND_MAP = {
    "sec": "secret",
    "secret": "secret",
    "secrets": "secret",
    "po": "pod",
    "pod": "pod",
    "pods": "pod",
    "deploy": "deployment",
    "deployment": "deployment",
    "deployments": "deployment",
    "sts": "statefulset",
    "statefulset": "statefulset",
    "statefulsets": "statefulset",
    "ds": "daemonset",
    "daemonset": "daemonset",
    "daemonsets": "daemonset",
    "rs": "replicaset",
    "replicaset": "replicaset",
    "replicasets": "replicaset",
    "cm": "configmap",
    "configmap": "configmap",
    "configmaps": "configmap",
    "svc": "service",
    "service": "service",
    "services": "service",
    "ing": "ingress",
    "ingress": "ingress",
    "ingresses": "ingress",
    "no": "node",
    "node": "node",
    "nodes": "node",
    "ns": "namespace",
    "namespace": "namespace",
    "namespaces": "namespace",
    "pv": "persistentvolume",
    "persistentvolume": "persistentvolume",
    "persistentvolumes": "persistentvolume",
    "pvc": "persistentvolumeclaim",
    "persistentvolumeclaim": "persistentvolumeclaim",
    "persistentvolumeclaims": "persistentvolumeclaim",
    "sa": "serviceaccount",
    "serviceaccount": "serviceaccount",
    "serviceaccounts": "serviceaccount",
    "ev": "event",
    "event": "event",
    "events": "event",
    "cj": "cronjob",
    "cronjob": "cronjob",
    "cronjobs": "cronjob",
    "job": "job",
    "jobs": "job",
    "cr": "clusterrole",
    "clusterrole": "clusterrole",
    "clusterroles": "clusterrole",
    "crb": "clusterrolebinding",
    "clusterrolebinding": "clusterrolebinding",
    "clusterrolebindings": "clusterrolebinding",
    "rb": "rolebinding",
    "rolebinding": "rolebinding",
    "rolebindings": "rolebinding",
    "role": "role",
    "roles": "role",
}

CLUSTER_SCOPED_KINDS = {
    "node",
    "namespace",
    "persistentvolume",
    "clusterrole",
    "clusterrolebinding",
    "customresourcedefinition",
    "mutatingwebhookconfiguration",
    "validatingwebhookconfiguration",
    "storageclass",
    "ingressclass",
    "priorityclass",
}

REST_RESOURCES = {
    "namespace": ("", "v1", "namespaces", False),
    "node": ("", "v1", "nodes", False),
    "pod": ("", "v1", "pods", True),
    "service": ("", "v1", "services", True),
    "configmap": ("", "v1", "configmaps", True),
    "secret": ("", "v1", "secrets", True),
    "event": ("", "v1", "events", True),
    "persistentvolumeclaim": ("", "v1", "persistentvolumeclaims", True),
    "persistentvolume": ("", "v1", "persistentvolumes", False),
    "serviceaccount": ("", "v1", "serviceaccounts", True),
    "deployment": ("apps", "v1", "deployments", True),
    "statefulset": ("apps", "v1", "statefulsets", True),
    "daemonset": ("apps", "v1", "daemonsets", True),
    "replicaset": ("apps", "v1", "replicasets", True),
    "ingress": ("networking.k8s.io", "v1", "ingresses", True),
    "job": ("batch", "v1", "jobs", True),
    "cronjob": ("batch", "v1", "cronjobs", True),
}

DATA_DIR = os.environ.get("ORBIT_PLUGIN_DATA_DIR", "")
CB_SEQ = 0


def send_json(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def call_host(method, params):
    global CB_SEQ
    CB_SEQ += 1
    rid = f"cb-{CB_SEQ}"
    send_json({"jsonrpc": "2.0", "id": rid, "method": method, "params": params})
    while True:
        raw = sys.stdin.readline()
        if not raw:
            raise RuntimeError("宿主连接已关闭")
        msg = json.loads(raw)
        if msg.get("id") == rid:
            if "error" in msg and msg["error"]:
                raise RuntimeError(msg["error"].get("message", "宿主回调失败"))
            return msg.get("result") or {}


def storage_get(key, default=None):
    res = call_host("host.storage.get", {"key": key})
    val = res.get("value")
    return default if val is None else val


def storage_set(key, value):
    call_host("host.storage.set", {"key": key, "value": value})


def secret_get(key):
    res = call_host("host.secrets.get", {"key": key})
    return res.get("value")


def secret_set(key, value):
    call_host("host.secrets.set", {"key": key, "value": value or ""})


def secret_delete(key):
    call_host("host.secrets.delete", {"key": key})


def normalize_kind(raw):
    text = (raw or "").strip().lower()
    if not text or "," in text or "/" in text or text.startswith("-"):
        raise ValueError(f"无效的资源类型: {raw}")
    head = text.split(".", 1)[0]
    if head in KIND_MAP:
        return KIND_MAP[head]
    if not re.match(r"^[a-z][a-z0-9-]{0,62}$", head):
        raise ValueError(f"无效的资源类型: {raw}")
    return head[:-1] if head.endswith("s") and not head.endswith("ss") and len(head) > 2 else head


def validate_ns(ns):
    text = (ns or "").strip()
    if not SAFE_NS_RE.match(text):
        raise ValueError(f"无效的 Namespace: {ns}")
    return text


def validate_name(name):
    text = (name or "").strip()
    if not SAFE_NAME_RE.match(text) or text.startswith("-"):
        raise ValueError(f"无效的资源名称: {name}")
    return text


def validate_selector(selector):
    text = (selector or "").strip()
    if not text:
        return ""
    if text.startswith("-") or not SAFE_SELECTOR_RE.match(text):
        raise ValueError("labelSelector 包含非法字符")
    return text


def validate_opt_value(val, label):
    text = (val or "").strip()
    if not text:
        return ""
    if text.startswith("-") or not SAFE_TOKEN_RE.match(text):
        raise ValueError(f"无效的 {label}: {val}")
    return text


def validate_kubeconfig_path(val):
    text = (val or "").strip()
    if not text:
        return ""
    if text.startswith("-") or not SAFE_PATH_RE.match(text):
        raise ValueError("无效的 kubeconfig 路径")
    return text


def scope_matches(pattern, value):
    p = (pattern or "").strip().lower()
    v = (value or "").strip().lower()
    if not p or not v:
        return False
    if p == "*":
        return True
    if p.endswith("*"):
        return v.startswith(p[:-1])
    return p == v


def check_policy_context(policy_ctx, namespace=None, all_namespaces=False, kind=None, mode="read"):
    if not policy_ctx:
        return
    allowed = policy_ctx.get("allowedScopes") or []
    denied = policy_ctx.get("deniedScopes") or []
    denied_read = {normalize_kind(k) for k in (policy_ctx.get("deniedReadResources") or []) if k}
    denied_write = {normalize_kind(k) for k in (policy_ctx.get("deniedWriteResources") or []) if k}
    access_mode = policy_ctx.get("accessMode") or "read_only"

    if mode != "read" and access_mode != "write_with_approval":
        raise PermissionError("当前集群为仅只读模式")

    if kind:
        norm = normalize_kind(kind)
        if norm in denied_read:
            raise PermissionError(f"策略禁止访问资源类型 {norm}")
        if mode != "read" and norm in denied_write:
            raise PermissionError(f"策略禁止修改资源类型 {norm}")
        if norm in CLUSTER_SCOPED_KINDS and allowed and "*" not in allowed:
            raise PermissionError("当前策略限制 Namespace 范围，禁止访问集群级资源")

    if all_namespaces:
        if (allowed and "*" not in allowed) or denied:
            raise PermissionError("当前策略限制 Namespace 范围，禁止跨全部 Namespace 查询")
        return

    if namespace:
        if any(scope_matches(p, namespace) for p in denied):
            raise PermissionError(f"Namespace {namespace} 被策略禁止")
        if allowed and not any(scope_matches(p, namespace) for p in allowed):
            raise PermissionError(f"Namespace {namespace} 不在允许列表内")
    elif allowed and "*" not in allowed:
        raise PermissionError("当前策略要求显式指定允许的 Namespace")


def cluster_secret_key(cluster_id):
    return f"cluster_secret_{cluster_id}"


def load_clusters():
    clusters = storage_get("clusters", [])
    return clusters if isinstance(clusters, list) else []


def save_clusters(clusters):
    storage_set("clusters", clusters)


def get_ui_state():
    state = storage_get("ui_state", {})
    return state if isinstance(state, dict) else {}


def set_ui_state(state):
    storage_set("ui_state", state)


def find_cluster(cluster_id):
    for item in load_clusters():
        if item.get("id") == cluster_id:
            return item
    raise ValueError(f"未找到集群: {cluster_id}")


def strip_sensitive_annotations(obj):
    if isinstance(obj, dict):
        meta = obj.get("metadata")
        if isinstance(meta, dict):
            ann = meta.get("annotations")
            if isinstance(ann, dict) and "kubectl.kubernetes.io/last-applied-configuration" in ann:
                ann.pop("kubectl.kubernetes.io/last-applied-configuration", None)
        if isinstance(obj.get("items"), list):
            for child in obj["items"]:
                strip_sensitive_annotations(child)
    return obj


def mask_secret_data(obj):
    if isinstance(obj, dict):
        kind = str(obj.get("kind") or "").lower()
        if kind == "secret":
            for field in ("data", "stringData"):
                if isinstance(obj.get(field), dict):
                    obj[field] = {k: "[MASKED]" for k in obj[field].keys()}
        if isinstance(obj.get("items"), list):
            for child in obj["items"]:
                mask_secret_data(child)
    return obj


def parse_age(ts):
    if not ts:
        return "-"
    try:
        dt = datetime.datetime.fromisoformat(ts.replace("Z", "+00:00"))
        delta = max(0, int((datetime.datetime.now(datetime.timezone.utc) - dt).total_seconds()))
        if delta < 60:
            return f"{delta}s"
        if delta < 3600:
            return f"{delta // 60}m"
        if delta < 86400:
            return f"{delta // 3600}h"
        return f"{delta // 86400}d"
    except Exception:
        return "-"


def build_ssh_kubectl_cmd(cluster, args, stdin_bytes=None):
    kbin = validate_kubeconfig_path(cluster.get("kubectlBin") or "kubectl") or "kubectl"
    parts = [kbin]
    raw_kc = cluster.get("remoteKubeconfig") or (cluster.get("kubeconfigPath") if cluster.get("mode") == "local_kube" else "") or ""
    kc = validate_kubeconfig_path(raw_kc)
    if kc:
        parts.extend(["--kubeconfig", kc])
    ctx = validate_opt_value(cluster.get("context") or "", "context")
    if ctx:
        parts.extend(["--context", ctx])
    parts.extend(args)
    quoted = " ".join(shlex.quote(p) for p in parts)
    if stdin_bytes is not None:
        b64 = base64.b64encode(stdin_bytes).decode("ascii")
        return f"printf '%s' {shlex.quote(b64)} | base64 -d | {quoted}"
    return quoted


def read_pem_file(raw_path, base_dir=None):
    p = os.path.expanduser((raw_path or "").strip().strip('"').strip("'"))
    if not p:
        return ""
    if not os.path.isabs(p) and base_dir:
        p = os.path.join(base_dir, p)
    if os.path.isfile(p):
        try:
            with open(p, "r", encoding="utf-8") as fh:
                return fh.read()
        except Exception:
            return ""
    return ""


def decode_b64_utf8(raw):
    if not raw:
        return ""
    try:
        return base64.b64decode(raw).decode("utf-8")
    except Exception:
        return ""


def clean_yaml_scalar(raw):
    text = (raw or "").strip()
    if len(text) >= 2 and text[0] == text[-1] and text[0] in ('"', "'"):
        return text[1:-1].strip()
    return text


def parse_simple_kubeconfig(raw, base_dir=None, context_name=""):
    current_context = ""
    clusters = []
    contexts = []
    users = []
    section = ""
    cur_item = None
    cur_sub = ""
    item_indent = None
    sub_indent = None

    for line in (raw or "").splitlines():
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(line) - len(line.lstrip(" "))
        if indent == 0 and not stripped.startswith("-"):
            if ":" in stripped:
                k, v = stripped.split(":", 1)
                key = k.strip()
                if key == "current-context":
                    current_context = clean_yaml_scalar(v)
                    section = ""
                    cur_item = None
                    cur_sub = ""
                    item_indent = None
                    sub_indent = None
                elif key in ("clusters", "contexts", "users"):
                    section = key
                    cur_item = None
                    cur_sub = ""
                    item_indent = None
                    sub_indent = None
                else:
                    section = ""
                    cur_item = None
                    cur_sub = ""
                    item_indent = None
                    sub_indent = None
            continue

        if section not in ("clusters", "contexts", "users"):
            continue

        is_dash = stripped == "-" or stripped.startswith("- ")
        if is_dash and (item_indent is None or indent <= item_indent):
            item_indent = indent
            cur_item = {}
            cur_sub = ""
            sub_indent = None
            if section == "clusters":
                clusters.append(cur_item)
            elif section == "contexts":
                contexts.append(cur_item)
            else:
                users.append(cur_item)
            after_dash = stripped[1:].strip()
            if after_dash and ":" in after_dash:
                k, v = after_dash.split(":", 1)
                key = k.strip()
                val = clean_yaml_scalar(v)
                if key == "name":
                    cur_item["name"] = val
                elif key in ("cluster", "context", "user") and not val:
                    cur_sub = key
            continue

        if cur_item is None or item_indent is None:
            continue

        if ":" not in stripped:
            continue
        k, v = stripped.split(":", 1)
        key = k.strip()
        val = clean_yaml_scalar(v)
        if indent == item_indent + 2:
            sub_indent = None
            if key == "name":
                cur_item["name"] = val
                cur_sub = ""
            elif key in ("cluster", "context", "user") and not val:
                cur_sub = key
            else:
                cur_sub = ""
        elif cur_sub and indent > item_indent + 2 and not is_dash:
            if sub_indent is None:
                sub_indent = indent
            if indent == sub_indent:
                cur_item.setdefault(cur_sub, {})[key] = val

    available_contexts = [c.get("name", "") for c in contexts if c.get("name")]
    requested_ctx = (context_name or "").strip()
    selected_ctx = None
    if requested_ctx:
        selected_ctx = next((c for c in contexts if c.get("name") == requested_ctx), None)
        if contexts and selected_ctx is None:
            raise ValueError(f"Kubeconfig 中未找到 Context: {requested_ctx}")
    elif current_context:
        selected_ctx = next((c for c in contexts if c.get("name") == current_context), None)
    if selected_ctx is None and contexts:
        selected_ctx = contexts[0]

    ctx_info = (selected_ctx or {}).get("context") or {}
    target_cluster_name = ctx_info.get("cluster") or ""
    target_user_name = ctx_info.get("user") or ""
    default_ns = ctx_info.get("namespace") or ""

    selected_cluster = next((c for c in clusters if c.get("name") == target_cluster_name), None) if target_cluster_name else None
    if selected_cluster is None and not contexts and clusters:
        selected_cluster = clusters[0]

    selected_user = next((u for u in users if u.get("name") == target_user_name), None) if target_user_name else None
    if selected_user is None and not contexts and users:
        selected_user = users[0]

    c_data = (selected_cluster or {}).get("cluster") or {}
    u_data = (selected_user or {}).get("user") or {}

    server = c_data.get("server") or ""
    if not server:
        return None
    ca_data = c_data.get("certificate-authority-data") or ""
    ca_file = c_data.get("certificate-authority") or ""
    insecure = str(c_data.get("insecure-skip-tls-verify") or "").lower() == "true"

    token = u_data.get("token") or ""
    token_file = u_data.get("tokenFile") or ""
    if not token and token_file:
        token = read_pem_file(token_file, base_dir).strip()
    client_cert_data = u_data.get("client-certificate-data") or ""
    client_cert_file = u_data.get("client-certificate") or ""
    client_key_data = u_data.get("client-key-data") or ""
    client_key_file = u_data.get("client-key") or ""

    ca_pem = decode_b64_utf8(ca_data) if ca_data else read_pem_file(ca_file, base_dir)
    client_cert_pem = decode_b64_utf8(client_cert_data) if client_cert_data else read_pem_file(client_cert_file, base_dir)
    client_key_pem = decode_b64_utf8(client_key_data) if client_key_data else read_pem_file(client_key_file, base_dir)
    return {
        "apiServer": server,
        "bearerToken": token,
        "caCert": ca_pem,
        "clientCert": client_cert_pem,
        "clientKey": client_key_pem,
        "insecureSkipTlsVerify": insecure,
        "resolvedContext": (selected_ctx or {}).get("name") or requested_ctx or current_context,
        "defaultNamespace": default_ns,
        "availableContexts": available_contexts,
    }


def load_local_auth(cluster):
    local_mode = cluster.get("localAuthMode") or "kubeconfig_path"
    context_name = (cluster.get("context") or "").strip()
    force_insecure = bool(cluster.get("insecureSkipTlsVerify"))
    raw_secret = secret_get(cluster_secret_key(cluster["id"])) or ""
    if local_mode == "token":
        return {
            "apiServer": (cluster.get("apiServer") or "").strip().rstrip("/"),
            "bearerToken": raw_secret.strip(),
            "caCert": (cluster.get("caCert") or "").strip(),
            "insecureSkipTlsVerify": force_insecure,
        }
    if local_mode == "inline_kubeconfig":
        parsed = parse_simple_kubeconfig(raw_secret, context_name=context_name)
        if parsed:
            if force_insecure:
                parsed["insecureSkipTlsVerify"] = True
            parsed["inlineKubeconfig"] = raw_secret
            return parsed
        return {"inlineKubeconfig": raw_secret, "insecureSkipTlsVerify": force_insecure}
    raw_path = (cluster.get("kubeconfigPath") or "").strip()
    path = os.path.expanduser(raw_path or "~/.kube/config")
    if os.path.isfile(path):
        try:
            with open(path, "r", encoding="utf-8") as fh:
                parsed = parse_simple_kubeconfig(
                    fh.read(),
                    base_dir=os.path.dirname(path),
                    context_name=context_name,
                )
                if parsed:
                    if force_insecure:
                        parsed["insecureSkipTlsVerify"] = True
                    parsed["kubeconfigPath"] = path
                    return parsed
        except ValueError:
            raise
        except Exception:
            pass
    return {"kubeconfigPath": path, "insecureSkipTlsVerify": force_insecure}


def resolve_kubectl_bin(cluster):
    explicit = (cluster.get("kubectlBin") or "").strip()
    if explicit:
        found = shutil.which(explicit)
        if found:
            return found
        exp = os.path.expanduser(explicit)
        if os.path.isfile(exp) and os.access(exp, os.X_OK):
            return exp
        return None
    found = shutil.which("kubectl")
    if found:
        return found
    if os.name == "nt":
        candidates = [
            os.path.join(os.environ.get("ProgramFiles", ""), "Docker", "Docker", "resources", "bin", "kubectl.exe"),
            os.path.join(os.environ.get("LOCALAPPDATA", ""), "Microsoft", "WinGet", "Links", "kubectl.exe"),
            os.path.join(os.environ.get("USERPROFILE", ""), "scoop", "shims", "kubectl.exe"),
            os.path.join(os.environ.get("USERPROFILE", ""), ".kube", "kubectl.exe"),
        ]
    else:
        candidates = [
            "/opt/homebrew/bin/kubectl",
            "/usr/local/bin/kubectl",
            "/usr/bin/kubectl",
            os.path.expanduser("~/.rd/bin/kubectl"),
            os.path.expanduser("~/.local/bin/kubectl"),
            os.path.expanduser("~/bin/kubectl"),
            "/Applications/OrbStack.app/Contents/MacOS/xbin/kubectl",
            "/Applications/Docker.app/Contents/Resources/bin/kubectl",
            "/snap/bin/kubectl",
        ]
    for path in candidates:
        if path and os.path.isfile(path) and (os.name == "nt" or os.access(path, os.X_OK)):
            return path
    return None


def is_private_or_loopback_host(host):
    h = (host or "").strip().lower()
    if not h:
        return False
    if h == "localhost" or h == "::1" or h.endswith(".local"):
        return True
    parts = h.split(".")
    if len(parts) == 4:
        try:
            a, b, _, _ = (int(p) for p in parts)
            return a == 127 or a == 10 or (a == 192 and b == 168) or (a == 172 and 16 <= b <= 31)
        except ValueError:
            return False
    return False


def write_temp_kubeconfig(cluster, auth):
    tmp_root = os.path.join(DATA_DIR, ".tmp") if DATA_DIR else tempfile.gettempdir()
    os.makedirs(tmp_root, exist_ok=True)
    fd, path = tempfile.mkstemp(prefix="kc-", suffix=".yaml", dir=tmp_root)
    try:
        if auth.get("inlineKubeconfig"):
            content = auth["inlineKubeconfig"]
        else:
            api = auth.get("apiServer") or ""
            token = auth.get("bearerToken") or ""
            ca = auth.get("caCert") or ""
            client_cert = auth.get("clientCert") or ""
            client_key = auth.get("clientKey") or ""
            insecure = bool(auth.get("insecureSkipTlsVerify"))
            ca_line = ""
            if ca:
                ca_b64 = base64.b64encode(ca.encode("utf-8")).decode("ascii")
                ca_line = f"\n    certificate-authority-data: {ca_b64}"
            elif insecure:
                ca_line = "\n    insecure-skip-tls-verify: true"
            user_lines = []
            if client_cert and client_key:
                cc_b64 = base64.b64encode(client_cert.encode("utf-8")).decode("ascii")
                ck_b64 = base64.b64encode(client_key.encode("utf-8")).decode("ascii")
                user_lines.append(f"    client-certificate-data: {cc_b64}")
                user_lines.append(f"    client-key-data: {ck_b64}")
            if token:
                user_lines.append(f"    token: {token}")
            user_block = "\n".join(user_lines) if user_lines else "    token: \"\""
            content = (
                "apiVersion: v1\nkind: Config\nclusters:\n- name: orbit\n  cluster:\n"
                f"    server: {api}{ca_line}\n"
                "users:\n- name: orbit\n  user:\n"
                f"{user_block}\n"
                "contexts:\n- name: orbit\n  context:\n    cluster: orbit\n    user: orbit\n"
                "current-context: orbit\n"
            )
        with os.fdopen(fd, "w", encoding="utf-8") as fh:
            fh.write(content)
        try:
            os.chmod(path, 0o600)
        except OSError:
            pass
        return path
    except Exception:
        try:
            os.unlink(path)
        except OSError:
            pass
        raise


def rest_request(auth, method, path, body=None, content_type="application/json", accept="application/json", timeout=20):
    base = (auth.get("apiServer") or "").strip().rstrip("/")
    if not base:
        raise RuntimeError("未找到本机 kubectl 且缺少可用的 API Server 地址")
    url = base + path
    headers = {"Accept": accept}
    token = auth.get("bearerToken") or ""
    if token:
        headers["Authorization"] = f"Bearer {token}"
    data = None
    if body is not None:
        if isinstance(body, (bytes, bytearray)):
            data = bytes(body)
        elif isinstance(body, str):
            data = body.encode("utf-8")
        else:
            data = json.dumps(body).encode("utf-8")
        headers["Content-Type"] = content_type

    ctx = None
    if url.startswith("https://"):
        if auth.get("insecureSkipTlsVerify"):
            ctx = ssl._create_unverified_context()
        elif auth.get("caCert"):
            ctx = ssl.create_default_context(cadata=auth["caCert"])
        else:
            ctx = ssl.create_default_context()
        client_cert = auth.get("clientCert") or ""
        client_key = auth.get("clientKey") or ""
        if client_cert and client_key:
            tmp_root = os.path.join(DATA_DIR, ".tmp") if DATA_DIR else tempfile.gettempdir()
            os.makedirs(tmp_root, exist_ok=True)
            fd, pem_path = tempfile.mkstemp(prefix="mtls-", suffix=".pem", dir=tmp_root)
            try:
                with os.fdopen(fd, "w", encoding="utf-8") as fh:
                    fh.write(client_cert.rstrip() + "\n" + client_key.rstrip() + "\n")
                try:
                    os.chmod(pem_path, 0o600)
                except OSError:
                    pass
                ctx.load_cert_chain(certfile=pem_path)
            finally:
                try:
                    os.unlink(pem_path)
                except OSError:
                    pass

    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    if getattr(urllib.request.urlopen, "__module__", "") != "urllib.request":
        try:
            with urllib.request.urlopen(req, context=ctx, timeout=timeout) as resp:
                raw = resp.read().decode("utf-8", errors="replace")
                return resp.status, raw
        except urllib.error.HTTPError as err:
            detail = err.read().decode("utf-8", errors="replace")
            try:
                msg = json.loads(detail).get("message", detail)
            except Exception:
                msg = detail
            raise RuntimeError(f"K8s API HTTP {err.code}: {msg}")

    hostname = urllib.parse.urlparse(url).hostname or ""
    direct_handlers = [urllib.request.ProxyHandler({})]
    default_handlers = []
    if ctx is not None:
        direct_handlers.append(urllib.request.HTTPSHandler(context=ctx))
        default_handlers.append(urllib.request.HTTPSHandler(context=ctx))
    direct_opener = urllib.request.build_opener(*direct_handlers)
    default_opener = urllib.request.build_opener(*default_handlers)
    openers = [direct_opener, default_opener] if is_private_or_loopback_host(hostname) else [default_opener, direct_opener]
    last_err = None
    for opener in openers:
        try:
            with opener.open(req, timeout=timeout) as resp:
                raw = resp.read().decode("utf-8", errors="replace")
                return resp.status, raw
        except urllib.error.HTTPError as err:
            detail = err.read().decode("utf-8", errors="replace")
            try:
                msg = json.loads(detail).get("message", detail)
            except Exception:
                msg = detail
            raise RuntimeError(f"K8s API HTTP {err.code}: {msg}")
        except urllib.error.URLError as err:
            last_err = err
    raise last_err


def run_kubectl(cluster, args, stdin_bytes=None, timeout=25):
    mode = cluster.get("mode") or "ssh_kubectl"
    if mode == "ssh_kubectl":
        server_id = (cluster.get("serverId") or "").strip()
        if not server_id:
            raise ValueError("SSH 模式集群未绑定服务器")
        cmd = build_ssh_kubectl_cmd(cluster, args, stdin_bytes=stdin_bytes)
        res = call_host(
            "host.ssh.exec",
            {"serverId": server_id, "command": cmd, "timeoutMs": min(60000, timeout * 1000)},
        )
        exit_code = int(res.get("exitCode") or 0)
        stdout = res.get("stdout") or ""
        stderr = res.get("stderr") or ""
        if exit_code != 0:
            raise RuntimeError(stderr.strip() or stdout.strip() or f"kubectl 退出码 {exit_code}")
        return stdout

    auth = load_local_auth(cluster)
    local_mode = cluster.get("localAuthMode") or "kubeconfig_path"
    if local_mode == "kubeconfig_path":
        kc = auth.get("kubeconfigPath") or ""
        if not kc or not os.path.isfile(kc):
            raise RuntimeError(f"未找到本机 Kubeconfig 文件: {kc or '~/.kube/config'}")

    kbin = resolve_kubectl_bin(cluster)
    if kbin:
        temp_path = None
        try:
            cmd = [kbin]
            if auth.get("inlineKubeconfig") or local_mode == "token":
                temp_path = write_temp_kubeconfig(cluster, auth)
                cmd.extend(["--kubeconfig", temp_path])
            else:
                kc = validate_kubeconfig_path(auth.get("kubeconfigPath") or "")
                if kc and os.path.isfile(kc):
                    cmd.extend(["--kubeconfig", kc])
            ctx = validate_opt_value(cluster.get("context") or "", "context")
            if ctx:
                cmd.extend(["--context", ctx])
            if bool(cluster.get("insecureSkipTlsVerify")) and not auth.get("caCert"):
                cmd.append("--insecure-skip-tls-verify=true")
            cmd.extend(args)
            env = os.environ.copy()
            bypass = "localhost,127.0.0.1,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16"
            for key in ("NO_PROXY", "no_proxy"):
                cur = (env.get(key) or "").strip()
                env[key] = f"{cur},{bypass}" if cur else bypass
            proc = subprocess.run(
                cmd,
                input=stdin_bytes,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                env=env,
                shell=False,
                timeout=timeout,
            )
            stdout = proc.stdout.decode("utf-8", errors="replace")
            stderr = proc.stderr.decode("utf-8", errors="replace")
            if proc.returncode != 0:
                raise RuntimeError(stderr.strip() or stdout.strip() or f"kubectl 退出码 {proc.returncode}")
            return stdout
        finally:
            if temp_path and os.path.exists(temp_path):
                try:
                    os.unlink(temp_path)
                except OSError:
                    pass

    return run_rest_fallback(cluster, args, stdin_bytes=stdin_bytes, timeout=timeout)


def rest_resource_path(kind, namespace=None, name=None, subresource=None):
    norm = normalize_kind(kind)
    meta = REST_RESOURCES.get(norm)
    if not meta:
        raise RuntimeError(f"REST 兜底模式暂不支持资源类型 {norm}，请安装本机 kubectl")
    group, version, plural, namespaced = meta
    prefix = f"/api/{version}" if not group else f"/apis/{group}/{version}"
    if namespaced and namespace:
        base = f"{prefix}/namespaces/{urllib.parse.quote(namespace)}/{plural}"
    else:
        base = f"{prefix}/{plural}"
    if name:
        base = f"{base}/{urllib.parse.quote(name)}"
    if subresource:
        base = f"{base}/{subresource}"
    return base


def run_rest_fallback(cluster, args, stdin_bytes=None, timeout=20):
    auth = load_local_auth(cluster)
    ns = None
    output = ""
    selector = ""
    tail = None
    container = None
    previous = False
    since_sec = None
    positional = []
    i = 0
    while i < len(args):
        tok = args[i]
        if tok in ("-n", "--namespace") and i + 1 < len(args):
            ns = args[i + 1]
            i += 2
        elif tok in ("-o", "--output") and i + 1 < len(args):
            output = args[i + 1]
            i += 2
        elif tok in ("-l", "--selector") and i + 1 < len(args):
            selector = args[i + 1]
            i += 2
        elif tok in ("-c", "--container") and i + 1 < len(args):
            container = args[i + 1]
            i += 2
        elif tok == "--tail" and i + 1 < len(args):
            tail = int(args[i + 1])
            i += 2
        elif tok == "--since" and i + 1 < len(args):
            raw_since = args[i + 1].rstrip("s")
            since_sec = int(raw_since)
            i += 2
        elif tok == "--previous":
            previous = True
            i += 1
        elif tok.startswith("-"):
            i += 1
        else:
            positional.append(tok)
            i += 1

    if not positional:
        raise RuntimeError("空的 kubectl 子命令")
    verb = positional[0]
    if verb == "version":
        _, raw = rest_request(auth, "GET", "/version", timeout=timeout)
        return raw
    if verb == "get":
        kind = positional[1]
        name = positional[2] if len(positional) > 2 else None
        path = rest_resource_path(kind, ns, name)
        if selector:
            path += "?" + urllib.parse.urlencode({"labelSelector": selector})
        accept = "application/yaml" if output == "yaml" else "application/json"
        _, raw = rest_request(auth, "GET", path, accept=accept, timeout=timeout)
        return raw
    if verb == "describe":
        kind = positional[1]
        name = positional[2]
        _, raw = rest_request(auth, "GET", rest_resource_path(kind, ns, name), timeout=timeout)
        return raw
    if verb == "logs":
        pod = positional[1]
        qs = {}
        if container:
            qs["container"] = container
        if tail is not None:
            qs["tailLines"] = str(tail)
        if previous:
            qs["previous"] = "true"
        if since_sec is not None:
            qs["sinceSeconds"] = str(since_sec)
        path = rest_resource_path("pod", ns, pod, "log")
        if qs:
            path += "?" + urllib.parse.urlencode(qs)
        _, raw = rest_request(auth, "GET", path, timeout=timeout)
        return raw
    if verb == "top":
        target = normalize_kind(positional[1])
        if target == "node":
            path = "/apis/metrics.k8s.io/v1beta1/nodes"
        elif ns:
            path = f"/apis/metrics.k8s.io/v1beta1/namespaces/{urllib.parse.quote(ns)}/pods"
        else:
            path = "/apis/metrics.k8s.io/v1beta1/pods"
        _, raw = rest_request(auth, "GET", path, timeout=timeout)
        return raw
    if verb == "delete":
        kind = positional[1]
        name = positional[2]
        _, raw = rest_request(auth, "DELETE", rest_resource_path(kind, ns, name), timeout=timeout)
        return raw
    if verb == "scale":
        target = positional[1]
        kind, name = target.split("/", 1)
        replicas = 0
        for tok in args:
            if tok.startswith("--replicas="):
                replicas = int(tok.split("=", 1)[1])
        path = rest_resource_path(kind, ns, name, "scale")
        patch = {"spec": {"replicas": replicas}}
        _, raw = rest_request(
            auth,
            "PATCH",
            path,
            body=patch,
            content_type="application/merge-patch+json",
            timeout=timeout,
        )
        return raw
    if verb == "rollout" and len(positional) >= 3:
        action = positional[1]
        kind, name = positional[2].split("/", 1)
        if action == "restart":
            now_iso = datetime.datetime.now(datetime.timezone.utc).isoformat()
            patch = {
                "spec": {
                    "template": {
                        "metadata": {
                            "annotations": {"kubectl.kubernetes.io/restartedAt": now_iso}
                        }
                    }
                }
            }
            _, raw = rest_request(
                auth,
                "PATCH",
                rest_resource_path(kind, ns, name),
                body=patch,
                content_type="application/merge-patch+json",
                timeout=timeout,
            )
            return raw
        if action == "status":
            _, raw = rest_request(auth, "GET", rest_resource_path(kind, ns, name), timeout=timeout)
            data = json.loads(raw)
            return json.dumps({"name": name, "status": data.get("status", {})}, ensure_ascii=False)
        if action == "history":
            _, raw = rest_request(auth, "GET", rest_resource_path(kind, ns, name), timeout=timeout)
            obj = json.loads(raw)
            meta = obj.get("metadata") or {}
            ann = meta.get("annotations") or {}
            rev = ann.get("deployment.kubernetes.io/revision") or (obj.get("status") or {}).get("observedGeneration") or 1
            revisions = []
            if normalize_kind(kind) == "deployment":
                _, rs_raw = rest_request(auth, "GET", rest_resource_path("replicaset", ns), timeout=timeout)
                uid = meta.get("uid")
                for item in (json.loads(rs_raw).get("items") or []):
                    rmeta = item.get("metadata") or {}
                    owners = rmeta.get("ownerReferences") or []
                    if uid and not any(o.get("uid") == uid for o in owners):
                        continue
                    rrev = int(((rmeta.get("annotations") or {}).get("deployment.kubernetes.io/revision")) or 0)
                    images = [c.get("image", "") for c in (((item.get("spec") or {}).get("template") or {}).get("spec") or {}).get("containers") or []]
                    revisions.append({"revision": rrev, "name": rmeta.get("name", ""), "images": images})
                revisions.sort(key=lambda x: x["revision"])
            return json.dumps({"name": name, "kind": normalize_kind(kind), "currentRevision": rev, "revisions": revisions}, ensure_ascii=False)
    if verb == "apply" and stdin_bytes is not None:
        raw_text = stdin_bytes.decode("utf-8", errors="replace").strip()
        if raw_text.startswith("{"):
            doc = json.loads(raw_text)
            kind = doc.get("kind", "")
            meta = doc.get("metadata") or {}
            name = meta.get("name", "")
            doc_ns = meta.get("namespace") or ns
            path = rest_resource_path(kind, doc_ns, name) + "?fieldManager=orbit-k8s&force=true"
            _, raw = rest_request(
                auth,
                "PATCH",
                path,
                body=doc,
                content_type="application/apply-patch+yaml",
                timeout=timeout,
            )
            return raw
        raise RuntimeError("REST 兜底模式 apply 仅支持 JSON 清单，YAML 清单请安装本机 kubectl")
    raise RuntimeError(f"REST 兜底模式暂不支持 '{verb}'，请安装本机 kubectl")


def fetch_namespaces(cluster):
    raw = run_kubectl(cluster, ["get", "namespaces", "-o", "json"])
    data = json.loads(raw)
    items = data.get("items") or []
    names = sorted(
        item.get("metadata", {}).get("name", "")
        for item in items
        if item.get("metadata", {}).get("name")
    )
    return names


def summarize_resource_item(item, kind):
    meta = item.get("metadata") or {}
    spec = item.get("spec") or {}
    status = item.get("status") or {}
    row = {
        "name": meta.get("name", ""),
        "namespace": meta.get("namespace", ""),
        "age": parse_age(meta.get("creationTimestamp")),
    }
    if kind == "pod":
        cs = status.get("containerStatuses") or []
        ready_cnt = sum(1 for c in cs if c.get("ready"))
        restarts = sum(int(c.get("restartCount") or 0) for c in cs)
        phase = status.get("phase") or "Unknown"
        for c in cs:
            waiting = (c.get("state") or {}).get("waiting") or {}
            if waiting.get("reason"):
                phase = waiting["reason"]
                break
        row.update(
            {
                "status": phase,
                "ready": f"{ready_cnt}/{len(spec.get('containers') or [])}",
                "restarts": restarts,
                "node": spec.get("nodeName") or "-",
                "ip": status.get("podIP") or "-",
            }
        )
    elif kind in ("deployment", "statefulset"):
        desired = int(spec.get("replicas") or 0)
        ready = int(status.get("readyReplicas") or 0)
        images = [c.get("image", "") for c in ((spec.get("template") or {}).get("spec") or {}).get("containers") or []]
        row.update({"ready": f"{ready}/{desired}", "images": images})
    elif kind == "daemonset":
        row.update(
            {
                "desired": int(status.get("desiredNumberScheduled") or 0),
                "ready": int(status.get("numberReady") or 0),
            }
        )
    elif kind == "service":
        ports = [
            f"{p.get('port')}{'/' + p.get('protocol') if p.get('protocol') else ''}"
            + (f"->{p.get('nodePort')}" if p.get("nodePort") else "")
            for p in (spec.get("ports") or [])
        ]
        row.update(
            {
                "type": spec.get("type") or "",
                "clusterIP": spec.get("clusterIP") or "",
                "ports": ", ".join(ports),
            }
        )
    elif kind == "node":
        conds = status.get("conditions") or []
        ready = any(c.get("type") == "Ready" and c.get("status") == "True" for c in conds)
        row.update(
            {
                "status": "Ready" if ready else "NotReady",
                "version": (status.get("nodeInfo") or {}).get("kubeletVersion") or "",
            }
        )
    elif kind == "event":
        row.update(
            {
                "type": item.get("type") or "",
                "reason": item.get("reason") or "",
                "object": f"{(item.get('involvedObject') or {}).get('kind', '')}/{(item.get('involvedObject') or {}).get('name', '')}",
                "message": item.get("message") or "",
                "count": int(item.get("count") or 1),
            }
        )
    elif kind == "ingress":
        rules = [r.get("host", "*") for r in (spec.get("rules") or [])]
        row.update({"hosts": ", ".join(rules)})
    elif kind == "persistentvolumeclaim":
        row.update(
            {
                "status": status.get("phase") or "",
                "storage": ((spec.get("resources") or {}).get("requests") or {}).get("storage") or "",
            }
        )
    elif kind == "configmap":
        row.update({"keys": len(item.get("data") or {})})
    elif kind == "secret":
        row.update({"type": item.get("type") or "", "keys": len(item.get("data") or {})})
    return row


def handle_ai_list_targets():
    out = []
    for c in load_clusters():
        mode = c.get("mode") or "ssh_kubectl"
        if mode == "ssh_kubectl":
            subtitle = f"ssh: {c.get('serverName') or c.get('serverId', '')}"
            if c.get("context"):
                subtitle += f" · ctx: {c['context']}"
        else:
            auth_mode = c.get("localAuthMode") or "kubeconfig_path"
            subtitle = f"local: {auth_mode}"
            if c.get("context"):
                subtitle += f" · ctx: {c['context']}"
        out.append(
            {
                "id": c["id"],
                "name": c["name"],
                "mode": mode,
                "subtitle": subtitle,
                "serverId": c.get("serverId"),
                "knownScopes": c.get("knownNamespaces") or [],
            }
        )
    return {"targets": out}


def handle_ai_invoke_tool(params):
    tool_id = params.get("toolId") or ""
    args = params.get("arguments") or {}
    policy_ctx = params.get("policyContext") or {}
    cluster = find_cluster(args.get("cluster") or "")

    if tool_id == "k8s.listNamespaces":
        names = fetch_namespaces(cluster)
        allowed = policy_ctx.get("allowedScopes") or []
        denied = policy_ctx.get("deniedScopes") or []
        filtered = [
            n
            for n in names
            if not any(scope_matches(p, n) for p in denied)
            and (not allowed or any(scope_matches(p, n) for p in allowed))
        ]
        return {"cluster": cluster["id"], "namespaces": filtered}

    if tool_id == "k8s.get":
        kind = normalize_kind(args.get("kind") or "")
        all_ns = bool(args.get("allNamespaces"))
        ns = validate_ns(args["namespace"]) if args.get("namespace") else None
        check_policy_context(policy_ctx, namespace=ns, all_namespaces=all_ns, kind=kind, mode="read")
        cmd_args = ["get", kind]
        if args.get("name"):
            cmd_args.append(validate_name(args["name"]))
        if kind not in CLUSTER_SCOPED_KINDS:
            if all_ns:
                cmd_args.append("-A")
            elif ns:
                cmd_args.extend(["-n", ns])
        selector = validate_selector(args.get("labelSelector") or "")
        if selector:
            cmd_args.extend(["-l", selector])
        output_fmt = args.get("output") or "table"
        if output_fmt == "yaml":
            cmd_args.extend(["-o", "yaml"])
            raw = run_kubectl(cluster, cmd_args)
            if kind == "secret":
                return {"cluster": cluster["id"], "kind": kind, "yaml": "[MASKED] Secret 数据受保护，请使用 table 视图查看键数量"}
            return {"cluster": cluster["id"], "kind": kind, "yaml": raw}
        cmd_args.extend(["-o", "json"])
        raw = run_kubectl(cluster, cmd_args)
        data = strip_sensitive_annotations(json.loads(raw))
        if kind == "secret":
            data = mask_secret_data(data)
        if output_fmt == "json":
            return {"cluster": cluster["id"], "kind": kind, "data": data}
        items = data.get("items") if isinstance(data.get("items"), list) else [data]
        return {
            "cluster": cluster["id"],
            "kind": kind,
            "items": [summarize_resource_item(item, kind) for item in items if isinstance(item, dict)],
        }

    if tool_id == "k8s.describe":
        kind = normalize_kind(args.get("kind") or "")
        ns = validate_ns(args["namespace"]) if args.get("namespace") else None
        name = validate_name(args.get("name") or "")
        check_policy_context(policy_ctx, namespace=ns, kind=kind, mode="read")
        cmd_args = ["describe", kind, name]
        if kind not in CLUSTER_SCOPED_KINDS and ns:
            cmd_args.extend(["-n", ns])
        raw = run_kubectl(cluster, cmd_args)
        return {"cluster": cluster["id"], "kind": kind, "name": name, "output": raw}

    if tool_id == "k8s.logs":
        ns = validate_ns(args.get("namespace") or "")
        pod = validate_name(args.get("pod") or "")
        check_policy_context(policy_ctx, namespace=ns, kind="pod", mode="read")
        tail = max(1, min(2000, int(args.get("tailLines") or 200)))
        cmd_args = ["logs", pod, "-n", ns, "--tail", str(tail)]
        if args.get("container"):
            cmd_args.extend(["-c", validate_name(args["container"])])
        if args.get("previous"):
            cmd_args.append("--previous")
        if args.get("sinceSeconds"):
            since_s = max(1, min(86400, int(args["sinceSeconds"])))
            cmd_args.extend(["--since", f"{since_s}s"])
        raw = run_kubectl(cluster, cmd_args)
        return {"cluster": cluster["id"], "namespace": ns, "pod": pod, "logs": raw}

    if tool_id == "k8s.events":
        all_ns = bool(args.get("allNamespaces"))
        ns = validate_ns(args["namespace"]) if args.get("namespace") else None
        check_policy_context(policy_ctx, namespace=ns, all_namespaces=all_ns, kind="event", mode="read")
        cmd_args = ["get", "events", "-o", "json"]
        if all_ns:
            cmd_args.append("-A")
        elif ns:
            cmd_args.extend(["-n", ns])
        raw = run_kubectl(cluster, cmd_args)
        items = (json.loads(raw).get("items") or [])
        if args.get("warningOnly"):
            items = [it for it in items if it.get("type") == "Warning"]
        limit = max(1, min(200, int(args.get("limit") or 50)))
        items = items[-limit:]
        return {
            "cluster": cluster["id"],
            "events": [summarize_resource_item(it, "event") for it in items],
        }

    if tool_id == "k8s.top":
        kind = normalize_kind(args.get("kind") or "pod")
        if kind not in ("pod", "node"):
            raise ValueError("top 仅支持 pod 或 node")
        all_ns = bool(args.get("allNamespaces"))
        ns = validate_ns(args["namespace"]) if args.get("namespace") else None
        check_policy_context(policy_ctx, namespace=ns, all_namespaces=all_ns, kind=kind, mode="read")
        cmd_args = ["top", kind]
        if kind == "pod":
            if all_ns:
                cmd_args.append("-A")
            elif ns:
                cmd_args.extend(["-n", ns])
        raw = run_kubectl(cluster, cmd_args)
        return {"cluster": cluster["id"], "kind": kind, "output": raw}

    if tool_id == "k8s.rollout":
        kind = normalize_kind(args.get("kind") or "deployment")
        if kind not in ("deployment", "statefulset", "daemonset"):
            raise ValueError("rollout 仅支持 deployment / statefulset / daemonset")
        ns = validate_ns(args.get("namespace") or "")
        name = validate_name(args.get("name") or "")
        action = (args.get("action") or "").strip().lower()
        if action not in ("status", "history", "restart", "undo"):
            raise ValueError(f"不支持的 rollout 动作: {action}")
        mode = "read" if action in ("status", "history") else "write"
        check_policy_context(policy_ctx, namespace=ns, kind=kind, mode=mode)
        raw = run_kubectl(cluster, ["rollout", action, f"{kind}/{name}", "-n", ns])
        return {"cluster": cluster["id"], "namespace": ns, "action": action, "output": raw}

    if tool_id == "k8s.scale":
        kind = normalize_kind(args.get("kind") or "deployment")
        if kind not in ("deployment", "statefulset"):
            raise ValueError("scale 仅支持 deployment / statefulset")
        ns = validate_ns(args.get("namespace") or "")
        name = validate_name(args.get("name") or "")
        replicas = int(args.get("replicas"))
        if replicas < 0 or replicas > 200:
            raise ValueError("replicas 必须在 0..200 范围内")
        check_policy_context(policy_ctx, namespace=ns, kind=kind, mode="write")
        raw = run_kubectl(cluster, ["scale", f"{kind}/{name}", "-n", ns, f"--replicas={replicas}"])
        return {"cluster": cluster["id"], "namespace": ns, "replicas": replicas, "output": raw}

    if tool_id == "k8s.exec":
        ns = validate_ns(args.get("namespace") or "")
        pod = validate_name(args.get("pod") or "")
        command_str = (args.get("command") or "").strip()
        if not command_str:
            raise ValueError("command 不能为空")
        check_policy_context(policy_ctx, namespace=ns, kind="pod", mode="high_risk")
        tokens = shlex.split(command_str)
        if not tokens:
            raise ValueError("command 不能为空")
        cmd_args = ["exec", pod, "-n", ns]
        if args.get("container"):
            cmd_args.extend(["-c", validate_name(args["container"])])
        cmd_args.append("--")
        cmd_args.extend(tokens)
        raw = run_kubectl(cluster, cmd_args, timeout=30)
        return {"cluster": cluster["id"], "namespace": ns, "pod": pod, "output": raw}

    if tool_id == "k8s.delete":
        kind = normalize_kind(args.get("kind") or "")
        ns = validate_ns(args.get("namespace") or "")
        name = validate_name(args.get("name") or "")
        check_policy_context(policy_ctx, namespace=ns, kind=kind, mode="high_risk")
        raw = run_kubectl(cluster, ["delete", kind, name, "-n", ns, "--wait=false"])
        return {"cluster": cluster["id"], "namespace": ns, "kind": kind, "name": name, "output": raw}

    if tool_id == "k8s.apply":
        ns = validate_ns(args["namespace"]) if args.get("namespace") else None
        manifest_yaml = (args.get("manifestYaml") or "").strip()
        if not manifest_yaml:
            raise ValueError("manifestYaml 不能为空")
        check_policy_context(policy_ctx, namespace=ns, mode="high_risk")
        cmd_args = ["apply", "-f", "-"]
        if ns:
            cmd_args.extend(["-n", ns])
        raw = run_kubectl(cluster, cmd_args, stdin_bytes=manifest_yaml.encode("utf-8"))
        return {"cluster": cluster["id"], "namespace": ns, "output": raw}

    raise ValueError(f"不支持的工具 ID: {tool_id}")


def tab_bar(active_tab):
    tabs = [
        ("overview", "概览"),
        ("workloads", "工作负载"),
        ("network", "服务与配置"),
        ("clusters", "集群管理"),
    ]
    return {
        "type": "action_bar",
        "actions": [
            {
                "id": "switch_tab",
                "label": label,
                "style": "primary" if tab_id == active_tab else "secondary",
                "payload": {"tab": tab_id},
            }
            for tab_id, label in tabs
        ],
    }


def default_add_mode():
    return "local_kubeconfig" if os.path.isfile(os.path.expanduser("~/.kube/config")) else "ssh_kubectl"


def render_clusters_blocks(clusters, active_id, add_mode=None):
    selected_mode = add_mode or default_add_mode()
    servers = []
    try:
        servers = call_host("host.servers.list", {}).get("servers") or []
    except Exception:
        servers = []
    server_opts = [{"label": f"{s['name']} ({s['host']})", "value": s["id"]} for s in servers]
    rows = []
    for c in clusters:
        cid = c["id"]
        is_active = cid == active_id
        mode = c.get("mode") or "ssh_kubectl"
        if mode == "ssh_kubectl":
            mode_text = "SSH 远端"
            target_text = c.get("serverName") or c.get("serverId") or "-"
            ctx_text = c.get("context") or "-"
        else:
            local_mode = c.get("localAuthMode") or "kubeconfig_path"
            if local_mode == "kubeconfig_path":
                kc_disp = c.get("kubeconfigPath") or "~/.kube/config"
                resolved_srv = ""
                resolved_ctx = ""
                try:
                    auth = load_local_auth(c)
                    resolved_srv = auth.get("apiServer") or ""
                    resolved_ctx = auth.get("resolvedContext") or ""
                except Exception:
                    pass
                mode_text = "本机 Kubeconfig"
                target_text = f"{kc_disp} ({resolved_srv})" if resolved_srv else kc_disp
                ctx_text = c.get("context") or resolved_ctx or "-"
            elif local_mode == "inline_kubeconfig":
                mode_text = "Vault Kubeconfig"
                target_text = c.get("resolvedApiServer") or c.get("apiServer") or "Vault 加密配置"
                ctx_text = c.get("context") or c.get("resolvedContext") or "-"
            else:
                mode_text = "Vault Token"
                target_text = c.get("apiServer") or "-"
                ctx_text = "-"
        ns_count = len(c.get("knownNamespaces") or [])
        rows.append(
            {
                "id": cid,
                "cells": {
                    "name": f"● {c['name']}" if is_active else c["name"],
                    "mode": mode_text,
                    "target": target_text,
                    "context": ctx_text,
                    "ns": str(ns_count) if ns_count else "-",
                },
                "rowActions": [
                    {"id": "select_cluster", "label": "设为当前", "payload": {"id": cid}},
                    {"id": "test_cluster", "label": "测试连接", "payload": {"id": cid}},
                    {
                        "id": "delete_cluster",
                        "label": "删除",
                        "style": "danger",
                        "payload": {"id": cid},
                        "confirm": {"title": "删除 K8s 集群", "message": f"确认删除集群「{c['name']}」及其保存的凭据？"},
                    },
                ],
            }
        )
    blocks = []
    if rows:
        blocks.append(
            {
                "type": "table",
                "title": "已配置集群",
                "searchable": True,
                "columns": [
                    {"key": "name", "title": "集群名称"},
                    {"key": "mode", "title": "接入模式"},
                    {"key": "target", "title": "连接目标"},
                    {"key": "context", "title": "Context"},
                    {"key": "ns", "title": "NS"},
                ],
                "rows": rows,
            }
        )
    else:
        blocks.append(
            {
                "type": "empty_state",
                "title": "尚未配置 Kubernetes 集群",
                "message": "支持借道已保存的 SSH 服务器执行 kubectl，或直接使用本机 Kubeconfig / Vault 加密 Token 接入。添加后可在「设置 → AI Agent」为每个集群配置独立的四层 MCP 能力边界。",
            }
        )

    mode_buttons = [
        ("local_kubeconfig", "本机 Kubeconfig"),
        ("ssh_kubectl", "SSH 远端 kubectl"),
        ("local_inline", "加密内联 Kubeconfig"),
        ("local_token", "API Server + Token"),
    ]
    blocks.append(
        {
            "type": "action_bar",
            "actions": [
                {
                    "id": "switch_add_mode",
                    "label": label,
                    "style": "primary" if mode_id == selected_mode else "secondary",
                    "payload": {"mode": mode_id},
                }
                for mode_id, label in mode_buttons
            ],
        }
    )

    if selected_mode == "local_kubeconfig":
        fields = [
            {"key": "name", "label": "集群名称", "type": "text", "placeholder": "如：高新区测试集群"},
            {"key": "kubeconfigFile", "label": "选择本机 Kubeconfig 文件（可选）", "type": "file", "placeholder": "未选择则默认读取 ~/.kube/config"},
            {"key": "remoteKubeconfig", "label": "或手动填写 Kubeconfig 路径（可选）", "type": "text", "placeholder": "默认 ~/.kube/config"},
            {"key": "context", "label": "Kubeconfig Context（可选）", "type": "text", "placeholder": "留空使用 current-context"},
            {"key": "insecureSkipTlsVerify", "label": "跳过 TLS 证书校验（仅限无 CA 内网自签）", "type": "boolean", "default": "false"},
        ]
        form_title = "添加 K8s 集群 · 本机 Kubeconfig"
    elif selected_mode == "ssh_kubectl":
        fields = [
            {"key": "name", "label": "集群名称", "type": "text", "placeholder": "如：生产集群 ACK"},
            {
                "key": "serverId",
                "label": "SSH 节点（SSH 模式）",
                "type": "select",
                "default": server_opts[0]["value"] if server_opts else "",
                "options": server_opts or [{"label": "暂无已保存 SSH 服务器", "value": ""}],
            },
            {"key": "remoteKubeconfig", "label": "远端 kubeconfig 路径（可选）", "type": "text", "placeholder": "留空使用远端默认 ~/.kube/config"},
            {"key": "context", "label": "Kubeconfig Context（可选）", "type": "text", "placeholder": "留空使用 current-context"},
        ]
        form_title = "添加 K8s 集群 · SSH 远端 kubectl"
    elif selected_mode == "local_inline":
        fields = [
            {"key": "name", "label": "集群名称", "type": "text", "placeholder": "如：测试集群（加密导入）"},
            {"key": "kubeconfigFile", "label": "从文件导入 Kubeconfig 到加密保险箱（推荐）", "type": "file", "placeholder": "选择本机 config.yaml 自动加密存入 Vault"},
            {"key": "bearerToken", "label": "或直接粘贴 Kubeconfig YAML（加密存储）", "type": "textarea", "placeholder": "粘贴完整 kubeconfig YAML，保存至 Hostwren 加密保险箱"},
            {"key": "context", "label": "Kubeconfig Context（可选）", "type": "text", "placeholder": "留空使用 current-context"},
            {"key": "insecureSkipTlsVerify", "label": "跳过 TLS 证书校验（仅限无 CA 内网自签）", "type": "boolean", "default": "false"},
        ]
        form_title = "添加 K8s 集群 · 加密内联 Kubeconfig"
    else:
        fields = [
            {"key": "name", "label": "集群名称", "type": "text", "placeholder": "如：测试集群（Token）"},
            {"key": "apiServer", "label": "API Server 地址", "type": "text", "placeholder": "https://10.1.101.85:6443"},
            {"key": "bearerToken", "label": "Bearer Token（加密存储）", "type": "textarea", "placeholder": "填写 ServiceAccount Token，保存至 Hostwren 加密保险箱"},
            {"key": "insecureSkipTlsVerify", "label": "跳过 TLS 证书校验（仅限内网自签）", "type": "boolean", "default": "false"},
        ]
        form_title = "添加 K8s 集群 · API Server + Token"

    blocks.append(
        {
            "type": "form",
            "title": form_title,
            "submitAction": "save_cluster",
            "submitLabel": "保存并测试连接",
            "fields": fields,
        }
    )
    return blocks


def render_panel(params):
    state = get_ui_state()
    clusters = load_clusters()
    active_tab = state.get("tab") or ("overview" if clusters else "clusters")
    active_id = state.get("clusterId") or (clusters[0]["id"] if clusters else "")
    active_ns = state.get("namespace") or "default"
    detail_title = state.get("detailTitle") or ""
    detail_text = state.get("detailText") or ""
    add_mode = state.get("addMode") or default_add_mode()

    blocks = [tab_bar(active_tab)]
    if active_tab == "clusters" or not clusters:
        blocks.extend(render_clusters_blocks(clusters, active_id, add_mode=add_mode))
        return {"title": "Kubernetes", "subtitle": "双模式集群接入与 AI 能力边界底座", "refreshAction": "refresh", "blocks": blocks}

    cluster = next((c for c in clusters if c["id"] == active_id), clusters[0])
    active_id = cluster["id"]
    known_ns = cluster.get("knownNamespaces") or ["default"]
    if active_ns not in known_ns and known_ns:
        active_ns = known_ns[0]

    blocks.append(
        {
            "type": "form",
            "title": "当前上下文",
            "submitAction": "switch_context",
            "submitLabel": "切换",
            "fields": [
                {
                    "key": "clusterId",
                    "label": "集群",
                    "type": "select",
                    "default": active_id,
                    "options": [{"label": c["name"], "value": c["id"]} for c in clusters],
                },
                {
                    "key": "namespace",
                    "label": "Namespace",
                    "type": "select",
                    "default": active_ns,
                    "options": [{"label": n, "value": n} for n in known_ns],
                },
            ],
        }
    )

    try:
        if active_tab == "overview":
            nodes_raw = json.loads(run_kubectl(cluster, ["get", "nodes", "-o", "json"])).get("items") or []
            ready_nodes = sum(
                1
                for n in nodes_raw
                if any(c.get("type") == "Ready" and c.get("status") == "True" for c in ((n.get("status") or {}).get("conditions") or []))
            )
            pods_raw = json.loads(run_kubectl(cluster, ["get", "pods", "-n", active_ns, "-o", "json"])).get("items") or []
            running_pods = sum(1 for p in pods_raw if (p.get("status") or {}).get("phase") == "Running")
            bad_pods = len(pods_raw) - running_pods
            deploys_raw = json.loads(run_kubectl(cluster, ["get", "deployments", "-n", active_ns, "-o", "json"])).get("items") or []
            events_raw = json.loads(run_kubectl(cluster, ["get", "events", "-n", active_ns, "-o", "json"])).get("items") or []
            warnings = [summarize_resource_item(e, "event") for e in events_raw if e.get("type") == "Warning"][-20:]
            blocks.append(
                {
                    "type": "stats_row",
                    "items": [
                        {"label": "Nodes Ready", "value": f"{ready_nodes}/{len(nodes_raw)}", "tone": "success" if ready_nodes == len(nodes_raw) and nodes_raw else "warning"},
                        {"label": "Running Pods", "value": str(running_pods), "tone": "success"},
                        {"label": "异常 Pods", "value": str(bad_pods), "tone": "danger" if bad_pods else "default"},
                        {"label": "Deployments", "value": str(len(deploys_raw)), "tone": "default"},
                    ],
                }
            )
            blocks.append(
                {
                    "type": "table",
                    "title": f"近期 Warning 事件 ({active_ns})",
                    "columns": [
                        {"key": "reason", "title": "原因"},
                        {"key": "object", "title": "对象"},
                        {"key": "count", "title": "次数"},
                        {"key": "message", "title": "信息"},
                    ],
                    "rows": [{"id": f"ev-{idx}", "cells": {k: str(v) for k, v in ev.items()}} for idx, ev in enumerate(warnings)],
                }
            )
        elif active_tab == "workloads":
            pods_raw = json.loads(run_kubectl(cluster, ["get", "pods", "-n", active_ns, "-o", "json"])).get("items") or []
            pod_rows = []
            for p in pods_raw:
                s = summarize_resource_item(p, "pod")
                pname = s["name"]
                pod_rows.append(
                    {
                        "id": pname,
                        "cells": {
                            "name": pname,
                            "status": s["status"],
                            "ready": s["ready"],
                            "restarts": str(s["restarts"]),
                            "node": s["node"],
                            "age": s["age"],
                        },
                        "rowActions": [
                            {"id": "pod_logs", "label": "查看日志", "payload": {"clusterId": active_id, "namespace": active_ns, "pod": pname}},
                            {"id": "pod_describe", "label": "Describe", "payload": {"clusterId": active_id, "namespace": active_ns, "pod": pname}},
                            {"id": "insert_logs_cmd", "label": "终端跟踪", "payload": {"clusterId": active_id, "namespace": active_ns, "pod": pname}},
                            {"id": "insert_exec_cmd", "label": "进入容器", "payload": {"clusterId": active_id, "namespace": active_ns, "pod": pname}},
                        ],
                    }
                )
            blocks.append(
                {
                    "type": "table",
                    "title": f"Pods ({active_ns})",
                    "searchable": True,
                    "columns": [
                        {"key": "name", "title": "名称"},
                        {"key": "status", "title": "状态"},
                        {"key": "ready", "title": "Ready"},
                        {"key": "restarts", "title": "重启"},
                        {"key": "node", "title": "Node"},
                        {"key": "age", "title": "Age"},
                    ],
                    "bulkActions": [
                        {
                            "id": "bulk_delete_pods",
                            "label": "批量删除重建",
                            "style": "danger",
                            "confirm": {"title": "批量删除 Pod", "message": "确认删除选中的 {{count}} 个 Pod？控制器将自动重建。"},
                        }
                    ],
                    "rows": pod_rows,
                }
            )

            deploys_raw = json.loads(run_kubectl(cluster, ["get", "deployments", "-n", active_ns, "-o", "json"])).get("items") or []
            dep_rows = []
            for d in deploys_raw:
                s = summarize_resource_item(d, "deployment")
                dname = s["name"]
                dep_rows.append(
                    {
                        "id": dname,
                        "cells": {
                            "name": dname,
                            "ready": s["ready"],
                            "images": ", ".join(s["images"]),
                            "age": s["age"],
                        },
                        "rowActions": [
                            {
                                "id": "restart_deploy",
                                "label": "滚动重启",
                                "payload": {"clusterId": active_id, "namespace": active_ns, "name": dname},
                                "confirm": {"title": "滚动重启", "message": f"确认重启 Deployment {dname}？"},
                            }
                        ],
                    }
                )
            blocks.append(
                {
                    "type": "table",
                    "title": f"Deployments ({active_ns})",
                    "searchable": True,
                    "columns": [
                        {"key": "name", "title": "名称"},
                        {"key": "ready", "title": "Ready"},
                        {"key": "images", "title": "镜像"},
                        {"key": "age", "title": "Age"},
                    ],
                    "rows": dep_rows,
                }
            )
            blocks.append(
                {
                    "type": "form",
                    "title": "弹性扩缩容 (Scale)",
                    "submitAction": "scale_workload",
                    "submitLabel": "应用副本数",
                    "fields": [
                        {"key": "kind", "label": "类型", "type": "select", "default": "deployment", "options": [{"label": "Deployment", "value": "deployment"}, {"label": "StatefulSet", "value": "statefulset"}]},
                        {"key": "name", "label": "工作负载名称", "type": "text", "placeholder": "如：api-server"},
                        {"key": "replicas", "label": "副本数", "type": "number", "default": "1"},
                    ],
                }
            )
        elif active_tab == "network":
            svcs = json.loads(run_kubectl(cluster, ["get", "services", "-n", active_ns, "-o", "json"])).get("items") or []
            blocks.append(
                {
                    "type": "table",
                    "title": f"Services ({active_ns})",
                    "searchable": True,
                    "columns": [
                        {"key": "name", "title": "名称"},
                        {"key": "type", "title": "类型"},
                        {"key": "clusterIP", "title": "ClusterIP"},
                        {"key": "ports", "title": "端口"},
                    ],
                    "rows": [
                        {"id": s["name"], "cells": {k: str(v) for k, v in s.items()}}
                        for s in (summarize_resource_item(x, "service") for x in svcs)
                    ],
                }
            )
            ings = json.loads(run_kubectl(cluster, ["get", "ingresses", "-n", active_ns, "-o", "json"])).get("items") or []
            blocks.append(
                {
                    "type": "table",
                    "title": f"Ingresses ({active_ns})",
                    "columns": [
                        {"key": "name", "title": "名称"},
                        {"key": "hosts", "title": "域名"},
                        {"key": "age", "title": "Age"},
                    ],
                    "rows": [
                        {"id": s["name"], "cells": {k: str(v) for k, v in s.items()}}
                        for s in (summarize_resource_item(x, "ingress") for x in ings)
                    ],
                }
            )
            cms = json.loads(run_kubectl(cluster, ["get", "configmaps", "-n", active_ns, "-o", "json"])).get("items") or []
            blocks.append(
                {
                    "type": "table",
                    "title": f"ConfigMaps ({active_ns})",
                    "searchable": True,
                    "columns": [
                        {"key": "name", "title": "名称"},
                        {"key": "keys", "title": "键数"},
                        {"key": "age", "title": "Age"},
                    ],
                    "rows": [
                        {"id": s["name"], "cells": {k: str(v) for k, v in s.items()}}
                        for s in (summarize_resource_item(x, "configmap") for x in cms)
                    ],
                }
            )
            pvcs = json.loads(run_kubectl(cluster, ["get", "pvc", "-n", active_ns, "-o", "json"])).get("items") or []
            blocks.append(
                {
                    "type": "table",
                    "title": f"PVCs ({active_ns})",
                    "columns": [
                        {"key": "name", "title": "名称"},
                        {"key": "status", "title": "状态"},
                        {"key": "storage", "title": "容量"},
                        {"key": "age", "title": "Age"},
                    ],
                    "rows": [
                        {"id": s["name"], "cells": {k: str(v) for k, v in s.items()}}
                        for s in (summarize_resource_item(x, "persistentvolumeclaim") for x in pvcs)
                    ],
                }
            )
    except Exception as err:
        blocks.append({"type": "empty_state", "title": "读取集群状态失败", "message": str(err)})

    if detail_text:
        blocks.append({"type": "code_block", "title": detail_title or "详情输出", "language": "text", "code": detail_text[:16000]})

    return {
        "title": f"Kubernetes · {cluster['name']}",
        "subtitle": f"Namespace: {active_ns}",
        "refreshAction": "refresh",
        "blocks": blocks,
    }


def handle_panel_action(params):
    action_id = params.get("actionId") or ""
    payload = params.get("payload") or {}
    state = get_ui_state()

    if action_id == "refresh":
        return {"panel": render_panel(params)}

    if action_id == "switch_tab":
        state["tab"] = payload.get("tab") or "overview"
        set_ui_state(state)
        return {"panel": render_panel(params)}

    if action_id == "switch_add_mode":
        mode_val = payload.get("mode") or "local_kubeconfig"
        if mode_val not in ("local_kubeconfig", "ssh_kubectl", "local_inline", "local_token"):
            mode_val = "local_kubeconfig"
        state["addMode"] = mode_val
        set_ui_state(state)
        return {"panel": render_panel(params)}

    if action_id == "switch_context":
        state["clusterId"] = payload.get("clusterId") or state.get("clusterId")
        state["namespace"] = payload.get("namespace") or "default"
        state["detailText"] = ""
        set_ui_state(state)
        return {"panel": render_panel(params)}

    if action_id == "select_cluster":
        state["clusterId"] = payload.get("id")
        state["tab"] = "overview"
        set_ui_state(state)
        return {"panel": render_panel(params)}

    if action_id == "save_cluster":
        name = (payload.get("name") or "").strip()
        if not name:
            return {"toast": {"level": "error", "message": "请填写集群名称"}, "panel": render_panel(params)}
        form_mode = payload.get("mode") or state.get("addMode") or default_add_mode()
        cid = f"cls-{uuid.uuid4().hex[:8]}"
        entry = {
            "id": cid,
            "name": name,
            "context": (payload.get("context") or "").strip(),
            "knownNamespaces": ["default"],
        }
        raw_picked = (payload.get("kubeconfigFile") or "").strip()
        picked_file = raw_picked.splitlines()[0].strip() if raw_picked else ""
        secret_payload = (payload.get("bearerToken") or "").strip()
        default_ns = ""

        if form_mode == "ssh_kubectl":
            sid = (payload.get("serverId") or "").strip()
            if not sid:
                return {"toast": {"level": "error", "message": "请选择 SSH 服务器"}, "panel": render_panel(params)}
            server_name = sid
            try:
                for s in call_host("host.servers.list", {}).get("servers") or []:
                    if s["id"] == sid:
                        server_name = s["name"]
                        break
            except Exception:
                pass
            entry.update(
                {
                    "mode": "ssh_kubectl",
                    "serverId": sid,
                    "serverName": server_name,
                    "remoteKubeconfig": (payload.get("remoteKubeconfig") or "").strip(),
                }
            )
        elif form_mode == "local_kubeconfig":
            raw_kc = picked_file or (payload.get("remoteKubeconfig") or "").strip()
            expanded = os.path.expanduser(raw_kc or "~/.kube/config")
            if not os.path.isfile(expanded):
                return {"toast": {"level": "error", "message": f"未找到本机 Kubeconfig 文件：{expanded}"}, "panel": render_panel(params)}
            try:
                with open(expanded, "r", encoding="utf-8") as fh:
                    parsed = parse_simple_kubeconfig(
                        fh.read(),
                        base_dir=os.path.dirname(expanded),
                        context_name=entry["context"],
                    )
                if parsed:
                    default_ns = parsed.get("defaultNamespace") or ""
            except Exception as err:
                return {"toast": {"level": "error", "message": f"解析 Kubeconfig 失败：{err}"}, "panel": render_panel(params)}
            entry.update(
                {
                    "mode": "local_kube",
                    "localAuthMode": "kubeconfig_path",
                    "kubeconfigPath": raw_kc,
                    "insecureSkipTlsVerify": str(payload.get("insecureSkipTlsVerify")).lower() == "true",
                }
            )
        elif form_mode == "local_inline":
            if picked_file:
                exp_file = os.path.expanduser(picked_file)
                try:
                    with open(exp_file, "r", encoding="utf-8") as fh:
                        secret_payload = fh.read().strip()
                except Exception as err:
                    return {"toast": {"level": "error", "message": f"读取 Kubeconfig 文件失败：{err}"}, "panel": render_panel(params)}
            if not secret_payload:
                return {"toast": {"level": "error", "message": "请选择 Kubeconfig 文件或粘贴 YAML 内容"}, "panel": render_panel(params)}
            try:
                parsed = parse_simple_kubeconfig(secret_payload, context_name=entry["context"])
                if not parsed:
                    return {"toast": {"level": "error", "message": "无法解析 Kubeconfig 中的 server 地址"}, "panel": render_panel(params)}
                default_ns = parsed.get("defaultNamespace") or ""
            except Exception as err:
                return {"toast": {"level": "error", "message": f"解析 Kubeconfig 失败：{err}"}, "panel": render_panel(params)}
            entry.update(
                {
                    "mode": "local_kube",
                    "localAuthMode": "inline_kubeconfig",
                    "resolvedApiServer": parsed.get("apiServer") or "",
                    "resolvedContext": parsed.get("resolvedContext") or "",
                    "insecureSkipTlsVerify": str(payload.get("insecureSkipTlsVerify")).lower() == "true",
                }
            )
            secret_set(cluster_secret_key(cid), secret_payload)
        else:
            api_srv = (payload.get("apiServer") or "").strip().rstrip("/")
            if not (api_srv.startswith("https://") or api_srv.startswith("http://")):
                return {"toast": {"level": "error", "message": "请填写有效的 API Server 地址（https:// 或 http://）"}, "panel": render_panel(params)}
            if not secret_payload:
                return {"toast": {"level": "error", "message": "请填写 Bearer Token"}, "panel": render_panel(params)}
            entry.update(
                {
                    "mode": "local_kube",
                    "localAuthMode": "token",
                    "apiServer": api_srv,
                    "insecureSkipTlsVerify": str(payload.get("insecureSkipTlsVerify")).lower() == "true",
                }
            )
            secret_set(cluster_secret_key(cid), secret_payload)

        toast = {"level": "success", "message": f"已保存集群「{name}」"}
        try:
            ns_list = fetch_namespaces(entry)
            if ns_list:
                entry["knownNamespaces"] = ns_list
                toast["message"] = f"已保存并连通「{name}」，发现 {len(ns_list)} 个 Namespace"
        except Exception as err:
            toast = {"level": "warning", "message": f"已保存「{name}」，但连通性探测失败：{err}"}

        clusters = load_clusters()
        clusters.append(entry)
        save_clusters(clusters)
        state["clusterId"] = cid
        state["namespace"] = default_ns if default_ns and default_ns in entry["knownNamespaces"] else entry["knownNamespaces"][0]
        set_ui_state(state)
        return {"toast": toast, "panel": render_panel(params)}

    if action_id == "test_cluster":
        clusters = load_clusters()
        target = next((c for c in clusters if c["id"] == payload.get("id")), None)
        if not target:
            return {"toast": {"level": "error", "message": "未找到集群"}}
        try:
            ns_list = fetch_namespaces(target)
            target["knownNamespaces"] = ns_list or ["default"]
            save_clusters(clusters)
            return {"toast": {"level": "success", "message": f"连接成功，发现 {len(target['knownNamespaces'])} 个 Namespace"}, "panel": render_panel(params)}
        except Exception as err:
            return {"toast": {"level": "error", "message": f"连接失败：{err}"}, "panel": render_panel(params)}

    if action_id == "delete_cluster":
        cid = payload.get("id") or ""
        clusters = [c for c in load_clusters() if c["id"] != cid]
        save_clusters(clusters)
        try:
            secret_delete(cluster_secret_key(cid))
        except Exception:
            pass
        if state.get("clusterId") == cid:
            state["clusterId"] = clusters[0]["id"] if clusters else ""
            set_ui_state(state)
        return {"toast": {"level": "success", "message": "已删除集群"}, "panel": render_panel(params)}

    if action_id in ("pod_logs", "pod_describe"):
        cluster = find_cluster(payload.get("clusterId") or state.get("clusterId"))
        ns = validate_ns(payload.get("namespace") or state.get("namespace") or "default")
        pod = validate_name(payload.get("pod") or "")
        if action_id == "pod_logs":
            out = run_kubectl(cluster, ["logs", pod, "-n", ns, "--tail", "200"])
            state["detailTitle"] = f"Pod 日志 · {pod}"
        else:
            out = run_kubectl(cluster, ["describe", "pod", pod, "-n", ns])
            state["detailTitle"] = f"Pod Describe · {pod}"
        state["detailText"] = out
        set_ui_state(state)
        return {"panel": render_panel(params)}

    if action_id in ("insert_logs_cmd", "insert_exec_cmd"):
        ns = validate_ns(payload.get("namespace") or state.get("namespace") or "default")
        pod = validate_name(payload.get("pod") or "")
        cluster = find_cluster(payload.get("clusterId") or state.get("clusterId"))
        if action_id == "insert_logs_cmd":
            cmd = build_ssh_kubectl_cmd(cluster, ["logs", "-f", "--tail=100", pod, "-n", ns])
        else:
            cmd = build_ssh_kubectl_cmd(cluster, ["exec", "-it", pod, "-n", ns, "--", "sh"])
        return {"insertCommand": cmd, "toast": {"level": "info", "message": "已插入命令到终端"}}

    if action_id == "bulk_delete_pods":
        cluster = find_cluster(state.get("clusterId"))
        ns = validate_ns(state.get("namespace") or "default")
        ids = payload.get("ids") or []
        for pod in ids:
            run_kubectl(cluster, ["delete", "pod", validate_name(pod), "-n", ns, "--wait=false"])
        return {"toast": {"level": "success", "message": f"已触发删除 {len(ids)} 个 Pod"}, "panel": render_panel(params)}

    if action_id == "restart_deploy":
        cluster = find_cluster(payload.get("clusterId") or state.get("clusterId"))
        ns = validate_ns(payload.get("namespace") or state.get("namespace") or "default")
        name = validate_name(payload.get("name") or "")
        run_kubectl(cluster, ["rollout", "restart", f"deployment/{name}", "-n", ns])
        return {"toast": {"level": "success", "message": f"已触发滚动重启 {name}"}, "panel": render_panel(params)}

    if action_id == "scale_workload":
        cluster = find_cluster(state.get("clusterId"))
        ns = validate_ns(state.get("namespace") or "default")
        kind = normalize_kind(payload.get("kind") or "deployment")
        name = validate_name(payload.get("name") or "")
        replicas = max(0, min(200, int(payload.get("replicas") or 0)))
        run_kubectl(cluster, ["scale", f"{kind}/{name}", "-n", ns, f"--replicas={replicas}"])
        return {"toast": {"level": "success", "message": f"已将 {kind}/{name} 副本数调整为 {replicas}"}, "panel": render_panel(params)}

    return {"toast": {"level": "warning", "message": f"未知操作: {action_id}"}}


def main():
    for stream in (sys.stdin, sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    for raw_line in sys.stdin:
        line = raw_line.strip()
        if not line:
            continue
        msg = json.loads(line)
        method = msg.get("method")
        mid = msg.get("id")
        params = msg.get("params") or {}
        if method == "shutdown":
            break
        try:
            if method == "initialize":
                send_json({"jsonrpc": "2.0", "id": mid, "result": {"ok": True}})
            elif method == "panel.render":
                send_json({"jsonrpc": "2.0", "id": mid, "result": render_panel(params)})
            elif method == "panel.action":
                send_json({"jsonrpc": "2.0", "id": mid, "result": handle_panel_action(params)})
            elif method == "ai.listTargets":
                send_json({"jsonrpc": "2.0", "id": mid, "result": handle_ai_list_targets()})
            elif method == "ai.invokeTool":
                send_json({"jsonrpc": "2.0", "id": mid, "result": handle_ai_invoke_tool(params)})
            else:
                send_json({"jsonrpc": "2.0", "id": mid, "error": {"code": -32601, "message": f"未知方法: {method}"}})
        except Exception as err:
            send_json({"jsonrpc": "2.0", "id": mid, "error": {"code": -32000, "message": str(err)}})


if __name__ == "__main__":
    main()
