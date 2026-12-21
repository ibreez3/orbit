import datetime
import json
import os
import re
import secrets
import shlex
import shutil
import sys

config = {}
plugin_data_dir = ""
cb_seq = 0

RUN_ID_RE = re.compile(r"^\d{8}-\d{6}-[0-9a-f]{4}$")
PROP_KEY_RE = re.compile(r"^[A-Za-z0-9_.\-]+$")
HEAP_RE = re.compile(r"^[-A-Za-z0-9=:._ ]*$")
SUMMARY_RE = re.compile(
    r"summary\s*=\s*(\d+)\s+in\s+([0-9:.]+)\s*=\s*([0-9.]+)/s\s+"
    r"Avg:\s*(\d+)\s+Min:\s*(\d+)\s+Max:\s*(\d+)\s+Err:\s*(\d+)\s*\(([^)]+)\)"
)

STAT_KEYS = (
    "transaction",
    "sampleCount",
    "errorCount",
    "errorPct",
    "meanResTime",
    "medianResTime",
    "minResTime",
    "maxResTime",
    "pct1ResTime",
    "pct2ResTime",
    "pct3ResTime",
    "throughput",
    "receivedKBytesPerSec",
    "sentKBytesPerSec",
)


def send(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def call_host(method, params):
    global cb_seq
    cb_seq += 1
    req_id = f"cb-{cb_seq}"
    send({"jsonrpc": "2.0", "id": req_id, "method": method, "params": params})
    while True:
        line = sys.stdin.readline()
        if not line:
            raise RuntimeError("host closed stdin")
        msg = json.loads(line)
        if msg.get("id") == req_id:
            if "error" in msg:
                raise RuntimeError(msg["error"].get("message", "host error"))
            return msg.get("result")


def storage_get(key, default=None):
    try:
        res = call_host("host.storage.get", {"key": key})
        val = (res or {}).get("value")
        return default if val is None else val
    except Exception:
        return default


def storage_set(key, value):
    try:
        call_host("host.storage.set", {"key": key, "value": value})
    except Exception:
        pass


def ssh_exec(server_id, command, timeout_ms=25000):
    return call_host(
        "host.ssh.exec",
        {"serverId": server_id, "command": command, "timeoutMs": int(timeout_ms)},
    )


def sftp_upload(server_id, local_path, remote_path, overwrite=True):
    return call_host(
        "host.sftp.upload",
        {
            "serverId": server_id,
            "localPath": local_path,
            "remotePath": remote_path,
            "overwrite": overwrite,
        },
    )


def sftp_download(server_id, remote_path, local_subdir, directory=False):
    return call_host(
        "host.sftp.download",
        {
            "serverId": server_id,
            "remotePath": remote_path,
            "localSubdir": local_subdir,
            "directory": directory,
        },
    )


def list_servers():
    res = call_host("host.servers.list", {})
    return (res or {}).get("servers") or []


def parse_int(value, default, lo, hi):
    try:
        raw = str(value).strip()
        if raw == "":
            return int(default)
        num = int(float(raw))
    except Exception:
        return int(default)
    return max(int(lo), min(int(hi), num))


def parse_props(text):
    props = []
    if not text:
        return props
    for idx, raw_line in enumerate(str(text).splitlines(), start=1):
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        if "=" not in line:
            raise ValueError(f"第 {idx} 行属性格式无效（缺少 '='）：{line}")
        key, val = line.split("=", 1)
        key = key.strip()
        val = val.strip()
        if not key or not PROP_KEY_RE.match(key):
            raise ValueError(f"第 {idx} 行属性名无效：{key}")
        props.append((key, val))
    return props


def validate_heap(s):
    cleaned = str(s or "").strip()
    if "\n" in cleaned or "\r" in cleaned or "\0" in cleaned:
        raise ValueError("heapOpts 不能包含换行或空字符")
    if not HEAP_RE.match(cleaned):
        raise ValueError(f"heapOpts 包含非法字符：{cleaned}")
    return cleaned


def _reject_control(value, label):
    if "\n" in value or "\r" in value or "\0" in value:
        raise ValueError(f"{label} 不能包含换行或空字符")


def jmeter_bin(cfg):
    home = str((cfg or {}).get("jmeterHome") or "").strip()
    _reject_control(home, "jmeterHome")
    if home:
        return shlex.quote(home.rstrip("/") + "/bin/jmeter")
    return "jmeter"


def env_prefix(cfg):
    parts = []
    heap = validate_heap((cfg or {}).get("heapOpts") or "")
    if heap:
        parts.append(f"HEAP={shlex.quote(heap)}")
    java_home = str((cfg or {}).get("javaHome") or "").strip()
    _reject_control(java_home, "javaHome")
    if java_home:
        parts.append(f"JAVA_HOME={shlex.quote(java_home)}")
    if not parts:
        return ""
    return "env " + " ".join(parts) + " "


def workdir_shell(cfg):
    raw = str((cfg or {}).get("workDir") or "~/orbit-jmeter").strip() or "~/orbit-jmeter"
    _reject_control(raw, "workDir")
    if raw == "~":
        return '"$HOME"'
    if raw.startswith("~/"):
        return '"$HOME"/' + shlex.quote(raw[2:])
    return shlex.quote(raw)


def new_run_id():
    return datetime.datetime.now().strftime("%Y%m%d-%H%M%S-") + secrets.token_hex(2)


def _data_dir_for_run(cfg, run_dir):
    base = str((cfg or {}).get("dataDir") or "/tmp/orbit-jmeter-data").strip() or "/tmp/orbit-jmeter-data"
    _reject_control(base, "dataDir")
    run_id = os.path.basename(str(run_dir).rstrip("/"))
    return base.rstrip("/") + "/" + run_id


def build_run_command(cfg, run_dir, jmx, props, report, remote_hosts=None, master_rmi_host=None):
    _reject_control(str(run_dir), "runDir")
    _reject_control(str(jmx), "jmx")
    jm = jmeter_bin(cfg)
    env = env_prefix(cfg)
    run_data_dir = _data_dir_for_run(cfg, run_dir)
    prop_items = list(props.items()) if isinstance(props, dict) else list(props or [])

    parts = [
        f"cd {shlex.quote(run_dir)} && nohup {env}{jm} -n",
        f"-t {shlex.quote(jmx)}",
        "-l result.jtl",
        "-j jmeter.log",
    ]
    if report:
        parts.append("-e -o report")

    if remote_hosts:
        client_port = parse_int((cfg or {}).get("clientRmiPort"), 60000, 1, 65535)
        parts.append(f"-R {shlex.quote(','.join(remote_hosts))}")
        parts.append("-Jserver.rmi.ssl.disable=true")
        parts.append(f"-Jclient.rmi.localport={client_port}")
        if master_rmi_host:
            _reject_control(str(master_rmi_host), "masterRmiHost")
            parts.append(shlex.quote(f"-Djava.rmi.server.hostname={master_rmi_host}"))
        parts.append(shlex.quote(f"-JdataDir={run_data_dir}"))
        parts.append(shlex.quote(f"-GdataDir={run_data_dir}"))
        for k, v in prop_items:
            parts.append(shlex.quote(f"-G{k}={v}"))
    else:
        parts.append(shlex.quote(f"-JdataDir={run_data_dir}"))
        for k, v in prop_items:
            parts.append(shlex.quote(f"-J{k}={v}"))

    return " ".join(parts) + " > run.log 2>&1 < /dev/null & echo $!"


def build_slave_start_command(cfg, agent_dir, rmi_host):
    _reject_control(str(agent_dir), "agentDir")
    _reject_control(str(rmi_host), "rmiHost")
    jm = jmeter_bin(cfg)
    env = env_prefix(cfg)
    server_port = parse_int((cfg or {}).get("rmiServerPort"), 1099, 1, 65535)
    local_port = parse_int((cfg or {}).get("rmiLocalPort"), 50000, 1, 65535)
    return (
        f"mkdir -p {shlex.quote(agent_dir)} && cd {shlex.quote(agent_dir)} && "
        f"nohup {env}{jm} -s -j jmeter-server.log "
        f"{shlex.quote(f'-Djava.rmi.server.hostname={rmi_host}')} "
        f"-Jserver.rmi.ssl.disable=true "
        f"-Jserver_port={server_port} "
        f"-Jserver.rmi.localport={local_port} "
        f"> jmeter-server.out 2>&1 < /dev/null & echo $!"
    )


def parse_summary_line(log_text):
    if not log_text:
        return None
    matches = SUMMARY_RE.findall(str(log_text))
    if not matches:
        return None
    samples, elapsed, tps, avg, min_ms, max_ms, err, err_pct = matches[-1]
    return {
        "samples": int(samples),
        "elapsed": elapsed,
        "tps": float(tps),
        "avg": int(avg),
        "min": int(min_ms),
        "max": int(max_ms),
        "err": int(err),
        "errPct": err_pct.strip(),
    }


def _extract_stat_item(name, raw):
    item = {"transaction": str((raw or {}).get("transaction") or name)}
    for key in STAT_KEYS:
        if key == "transaction":
            continue
        item[key] = (raw or {}).get(key, 0)
    return item


def parse_statistics(json_text):
    data = json.loads(json_text)
    if not isinstance(data, dict):
        raise ValueError("statistics.json 内容不是对象")
    total = _extract_stat_item("Total", data.get("Total")) if "Total" in data else None
    rows = []
    for name, raw in data.items():
        if name == "Total":
            continue
        if isinstance(raw, dict):
            rows.append(_extract_stat_item(name, raw))
    return total, rows


def _fmt_num(val, digits=1):
    try:
        return f"{float(val):.{digits}f}"
    except Exception:
        return str(val)


def _now_str():
    return datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")


def _history_limit():
    return parse_int(config.get("historyLimit"), 20, 1, 200)


def _data_dir_abs_root():
    return plugin_data_dir or os.environ.get("ORBIT_PLUGIN_DATA_DIR", "")


def _local_report_dir(run_id):
    return os.path.join(_data_dir_abs_root(), "reports", run_id, "report")


def _resolve_work_dir(server_id):
    cache = storage_get("workDirAbs", {}) or {}
    cached = cache.get(server_id)
    if isinstance(cached, str) and cached.startswith("/"):
        return cached
    wd = workdir_shell(config)
    res = ssh_exec(server_id, f"mkdir -p {wd} && cd {wd} && pwd")
    if res.get("exitCode", 1) != 0:
        raise RuntimeError(f"无法解析远端工作目录：{(res.get('stderr') or res.get('stdout') or '').strip()}")
    lines = [l.strip() for l in (res.get("stdout") or "").splitlines() if l.strip()]
    path = lines[-1] if lines else ""
    if not path.startswith("/"):
        raise RuntimeError(f"远端工作目录返回异常：{path}")
    cache[server_id] = path
    storage_set("workDirAbs", cache)
    return path


def _resolve_rmi_host(server_id, fallback_host):
    mode = str(config.get("rmiAddressMode") or "auto_private")
    if mode == "ssh_host":
        return fallback_host
    res = ssh_exec(server_id, "hostname -I 2>/dev/null | awk '{print $1}'")
    ip = ((res.get("stdout") or "").strip().splitlines() or [""])[0].strip()
    return ip if ip else fallback_host


def _probe_env(server_id):
    jm = jmeter_bin(config)
    env = env_prefix(config)
    cmd = (
        "echo '__JAVA__'; (java -version 2>&1 | head -n 1 || true); "
        f"echo '__JM__'; ({env}{jm} -v 2>&1 | grep -m1 -i version || {env}{jm} -v 2>&1 | head -n 2 || true); "
        "echo '__CPU__'; (nproc 2>/dev/null || echo '-'); "
        "echo '__MEM__'; (free -m 2>/dev/null | awk '/Mem:/{print $2}' || echo '-'); "
        "echo '__ULIMIT__'; (ulimit -n 2>/dev/null || echo '-'); "
        "echo '__IP__'; (hostname -I 2>/dev/null || echo '-')"
    )
    res = ssh_exec(server_id, cmd)
    raw = res.get("stdout") or ""
    sections = {}
    current = None
    for line in raw.splitlines():
        tag = line.strip()
        if tag in ("__JAVA__", "__JM__", "__CPU__", "__MEM__", "__ULIMIT__", "__IP__"):
            current = tag
            sections[current] = []
        elif current is not None:
            sections[current].append(line.strip())
    get_val = lambda k: " ".join([x for x in sections.get(k, []) if x]).strip() or "-"
    java_ver = get_val("__JAVA__")
    jm_ver = get_val("__JM__")
    ulimit_raw = get_val("__ULIMIT__")
    return {
        "java": java_ver,
        "jmeter": jm_ver,
        "cpu": get_val("__CPU__"),
        "memMb": get_val("__MEM__"),
        "ulimit": ulimit_raw,
        "ips": get_val("__IP__"),
        "javaMissing": java_ver == "-" or "not found" in java_ver.lower(),
        "jmeterMissing": jm_ver == "-" or "not found" in jm_ver.lower(),
    }


def _check_pid_alive(server_id, pid):
    try:
        pid_int = int(str(pid).strip())
    except Exception:
        return False
    if pid_int <= 0:
        return False
    res = ssh_exec(server_id, f"kill -0 {pid_int} 2>/dev/null && echo ALIVE || echo DEAD")
    return "ALIVE" in (res.get("stdout") or "")


def _extract_pid(stdout):
    for line in reversed((stdout or "").splitlines()):
        s = line.strip()
        if s.isdigit():
            return int(s)
    raise RuntimeError(f"未获取到后台进程 PID：{(stdout or '').strip()}")


def _get_runs():
    runs = storage_get("runs", [])
    return runs if isinstance(runs, list) else []


def _save_runs(runs):
    storage_set("runs", runs[: _history_limit()])


def _default_tab():
    saved = storage_get("tab")
    if saved in ("env", "nodes", "new", "runs"):
        return saved
    for r in _get_runs():
        if r.get("status") == "running":
            return "runs"
    return "new"


def _nav_bar(active_tab):
    tabs = [
        ("env", "环境"),
        ("nodes", "分布式节点"),
        ("new", "新建压测"),
        ("runs", "任务与报告"),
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


def _empty_no_server():
    return {
        "title": "JMeter 压测控制台",
        "blocks": [
            {
                "type": "empty_state",
                "title": "请先连接一台已保存的 SSH 服务器作为 Master",
                "message": "连接 Linux 主机后即可检测 JMeter 环境、管理分布式施压节点、发起压测并一键拉回 HTML 报告。",
            }
        ],
    }


def _render_env(server_id, server_name):
    info = _probe_env(server_id)
    warnings = []
    if info["javaMissing"]:
        warnings.append("未检测到 Java 运行环境（需要 Java 8+ / 17）。")
    if info["jmeterMissing"]:
        warnings.append("未检测到 JMeter（请在插件设置填写 JMeter 安装目录或安装至 PATH）。")
    try:
        if info["ulimit"] != "-" and int(info["ulimit"]) < 65535:
            warnings.append(f"当前 `ulimit -n` 为 {info['ulimit']}，建议高并发压测前调高至 65535 以上。")
    except Exception:
        pass

    blocks = [
        _nav_bar("env"),
        {
            "type": "key_value",
            "title": "Master 环境检测",
            "items": [
                {"key": "Java 版本", "value": info["java"], "mono": True},
                {"key": "JMeter 版本", "value": info["jmeter"], "mono": True},
                {"key": "CPU 核数", "value": info["cpu"]},
                {"key": "内存 (MB)", "value": info["memMb"]},
                {"key": "ulimit -n", "value": info["ulimit"], "mono": True},
                {"key": "本机 IP", "value": info["ips"], "mono": True},
            ],
        },
        {
            "type": "action_bar",
            "actions": [
                {"id": "insert_install", "label": "插入 JMeter 5.6.3 安装命令", "style": "primary"},
                {"id": "insert_java_hint", "label": "插入 Java 安装提示", "style": "secondary"},
            ],
        },
    ]
    if warnings:
        blocks.append({"type": "markdown", "content": "\n".join(f"- ⚠ {w}" for w in warnings)})
    return {
        "title": f"JMeter · {server_name}",
        "subtitle": "Master 环境检测",
        "refreshAction": "refresh",
        "blocks": blocks,
    }


def _render_nodes(server_id, server_name, extra_blocks=None):
    all_servers = list_servers()
    slave_group = set(storage_get("slaveGroup", []) or [])
    slaves_state = storage_get("slaves", {}) or {}
    node_checks = storage_get("nodeChecks", {}) or {}

    rows = []
    running_cnt = 0
    for srv in all_servers:
        sid = srv.get("id")
        if not sid or sid == server_id:
            continue
        in_group = sid in slave_group
        st = slaves_state.get(sid) or {}
        chk = node_checks.get(sid) or {}
        pid = st.get("pid")
        status_text = chk.get("status") or ("已启动 (PID %s)" % pid if pid else "未启动")
        if "运行中" in status_text or (pid and "已停止" not in status_text and "异常" not in status_text):
            running_cnt += 1
        rmi_info = st.get("rmiHost") or chk.get("rmiHost") or "-"
        if pid:
            row_actions = [
                {
                    "id": "node_stop",
                    "label": "停止",
                    "style": "danger",
                    "payload": {"nodeId": sid, "nodeName": srv.get("name", sid)},
                    "confirm": {"title": f"确认停止节点 {srv.get('name', sid)}？", "message": f"将终止 PID {pid} 上的 jmeter-server。"},
                },
                {"id": "node_log", "label": "查看日志命令", "style": "secondary", "payload": {"nodeId": sid}},
            ]
        else:
            row_actions = [
                {
                    "id": "node_start",
                    "label": "启动",
                    "style": "primary",
                    "payload": {"nodeId": sid, "nodeName": srv.get("name", sid), "nodeHost": srv.get("host", "")},
                    "confirm": {"title": f"确认在 {srv.get('name', sid)} 启动 jmeter-server？", "message": "将使用插件配置中的 RMI 端口与地址策略以后台方式启动。"},
                },
                {"id": "node_log", "label": "查看日志命令", "style": "secondary", "payload": {"nodeId": sid}},
            ]
        rows.append(
            {
                "id": sid,
                "cells": {
                    "name": srv.get("name", sid),
                    "host": srv.get("host", ""),
                    "group": "是" if in_group else "否",
                    "status": status_text,
                    "rmi": rmi_info,
                },
                "rowActions": row_actions,
            }
        )

    rmi_server_port = parse_int(config.get("rmiServerPort"), 1099, 1, 65535)
    rmi_local_port = parse_int(config.get("rmiLocalPort"), 50000, 1, 65535)
    client_rmi_port = parse_int(config.get("clientRmiPort"), 60000, 1, 65535)

    blocks = [
        _nav_bar("nodes"),
        {
            "type": "stats_row",
            "items": [
                {"label": "候选节点", "value": str(len(rows)), "tone": "default"},
                {"label": "施压组成员", "value": str(len([r for r in rows if r["id"] in slave_group])), "tone": "success" if slave_group else "default"},
                {"label": "运行中", "value": str(running_cnt), "tone": "success" if running_cnt else "default"},
            ],
        },
        {
            "type": "table",
            "title": "分布式施压节点（不含当前 Master）",
            "searchable": True,
            "columns": [
                {"key": "name", "title": "名称"},
                {"key": "host", "title": "主机"},
                {"key": "group", "title": "施压组"},
                {"key": "status", "title": "状态"},
                {"key": "rmi", "title": "RMI 地址"},
            ],
            "bulkActions": [
                {"id": "group_add", "label": "加入施压组", "style": "primary"},
                {"id": "group_remove", "label": "移出施压组", "style": "secondary"},
                {"id": "nodes_check", "label": "检查节点", "style": "secondary"},
                {
                    "id": "nodes_start",
                    "label": "批量启动",
                    "style": "primary",
                    "confirm": {"title": "确认批量启动 {{count}} 台节点的 jmeter-server？", "message": "启动前请确保防火墙已放通 RMI 端口，且各节点 JMeter 版本一致。"},
                },
                {
                    "id": "nodes_stop",
                    "label": "批量停止",
                    "style": "danger",
                    "confirm": {"title": "确认批量停止 {{count}} 台节点的 jmeter-server？", "message": "将向已记录的 PID 发送 TERM 信号。"},
                },
            ],
            "rows": rows,
        },
        {
            "type": "markdown",
            "content": (
                f"**防火墙与网络要求**：Master → Slave 放通 `{rmi_server_port}` 与 `{rmi_local_port}`；"
                f"Slave → Master 放通 `{client_rmi_port}`。各节点之间必须能通过 IP 直连，仅配置跳板机无法建立 RMI 通信。"
                "「查看日志命令」仅在当前活跃终端切换到对应节点时插入有效。"
            ),
        },
    ]
    if extra_blocks:
        blocks.extend(extra_blocks)
    return {
        "title": f"JMeter · {server_name}",
        "subtitle": "分布式节点管理",
        "refreshAction": "refresh",
        "blocks": blocks,
    }


def _render_new(server_id, server_name, extra_blocks=None):
    pending = storage_get("pending")
    blocks = [_nav_bar("new")]

    if pending and isinstance(pending, dict):
        items = [
            {"key": "任务 ID", "value": str(pending.get("runId") or ""), "mono": True},
            {"key": "模式", "value": "分布式" if pending.get("mode") == "distributed" else "单机"},
            {"key": "JMX", "value": str(pending.get("jmxName") or ""), "mono": True},
            {"key": "远端目录", "value": str(pending.get("runDir") or ""), "mono": True},
            {"key": "并发/爬坡/时长", "value": f"{pending.get('threads')} 线程 / {pending.get('rampUp')}s / {pending.get('duration')}s"},
            {"key": "生成 HTML 报告", "value": "是" if pending.get("report") else "否"},
            {"key": "数据文件数", "value": str(pending.get("dataFileCount", 0))},
        ]
        if pending.get("mode") == "distributed":
            names = ", ".join(s.get("name", s.get("rmiHost", "")) for s in (pending.get("slaves") or []))
            items.append({"key": "施压节点", "value": names or "-"})
        confirm_msg = (
            f"模式：{'分布式' if pending.get('mode') == 'distributed' else '单机'}，"
            f"并发：{pending.get('threads')}，时长：{pending.get('duration')}s"
            + (f"，节点：{len(pending.get('slaves') or [])} 台" if pending.get("mode") == "distributed" else "")
            + "。请确认目标系统允许压测。"
        )
        blocks.append({"type": "key_value", "title": "预检通过 · 待确认压测任务", "items": items})
        blocks.append(
            {
                "type": "action_bar",
                "actions": [
                    {
                        "id": "start_run",
                        "label": "确认启动压测",
                        "style": "primary",
                        "confirm": {"title": "确认开始压测？", "message": confirm_msg},
                    },
                    {"id": "cancel_pending", "label": "取消本次任务", "style": "danger"},
                ],
            }
        )

    blocks.append(
        {
            "type": "markdown",
            "content": (
                "**JMX 脚本约定**：建议使用 `${__P(threads,10)}`、`${__P(rampUp,10)}`、`${__P(duration,60)}`，"
                "并在线程组勾选 **Scheduler**；CSV 参数化路径使用 `${__P(dataDir,.)}/users.csv`。"
            ),
        }
    )
    blocks.append(
        {
            "type": "form",
            "title": "新建压测任务（预检并上传文件）",
            "submitAction": "precheck",
            "submitLabel": "执行预检并上传",
            "fields": [
                {"key": "jmxLocal", "label": "本地 .jmx 文件（与远端路径二选一）", "type": "file", "extensions": ["jmx"], "placeholder": "选择本地测试计划"},
                {"key": "jmxRemote", "label": "远端已有 .jmx 路径", "type": "text", "placeholder": "例如 /opt/tests/api.jmx"},
                {"key": "dataFiles", "label": "参数化数据文件（可选，多选）", "type": "file", "multiple": True, "placeholder": "选择 CSV 等数据文件"},
                {
                    "key": "mode",
                    "label": "压测模式",
                    "type": "select",
                    "default": "local",
                    "options": [
                        {"label": "单机（仅在当前 Master 执行）", "value": "local"},
                        {"label": "分布式（Master-Slave）", "value": "distributed"},
                    ],
                },
                {"key": "threads", "label": "并发线程数 (-Jthreads)", "type": "number", "default": 10},
                {"key": "rampUp", "label": "爬坡时间秒 (-JrampUp)", "type": "number", "default": 10},
                {"key": "duration", "label": "持续时间秒 (-Jduration)", "type": "number", "default": 60},
                {"key": "report", "label": "生成 HTML 报告 (-e -o report)", "type": "boolean", "default": "true"},
                {"key": "extraProps", "label": "附加属性（每行 key=value）", "type": "textarea", "placeholder": "targetHost=10.0.0.100\ntargetPort=8080"},
            ],
        }
    )
    if extra_blocks:
        blocks.extend(extra_blocks)
    return {
        "title": f"JMeter · {server_name}",
        "subtitle": "新建压测任务",
        "refreshAction": "refresh",
        "blocks": blocks,
    }


def _render_runs(server_id, server_name, extra_blocks=None):
    runs = _get_runs()
    dirty = False
    active_run = None
    active_blocks = []
    auto_refresh = None

    for run in runs:
        if run.get("status") != "running":
            continue
        r_sid = run.get("serverId") or server_id
        if _check_pid_alive(r_sid, run.get("pid")):
            if active_run is None:
                active_run = run
        else:
            run_dir = str(run.get("runDir") or "")
            if run.get("report"):
                chk = ssh_exec(r_sid, f"test -s {shlex.quote(run_dir + '/report/statistics.json')} && echo OK || echo NO")
                ok = "OK" in (chk.get("stdout") or "")
            else:
                chk = ssh_exec(
                    r_sid,
                    f"test -s {shlex.quote(run_dir + '/result.jtl')} && grep -q 'end of run' {shlex.quote(run_dir + '/run.log')} && echo OK || echo NO",
                )
                ok = "OK" in (chk.get("stdout") or "")
            run["status"] = "completed" if ok else "failed"
            dirty = True
            if not ok:
                tail_res = ssh_exec(r_sid, f"tail -n 30 {shlex.quote(run_dir + '/run.log')} 2>&1 || true")
                active_blocks.append(
                    {
                        "type": "code_block",
                        "title": f"任务 {run.get('runId')} 异常退出日志",
                        "language": "text",
                        "code": (tail_res.get("stdout") or "").strip(),
                    }
                )

    if dirty:
        _save_runs(runs)

    if active_run:
        r_sid = active_run.get("serverId") or server_id
        run_dir = str(active_run.get("runDir") or "")
        log_res = ssh_exec(r_sid, f"tail -n 400 {shlex.quote(run_dir + '/run.log')} 2>&1 || true")
        log_text = log_res.get("stdout") or ""
        summary = parse_summary_line(log_text)
        tail15 = "\n".join(log_text.splitlines()[-15:]).strip()
        auto_refresh = 5
        if summary:
            err_tone = "danger" if summary["err"] > 0 else "success"
            active_blocks.append(
                {
                    "type": "stats_row",
                    "items": [
                        {"label": "样本数", "value": str(summary["samples"]), "tone": "default"},
                        {"label": "TPS", "value": _fmt_num(summary["tps"], 1), "tone": "success"},
                        {"label": "Avg (ms)", "value": str(summary["avg"]), "tone": "default"},
                        {"label": "错误", "value": f"{summary['err']} ({summary['errPct']})", "tone": err_tone},
                    ],
                }
            )
        else:
            active_blocks.append(
                {
                    "type": "key_value",
                    "title": f"运行中 · {active_run.get('runId')}",
                    "items": [
                        {"key": "PID", "value": str(active_run.get("pid")), "mono": True},
                        {"key": "模式", "value": "分布式" if active_run.get("mode") == "distributed" else "单机"},
                        {"key": "状态", "value": "正在初始化或等待首个 summary 输出..."},
                    ],
                }
            )
        active_blocks.append(
            {
                "type": "action_bar",
                "actions": [
                    {
                        "id": "stop_run",
                        "label": "优雅停止",
                        "style": "secondary",
                        "payload": {"runId": active_run.get("runId")},
                        "confirm": {"title": "确认优雅停止当前压测？", "message": "将调用 stoptest.sh（或发送 SIGTERM）。"},
                    },
                    {
                        "id": "kill_run",
                        "label": "强制终止",
                        "style": "danger",
                        "payload": {"runId": active_run.get("runId")},
                        "confirm": {"title": "确认强制终止当前压测？", "message": "将发送 SIGKILL，可能导致 JTL 未刷新完整。"},
                    },
                    {
                        "id": "follow_log",
                        "label": "终端跟踪日志",
                        "style": "secondary",
                        "payload": {"runId": active_run.get("runId")},
                    },
                ],
            }
        )
        active_blocks.append(
            {
                "type": "code_block",
                "title": f"实时日志尾部（{active_run.get('runId')}）",
                "language": "text",
                "code": tail15 or "暂无日志输出",
            }
        )

    rows = []
    for run in runs:
        total = run.get("total") or {}
        run_id = run.get("runId", "")
        st = run.get("status", "")
        actions = []
        if st == "completed" and run.get("report", True):
            actions.append({"id": "view_result", "label": "查看结果", "style": "primary", "payload": {"runId": run_id}})
            actions.append({"id": "open_report", "label": "打开报告", "style": "secondary", "payload": {"runId": run_id}})
        actions.append(
            {
                "id": "delete_run",
                "label": "删除",
                "style": "danger",
                "payload": {"runId": run_id},
                "confirm": {"title": f"确认删除压测记录 {run_id}？", "message": "将清理远端目录、数据目录及本地缓存报告。"},
            }
        )
        rows.append(
            {
                "id": run_id,
                "cells": {
                    "time": str(run.get("startedAt") or "-"),
                    "mode": "分布式" if run.get("mode") == "distributed" else "单机",
                    "jmx": str(run.get("jmxName") or "-"),
                    "samples": str(total.get("sampleCount", "-")) if total else "-",
                    "tps": _fmt_num(total.get("throughput"), 1) if total else "-",
                    "avg": _fmt_num(total.get("meanResTime"), 1) if total else "-",
                    "p95": _fmt_num(total.get("pct2ResTime"), 1) if total else "-",
                    "err": f"{_fmt_num(total.get('errorPct'), 2)}%" if total else "-",
                    "status": st,
                },
                "rowActions": actions,
            }
        )

    blocks = [_nav_bar("runs")]
    blocks.extend(active_blocks)
    blocks.append(
        {
            "type": "table",
            "title": "压测任务历史",
            "searchable": True,
            "columns": [
                {"key": "time", "title": "时间"},
                {"key": "mode", "title": "模式"},
                {"key": "jmx", "title": "脚本"},
                {"key": "samples", "title": "样本"},
                {"key": "tps", "title": "TPS"},
                {"key": "avg", "title": "Avg(ms)"},
                {"key": "p95", "title": "P95(ms)"},
                {"key": "err", "title": "错误率"},
                {"key": "status", "title": "状态"},
            ],
            "rows": rows,
        }
    )
    if extra_blocks:
        blocks.extend(extra_blocks)
    doc = {
        "title": f"JMeter · {server_name}",
        "subtitle": "任务与报告",
        "refreshAction": "refresh",
        "blocks": blocks,
    }
    if auto_refresh:
        doc["autoRefreshSec"] = auto_refresh
    return doc


def render_panel(ctx, tab=None):
    ctx = ctx or {}
    server_id = ctx.get("serverId") or ""
    if not server_id:
        return _empty_no_server()
    server_name = ctx.get("serverName") or ctx.get("host") or server_id
    active_tab = tab or _default_tab()
    if active_tab == "env":
        return _render_env(server_id, server_name)
    if active_tab == "nodes":
        return _render_nodes(server_id, server_name)
    if active_tab == "new":
        return _render_new(server_id, server_name)
    return _render_runs(server_id, server_name)


def _find_run(run_id):
    for r in _get_runs():
        if r.get("runId") == run_id:
            return r
    raise RuntimeError(f"未找到压测任务：{run_id}")


def _handle_action(action_id, payload, ctx):
    server_id = (ctx or {}).get("serverId") or ""
    server_name = (ctx or {}).get("serverName") or (ctx or {}).get("host") or server_id
    host = (ctx or {}).get("host") or ""
    payload = payload or {}

    if action_id == "switch_tab":
        tab = payload.get("tab") or "new"
        storage_set("tab", tab)
        return {"panel": render_panel(ctx, tab=tab)}

    if action_id == "refresh":
        return {"panel": render_panel(ctx)}

    if action_id == "insert_install":
        cmd = (
            "curl -fSL https://archive.apache.org/dist/jmeter/binaries/apache-jmeter-5.6.3.tgz -o /tmp/jmeter.tgz "
            "&& sudo tar -xzf /tmp/jmeter.tgz -C /opt "
            "&& sudo ln -sf /opt/apache-jmeter-5.6.3/bin/jmeter /usr/local/bin/jmeter "
            "&& rm -f /tmp/jmeter.tgz && jmeter -v"
        )
        return {
            "insertCommand": cmd,
            "toast": {"level": "info", "message": "已将 JMeter 5.6.3 安装命令插入终端，请确认后回车执行。"},
        }

    if action_id == "insert_java_hint":
        return {
            "insertCommand": "sudo apt-get update && sudo apt-get install -y openjdk-17-jre-headless || sudo dnf install -y java-17-openjdk-headless",
            "toast": {"level": "info", "message": "已将 Java 17 安装命令插入终端，请按发行版确认后执行。"},
        }

    if not server_id:
        return {"panel": _empty_no_server(), "toast": {"level": "warning", "message": "请先连接 SSH 服务器"}}

    if action_id == "group_add":
        ids = payload.get("ids") or []
        group = set(storage_get("slaveGroup", []) or [])
        for nid in ids:
            if nid != server_id:
                group.add(nid)
        storage_set("slaveGroup", sorted(group))
        return {"toast": {"level": "success", "message": f"已将 {len(ids)} 台节点加入施压组"}, "panel": _render_nodes(server_id, server_name)}

    if action_id == "group_remove":
        ids = set(payload.get("ids") or [])
        group = [nid for nid in (storage_get("slaveGroup", []) or []) if nid not in ids]
        storage_set("slaveGroup", group)
        return {"toast": {"level": "success", "message": f"已移出 {len(ids)} 台节点"}, "panel": _render_nodes(server_id, server_name)}

    if action_id == "nodes_check":
        ids = payload.get("ids") or []
        slaves_state = storage_get("slaves", {}) or {}
        checks = storage_get("nodeChecks", {}) or {}
        jm = jmeter_bin(config)
        env = env_prefix(config)
        ok_cnt = 0
        for nid in ids:
            st = slaves_state.get(nid) or {}
            pid = st.get("pid")
            probe = ssh_exec(
                nid,
                f"(java -version 2>&1 | head -n 1 || true); echo '---'; ({env}{jm} -v 2>&1 | grep -m1 -i version || true); echo '---'; "
                + (f"(kill -0 {int(pid)} 2>/dev/null && echo ALIVE || echo DEAD)" if pid else "echo DEAD"),
            )
            out = probe.get("stdout") or ""
            alive = "ALIVE" in out
            parts = [p.strip() for p in out.split("---")]
            has_java = bool(parts[0]) and "not found" not in parts[0].lower()
            has_jm = len(parts) > 1 and bool(parts[1]) and "not found" not in parts[1].lower()
            if alive:
                status = f"运行中 (PID {pid})"
            elif not has_java:
                status = "缺少 Java"
            elif not has_jm:
                status = "缺少 JMeter"
            else:
                status = "就绪（未启动）"
                if pid:
                    slaves_state.pop(nid, None)
            checks[nid] = {"status": status, "rmiHost": st.get("rmiHost") or "-"}
            if has_java and has_jm:
                ok_cnt += 1
        storage_set("slaves", slaves_state)
        storage_set("nodeChecks", checks)
        return {"toast": {"level": "info", "message": f"节点检查完成：{ok_cnt}/{len(ids)} 环境就绪"}, "panel": _render_nodes(server_id, server_name)}

    if action_id in ("nodes_start", "node_start"):
        target_ids = [payload["nodeId"]] if action_id == "node_start" else (payload.get("ids") or [])
        all_map = {s["id"]: s for s in list_servers()}
        slaves_state = storage_get("slaves", {}) or {}
        checks = storage_get("nodeChecks", {}) or {}
        started = 0
        errors = []
        for nid in target_ids:
            srv = all_map.get(nid)
            if not srv:
                errors.append(f"{nid}: 未找到服务器")
                continue
            try:
                wd = _resolve_work_dir(nid)
                agent_dir = wd.rstrip("/") + "/agent"
                rmi_host = _resolve_rmi_host(nid, srv.get("host") or "")
                cmd = build_slave_start_command(config, agent_dir, rmi_host)
                res = ssh_exec(nid, cmd)
                if res.get("exitCode", 1) != 0:
                    raise RuntimeError((res.get("stderr") or res.get("stdout") or "启动失败").strip())
                pid = _extract_pid(res.get("stdout"))
                slaves_state[nid] = {"pid": pid, "rmiHost": rmi_host, "startedAt": _now_str(), "agentDir": agent_dir}
                checks[nid] = {"status": f"运行中 (PID {pid})", "rmiHost": rmi_host}
                started += 1
            except Exception as exc:
                errors.append(f"{srv.get('name', nid)}: {exc}")
        storage_set("slaves", slaves_state)
        storage_set("nodeChecks", checks)
        lvl = "success" if not errors else ("warning" if started else "error")
        msg = f"已启动 {started} 台节点" + (f"；失败：{'; '.join(errors)}" if errors else "")
        return {"toast": {"level": lvl, "message": msg}, "panel": _render_nodes(server_id, server_name)}

    if action_id in ("nodes_stop", "node_stop"):
        target_ids = [payload["nodeId"]] if action_id == "node_stop" else (payload.get("ids") or [])
        slaves_state = storage_get("slaves", {}) or {}
        checks = storage_get("nodeChecks", {}) or {}
        stopped = 0
        for nid in target_ids:
            st = slaves_state.get(nid) or {}
            pid = st.get("pid")
            if pid:
                ssh_exec(nid, f"kill {int(pid)} 2>/dev/null || true")
                slaves_state.pop(nid, None)
                checks[nid] = {"status": "已停止", "rmiHost": st.get("rmiHost") or "-"}
                stopped += 1
        storage_set("slaves", slaves_state)
        storage_set("nodeChecks", checks)
        return {"toast": {"level": "success", "message": f"已停止 {stopped} 台节点的 jmeter-server"}, "panel": _render_nodes(server_id, server_name)}

    if action_id == "node_log":
        nid = payload.get("nodeId") or ""
        slaves_state = storage_get("slaves", {}) or {}
        agent_dir = (slaves_state.get(nid) or {}).get("agentDir") or "~/orbit-jmeter/agent"
        return {
            "insertCommand": f"tail -n 200 -f {shlex.quote(agent_dir)}/jmeter-server.log" if not agent_dir.startswith("~/") else f'tail -n 200 -f "$HOME"/{shlex.quote(agent_dir[2:])}/jmeter-server.log',
            "toast": {"level": "info", "message": "已插入节点日志命令（请确认当前活跃终端为该节点）。"},
        }

    if action_id == "cancel_pending":
        storage_set("pending", None)
        return {"toast": {"level": "info", "message": "已取消待启动任务"}, "panel": _render_new(server_id, server_name)}

    if action_id == "precheck":
        jmx_local = str(payload.get("jmxLocal") or "").strip()
        jmx_remote = str(payload.get("jmxRemote") or "").strip()
        if bool(jmx_local) == bool(jmx_remote):
            raise ValueError("请二选一填写「本地 .jmx 文件」或「远端已有 .jmx 路径」。")
        data_files = [p.strip() for p in str(payload.get("dataFiles") or "").splitlines() if p.strip()]
        mode = str(payload.get("mode") or "local")
        if mode not in ("local", "distributed"):
            mode = "local"
        threads = parse_int(payload.get("threads"), 10, 1, 1000000)
        ramp_up = parse_int(payload.get("rampUp"), 10, 0, 86400)
        duration = parse_int(payload.get("duration"), 60, 1, 604800)
        report = str(payload.get("report") or "true").lower() in ("true", "1", "yes")
        extra_props = parse_props(payload.get("extraProps") or "")
        props = [("threads", str(threads)), ("rampUp", str(ramp_up)), ("duration", str(duration))] + extra_props

        run_id = new_run_id()
        work_abs = _resolve_work_dir(server_id)
        run_dir = work_abs.rstrip("/") + "/runs/" + run_id
        shared_root = (str(config.get("dataDir") or "/tmp/orbit-jmeter-data").strip() or "/tmp/orbit-jmeter-data").rstrip("/")
        run_data_dir = shared_root + "/" + run_id

        mk_res = ssh_exec(server_id, f"mkdir -p {shlex.quote(run_dir)} {shlex.quote(run_data_dir)}")
        if mk_res.get("exitCode", 1) != 0:
            raise RuntimeError(f"创建远端目录失败：{(mk_res.get('stderr') or mk_res.get('stdout') or '').strip()}")

        if jmx_local:
            sftp_upload(server_id, jmx_local, run_dir + "/test.jmx", overwrite=True)
            jmx_name = os.path.basename(jmx_local)
        else:
            cp_res = ssh_exec(server_id, f"test -f {shlex.quote(jmx_remote)} && cp {shlex.quote(jmx_remote)} {shlex.quote(run_dir + '/test.jmx')}")
            if cp_res.get("exitCode", 1) != 0:
                raise RuntimeError(f"无法读取或复制远端 JMX 文件：{jmx_remote}")
            jmx_name = os.path.basename(jmx_remote)

        for lf in data_files:
            sftp_upload(server_id, lf, run_data_dir + "/" + os.path.basename(lf), overwrite=True)

        selected_slaves = []
        if mode == "distributed":
            group = [nid for nid in (storage_get("slaveGroup", []) or []) if nid != server_id]
            if not group:
                raise RuntimeError("分布式模式需先在「分布式节点」页将至少 1 台服务器加入施压组。")
            slaves_state = storage_get("slaves", {}) or {}
            all_map = {s["id"]: s for s in list_servers()}
            rmi_port = parse_int(config.get("rmiServerPort"), 1099, 1, 65535)
            error_rows = []
            for nid in group:
                srv = all_map.get(nid)
                name = (srv or {}).get("name", nid)
                st = slaves_state.get(nid)
                if not st or not st.get("pid"):
                    error_rows.append({"id": nid, "cells": {"node": name, "reason": "未启动 jmeter-server（无 PID 记录）"}})
                    continue
                if not _check_pid_alive(nid, st["pid"]):
                    error_rows.append({"id": nid, "cells": {"node": name, "reason": f"PID {st['pid']} 已退出"}})
                    continue
                rmi_host = st.get("rmiHost") or (srv or {}).get("host") or ""
                tcp_cmd = f"timeout 3 bash -c {shlex.quote(f'</dev/tcp/{rmi_host}/{rmi_port}')} 2>/dev/null && echo OK || echo FAIL"
                tcp_res = ssh_exec(server_id, tcp_cmd)
                if "OK" not in (tcp_res.get("stdout") or ""):
                    error_rows.append({"id": nid, "cells": {"node": name, "reason": f"Master 无法连通 {rmi_host}:{rmi_port}"}})
                    continue
                if data_files:
                    mk_s = ssh_exec(nid, f"mkdir -p {shlex.quote(run_data_dir)}")
                    if mk_s.get("exitCode", 1) != 0:
                        error_rows.append({"id": nid, "cells": {"node": name, "reason": "无法创建节点 dataDir"}})
                        continue
                    for lf in data_files:
                        sftp_upload(nid, lf, run_data_dir + "/" + os.path.basename(lf), overwrite=True)
                selected_slaves.append({"serverId": nid, "name": name, "rmiHost": rmi_host})

            if error_rows:
                err_table = {
                    "type": "table",
                    "title": "分布式预检未通过",
                    "columns": [{"key": "node", "title": "节点"}, {"key": "reason", "title": "原因"}],
                    "rows": error_rows,
                }
                return {
                    "toast": {"level": "error", "message": f"{len(error_rows)} 台施压节点预检失败，请修复后重试。"},
                    "panel": _render_new(server_id, server_name, extra_blocks=[err_table]),
                }

        pending = {
            "runId": run_id,
            "serverId": server_id,
            "serverName": server_name,
            "mode": mode,
            "jmxName": jmx_name,
            "runDir": run_dir,
            "dataDir": run_data_dir,
            "threads": threads,
            "rampUp": ramp_up,
            "duration": duration,
            "report": report,
            "props": props,
            "dataFileCount": len(data_files),
            "slaves": selected_slaves,
        }
        storage_set("pending", pending)
        return {"toast": {"level": "success", "message": "预检与文件上传完成，请点击「确认启动压测」。"}, "panel": _render_new(server_id, server_name)}

    if action_id == "start_run":
        pending = storage_get("pending")
        if not pending or not isinstance(pending, dict):
            raise RuntimeError("没有待启动的预检任务，请先执行预检。")
        remote_hosts = None
        master_rmi_host = None
        if pending.get("mode") == "distributed":
            rmi_port = parse_int(config.get("rmiServerPort"), 1099, 1, 65535)
            remote_hosts = [f"{s['rmiHost']}:{rmi_port}" for s in (pending.get("slaves") or [])]
            master_rmi_host = _resolve_rmi_host(server_id, host)

        cmd = build_run_command(
            config,
            pending["runDir"],
            "test.jmx",
            pending.get("props") or [],
            bool(pending.get("report", True)),
            remote_hosts=remote_hosts,
            master_rmi_host=master_rmi_host,
        )
        res = ssh_exec(server_id, cmd)
        if res.get("exitCode", 1) != 0:
            raise RuntimeError(f"启动压测失败：{(res.get('stderr') or res.get('stdout') or '').strip()}")
        pid = _extract_pid(res.get("stdout"))

        run_entry = {
            "runId": pending["runId"],
            "serverId": server_id,
            "serverName": server_name,
            "mode": pending["mode"],
            "jmxName": pending["jmxName"],
            "runDir": pending["runDir"],
            "pid": pid,
            "startedAt": _now_str(),
            "status": "running",
            "report": bool(pending.get("report", True)),
            "slaves": pending.get("slaves") or [],
        }
        runs = [run_entry] + _get_runs()
        _save_runs(runs)
        storage_set("pending", None)
        storage_set("tab", "runs")
        return {"toast": {"level": "success", "message": f"压测已启动（PID {pid}）"}, "panel": _render_runs(server_id, server_name)}

    if action_id in ("stop_run", "kill_run"):
        run = _find_run(payload.get("runId"))
        r_sid = run.get("serverId") or server_id
        pid = int(run.get("pid"))
        if action_id == "kill_run":
            ssh_exec(r_sid, f"kill -9 {pid} 2>/dev/null || true")
            msg = f"已强制终止压测 PID {pid}"
        else:
            home = str(config.get("jmeterHome") or "").strip()
            if home:
                stop_bin = shlex.quote(home.rstrip("/") + "/bin/stoptest.sh")
                ssh_exec(r_sid, f"{stop_bin} >/dev/null 2>&1 || kill -TERM {pid} 2>/dev/null || true")
            else:
                ssh_exec(r_sid, f"kill -TERM {pid} 2>/dev/null || true")
            msg = f"已向压测任务 {run.get('runId')} 发送停止信号"
        return {"toast": {"level": "info", "message": msg}, "panel": _render_runs(server_id, server_name)}

    if action_id == "follow_log":
        run = _find_run(payload.get("runId"))
        log_path = shlex.quote(str(run.get("runDir") or "") + "/run.log")
        return {
            "insertCommand": f"tail -n 100 -f {log_path}",
            "toast": {"level": "info", "message": "已将实时日志跟踪命令插入终端。"},
        }

    if action_id == "view_result":
        run = _find_run(payload.get("runId"))
        r_sid = run.get("serverId") or server_id
        stat_path = str(run.get("runDir") or "") + "/report/statistics.json"
        res = ssh_exec(r_sid, f"cat {shlex.quote(stat_path)}")
        if res.get("exitCode", 1) != 0:
            raise RuntimeError(f"无法读取 statistics.json：{(res.get('stderr') or res.get('stdout') or '').strip()}")
        raw_json = res.get("stdout") or ""
        truncated = bool(res.get("truncated"))
        total, label_rows = parse_statistics(raw_json)
        if total:
            runs = _get_runs()
            for r in runs:
                if r.get("runId") == run.get("runId"):
                    r["total"] = total
                    break
            _save_runs(runs)

        blocks = [_nav_bar("runs")]
        if total:
            err_tone = "danger" if float(total.get("errorPct") or 0) > 0 else "success"
            blocks.append(
                {
                    "type": "stats_row",
                    "items": [
                        {"label": "样本数", "value": str(total.get("sampleCount", 0)), "tone": "default"},
                        {"label": "TPS", "value": _fmt_num(total.get("throughput"), 1), "tone": "success"},
                        {"label": "错误率", "value": f"{_fmt_num(total.get('errorPct'), 2)}%", "tone": err_tone},
                        {"label": "Avg (ms)", "value": _fmt_num(total.get("meanResTime"), 1), "tone": "default"},
                        {"label": "P95 (ms)", "value": _fmt_num(total.get("pct2ResTime"), 1), "tone": "default"},
                        {"label": "P99 (ms)", "value": _fmt_num(total.get("pct3ResTime"), 1), "tone": "default"},
                    ],
                }
            )
        tbl_rows = []
        for idx, item in enumerate(label_rows):
            tbl_rows.append(
                {
                    "id": f"lbl-{idx}",
                    "cells": {
                        "label": item["transaction"],
                        "samples": str(item["sampleCount"]),
                        "err": f"{item['errorCount']} ({_fmt_num(item['errorPct'], 2)}%)",
                        "tps": _fmt_num(item["throughput"], 1),
                        "avg": _fmt_num(item["meanResTime"], 1),
                        "p90": _fmt_num(item["pct1ResTime"], 1),
                        "p95": _fmt_num(item["pct2ResTime"], 1),
                        "p99": _fmt_num(item["pct3ResTime"], 1),
                    },
                    "rowActions": [],
                }
            )
        blocks.append(
            {
                "type": "table",
                "title": f"压测结果明细（{run.get('runId')}）",
                "searchable": True,
                "columns": [
                    {"key": "label", "title": "接口/事务"},
                    {"key": "samples", "title": "样本"},
                    {"key": "err", "title": "错误"},
                    {"key": "tps", "title": "TPS"},
                    {"key": "avg", "title": "Avg"},
                    {"key": "p90", "title": "P90"},
                    {"key": "p95", "title": "P95"},
                    {"key": "p99", "title": "P99"},
                ],
                "rows": tbl_rows,
            }
        )
        blocks.append(
            {
                "type": "action_bar",
                "actions": [
                    {"id": "open_report", "label": "拉回并打开 HTML 报告", "style": "primary", "payload": {"runId": run.get("runId")}},
                    {"id": "switch_tab", "label": "返回任务列表", "style": "secondary", "payload": {"tab": "runs"}},
                ],
            }
        )
        out = {
            "panel": {
                "title": f"JMeter · {server_name}",
                "subtitle": f"结果：{run.get('runId')}",
                "refreshAction": "refresh",
                "blocks": blocks,
            }
        }
        if truncated:
            out["toast"] = {"level": "warning", "message": "statistics.json 超过 64 KB 已截断，建议拉回完整 HTML 报告查看。"}
        return out

    if action_id == "open_report":
        run = _find_run(payload.get("runId"))
        run_id = run["runId"]
        if not RUN_ID_RE.match(run_id):
            raise ValueError("非法的 runId")
        cached_dir = _local_report_dir(run_id)
        cached_index = os.path.join(cached_dir, "index.html")
        if os.path.isfile(cached_index):
            return {
                "openPath": cached_index,
                "toast": {"level": "success", "message": "已打开本地缓存的 HTML 报告。"},
            }
        r_sid = run.get("serverId") or server_id
        dl = sftp_download(
            r_sid,
            str(run.get("runDir") or "").rstrip("/") + "/report",
            "reports/" + run_id,
            directory=True,
        )
        local_dir = (dl or {}).get("localPath") or ""
        index_path = os.path.join(local_dir, "index.html")
        return {
            "openPath": index_path,
            "toast": {"level": "success", "message": f"HTML 报告已拉回：{index_path}"},
        }

    if action_id == "delete_run":
        run_id = str(payload.get("runId") or "")
        if not RUN_ID_RE.match(run_id):
            raise ValueError("非法的 runId")
        run = _find_run(run_id)
        r_sid = run.get("serverId") or server_id
        work_abs = _resolve_work_dir(r_sid).rstrip("/")
        run_dir = str(run.get("runDir") or "")
        if not run_dir.startswith(work_abs + "/runs/"):
            raise ValueError("拒绝删除工作目录之外的路径")
        shared_root = (str(config.get("dataDir") or "/tmp/orbit-jmeter-data").strip() or "/tmp/orbit-jmeter-data").rstrip("/")
        ssh_exec(r_sid, f"rm -rf {shlex.quote(run_dir)} {shlex.quote(shared_root + '/' + run_id)}")
        local_parent = os.path.join(_data_dir_abs_root(), "reports", run_id)
        if os.path.isdir(local_parent):
            shutil.rmtree(local_parent, ignore_errors=True)
        runs = [r for r in _get_runs() if r.get("runId") != run_id]
        _save_runs(runs)
        return {"toast": {"level": "success", "message": f"已删除压测记录 {run_id}"}, "panel": _render_runs(server_id, server_name)}

    return {"panel": render_panel(ctx)}


def handle(method, params):
    global config, plugin_data_dir
    params = params or {}
    if method == "initialize":
        config = params.get("config") or {}
        plugin_data_dir = params.get("dataDir") or os.environ.get("ORBIT_PLUGIN_DATA_DIR", "")
        return {"ok": True}
    if method == "panel.render":
        return render_panel(params.get("sessionContext"))
    if method == "panel.action":
        ctx = params.get("sessionContext") or {}
        try:
            return _handle_action(params.get("actionId") or "", params.get("payload") or {}, ctx)
        except Exception as exc:
            return {
                "toast": {"level": "error", "message": str(exc)},
                "panel": render_panel(ctx),
            }
    return {"ok": True}


def main():
    for raw in sys.stdin:
        raw = raw.strip()
        if not raw:
            continue
        msg = json.loads(raw)
        if msg.get("method") == "shutdown":
            break
        req_id = msg.get("id")
        try:
            res = handle(msg.get("method"), msg.get("params"))
            if req_id is not None:
                send({"jsonrpc": "2.0", "id": req_id, "result": res})
        except Exception as exc:
            if req_id is not None:
                send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32000, "message": str(exc)}})


if __name__ == "__main__":
    main()
