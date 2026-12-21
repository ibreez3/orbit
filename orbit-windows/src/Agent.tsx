import { useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { message, Organization, request, Server } from './api';
import { ModalScrim } from './ModalScrim';

type Approval = { requestId: string; kind: string; agentName: string; serverId: string | null; command: string };
type Snapshot = { enabled: boolean; redactSecrets?: boolean; exposed: string[]; approvals: Approval[]; sessions: { sessionId: string; agentName: string; createdAt: number; openJobCount: number; writeServers: string[] }[]; audit: Record<string, unknown>[] };
const empty: Snapshot = { enabled: false, redactSecrets: true, exposed: [], approvals: [], sessions: [], audit: [] };
const emptyOrg: Organization = { folders: [], tags: [], tag_links: [] };

export function Agent({ servers, visible, close }: { servers: Server[]; visible: boolean; close: () => void }) {
  const [snapshot, setSnapshot] = useState<Snapshot>(empty);
  const [org, setOrg] = useState<Organization>(emptyOrg);
  const [query, setQuery] = useState('');
  const [tagFilter, setTagFilter] = useState('all');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);

  const refresh = async () => setSnapshot(await invoke<Snapshot>('gateway_snapshot') || empty);
  const refreshOrg = async () => {
    const next = await request<Organization>('organization.list');
    setOrg(next || emptyOrg);
  };

  useEffect(() => {
    let disposed = false; let off: (() => void) | undefined;
    const onVisible = () => { if (document.visibilityState === 'visible') void refresh().catch(() => {}); };
    const onFocus = () => { void refresh().catch(() => {}); };
    void listen('agent-changed', () => void refresh().catch(error => setError(message(error)))).then(unlisten => { if (disposed) unlisten(); else off = unlisten; }).catch(error => setError(message(error)));
    document.addEventListener('visibilitychange', onVisible);
    window.addEventListener('focus', onFocus);
    void refresh().catch(error => setError(message(error)));
    const onAssetsChanged = () => { void refreshOrg().catch(() => {}); };
    window.addEventListener('orbit-assets-changed', onAssetsChanged);
    return () => {
      disposed = true;
      off?.();
      document.removeEventListener('visibilitychange', onVisible);
      window.removeEventListener('focus', onFocus);
      window.removeEventListener('orbit-assets-changed', onAssetsChanged);
    };
  }, []);

  useEffect(() => {
    if (visible) void refreshOrg().catch(() => {});
  }, [visible, servers]);

  const folderPathById = useMemo(() => {
    const byId = new Map(org.folders.map(f => [f.id, f]));
    const out = new Map<string, string>();
    for (const folder of org.folders) {
      const names = [folder.name];
      const visited = new Set([folder.id]);
      let current = folder;
      while (current.parent_id && byId.has(current.parent_id) && !visited.has(current.parent_id)) {
        const parent = byId.get(current.parent_id)!;
        visited.add(parent.id);
        names.push(parent.name);
        current = parent;
      }
      out.set(folder.id, names.reverse().join(' / '));
    }
    return out;
  }, [org.folders]);

  const tagsByServerId = useMemo(() => {
    const tagById = new Map(org.tags.map(t => [t.id, t]));
    const map = new Map<string, { id: string; name: string }[]>();
    for (const link of org.tag_links) {
      const tag = tagById.get(link.tag_id);
      if (!tag) continue;
      const list = map.get(link.server_id);
      if (list) list.push(tag);
      else map.set(link.server_id, [tag]);
    }
    for (const list of map.values()) {
      list.sort((a, b) => a.name.localeCompare(b.name));
    }
    return map;
  }, [org.tags, org.tag_links]);

  const sortedTags = useMemo(() => [...org.tags].sort((a, b) => a.name.localeCompare(b.name)), [org.tags]);
  const exposedSet = useMemo(() => new Set(snapshot.exposed), [snapshot.exposed]);

  const untaggedCount = useMemo(
    () => servers.filter(s => !(tagsByServerId.get(s.id)?.length)).length,
    [servers, tagsByServerId],
  );

  const filteredServers = useMemo(() => {
    const q = query.trim().toLowerCase();
    return servers.filter(server => {
      const serverTags = tagsByServerId.get(server.id) || [];
      if (tagFilter === 'untagged' && serverTags.length > 0) return false;
      if (tagFilter !== 'all' && tagFilter !== 'untagged' && !serverTags.some(t => t.id === tagFilter)) return false;
      if (!q) return true;
      const folderPath = server.folder_id ? (folderPathById.get(server.folder_id) || '') : '';
      const haystack = `${server.name} ${server.host} ${server.username} ${folderPath} ${serverTags.map(t => t.name).join(' ')}`.toLowerCase();
      return haystack.includes(q);
    });
  }, [servers, tagsByServerId, folderPathById, tagFilter, query]);

  const exposedFilteredCount = useMemo(
    () => filteredServers.filter(s => exposedSet.has(s.id)).length,
    [filteredServers, exposedSet],
  );

  const activeTag = tagFilter !== 'all' && tagFilter !== 'untagged' ? sortedTags.find(t => t.id === tagFilter) : undefined;
  const openLabel = activeTag && !query.trim() ? `开放「${activeTag.name}」` : '开放当前筛选';
  const revokeLabel = activeTag && !query.trim() ? `撤销「${activeTag.name}」` : '撤销当前筛选';

  const run = async (command: string, args: Record<string, unknown>) => { setBusy(true); setError(''); try { await invoke(command, args); await refresh(); } catch (error) { setError(message(error)); } finally { setBusy(false); } };
  const approval = snapshot.approvals[0];
  return <>{visible && <section className="tool-panel"><div className="dialog-heading"><h2>Agent 授权与活动</h2><button onClick={close}>关闭</button></div>
    <label className="toolbar"><input type="checkbox" disabled={busy} checked={snapshot.enabled} onChange={event => void run('gateway_enable', { enabled: event.target.checked })} />启用本机 Agent 网关</label>
    <label className="toolbar"><input type="checkbox" disabled={busy} checked={snapshot.redactSecrets !== false} onChange={event => { const next = event.target.checked; if (!next && !window.confirm('关闭后，远端输出中的 .env 密码、私钥和 API Token 将以明文返回给外部 AI Agent。确认关闭？')) return; void run('gateway_redact_secrets', { enabled: next }); }} />自动脱敏 Agent 返回的敏感凭据</label>
    <p className="muted">客户端通过 Windows 本机命名管道连接。每个客户端首次连接需批准；仅开放下方选中的服务器。写权限按客户端会话和服务器授予，撤销会停止该会话的作业。</p>
    {error && <p className="error" role="alert">{error}</p>}
    <fieldset disabled={busy}><legend>向 Agent 开放的服务器</legend>
      <input className="agent-filter-input" aria-label="筛选开放给 Agent 的服务器" placeholder="按名称、地址、目录或标签筛选…" value={query} onChange={event => setQuery(event.target.value)} />
      <div className="tag-filter-bar" role="group" aria-label="按标签筛选服务器">
        <button type="button" className="tag-chip" aria-pressed={tagFilter === 'all'} onClick={() => setTagFilter('all')}>全部 ({servers.length})</button>
        {untaggedCount > 0 && <button type="button" className="tag-chip" aria-pressed={tagFilter === 'untagged'} onClick={() => setTagFilter('untagged')}>未打标 ({untaggedCount})</button>}
        {sortedTags.map(tag => {
          const tagged = servers.filter(s => (tagsByServerId.get(s.id) || []).some(t => t.id === tag.id));
          const exposed = tagged.filter(s => exposedSet.has(s.id)).length;
          return <button type="button" className="tag-chip" key={tag.id} aria-pressed={tagFilter === tag.id} onClick={() => setTagFilter(tagFilter === tag.id ? 'all' : tag.id)}>{tag.name} ({exposed}/{tagged.length})</button>;
        })}
      </div>
      <div className="agent-batch-bar">
        <small className="muted">当前 {filteredServers.length} 台 · 已开放 {exposedFilteredCount} 台</small>
        <div className="toolbar">
          <button type="button" disabled={busy || filteredServers.length === 0} onClick={() => void run('gateway_expose_batch', { ids: filteredServers.map(s => s.id), enabled: true })}>{openLabel}</button>
          <button type="button" disabled={busy || filteredServers.length === 0} onClick={() => void run('gateway_expose_batch', { ids: filteredServers.map(s => s.id), enabled: false })}>{revokeLabel}</button>
        </div>
      </div>
      <div className="agent-server-list">
        {filteredServers.length === 0
          ? <p className="muted">无匹配服务器</p>
          : filteredServers.map(server => {
              const serverTags = tagsByServerId.get(server.id) || [];
              const folderPath = server.folder_id ? folderPathById.get(server.folder_id) : '';
              return <label className="agent-server-row" key={server.id}>
                <input type="checkbox" checked={exposedSet.has(server.id)} onChange={event => void run('gateway_expose', { id: server.id, enabled: event.target.checked })} />
                <span className="agent-server-meta">
                  <span>{server.name} · {server.host}</span>
                  {(folderPath || serverTags.length > 0) && <span className="agent-server-badges">
                    {folderPath && <span className="tag-pill muted-pill">{folderPath}</span>}
                    {serverTags.map(tag => <span className="tag-pill" key={tag.id}>{tag.name}</span>)}
                  </span>}
                </span>
              </label>;
            })}
      </div>
    </fieldset>
    <fieldset><legend>已授权客户端</legend>{!snapshot.sessions.length && <p className="muted">暂无已授权客户端</p>}{snapshot.sessions.map(session => <div className="row" key={session.sessionId}><span>{session.agentName} · {new Date(session.createdAt * 1000).toLocaleString()} · {session.openJobCount} 个运行作业<br />写权限：{session.writeServers.map(id => servers.find(server => server.id === id)?.name || id).join('、') || '无'}</span><button disabled={busy} onClick={() => void run('gateway_revoke', { id: session.sessionId })}>撤销授权</button></div>)}</fieldset>
    <details><summary>最近审计记录</summary>{snapshot.audit.slice().reverse().map((event, index) => <pre key={index} className="result-output">{JSON.stringify(event, null, 2)}</pre>)}</details>
    <p>CLI：<code>orbit-cli.exe auth --client Codex</code><br />MCP：<code>orbit-cli.exe mcp --client Codex</code></p>
  </section>}
  {approval && <ModalScrim className="agent-approval" dismissible={false}><section className="dialog" role="dialog" aria-modal="true" aria-label="Agent 授权请求"><h2>{approval.kind === 'admission' ? '允许客户端连接？' : '允许服务器写入？'}</h2><p>客户端声明的名称：<strong>{approval.agentName}</strong></p>{approval.kind === 'admission' ? <p>批准后，此客户端可读取已开放服务器的列表并执行只读命令。写操作仍需单独授权。</p> : <><p>服务器：{servers.find(server => server.id === approval.serverId)?.name || approval.serverId}</p><pre className="result-output">{approval.command}</pre><p>批准后，该客户端在当前会话内获得此服务器的写权限。后续写命令不再逐条询问，可在 Agent 面板随时撤销。</p></>}{error && <p className="error">{error}</p>}<div className="dialog-actions"><button disabled={busy} onClick={() => void run('gateway_approve', { id: approval.requestId, approved: false })}>拒绝</button><button disabled={busy} className="primary" onClick={() => void run('gateway_approve', { id: approval.requestId, approved: true })}>批准</button></div></section></ModalScrim>}
  </>;
}
