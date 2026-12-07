import React, { useState } from 'react';
import { message, request, Server } from './api';

export type Forward = { id: string; server: string; local: number; host: string; port: number };
type TunnelRule = { id: string; name: string; serverId: string; kind: 'local' | 'remote' | 'dynamic_socks5'; bindHost: string; bindPort: number; targetHost: string; targetPort: number; lifecycle: 'manual' | 'FollowSession' };
type TunnelRuntime = { id: string; actualBindPort: number; activeConnections: number; bytesIn: number; bytesOut: number; lastError?: string };

export function Forwards({ servers, forwards, setForwards, close }: { servers: Server[]; forwards: Forward[]; setForwards: React.Dispatch<React.SetStateAction<Forward[]>>; close: () => void }) {
  const [busy, setBusy] = useState(false); const [error, setError] = useState(''); const [notice, setNotice] = useState('');
  const [rules, setRules] = useState<TunnelRule[]>([]); const [active, setActive] = useState<Record<string, TunnelRuntime>>({});
  const [kind, setKind] = useState<'local' | 'remote' | 'dynamic_socks5'>('dynamic_socks5');
  const [lifecycle, setLifecycle] = useState<'manual' | 'FollowSession'>('FollowSession');

  const refresh = async () => {
    const [list, running] = await Promise.all([
      request<TunnelRule[]>('tunnel.list_rules', {}),
      request<TunnelRuntime[]>('tunnel.list_active', {}),
    ]);
    setRules(list || []);
    const map: Record<string, TunnelRuntime> = {};
    for (const item of running || []) map[item.id] = item;
    setActive(map);
  };
  React.useEffect(() => {
    void refresh().catch(err => setError(message(err)));
    const timer = setInterval(() => { void refresh().catch(() => {}); }, 2500);
    return () => clearInterval(timer);
  }, []);

  async function submit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault(); const data = new FormData(event.currentTarget); setBusy(true); setError(''); setNotice('');
    const serverId = String(data.get('server'));
    const bindPort = Number(data.get('local'));
    const targetHost = kind === 'dynamic_socks5' ? '' : String(data.get('host') || '127.0.0.1');
    const targetPort = kind === 'dynamic_socks5' ? 0 : Number(data.get('port') || 0);
    const name = String(data.get('name') || '').trim() || (kind === 'dynamic_socks5' ? `SOCKS5 :${bindPort}` : `${kind} :${bindPort}`);
    try {
      await request<TunnelRule>('tunnel.save_rule', { input: { name, serverId, kind, bindHost: '127.0.0.1', bindPort, targetHost, targetPort, lifecycle } });
      await refresh();
      setNotice('隧道规则已保存');
    } catch (error) { setError(message(error)); } finally { setBusy(false); }
  }

  return <section className="tool-panel"><div className="dialog-heading"><h2>SSH 隧道与 SOCKS5 代理</h2><button disabled={busy} onClick={close}>关闭</button></div>
    <form className="stack" onSubmit={submit}>
      <div className="toolbar">
        <label>SSH 服务器<select name="server" required>{servers.map(server => <option key={server.id} value={server.id}>{server.name}</option>)}</select></label>
        <label>类型<select value={kind} onChange={e => setKind(e.target.value as TunnelRule['kind'])}><option value="dynamic_socks5">SOCKS5 (-D)</option><option value="local">本地转发 (-L)</option><option value="remote">远程转发 (-R)</option></select></label>
        <label>生命周期<select value={lifecycle} onChange={e => setLifecycle(e.target.value as TunnelRule['lifecycle'])}><option value="FollowSession">跟随会话</option><option value="manual">手动管理</option></select></label>
      </div>
      <div className="toolbar">
        <label>名称<input name="name" placeholder="内网代理 / DB 转发" /></label>
        <label>监听端口<input name="local" type="number" min="0" max="65535" defaultValue="1080" required /></label>
        {kind !== 'dynamic_socks5' && <><label>目标主机<input name="host" defaultValue="127.0.0.1" required /></label><label>目标端口<input name="port" type="number" min="1" max="65535" defaultValue="8080" required /></label></>}
        <button disabled={busy || !servers.length}>保存规则</button>
      </div>
    </form>
    <p className="muted">默认仅监听 127.0.0.1。SOCKS5 域名由远端解析，避免本地 DNS 泄露。</p>
    {error && <p className="error" role="alert">{error}</p>}
    {notice && <p role="status">{notice}</p>}
    {rules.map(rule => {
      const rt = active[rule.id]; const port = rt?.actualBindPort ?? rule.bindPort;
      return <div className="row" key={rule.id}>
        <span><strong>{rule.name}</strong> [{rule.kind}] · {servers.find(s => s.id === rule.serverId)?.name || rule.serverId}<br />
          <small>{rule.kind === 'dynamic_socks5' ? `socks5h://${rule.bindHost}:${port}` : `${rule.bindHost}:${port} → ${rule.targetHost}:${rule.targetPort}`}{rt ? ` · 连接 ${rt.activeConnections} · ↓${rt.bytesIn}B ↑${rt.bytesOut}B` : ''}{rt?.lastError ? ` · ⚠ ${rt.lastError}` : ''}</small>
        </span>
        <div className="toolbar">
          {rule.kind === 'dynamic_socks5' && <button type="button" onClick={() => { void navigator.clipboard.writeText(`export ALL_PROXY=socks5h://${rule.bindHost}:${port}`); setNotice('已复制代理命令'); }}>复制代理</button>}
          {rt ? <button disabled={busy} onClick={() => { setBusy(true); void request('tunnel.stop', { id: rule.id }).then(refresh).catch(err => setError(message(err))).finally(() => setBusy(false)); }}>停止</button>
            : <button disabled={busy} onClick={() => { setBusy(true); void request('tunnel.start', { id: rule.id }).then(refresh).catch(err => setError(message(err))).finally(() => setBusy(false)); }}>启动</button>}
          <button disabled={busy} onClick={() => { setBusy(true); void request('tunnel.delete_rule', { id: rule.id }).then(refresh).catch(err => setError(message(err))).finally(() => setBusy(false)); }}>删除</button>
        </div>
      </div>;
    })}
    {forwards.map(forward => <div className="row" key={forward.id}><span>127.0.0.1:{forward.local} → {forward.host}:{forward.port} · {servers.find(server => server.id === forward.server)?.name}</span><button disabled={busy} onClick={() => { setBusy(true); void request('forward.stop', { id: forward.id }).then(() => setForwards(forwards => forwards.filter(item => item.id !== forward.id))).catch(error => setError(message(error))).finally(() => setBusy(false)); }}>停止</button></div>)}
  </section>;
}

type Snippet = { id: string; name: string; command: string; group: string; description?: string; tags?: string[] };
export function Snippets({ close, insert }: { close: () => void; insert: (text: string) => void }) {
  const [snippets, setSnippets] = useState<Snippet[]>(() => { try { return JSON.parse(localStorage.getItem('orbit-snippets') || '[]'); } catch { return []; } });
  const [editing, setEditing] = useState<Snippet>({ id: '', name: '', command: '', group: '' }); const [query, setQuery] = useState(''); const [error, setError] = useState('');
  function save(next: Snippet[]) { localStorage.setItem('orbit-snippets', JSON.stringify(next)); setSnippets(next); window.dispatchEvent(new Event('orbit-assets-changed')); }
  return <section className="tool-panel"><div className="dialog-heading"><h2>命令片段</h2><button onClick={close}>关闭</button></div><input aria-label="搜索片段" value={query} onChange={event => setQuery(event.target.value)} placeholder="搜索名称、分组、命令、描述或标签" />{error && <p className="error">{error}</p>}{snippets.filter(snippet => `${snippet.name} ${snippet.group} ${snippet.command} ${snippet.description || ''} ${(snippet.tags || []).join(' ')}`.toLowerCase().includes(query.toLowerCase())).map(snippet => <div className="row" key={snippet.id}><span>{snippet.group} / {snippet.name}{snippet.description && <small>{snippet.description}</small>}{!!snippet.tags?.length && <small>{snippet.tags.join(' · ')}</small>}<pre>{snippet.command}</pre></span><button onClick={() => void navigator.clipboard.writeText(snippet.command).catch(error => setError(message(error)))}>复制</button><button onClick={() => insert(snippet.command)}>插入终端</button><button onClick={() => setEditing(snippet)}>编辑</button><button onClick={() => { if (window.confirm(`删除片段“${snippet.name}”？`)) save(snippets.filter(item => item.id !== snippet.id)); }}>删除</button></div>)}<form className="stack" onSubmit={event => { event.preventDefault(); save([...snippets.filter(item => item.id !== editing.id), { ...editing, tags: (editing.tags || []).map(tag => tag.trim()).filter(Boolean), id: editing.id || crypto.randomUUID() }]); setEditing({ id: '', name: '', command: '', group: '' }); }}><div className="fields"><label>片段名称<input required value={editing.name} onChange={event => setEditing({ ...editing, name: event.target.value })} /></label><label>分组<input value={editing.group} onChange={event => setEditing({ ...editing, group: event.target.value })} /></label></div><label>描述（可选）<input value={editing.description || ''} onChange={event => setEditing({ ...editing, description: event.target.value })} /></label><label>标签（逗号分隔）<input value={(editing.tags || []).join(',')} onChange={event => setEditing({ ...editing, tags: event.target.value.split(',') })} /></label><textarea className="sql-editor" required aria-label="片段命令" value={editing.command} onChange={event => setEditing({ ...editing, command: event.target.value })} /><div className="toolbar"><button className="primary">保存片段</button><button type="button" onClick={() => setEditing({ id: '', name: '', command: '', group: '' })}>新建片段</button></div></form></section>;
}
