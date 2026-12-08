use crate::models::{DiskMountInfo, ListeningPortInfo, ProcessInfo, ServerStats};
use anyhow::{bail, Result};

pub fn collect_stats(output: &str) -> Result<ServerStats> {
    let lines: Vec<&str> = output.lines().collect();
    let mut cpu_usage = 0.0;
    let mut mem_total_mb = 0u64;
    let mut mem_used_mb = 0u64;
    let mut mem_percent = 0.0;
    let mut disk_total = String::new();
    let mut disk_used = String::new();
    let mut disk_percent = 0.0;
    let mut net_rx_kbps = None;
    let mut net_tx_kbps = None;
    let mut net_rx_bytes = None;
    let mut net_tx_bytes = None;
    let mut net_interface = String::new();
    let mut uptime = String::new();
    let mut load_avg = String::new();
    let mut disks = Vec::new();
    let mut disk_read_bytes = None;
    let mut disk_write_bytes = None;
    let mut os_name = String::new();
    let mut kernel = String::new();
    let mut cpu_model = String::new();
    let mut cpu_cores = 0u32;
    let mut hostname = String::new();
    let mut ip_addresses = String::new();
    let mut tcp_established = 0u32;
    let mut tcp_listen = 0u32;

    for line in &lines {
        if let Some(val) = line.strip_prefix("CPU:") {
            cpu_usage = val.trim().parse().unwrap_or(0.0);
        } else if let Some(val) = line.strip_prefix("MEM_TOTAL:") {
            mem_total_mb = val.trim().parse().unwrap_or(0);
        } else if let Some(val) = line.strip_prefix("MEM_USED:") {
            mem_used_mb = val.trim().parse().unwrap_or(0);
        } else if let Some(val) = line.strip_prefix("MEM_PERCENT:") {
            mem_percent = val.trim().parse().unwrap_or(0.0);
        } else if let Some(val) = line.strip_prefix("DISK_TOTAL:") {
            disk_total = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("DISK_USED:") {
            disk_used = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("DISK_PERCENT:") {
            disk_percent = val.trim().parse().unwrap_or(0.0);
        } else if let Some(val) = line.strip_prefix("DISK_MOUNT:") {
            let parts: Vec<&str> = val.split('|').collect();
            if parts.len() >= 6 {
                disks.push(DiskMountInfo {
                    filesystem: parts[0].trim().to_string(),
                    mount_point: parts[1].trim().to_string(),
                    total: parts[2].trim().to_string(),
                    used: parts[3].trim().to_string(),
                    available: parts[4].trim().to_string(),
                    percent: parts[5].trim().trim_end_matches('%').parse().unwrap_or(0.0),
                });
            }
        } else if let Some(val) = line.strip_prefix("DISK_IO:") {
            let parts: Vec<&str> = val.split_whitespace().collect();
            if parts.len() >= 2 {
                disk_read_bytes = parts[0].parse().ok();
                disk_write_bytes = parts[1].parse().ok();
            }
        } else if let Some(val) = line.strip_prefix("NET_RX_KBPS:") {
            net_rx_kbps = val.trim().parse().ok();
        } else if let Some(val) = line.strip_prefix("NET_TX_KBPS:") {
            net_tx_kbps = val.trim().parse().ok();
        } else if let Some(val) = line.strip_prefix("NET_RX_BYTES:") {
            net_rx_bytes = val.trim().parse().ok();
        } else if let Some(val) = line.strip_prefix("NET_TX_BYTES:") {
            net_tx_bytes = val.trim().parse().ok();
        } else if let Some(val) = line.strip_prefix("NET_IFACE:") {
            net_interface = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("UPTIME:") {
            uptime = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("LOAD:") {
            load_avg = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("SYS_OS:") {
            os_name = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("SYS_KERNEL:") {
            kernel = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("SYS_CPU_MODEL:") {
            cpu_model = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("SYS_CPU_CORES:") {
            cpu_cores = val.trim().parse().unwrap_or(0);
        } else if let Some(val) = line.strip_prefix("SYS_HOSTNAME:") {
            hostname = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("SYS_IPS:") {
            ip_addresses = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("TCP_ESTAB:") {
            tcp_established = val.trim().parse().unwrap_or(0);
        } else if let Some(val) = line.strip_prefix("TCP_LISTEN:") {
            tcp_listen = val.trim().parse().unwrap_or(0);
        }
    }

    Ok(ServerStats {
        cpu_usage,
        mem_total_mb,
        mem_used_mb,
        mem_percent,
        disk_total,
        disk_used,
        disk_percent,
        net_rx_kbps,
        net_tx_kbps,
        net_rx_bytes,
        net_tx_bytes,
        net_interface,
        uptime,
        load_avg,
        disks,
        disk_read_bytes,
        disk_write_bytes,
        os_name,
        kernel,
        cpu_model,
        cpu_cores,
        hostname,
        ip_addresses,
        tcp_established,
        tcp_listen,
    })
}

pub fn get_monitor_script() -> &'static str {
    r#"
#!/bin/bash
CPU_IDLE=$(top -bn1 | grep "Cpu(s)" | awk '{print $8}' | cut -d'%' -f1)
CPU_USAGE=$(echo "100 - $CPU_IDLE" | bc)
echo "CPU:$CPU_USAGE"

MEM_INFO=$(free -m | grep "Mem:")
MEM_TOTAL=$(echo $MEM_INFO | awk '{print $2}')
MEM_USED=$(echo $MEM_INFO | awk '{print $3}')
MEM_PERCENT=$(echo "scale=1; $MEM_USED * 100 / $MEM_TOTAL" | bc)
echo "MEM_TOTAL:$MEM_TOTAL"
echo "MEM_USED:$MEM_USED"
echo "MEM_PERCENT:$MEM_PERCENT"

DISK_INFO=$(df -h / | tail -1)
DISK_TOTAL=$(echo $DISK_INFO | awk '{print $2}')
DISK_USED=$(echo $DISK_INFO | awk '{print $3}')
DISK_PERCENT=$(echo $DISK_INFO | awk '{print $5}' | tr -d '%')
echo "DISK_TOTAL:$DISK_TOTAL"
echo "DISK_USED:$DISK_USED"
echo "DISK_PERCENT:$DISK_PERCENT"

NET_IFACE=$(ip route get 1.1.1.1 2>/dev/null | awk '{for(i=1;i<=NF;i++) if($i=="dev"){print $(i+1); exit}}')
if [ -z "$NET_IFACE" ]; then
    NET_IFACE=$(ip route show default 2>/dev/null | awk '{for(i=1;i<=NF;i++) if($i=="dev"){print $(i+1); exit}}')
fi
if [ -z "$NET_IFACE" ]; then
    NET_IFACE=$(awk '$1 != "Inter-|" && $1 != "face" {
        iface=$1; gsub(":", "", iface);
        if (iface == "lo" || iface ~ /^(docker|veth|br-|virbr|cni|flannel|kube|calico|tun|tap|tailscale|wg|podman)/) next;
        print iface; exit
    }' /proc/net/dev 2>/dev/null)
fi
if [ -z "$NET_IFACE" ]; then
    NET_IFACE=$(awk '$1 != "Inter-|" && $1 != "face" {
        iface=$1; gsub(":", "", iface);
        if (iface != "lo") { print iface; exit }
    }' /proc/net/dev 2>/dev/null)
fi

read_net_bytes() {
    local iface="$1"
    if [ -n "$iface" ] && [ -r "/sys/class/net/$iface/statistics/rx_bytes" ]; then
        local rx=$(cat "/sys/class/net/$iface/statistics/rx_bytes" 2>/dev/null || echo 0)
        local tx=$(cat "/sys/class/net/$iface/statistics/tx_bytes" 2>/dev/null || echo 0)
        echo "$rx $tx"
        return
    fi
    awk -v iface="$iface" -F'[: ]+' '$2 == iface { print $3, $11; exit }' /proc/net/dev 2>/dev/null
}

NET_SAMPLE=$(read_net_bytes "$NET_IFACE")
NET_RX_BYTES=$(echo "$NET_SAMPLE" | awk '{print $1 + 0}')
NET_TX_BYTES=$(echo "$NET_SAMPLE" | awk '{print $2 + 0}')
echo "NET_IFACE:$NET_IFACE"
echo "NET_RX_BYTES:$NET_RX_BYTES"
echo "NET_TX_BYTES:$NET_TX_BYTES"

UPTIME_STR=$(uptime -p 2>/dev/null || uptime | awk -F'up ' '{print $2}' | awk -F',' '{print $1}')
echo "UPTIME:$UPTIME_STR"

LOAD=$(cat /proc/loadavg 2>/dev/null | awk '{print $1, $2, $3}' || echo "N/A")
echo "LOAD:$LOAD"

df -hP -x tmpfs -x devtmpfs -x squashfs -x overlay 2>/dev/null | awk 'NR>1 && $1 ~ /^\// {printf "DISK_MOUNT:%s|%s|%s|%s|%s|%s\n", $1, $6, $2, $3, $4, $5}'

if [ -r /proc/diskstats ]; then
    awk '$3 ~ /^(sd[a-z]+|vd[a-z]+|xvd[a-z]+|nvme[0-9]+n[0-9]+)$/ {r+=$6; w+=$10} END {printf "DISK_IO:%.0f %.0f\n", r*512, w*512}' /proc/diskstats
fi

OS_NAME=$(grep -m1 '^PRETTY_NAME=' /etc/os-release 2>/dev/null | cut -d= -f2- | tr -d '"' || uname -s)
echo "SYS_OS:$OS_NAME"
echo "SYS_KERNEL:$(uname -r 2>/dev/null)"
CPU_MODEL=$(awk -F': ' '/model name/ {print $2; exit}' /proc/cpuinfo 2>/dev/null)
echo "SYS_CPU_MODEL:$CPU_MODEL"
CPU_CORES=$(nproc 2>/dev/null || grep -c '^processor' /proc/cpuinfo 2>/dev/null || echo 0)
echo "SYS_CPU_CORES:$CPU_CORES"
echo "SYS_HOSTNAME:$(hostname 2>/dev/null)"
SYS_IPS=$(hostname -I 2>/dev/null | awk '{for(i=1;i<=NF&&i<=4;i++) printf "%s%s", (i>1?", ":""), $i}')
echo "SYS_IPS:$SYS_IPS"
if command -v ss >/dev/null 2>&1; then
    echo "TCP_ESTAB:$(ss -Htan state established 2>/dev/null | wc -l | tr -d ' ')"
    echo "TCP_LISTEN:$(ss -Htan state listening 2>/dev/null | wc -l | tr -d ' ')"
fi
"#
}

pub fn get_ports_script() -> &'static str {
    r#"
if command -v ss >/dev/null 2>&1; then
    ss -Htulnp 2>/dev/null | awk '{
        proto=$1; state=$2; local=$5;
        proc="";
        for(i=7;i<=NF;i++) proc=proc (i>7?" ":"") $i;
        printf "SS|%s|%s|%s|%s\n", proto, state, local, proc;
    }'
elif command -v netstat >/dev/null 2>&1; then
    netstat -tulnp 2>/dev/null | awk 'NR>2 {
        proto=$1; local=$4;
        if (proto ~ /^tcp/) { state=$6; proc=$7; } else { state="LISTEN"; proc=$6; }
        printf "NS|%s|%s|%s|%s\n", proto, state, local, proc;
    }'
fi
"#
}

pub fn build_kill_process_command(pid: u32, force: bool) -> Result<String> {
    if pid <= 1 {
        bail!("禁止终止系统关键进程 (PID {})", pid);
    }
    let signal = if force { "KILL" } else { "TERM" };
    Ok(format!("kill -{} {}", signal, pid))
}

fn split_host_port(addr: &str) -> (String, String) {
    if let Some(pos) = addr.rfind(':') {
        let host = addr[..pos].trim_matches(['[', ']']).to_string();
        let port = addr[pos + 1..].to_string();
        (host, port)
    } else {
        (addr.to_string(), String::new())
    }
}

fn parse_ss_process(raw: &str) -> (Option<u32>, String) {
    let mut name = String::new();
    let mut pid = None;
    if let Some(start) = raw.find("((\"") {
        let rest = &raw[start + 3..];
        if let Some(end) = rest.find('"') {
            name = rest[..end].to_string();
        }
    }
    if let Some(start) = raw.find("pid=") {
        let rest = &raw[start + 4..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        pid = digits.parse().ok();
    }
    (pid, name)
}

fn parse_netstat_process(raw: &str) -> (Option<u32>, String) {
    if raw == "-" || raw.is_empty() {
        return (None, String::new());
    }
    if let Some((pid_part, name_part)) = raw.split_once('/') {
        return (pid_part.trim().parse().ok(), name_part.trim().to_string());
    }
    (None, raw.trim().to_string())
}

pub fn parse_listening_ports(output: &str) -> Vec<ListeningPortInfo> {
    let mut result = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        let parts: Vec<&str> = line.splitn(5, '|').collect();
        if parts.len() < 5 {
            continue;
        }
        let kind = parts[0];
        let proto = parts[1].trim().to_string();
        let state = parts[2].trim().to_string();
        let (local_address, port) = split_host_port(parts[3].trim());
        let (pid, process_name) = match kind {
            "SS" => parse_ss_process(parts[4].trim()),
            "NS" => parse_netstat_process(parts[4].trim()),
            _ => continue,
        };
        result.push(ListeningPortInfo {
            proto,
            local_address,
            port,
            state,
            pid,
            process_name,
        });
    }
    result.sort_by(|a, b| {
        let pa = a.port.parse::<u32>().unwrap_or(u32::MAX);
        let pb = b.port.parse::<u32>().unwrap_or(u32::MAX);
        pa.cmp(&pb).then_with(|| a.proto.cmp(&b.proto))
    });
    result
}

pub fn get_process_script() -> &'static str {
    r#"
ps aux --sort=-%cpu 2>/dev/null | head -51 | tail -50 | awk -F' ' '{
    printf "{\"pid\":%s,\"user\":\"%s\",\"cpu\":%s,\"mem\":%s,\"vsz\":%s,\"rss\":%s,\"stat\":\"%s\",\"command\":\"",
        $2, $1, $3, $4, $5, $6, $8;
    for(i=11;i<=NF;i++) {
        if(i>11) printf " ";
        gsub(/"/, "\\\"", $i);
        printf "%s", $i;
    }
    printf "\"}\n"
}'
"#
}

#[cfg(test)]
mod tests {
    use super::{
        build_kill_process_command, collect_stats, get_monitor_script, parse_listening_ports,
        parse_processes,
    };

    #[test]
    fn monitor_script_prefers_default_route_and_skips_virtual_nics() {
        let script = get_monitor_script();
        assert!(script.contains("ip route show default"));
        assert!(script.contains("docker|veth|br-|virbr"));
    }

    #[test]
    fn parses_numeric_and_string_process_metrics() {
        let output = r#"{"pid":1,"user":"root","cpu":12.5,"mem":3.2,"vsz":100,"rss":50,"stat":"S","command":"init"}
{"pid":2,"user":"alice","cpu":"7.5","mem":"1.25","vsz":200,"rss":60,"stat":"R","command":"bash"}"#;

        let processes = parse_processes(output);

        assert_eq!(processes.len(), 2);
        assert_eq!(processes[0].cpu, 12.5);
        assert_eq!(processes[0].mem, 3.2);
        assert_eq!(processes[1].cpu, 7.5);
        assert_eq!(processes[1].mem, 1.25);
    }

    #[test]
    fn parses_extended_stats_disks_io_and_sysinfo() {
        let raw = "\
CPU:14.2
MEM_TOTAL:16000
MEM_USED:4000
MEM_PERCENT:25.0
DISK_TOTAL:100G
DISK_USED:40G
DISK_PERCENT:40
DISK_MOUNT:/dev/sda1|/|100G|40G|60G|40%
DISK_MOUNT:/dev/sdb1|/data|500G|250G|250G|50%
DISK_IO:1048576 2097152
SYS_OS:Ubuntu 24.04 LTS
SYS_KERNEL:6.8.0-45-generic
SYS_CPU_MODEL:Intel Xeon
SYS_CPU_CORES:8
SYS_HOSTNAME:prod-api-01
SYS_IPS:10.0.1.5, 192.168.1.5
TCP_ESTAB:42
TCP_LISTEN:9
";
        let stats = collect_stats(raw).unwrap();
        assert_eq!(stats.disks.len(), 2);
        assert_eq!(stats.disks[1].mount_point, "/data");
        assert_eq!(stats.disks[1].percent, 50.0);
        assert_eq!(stats.disk_read_bytes, Some(1048576));
        assert_eq!(stats.disk_write_bytes, Some(2097152));
        assert_eq!(stats.os_name, "Ubuntu 24.04 LTS");
        assert_eq!(stats.cpu_cores, 8);
        assert_eq!(stats.tcp_established, 42);
        assert_eq!(stats.tcp_listen, 9);
    }

    #[test]
    fn parses_ss_and_netstat_listening_ports() {
        let raw = "\
SS|tcp|LISTEN|0.0.0.0:443|users:((\"nginx\",pid=1234,fd=6))
SS|tcp|LISTEN|[::]:22|users:((\"sshd\",pid=800,fd=4))
NS|tcp|LISTEN|127.0.0.1:5432|991/postgres
";
        let ports = parse_listening_ports(raw);
        assert_eq!(ports.len(), 3);
        assert_eq!(ports[0].port, "22");
        assert_eq!(ports[0].pid, Some(800));
        assert_eq!(ports[0].process_name, "sshd");
        assert_eq!(ports[1].port, "443");
        assert_eq!(ports[1].process_name, "nginx");
        assert_eq!(ports[2].port, "5432");
        assert_eq!(ports[2].pid, Some(991));
        assert_eq!(ports[2].process_name, "postgres");
    }

    #[test]
    fn kill_process_rejects_pid_zero_and_one() {
        assert!(build_kill_process_command(0, false).is_err());
        assert!(build_kill_process_command(1, true).is_err());
        assert_eq!(build_kill_process_command(4321, false).unwrap(), "kill -TERM 4321");
        assert_eq!(build_kill_process_command(4321, true).unwrap(), "kill -KILL 4321");
    }
}

fn parse_metric(value: Option<&serde_json::Value>) -> f64 {
    match value {
        Some(serde_json::Value::Number(number)) => number.as_f64().unwrap_or(0.0),
        Some(serde_json::Value::String(text)) => text.parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

pub fn parse_processes(output: &str) -> Vec<ProcessInfo> {
    let mut processes = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() || !line.starts_with('{') {
            continue;
        }
        if let Ok(p) = serde_json::from_str::<serde_json::Value>(line) {
            processes.push(ProcessInfo {
                pid: p.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                user: p
                    .get("user")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                cpu: parse_metric(p.get("cpu")),
                mem: parse_metric(p.get("mem")),
                vsz: p.get("vsz").and_then(|v| v.as_u64()).unwrap_or(0),
                rss: p.get("rss").and_then(|v| v.as_u64()).unwrap_or(0),
                stat: p
                    .get("stat")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                command: p
                    .get("command")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            });
        }
    }
    processes
}
