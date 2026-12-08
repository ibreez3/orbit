import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Settings } from './Settings';
import { message, request, Server } from './api';

type DiskMountInfo = {
  filesystem: string;
  mount_point: string;
  total: string;
  used: string;
  available: string;
  percent: number;
};

type ListeningPortInfo = {
  proto: string;
  local_address: string;
  port: string;
  pid: number | null;
  process_name: string;
  state: string;
};

type Stats = {
  cpu_usage: number;
  mem_percent: number;
  disk_percent: number;
  mem_used_mb: number;
  mem_total_mb: number;
  disk_used: string;
  disk_total: string;
  uptime: string;
  load_avg: string;
  net_rx_bytes: number | null;
  net_tx_bytes: number | null;
  net_interface: string;
  disks?: DiskMountInfo[];
  disk_read_bytes?: number | null;
  disk_write_bytes?: number | null;
  os_name?: string;
  kernel?: string;
  cpu_model?: string;
  cpu_cores?: number;
  hostname?: string;
  ip_addresses?: string;
  tcp_established?: number;
  tcp_listen?: number;
};

type Process = { pid: number; user: string; cpu: number; mem: number; rss?: number; stat?: string; command: string };
type Sample = Stats & { time: number; rx: number | null; tx: number | null; diskRead: number | null; diskWrite: number | null };
type MonitorTab = 'overview' | 'processes' | 'ports' | 'diagnostics';
type PingSummary = { transmitted: number; received: number; loss: number; minMs?: number; avgMs?: number; maxMs?: number };

export function parsePingSummary(output: string): PingSummary | null {
  let transmitted: number | null = null;
  let received: number | null = null;
  let loss: number | null = null;
  let minMs: number | undefined;
  let avgMs: number | undefined;
  let maxMs: number | undefined;

  for (const raw of output.split(/\r?\n/)) {
    const line = raw.trim();
    if (line.includes('packets transmitted')) {
      for (const part of line.split(',')) {
        const trimmed = part.trim();
        const num = trimmed.match(/[0-9]+(?:\.[0-9]+)?/);
        if (!num) continue;
        if (trimmed.includes('transmitted')) transmitted = Number(num[0]);
        else if (trimmed.includes('received')) received = Number(num[0]);
        else if (trimmed.includes('loss')) loss = Number(num[0]);
      }
    } else if (line.includes('min/avg/max') || line.startsWith('rtt ') || line.startsWith('round-trip ')) {
      const idx = line.indexOf('=');
      if (idx >= 0) {
        const token = line.slice(idx + 1).trim().split(/\s+/)[0] || '';
        const nums = token.split('/').map(Number).filter(n => !Number.isNaN(n));
        if (nums.length >= 3) {
          minMs = nums[0];
          avgMs = nums[1];
          maxMs = nums[2];
        }
      }
    }
  }
  if (transmitted === null || received === null) return null;
  return {
    transmitted,
    received,
    loss: loss ?? (transmitted > 0 ? ((transmitted - received) / transmitted) * 100 : 0),
    minMs,
    avgMs,
    maxMs,
  };
}

function formatRate(bytesPerSec: number | null | undefined): string {
  if (bytesPerSec == null) return '等待采样';
  const kbps = bytesPerSec / 1024;
  return kbps >= 1024 ? `${(kbps / 1024).toFixed(1)} MB/s` : `${kbps.toFixed(1)} KB/s`;
}

function formatMemoryKb(kb: number | undefined): string {
  if (kb == null) return '—';
  const bytes = kb * 1024;
  if (bytes >= 1073741824) return `${(bytes / 1073741824).toFixed(1)}G`;
  if (bytes >= 1048576) return `${Math.round(bytes / 1048576)}M`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)}K`;
  return `${bytes}B`;
}

function Trend({ values, maximum = 100 }: { values: number[]; maximum?: number }) {
  return <svg viewBox="0 0 200 45" preserveAspectRatio="none" role="img" aria-label="最近采样趋势"><polyline fill="none" stroke="#547b68" strokeWidth="2" points={values.map((value, index) => `${index / Math.max(values.length - 1, 1) * 200},${44 - Math.min(maximum, Math.max(0, value)) / Math.max(1, maximum) * 42}`).join(' ')} /></svg>;
}

const DIAG_PRESETS = ['1.1.1.1', '8.8.8.8', '223.5.5.5', 'github.com', 'baidu.com'];

export function Monitor({ server, close, settings }: { server: Server; close: () => void; settings: Settings }) {
  const [tab, setTab] = useState<MonitorTab>('overview');
  const [stats, setStats] = useState<Stats | null>(null);
  const [history, setHistory] = useState<Sample[]>([]);
  const [processes, setProcesses] = useState<Process[]>([]);
  const [ports, setPorts] = useState<ListeningPortInfo[]>([]);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const [paused, setPaused] = useState(false);
  const [refreshTick, setRefreshTick] = useState(0);
  const [filter, setFilter] = useState('');
  const [procQuickFilter, setProcQuickFilter] = useState<'all' | 'cpu' | 'mem'>('all');
  const [sort, setSort] = useState<'cpu' | 'mem' | 'pid' | 'rss'>('cpu');
  const [portFilter, setPortFilter] = useState('');
  const [portProto, setPortProto] = useState<'all' | 'tcp' | 'udp'>('all');
  const [portSort, setPortSort] = useState<'port' | 'proto' | 'pid' | 'process'>('port');
  const [diagMode, setDiagMode] = useState<'ping' | 'traceroute'>('ping');
  const [diagHost, setDiagHost] = useState('1.1.1.1');
  const [diagCount, setDiagCount] = useState(4);
  const [diagOutput, setDiagOutput] = useState('');
  const [diagCmd, setDiagCmd] = useState('');
  const [diagRunning, setDiagRunning] = useState(false);

  const flashNotice = (text: string) => {
    setNotice(text);
    setTimeout(() => setNotice(curr => curr === text ? '' : curr), 2500);
  };

  useEffect(() => {
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    async function sample() {
      try {
        const [next, procs, listening] = await Promise.all([
          request<Stats>('monitor.stats', { server_id: server.id }),
          request<Process[]>('monitor.processes', { server_id: server.id }),
          request<ListeningPortInfo[]>('monitor.ports', { server_id: server.id }).catch(() => []),
        ]);
        if (!disposed) {
          setStats(next);
          setProcesses(procs || []);
          setPorts(listening || []);
          setHistory(prev => {
            const time = Date.now();
            const previous = prev.at(-1);
            const seconds = previous ? (time - previous.time) / 1000 : 0;
            const netRate = (field: 'net_rx_bytes' | 'net_tx_bytes') =>
              previous && seconds > 0 && previous.net_interface === next.net_interface && previous[field] != null && next[field] != null && next[field]! >= previous[field]!
                ? (next[field]! - previous[field]!) / seconds : null;
            const diskRate = (field: 'disk_read_bytes' | 'disk_write_bytes') =>
              previous && seconds > 0 && previous[field] != null && next[field] != null && next[field]! >= previous[field]!
                ? (next[field]! - previous[field]!) / seconds : null;
            return [...prev.slice(-(settings.monitorHistory - 1)), {
              ...next,
              time,
              rx: netRate('net_rx_bytes'),
              tx: netRate('net_tx_bytes'),
              diskRead: diskRate('disk_read_bytes'),
              diskWrite: diskRate('disk_write_bytes'),
            }];
          });
          setError('');
        }
      } catch (err) {
        if (!disposed) setError(message(err));
      } finally {
        if (!disposed && !paused) timer = setTimeout(() => void sample(), settings.monitorInterval * 1000);
      }
    }
    if (!paused || refreshTick > 0) void sample();
    return () => { disposed = true; clearTimeout(timer); };
  }, [server.id, paused, settings.monitorInterval, settings.monitorHistory, refreshTick]);

  async function killProcess(pid: number, label: string, force: boolean) {
    if (pid <= 1) return;
    if (!window.confirm(`确认向 PID ${pid} (${label}) 发送 ${force ? 'SIGKILL (强制终止)' : 'SIGTERM (终止)'}？`)) return;
    try {
      await request('monitor.kill', { server_id: server.id, pid, force });
      flashNotice(`已向 PID ${pid} 发送 ${force ? 'SIGKILL' : 'SIGTERM'}`);
      setRefreshTick(v => v + 1);
    } catch (err) {
      setError(message(err));
    }
  }

  async function runDiagnostic() {
    const safeHost = diagHost.trim().replace(/[^a-zA-Z0-9.\-:]/g, '');
    if (!safeHost) { setDiagOutput('目标地址包含非法字符'); return; }
    setDiagRunning(true);
    const labelCmd = diagMode === 'ping' ? `ping -c ${diagCount} -W 2 ${safeHost}` : `traceroute -n -m 20 -w 2 ${safeHost}`;
    const cmd = diagMode === 'ping'
      ? `ping -c ${diagCount} -W 2 '${safeHost}' 2>&1`
      : `(command -v traceroute >/dev/null 2>&1 && traceroute -n -m 20 -w 2 '${safeHost}' 2>&1) || (command -v tracepath >/dev/null 2>&1 && tracepath -n '${safeHost}' 2>&1) || echo '服务器未安装 traceroute 或 tracepath'`;
    setDiagCmd(labelCmd);
    setDiagOutput(`正在远程执行 ${labelCmd}...\n`);
    try {
      const output = await request<string>('exec', { server_id: server.id, command: cmd });
      setDiagOutput(output || '(无输出)');
    } catch (err) {
      setDiagOutput(`执行失败: ${message(err)}`);
    } finally {
      setDiagRunning(false);
    }
  }

  const filteredProcesses = processes
    .filter(p => {
      if (procQuickFilter === 'cpu' && p.cpu <= 5) return false;
      if (procQuickFilter === 'mem' && p.mem <= 2) return false;
      const q = filter.trim().toLowerCase();
      return !q || `${p.pid} ${p.user} ${p.command}`.toLowerCase().includes(q);
    })
    .sort((a, b) => {
      if (sort === 'pid') return a.pid - b.pid;
      if (sort === 'rss') return (b.rss || 0) - (a.rss || 0);
      return b[sort] - a[sort];
    });

  const filteredPorts = ports
    .filter(item => {
      if (portProto === 'tcp' && !item.proto.toLowerCase().startsWith('tcp')) return false;
      if (portProto === 'udp' && !item.proto.toLowerCase().startsWith('udp')) return false;
      const q = portFilter.trim().toLowerCase();
      return !q || `${item.proto} ${item.port} ${item.local_address} ${item.process_name} ${item.pid ?? ''}`.toLowerCase().includes(q);
    })
    .sort((a, b) => {
      if (portSort === 'port') return (Number(a.port) || 0) - (Number(b.port) || 0);
      if (portSort === 'pid') return (a.pid || 0) - (b.pid || 0);
      if (portSort === 'proto') return a.proto.localeCompare(b.proto);
      return a.process_name.localeCompare(b.process_name);
    });

  const pingSummary = diagMode === 'ping' ? parsePingSummary(diagOutput) : null;
  const lastSample = history.at(-1);

  return <section className="tool-panel monitor-panel">
    <div className="monitor-header">
      <div className="monitor-title">
        <h2>资源监控 · {server.name}</h2>
        <div className="monitor-tabs" role="tablist" aria-label="监控视图">
          {([
            ['overview', '概览', null],
            ['processes', '进程', processes.length || null],
            ['ports', '端口监听', ports.length || null],
            ['diagnostics', '网络诊断', null],
          ] as const).map(([key, label, count]) => (
            <button key={key} type="button" role="tab" aria-selected={tab === key} className={tab === key ? 'active' : ''} onClick={() => setTab(key)}>
              {label}{count != null && <span className="pill-count">{count}</span>}
            </button>
          ))}
        </div>
      </div>
      <div className="toolbar">
        {notice && <span className="monitor-notice" role="status">{notice}</span>}
        <button type="button" onClick={() => setRefreshTick(v => v + 1)}>刷新</button>
        <button type="button" onClick={() => setPaused(!paused)}>{paused ? '继续采样' : '暂停采样'}</button>
        <button type="button" onClick={close}>返回终端</button>
      </div>
    </div>

    {error && <p className="error" role="alert">{error}</p>}

    {tab === 'overview' && (
      <div className="monitor-body">
        {!stats ? <p className="muted">等待 Linux 服务器采样…</p> : <>
          <div className="metric-grid">
            {([
              ['CPU', 'cpu_usage', stats.cpu_cores ? `${stats.cpu_cores} 核心` : ''],
              ['内存', 'mem_percent', `${stats.mem_used_mb} / ${stats.mem_total_mb} MB`],
              ['磁盘', 'disk_percent', `${stats.disk_used} / ${stats.disk_total}`],
            ] as const).map(([label, field, detail]) => (
              <div className={`metric ${field === 'disk_percent' && stats.disk_percent >= settings.diskThreshold ? 'warning' : ''}`} key={field}>
                <div className="metric-head"><span>{label}</span><small>{detail}</small></div>
                <strong>{stats[field].toFixed(1)}%</strong>
                <Trend values={history.map(sample => sample[field])} />
              </div>
            ))}
          </div>

          <div className="monitor-info-grid">
            <div className="metric compact"><span>运行时间</span><strong>{stats.uptime || 'N/A'}</strong></div>
            <div className="metric compact"><span>负载均值</span><strong>{stats.load_avg || 'N/A'}</strong></div>
            <div className="metric compact"><span>TCP 连接</span><strong>活跃 {stats.tcp_established ?? 0} · 监听 {stats.tcp_listen ?? 0}</strong></div>
          </div>

          <div className="network-metrics four-col">
            {(['rx', 'tx'] as const).map(field => {
              const value = lastSample?.[field];
              const values = history.map(sample => (sample[field] || 0) / 1024);
              return <div className="metric" key={field}>
                <span>{field === 'rx' ? '网络下行' : '网络上行'} · {stats.net_interface || 'N/A'}</span>
                <strong>{formatRate(value)}</strong>
                <Trend values={values} maximum={Math.max(1, ...values)} />
              </div>;
            })}
            <div className="metric"><span>磁盘读取</span><strong>{formatRate(lastSample?.diskRead)}</strong></div>
            <div className="metric"><span>磁盘写入</span><strong>{formatRate(lastSample?.diskWrite)}</strong></div>
          </div>

          {!!stats.disks?.length && (
            <div className="monitor-card">
              <div className="monitor-card-head"><h3>全分区磁盘</h3><small>{stats.disks.length} 个挂载点</small></div>
              <div className="disk-mounts-list">
                {stats.disks.map(disk => (
                  <div className="disk-mount-row" key={`${disk.filesystem}-${disk.mount_point}`}>
                    <div className="disk-mount-name"><strong>{disk.mount_point}</strong><small>{disk.filesystem}</small></div>
                    <progress max={100} value={Math.min(100, Math.max(0, disk.percent))} className={disk.percent >= settings.diskThreshold ? 'danger' : ''} />
                    <span className="mono">{disk.used} / {disk.total}</span>
                    <span className="mono muted">可用 {disk.available}</span>
                    <strong className={`mono pct ${disk.percent >= settings.diskThreshold ? 'danger' : ''}`}>{Math.round(disk.percent)}%</strong>
                  </div>
                ))}
              </div>
            </div>
          )}

          <div className="monitor-card">
            <div className="monitor-card-head">
              <h3>系统信息</h3>
              <button type="button" onClick={() => {
                const lines = [
                  `主机名: ${stats.hostname || server.name}`,
                  `操作系统: ${stats.os_name || 'N/A'}`,
                  `内核版本: ${stats.kernel || 'N/A'}`,
                  `CPU: ${stats.cpu_model ? `${stats.cpu_model} (${stats.cpu_cores || 0}C)` : `${stats.cpu_cores || 0} Cores`}`,
                  `IP 地址: ${stats.ip_addresses || 'N/A'}`,
                ].join('\n');
                void navigator.clipboard.writeText(lines).then(() => flashNotice('已复制系统信息')).catch(() => {});
              }}>一键复制系统信息</button>
            </div>
            <div className="sysinfo-grid">
              <div><small>主机名</small><code>{stats.hostname || server.name}</code></div>
              <div><small>操作系统</small><code>{stats.os_name || 'N/A'}</code></div>
              <div><small>内核版本</small><code>{stats.kernel || 'N/A'}</code></div>
              <div><small>CPU</small><code>{stats.cpu_model ? `${stats.cpu_model} (${stats.cpu_cores || 0}C)` : `${stats.cpu_cores || 0} Cores`}</code></div>
              <div><small>IP 地址</small><code>{stats.ip_addresses || 'N/A'}</code></div>
            </div>
          </div>
        </>}
      </div>
    )}

    {tab === 'processes' && (
      <div className="monitor-body monitor-table-wrap">
        <div className="toolbar monitor-toolbar">
          <input aria-label="搜索进程" placeholder="搜索 PID、用户或命令" value={filter} onChange={event => setFilter(event.target.value)} />
          <div className="chip-group">
            {([['all', '全部'], ['cpu', 'CPU > 5%'], ['mem', '内存 > 2%']] as const).map(([key, label]) => (
              <button key={key} type="button" className={procQuickFilter === key ? 'active' : ''} onClick={() => setProcQuickFilter(key)}>{label}</button>
            ))}
          </div>
          <select aria-label="进程排序" value={sort} onChange={event => setSort(event.target.value as typeof sort)}>
            <option value="cpu">CPU 降序</option>
            <option value="mem">内存 降序</option>
            <option value="rss">RSS 降序</option>
            <option value="pid">PID 升序</option>
          </select>
          <small className="muted" style={{ marginLeft: 'auto' }}>显示 {filteredProcesses.length} / {processes.length} 个进程</small>
        </div>
        <div className="monitor-table-card">
          <table className="data-table monitor-table process-table">
            <thead>
              <tr>
                <th className="num">PID</th>
                <th>用户</th>
                <th className="num">CPU%</th>
                <th className="num">MEM%</th>
                <th className="num">RSS</th>
                <th className="center">STAT</th>
                <th>命令</th>
                <th className="actions">操作</th>
              </tr>
            </thead>
            <tbody>
              {filteredProcesses.map(proc => (
                <tr key={proc.pid}>
                  <td className="num">{proc.pid}</td>
                  <td>{proc.user}</td>
                  <td className={`num ${proc.cpu > 50 ? 'danger' : proc.cpu > 20 ? 'warn' : ''}`}>{proc.cpu.toFixed(1)}%</td>
                  <td className={`num ${proc.mem > 50 ? 'danger' : proc.mem > 20 ? 'warn' : ''}`}>{proc.mem.toFixed(1)}%</td>
                  <td className="num muted">{formatMemoryKb(proc.rss)}</td>
                  <td className="center"><span className="stat-badge">{proc.stat || '—'}</span></td>
                  <td className="cmd-cell" title={proc.command}>{proc.command}</td>
                  <td className="actions">
                    <button type="button" title="复制完整命令" onClick={() => void navigator.clipboard.writeText(proc.command).then(() => flashNotice('已复制命令')).catch(() => {})}>复制</button>
                    {proc.pid > 1 && <>
                      <button type="button" className="warn-btn" title="终止进程 (SIGTERM)" onClick={() => void killProcess(proc.pid, proc.command, false)}>终止</button>
                      <button type="button" className="danger-btn" title="强制终止 (SIGKILL)" onClick={() => void killProcess(proc.pid, proc.command, true)}>强杀</button>
                    </>}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    )}

    {tab === 'ports' && (
      <div className="monitor-body monitor-table-wrap ports-wrap">
        <div className="toolbar monitor-toolbar">
          <input aria-label="搜索监听端口" placeholder="搜索端口、协议、地址、进程名或 PID" value={portFilter} onChange={event => setPortFilter(event.target.value)} />
          <div className="chip-group">
            {([['all', '全部'], ['tcp', 'TCP'], ['udp', 'UDP']] as const).map(([key, label]) => (
              <button key={key} type="button" className={portProto === key ? 'active' : ''} onClick={() => setPortProto(key)}>{label}</button>
            ))}
          </div>
          <select aria-label="端口排序" value={portSort} onChange={event => setPortSort(event.target.value as typeof portSort)}>
            <option value="port">端口升序</option>
            <option value="proto">协议</option>
            <option value="pid">PID</option>
            <option value="process">进程名</option>
          </select>
          <small className="muted" style={{ marginLeft: 'auto' }}>显示 {filteredPorts.length} / {ports.length} 个监听端口</small>
        </div>
        <div className="monitor-table-card">
          <table className="data-table monitor-table ports-table">
            <thead>
              <tr>
                <th>协议</th>
                <th className="num">端口</th>
                <th>监听地址</th>
                <th className="center">状态</th>
                <th className="num">PID</th>
                <th>进程</th>
                <th className="actions">操作</th>
              </tr>
            </thead>
            <tbody>
              {filteredPorts.length === 0 ? (
                <tr><td colSpan={7} className="muted center">暂无匹配的监听端口</td></tr>
              ) : filteredPorts.map((item, idx) => (
                <tr key={`${item.proto}-${item.local_address}-${item.port}-${idx}`}>
                  <td><span className={`proto-badge ${item.proto.toLowerCase().startsWith('udp') ? 'udp' : 'tcp'}`}>{item.proto.toUpperCase()}</span></td>
                  <td className="num port-num">{item.port}</td>
                  <td title={item.local_address}>{item.local_address}</td>
                  <td className="center"><span className="stat-badge">{item.state}</span></td>
                  <td className="num muted">{item.pid ?? '—'}</td>
                  <td title={item.process_name}>{item.process_name || '—'}</td>
                  <td className="actions">
                    <button type="button" onClick={() => void navigator.clipboard.writeText(`${item.local_address}:${item.port}`).then(() => flashNotice(`已复制 ${item.local_address}:${item.port}`)).catch(() => {})}>复制</button>
                    {item.pid != null && item.pid > 1 && (
                      <button type="button" className="warn-btn" onClick={() => void killProcess(item.pid!, item.process_name || `PID ${item.pid}`, false)}>终止</button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    )}

    {tab === 'diagnostics' && (
      <div className="monitor-body diag-wrap">
        <div className="monitor-card">
          <form className="toolbar" onSubmit={e => { e.preventDefault(); void runDiagnostic(); }}>
            <div className="chip-group">
              <button type="button" className={diagMode === 'ping' ? 'active' : ''} onClick={() => setDiagMode('ping')}>Ping</button>
              <button type="button" className={diagMode === 'traceroute' ? 'active' : ''} onClick={() => setDiagMode('traceroute')}>Traceroute</button>
            </div>
            <input aria-label="诊断目标主机" style={{ flex: 1, minWidth: 220 }} value={diagHost} onChange={e => setDiagHost(e.target.value)} placeholder="目标主机或 IP（如 1.1.1.1 / github.com）" />
            {diagMode === 'ping' && (
              <select aria-label="Ping 次数" value={diagCount} onChange={e => setDiagCount(Number(e.target.value))}>
                <option value={4}>4 次</option>
                <option value={10}>10 次</option>
              </select>
            )}
            <button type="submit" className="primary" disabled={diagRunning || !diagHost.trim()}>{diagRunning ? '检测中…' : '开始检测'}</button>
          </form>
          <div className="toolbar" style={{ marginTop: 8 }}>
            <small className="muted">常用目标:</small>
            {DIAG_PRESETS.map(host => (
              <button key={host} type="button" className={`preset-chip ${diagHost === host ? 'active' : ''}`} onClick={() => setDiagHost(host)}>{host}</button>
            ))}
          </div>
        </div>

        {pingSummary && (
          <div className="diag-kpi-grid">
            <div className="metric compact"><span>收发包</span><strong>{pingSummary.received} / {pingSummary.transmitted}</strong></div>
            <div className="metric compact"><span>丢包率</span><strong className={pingSummary.loss > 0 ? 'warn' : ''}>{pingSummary.loss.toFixed(1)}%</strong></div>
            <div className="metric compact"><span>最小延迟</span><strong>{pingSummary.minMs != null ? `${pingSummary.minMs.toFixed(2)} ms` : '—'}</strong></div>
            <div className="metric compact"><span>平均延迟</span><strong>{pingSummary.avgMs != null ? `${pingSummary.avgMs.toFixed(2)} ms` : '—'}</strong></div>
            <div className="metric compact"><span>最大延迟</span><strong>{pingSummary.maxMs != null ? `${pingSummary.maxMs.toFixed(2)} ms` : '—'}</strong></div>
          </div>
        )}

        <div className="monitor-card diag-output-card">
          <div className="monitor-card-head">
            <code>{diagCmd || '远程诊断输出'}</code>
            {diagOutput && <div className="toolbar">
              <button type="button" onClick={() => void navigator.clipboard.writeText(diagOutput).then(() => flashNotice('已复制诊断结果')).catch(() => {})}>复制</button>
              <button type="button" onClick={() => { setDiagOutput(''); setDiagCmd(''); }}>清空</button>
            </div>}
          </div>
          {diagOutput ? <pre className="result-output diag-pre">{diagOutput}</pre> : <p className="muted center" style={{ padding: 32 }}>在远程服务器上执行 Ping 延迟丢包测试或 Traceroute 路由追踪，结果将显示在此处。</p>}
        </div>
      </div>
    )}
  </section>;
}

export function Batch({ servers, close, visible }: { servers: Server[]; close: () => void; visible: boolean }) {
  const [ids, setIds] = useState<string[]>([]); const [command, setCommand] = useState(''); const [busy, setBusy] = useState(false);
  const [timeout, setTimeoutSeconds] = useState(15); const [concurrency, setConcurrency] = useState(5);
  const [results, setResults] = useState<{ id: string; output: string; status: string }[]>([]);
  const cancelled = useRef(false), jobs = useRef(new Set<string>()), alive = useRef(true);
  const cancel = () => { cancelled.current = true; for (const id of jobs.current) void invoke('command_cancel', { id }).catch(() => {}); };
  useEffect(() => () => { alive.current = false; cancel(); }, []);
  const update = (id: string, output: string, status: string) => { if (alive.current) setResults(items => items.map(item => item.id === id ? { id, output, status } : item)); };
  const execute = async () => {
    if (!window.confirm(`在选中的 ${ids.length} 台服务器上执行以下命令？\n\n${command}`)) return;
    cancelled.current = false; setBusy(true); setResults(ids.map(id => ({ id, output: '', status: '等待' })));
    let next = 0;
    await Promise.all(Array.from({ length: Math.min(concurrency, ids.length) }, async () => {
      while (next < ids.length) {
        const serverId = ids[next++];
        if (cancelled.current) { update(serverId, '', '已取消'); continue; }
        let id: string | undefined; let output = ''; let cursor = 0;
        try {
          update(serverId, '', '执行中');
          id = await invoke<string>('command_start', { serverId, command, timeoutMs: timeout * 1000 }); jobs.current.add(id);
          if (cancelled.current) await invoke('command_cancel', { id });
          while (alive.current) {
            const result = await invoke<{ status: { status: string; exitCode: number | null; truncated: boolean }; output: { chunk: string; nextCursor: number } }>('command_poll', { id, cursor });
            output += result.output.chunk; cursor = result.output.nextCursor;
            const status = result.status.status;
            update(serverId, output, status === 'running' ? '执行中' : `${status} · 退出码 ${result.status.exitCode ?? '—'}${result.status.truncated ? ' · 输出已截断' : ''}`);
            if (status !== 'running') break;
            await new Promise(resolve => setTimeout(resolve, 300));
          }
        } catch (error) { update(serverId, output + '\n' + message(error), '失败'); }
        finally { if (id) { jobs.current.delete(id); await invoke('command_release', { id }).catch(() => {}); } }
      }
    }));
    if (alive.current) setBusy(false);
  };
  return <section className="tool-panel" style={{ display: visible ? undefined : 'none' }}><div className="dialog-heading"><h2>批量执行</h2><button onClick={close}>关闭</button></div><div className="toolbar"><button disabled={busy} onClick={() => setIds(servers.map(server => server.id))}>全选</button><button disabled={busy} onClick={() => setIds([])}>清空选择</button>{servers.map(server => <label key={server.id}><input type="checkbox" disabled={busy} checked={ids.includes(server.id)} onChange={event => setIds(ids => event.target.checked ? [...ids, server.id] : ids.filter(id => id !== server.id))} />{server.name}</label>)}</div><textarea aria-label="批量命令" className="sql-editor" disabled={busy} value={command} onChange={event => setCommand(event.target.value)} placeholder="输入要执行的 Shell 命令" /><div className="toolbar"><label>超时（秒）<input disabled={busy} type="number" min="1" max="300" value={timeout} onChange={event => setTimeoutSeconds(Math.max(1, Math.min(300, Number(event.target.value))))} /></label><label>最大并发<input disabled={busy} type="number" min="1" max="16" value={concurrency} onChange={event => setConcurrency(Math.max(1, Math.min(16, Number(event.target.value))))} /></label><button disabled={busy || !ids.length || !command.trim()} onClick={() => void execute()}>{busy ? '执行中…' : '确认并执行'}</button>{busy && <button onClick={cancel}>取消执行</button>}</div>{results.map(result => <div key={result.id}><h3>{servers.find(server => server.id === result.id)?.name} · {result.status}</h3><pre className="result-output">{result.output}</pre></div>)}</section>;
}
