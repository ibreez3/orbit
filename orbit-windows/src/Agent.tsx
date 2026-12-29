import { useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { message, Organization, request, Server } from './api';
import { ModalScrim } from './ModalScrim';

type Approval = { requestId: string; kind: string; agentName: string; serverId: string | null; targetName?: string | null; command: string };
type Snapshot = { enabled: boolean; redactSecrets?: boolean; exposed: string[]; approvals: Approval[]; sessions: { sessionId: string; agentName: string; createdAt: number; openJobCount: number; writeServers: string[] }[]; audit: Record<string, unknown>[] };
type PluginPolicy = { pluginId: string; targetId: string; enabled: boolean; accessMode: string; allowedScopes: string[]; deniedScopes: string[]; deniedReadResources: string[]; deniedWriteResources: string[]; effectiveEnabledTools: string[] };
type PluginTool = { id: string; mcpName: string; title: string; description: string; mode: string; defaultEnabled: boolean; isListTargets: boolean };
type PluginTarget = { target: { id: string; name: string; subtitle?: string | null; knownScopes: string[] }; policy: PluginPolicy };
type PluginOverview = {
  pluginId: string;
  pluginName: string;
  enabled: boolean;
  aiPolicy?: {
    targetLabel: string;
    scopeLabel: string;
    supportsScopeAllowlist?: boolean;
    supportsResourceDenylist?: boolean;
  } | null;
  tools: PluginTool[];
  targets: PluginTarget[];
  targetError?: string | null;
};
type PolicyDraft = { enabled: boolean; accessMode: string; allowedText: string; deniedText: string; denySecretRead: boolean; enabledTools: string[]; deniedReadResources: string[]; deniedWriteResources: string[] };
type AgentRoute =
  | { page: 'overview' }
  | { page: 'servers' }
  | { page: 'plugins' }
  | { page: 'pluginTarget'; pluginId: string; targetId: string }
  | { page: 'activity' }
  | { page: 'setup' };

const empty: Snapshot = { enabled: false, redactSecrets: true, exposed: [], approvals: [], sessions: [], audit: [] };
const emptyOrg: Organization = { folders: [], tags: [], tag_links: [] };

function toDraft(policy: PluginPolicy): PolicyDraft {
  return {
    enabled: policy.enabled,
    accessMode: policy.accessMode,
    allowedText: policy.allowedScopes.join(', '),
    deniedText: policy.deniedScopes.join(', '),
    denySecretRead: policy.deniedReadResources.includes('secret'),
    enabledTools: [...policy.effectiveEnabledTools],
    deniedReadResources: [...policy.deniedReadResources],
    deniedWriteResources: [...policy.deniedWriteResources],
  };
}

function splitList(text: string): string[] {
  return text.split(',').map(s => s.trim()).filter(Boolean);
}

export function Agent({ servers, visible, close }: { servers: Server[]; visible: boolean; close: () => void }) {
  const [snapshot, setSnapshot] = useState<Snapshot>(empty);
  const [org, setOrg] = useState<Organization>(emptyOrg);
  const [pluginItems, setPluginItems] = useState<PluginOverview[]>([]);
  const [drafts, setDrafts] = useState<Record<string, PolicyDraft>>({});
  const [pluginMsg, setPluginMsg] = useState('');
  const [query, setQuery] = useState('');
  const [tagFilter, setTagFilter] = useState('all');
  const [route, setRoute] = useState<AgentRoute>({ page: 'overview' });
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);

  const refresh = async () => setSnapshot(await invoke<Snapshot>('gateway_snapshot') || empty);
  const refreshOrg = async () => {
    const next = await request<Organization>('organization.list');
    setOrg(next || emptyOrg);
  };
  const refreshPluginPolicies = async () => {
    try {
      const res = await request<{ plugins: PluginOverview[] }>('plugins.agent_overview');
      const items = res?.plugins || [];
      setPluginItems(items);
      const next: Record<string, PolicyDraft> = {};
      for (const item of items) {
        for (const t of item.targets) {
          next[`${item.pluginId}::${t.target.id}`] = toDraft(t.policy);
        }
      }
      setDrafts(next);
      setPluginMsg('');
    } catch {
      setPluginItems([]);
    }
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
    if (visible) {
      void refreshOrg().catch(() => {});
      void refreshPluginPolicies();
    } else {
      setRoute({ page: 'overview' });
    }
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

  const exposedTotalCount = useMemo(
    () => servers.filter(s => exposedSet.has(s.id)).length,
    [servers, exposedSet],
  );

  const activeTag = tagFilter !== 'all' && tagFilter !== 'untagged' ? sortedTags.find(t => t.id === tagFilter) : undefined;
  const openLabel = activeTag && !query.trim() ? `开放「${activeTag.name}」` : '开放当前筛选';
  const revokeLabel = activeTag && !query.trim() ? `撤销「${activeTag.name}」` : '撤销当前筛选';

  const targetNameByGrant = useMemo(() => {
    const map = new Map<string, string>();
    for (const item of pluginItems) {
      for (const t of item.targets) {
        map.set(`plugin:${item.pluginId}:${t.target.id}`, t.target.name);
      }
    }
    return map;
  }, [pluginItems]);

  const pluginTargetStats = useMemo(() => {
    let total = 0;
    let exposed = 0;
    for (const item of pluginItems) {
      for (const t of item.targets) {
        total += 1;
        const draft = drafts[`${item.pluginId}::${t.target.id}`];
        if (draft ? draft.enabled : t.policy.enabled) {
          exposed += 1;
        }
      }
    }
    return { plugins: pluginItems.length, total, exposed };
  }, [pluginItems, drafts]);

  const updateDraft = (key: string, patch: Partial<PolicyDraft>, fallback: PluginPolicy) => {
    setDrafts(prev => ({ ...prev, [key]: { ...(prev[key] || toDraft(fallback)), ...patch } }));
  };

  const copyText = (key: string, value: string) => {
    void navigator.clipboard?.writeText(value).catch(() => {});
    setCopiedKey(key);
    window.setTimeout(() => {
      setCopiedKey(prev => (prev === key ? null : prev));
    }, 1500);
  };

  const savePolicy = async (pluginId: string, targetId: string, fallback: PluginPolicy, draftOverride?: PolicyDraft) => {
    const key = `${pluginId}::${targetId}`;
    const draft = draftOverride || drafts[key] || toDraft(fallback);
    const deniedRead = draft.deniedReadResources.filter(r => r !== 'secret');
    if (draft.denySecretRead) deniedRead.push('secret');
    setBusy(true);
    setError('');
    setPluginMsg('');
    try {
      const saved = await invoke<PluginPolicy>('gateway_save_plugin_policy', {
        policy: {
          pluginId,
          targetId,
          enabled: draft.enabled,
          accessMode: draft.accessMode,
          allowedScopes: splitList(draft.allowedText),
          deniedScopes: splitList(draft.deniedText),
          deniedReadResources: deniedRead,
          deniedWriteResources: draft.deniedWriteResources,
          enabledTools: draft.enabledTools,
        },
      });
      setDrafts(prev => ({ ...prev, [key]: toDraft(saved) }));
      setPluginMsg(`已保存策略：${targetNameByGrant.get(`plugin:${pluginId}:${targetId}`) || targetId}`);
      await refresh();
    } catch (err) {
      setError(message(err));
    } finally {
      setBusy(false);
    }
  };

  const run = async (command: string, args: Record<string, unknown>) => { setBusy(true); setError(''); try { await invoke(command, args); await refresh(); } catch (error) { setError(message(error)); } finally { setBusy(false); } };
  const restartGateway = async () => {
    if (snapshot.sessions.length > 0 && !window.confirm(`重启会重新绑定本机 Agent 管道，并断开当前 ${snapshot.sessions.length} 个已授权 AI 会话与进行中的作业（不会影响已打开的终端标签页）。确认重启？`)) {
      return;
    }
    setBusy(true);
    setError('');
    try {
      await invoke('gateway_enable', { enabled: false });
      await invoke('gateway_enable', { enabled: true });
    } catch (err) {
      setError(message(err));
    } finally {
      try {
        await refresh();
      } catch (err) {
        setError(prev => prev || message(err));
      }
      setBusy(false);
    }
  };
  const approval = snapshot.approvals[0];
  const approvalTitle = approval?.kind === 'admission'
    ? '允许客户端连接？'
    : approval?.kind === 'high_risk'
      ? '允许执行高危操作？（仅本次生效）'
      : approval?.kind === 'plugin_write'
        ? '允许集群写入？'
        : '允许服务器写入？';

  const resolvedPluginTarget = route.page === 'pluginTarget'
    ? (() => {
        const item = pluginItems.find(p => p.pluginId === route.pluginId);
        const target = item?.targets.find(t => t.target.id === route.targetId);
        return item && target ? { item, target } : null;
      })()
    : null;

  const backTarget: AgentRoute = route.page === 'pluginTarget' ? { page: 'plugins' } : { page: 'overview' };
  const backLabel = route.page === 'pluginTarget' ? '← 返回插件能力边界' : '← 返回 Agent';
  const subpageTitle = route.page === 'servers'
    ? '服务器暴露'
    : route.page === 'plugins'
      ? '插件能力边界'
      : route.page === 'pluginTarget'
        ? (resolvedPluginTarget?.target.target.name || '目标策略配置')
        : route.page === 'activity'
          ? '已授权客户端与审计'
          : route.page === 'setup'
            ? 'MCP / CLI 接入指引'
            : '';

  return <>
    {visible && (
      <section className="tool-panel agent-panel">
        {route.page === 'overview' ? (
          <>
            <div className="dialog-heading">
              <h2>Agent 授权与活动</h2>
              <button type="button" onClick={close}>关闭</button>
            </div>

            <div className="agent-status-card">
              <div className="toolbar agent-status-head">
                <div className="toolbar">
                  <span className={`agent-pill ${snapshot.enabled ? 'is-ok' : 'is-muted'}`}>
                    {snapshot.enabled ? '运行中' : '已停止'}
                  </span>
                  <small className="muted">Windows 本机命名管道 · 凭据仅保留在 Hostwren</small>
                </div>
                <button type="button" disabled={busy || !snapshot.enabled} onClick={() => void restartGateway()}>重启网关</button>
              </div>
              <label className="toolbar">
                <input type="checkbox" disabled={busy} checked={snapshot.enabled} onChange={event => void run('gateway_enable', { enabled: event.target.checked })} />
                启用本机 Agent 网关
              </label>
              <label className="toolbar">
                <input type="checkbox" disabled={busy} checked={snapshot.redactSecrets !== false} onChange={event => { const next = event.target.checked; if (!next && !window.confirm('关闭后，远端输出中的 .env 密码、私钥和 API Token 将以明文返回给外部 AI Agent。确认关闭？')) return; void run('gateway_redact_secrets', { enabled: next }); }} />
                自动脱敏 Agent 返回的敏感凭据
              </label>
              <p className="muted">每个客户端首次连接需批准；仅开放已授权的资源与工具。写权限按客户端会话与目标授予，撤销会停止该会话的作业。</p>
            </div>

            {error && <p className="error" role="alert">{error}</p>}

            <div className="agent-nav-group" role="navigation" aria-label="Agent 配置分区">
              <button type="button" className="agent-nav-row" onClick={() => setRoute({ page: 'servers' })}>
                <span className="agent-nav-meta">
                  <strong>服务器暴露</strong>
                  <small className="muted">按标签或目录筛选并批量开放/撤销 SSH 主机</small>
                </span>
                <span className="agent-nav-badge">已开放 {exposedTotalCount} / {servers.length} 台</span>
                <span className="agent-nav-chevron" aria-hidden="true">›</span>
              </button>
              <button type="button" className="agent-nav-row" onClick={() => setRoute({ page: 'plugins' })}>
                <span className="agent-nav-meta">
                  <strong>插件能力边界</strong>
                  <small className="muted">为每个插件目标独立配置读写模式、作用域与工具</small>
                </span>
                <span className="agent-nav-badge">
                  {pluginTargetStats.plugins === 0
                    ? '暂无 AI 插件'
                    : `${pluginTargetStats.plugins} 个插件 · ${pluginTargetStats.exposed}/${pluginTargetStats.total} 已开放`}
                </span>
                <span className="agent-nav-chevron" aria-hidden="true">›</span>
              </button>
              <button type="button" className="agent-nav-row" onClick={() => setRoute({ page: 'activity' })}>
                <span className="agent-nav-meta">
                  <strong>已授权客户端与审计</strong>
                  <small className="muted">管理活跃会话并查看近期工具调用记录</small>
                </span>
                <span className="agent-nav-badge">{snapshot.sessions.length} 个会话 · {snapshot.audit.length} 条记录</span>
                <span className="agent-nav-chevron" aria-hidden="true">›</span>
              </button>
              <button type="button" className="agent-nav-row" onClick={() => setRoute({ page: 'setup' })}>
                <span className="agent-nav-meta">
                  <strong>MCP / CLI 接入指引</strong>
                  <small className="muted">查看并复制 orbit-cli.exe 认证与 MCP 命令</small>
                </span>
                <span className="agent-nav-badge">orbit-cli.exe</span>
                <span className="agent-nav-chevron" aria-hidden="true">›</span>
              </button>
            </div>
          </>
        ) : (
          <>
            <div className="agent-subpage-header">
              <div className="toolbar">
                <button type="button" className="agent-back-btn" onClick={() => setRoute(backTarget)}>
                  {backLabel}
                </button>
                <h2>{subpageTitle}</h2>
              </div>
              <div className="toolbar">
                {route.page === 'plugins' && (
                  <button type="button" disabled={busy} onClick={() => void refreshPluginPolicies()}>刷新目标</button>
                )}
                <button type="button" onClick={close}>关闭</button>
              </div>
            </div>

            {error && <p className="error" role="alert">{error}</p>}

            {route.page === 'servers' && (
              <fieldset className="agent-subpage-fieldset" disabled={busy}>
                <legend>向 Agent 开放的服务器</legend>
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
                <div className="agent-server-list agent-server-list-full">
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
            )}

            {route.page === 'plugins' && (
              <div className="agent-subpage-body">
                <small className="muted">SSH 借道模式无需在「服务器暴露」中开放通用 SSH 服务器；exec / delete / apply 默认禁用，Secret 默认禁读。</small>
                {pluginMsg && <p className="muted">{pluginMsg}</p>}
                {pluginItems.length === 0 && <p className="muted">暂无已安装的 AI 插件（可在插件设置中安装 com.orbit.k8s）</p>}
                {pluginItems.map(item => (
                  <fieldset key={item.pluginId} disabled={busy}>
                    <legend>{item.pluginName} ({item.pluginId})</legend>
                    {item.targetError && <p className="error">{item.targetError}</p>}
                    {!item.targetError && item.targets.length === 0 && <p className="muted">尚未配置任何{item.aiPolicy?.targetLabel || '目标'}</p>}
                    <div className="plugin-policy-group">
                      {item.targets.map(t => {
                        const key = `${item.pluginId}::${t.target.id}`;
                        const draft = drafts[key] || toDraft(t.policy);
                        const configurableCount = item.tools.filter(tool => !tool.isListTargets).length;
                        return (
                          <div className="agent-plugin-target-row" key={t.target.id}>
                            <button
                              type="button"
                              className="agent-plugin-target-main"
                              onClick={() => setRoute({ page: 'pluginTarget', pluginId: item.pluginId, targetId: t.target.id })}
                            >
                              <strong>{t.target.name}</strong>
                              {t.target.subtitle && <small className="muted">{t.target.subtitle}</small>}
                              <span className="agent-server-badges">
                                <span className={`agent-pill ${draft.enabled ? 'is-ok' : 'is-muted'}`}>{draft.enabled ? '已开放' : '未开放'}</span>
                                <span className={`agent-pill ${draft.accessMode === 'write_with_approval' ? 'is-warn' : 'is-info'}`}>
                                  {draft.accessMode === 'write_with_approval' ? '读写审批' : '仅只读'}
                                </span>
                                <span className="agent-pill is-muted">{draft.enabledTools.length}/{configurableCount} 工具</span>
                              </span>
                            </button>
                            <div className="toolbar">
                              <input
                                type="checkbox"
                                aria-label={`快捷开放 ${t.target.name}`}
                                checked={draft.enabled}
                                onChange={e => {
                                  const nextDraft = { ...draft, enabled: e.target.checked };
                                  updateDraft(key, { enabled: e.target.checked }, t.policy);
                                  void savePolicy(item.pluginId, t.target.id, t.policy, nextDraft);
                                }}
                              />
                              <button
                                type="button"
                                onClick={() => setRoute({ page: 'pluginTarget', pluginId: item.pluginId, targetId: t.target.id })}
                              >
                                配置
                              </button>
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </fieldset>
                ))}
              </div>
            )}

            {route.page === 'pluginTarget' && (
              resolvedPluginTarget ? (() => {
                const { item, target: t } = resolvedPluginTarget;
                const key = `${item.pluginId}::${t.target.id}`;
                const draft = drafts[key] || toDraft(t.policy);
                const showsScopes = item.aiPolicy ? item.aiPolicy.supportsScopeAllowlist !== false : false;
                const showsResourceDenylist = item.aiPolicy ? item.aiPolicy.supportsResourceDenylist !== false : false;
                return (
                  <fieldset className="agent-subpage-fieldset" disabled={busy}>
                    <legend>{item.pluginName} · {t.target.name}</legend>
                    <div className="plugin-policy-card">
                      <div className="toolbar plugin-policy-head">
                        <div><strong>{t.target.name}</strong>{t.target.subtitle && <small className="muted"> · {t.target.subtitle}</small>}</div>
                        <label><input type="checkbox" checked={draft.enabled} onChange={e => updateDraft(key, { enabled: e.target.checked }, t.policy)} />开放给 AI</label>
                      </div>
                      <label className="plugin-policy-field">访问模式
                        <select aria-label={`${t.target.name} 访问模式`} value={draft.accessMode} onChange={e => updateDraft(key, { accessMode: e.target.value }, t.policy)}>
                          <option value="read_only">仅只读</option>
                          <option value="write_with_approval">读写（写会话审批 / 高危逐次审批）</option>
                        </select>
                      </label>
                      {showsScopes && <>
                        <label className="plugin-policy-field">允许的 {item.aiPolicy?.scopeLabel || 'Namespace'}
                          <input aria-label={`${t.target.name} 允许的 ${item.aiPolicy?.scopeLabel || 'Namespace'}`} value={draft.allowedText} onChange={e => updateDraft(key, { allowedText: e.target.value }, t.policy)} placeholder="default, app-*" />
                        </label>
                        <label className="plugin-policy-field">禁止的 {item.aiPolicy?.scopeLabel || 'Namespace'}
                          <input aria-label={`${t.target.name} 禁止的 ${item.aiPolicy?.scopeLabel || 'Namespace'}`} value={draft.deniedText} onChange={e => updateDraft(key, { deniedText: e.target.value }, t.policy)} placeholder="kube-system, kube-node-lease" />
                        </label>
                        {t.target.knownScopes.length > 0 && <div className="tag-filter-bar">{t.target.knownScopes.map(scope => {
                          const selected = splitList(draft.allowedText).includes(scope);
                          return <button type="button" className="tag-chip" key={scope} aria-pressed={selected} onClick={() => {
                            const list = splitList(draft.allowedText);
                            const next = selected ? list.filter(s => s !== scope) : [...list, scope];
                            updateDraft(key, { allowedText: next.join(', ') }, t.policy);
                          }}>{scope}</button>;
                        })}</div>}
                      </>}
                      {showsResourceDenylist && (
                        <label><input type="checkbox" checked={draft.denySecretRead} onChange={e => updateDraft(key, { denySecretRead: e.target.checked }, t.policy)} />禁止读取 Secret</label>
                      )}
                      <div className="plugin-policy-tools">{item.tools.filter(tool => !tool.isListTargets).map(tool => {
                        const checked = draft.enabledTools.includes(tool.mcpName);
                        const badge = tool.mode === 'high_risk' ? '高危·逐次' : (tool.mode === 'write' ? '写审批' : '只读');
                        return <label key={tool.mcpName}><input type="checkbox" checked={checked} onChange={e => {
                          const next = e.target.checked ? [...draft.enabledTools, tool.mcpName] : draft.enabledTools.filter(n => n !== tool.mcpName);
                          updateDraft(key, { enabledTools: Array.from(new Set(next)) }, t.policy);
                        }} />[{badge}] {tool.title} ({tool.mcpName})</label>;
                      })}</div>
                      {pluginMsg && <p className="muted">{pluginMsg}</p>}
                      <div className="toolbar"><button type="button" className="primary" onClick={() => void savePolicy(item.pluginId, t.target.id, t.policy)}>保存策略</button></div>
                    </div>
                  </fieldset>
                );
              })() : (
                <div className="agent-subpage-body">
                  <p className="muted">未找到该插件目标，可能已被移除或尚未加载。</p>
                  <button type="button" onClick={() => setRoute({ page: 'plugins' })}>返回插件能力边界</button>
                </div>
              )
            )}

            {route.page === 'activity' && (
              <div className="agent-subpage-body">
                <fieldset>
                  <legend>已授权客户端</legend>
                  {!snapshot.sessions.length && <p className="muted">暂无已授权客户端</p>}
                  {snapshot.sessions.map(session => (
                    <div className="row" key={session.sessionId}>
                      <span>{session.agentName} · {new Date(session.createdAt * 1000).toLocaleString()} · {session.openJobCount} 个运行作业<br />写权限：{session.writeServers.map(id => targetNameByGrant.get(id) || servers.find(server => server.id === id)?.name || id).join('、') || '无'}</span>
                      <button type="button" disabled={busy} onClick={() => void run('gateway_revoke', { id: session.sessionId })}>撤销授权</button>
                    </div>
                  ))}
                </fieldset>
                <fieldset>
                  <legend>最近审计记录 ({snapshot.audit.length})</legend>
                  {snapshot.audit.length === 0
                    ? <p className="muted">暂无审计记录</p>
                    : snapshot.audit.slice().reverse().map((event, index) => <pre key={index} className="result-output">{JSON.stringify(event, null, 2)}</pre>)}
                </fieldset>
              </div>
            )}

            {route.page === 'setup' && (
              <div className="agent-subpage-body">
                <fieldset>
                  <legend>CLI / MCP 启动命令</legend>
                  <div className="agent-setup-row">
                    <div className="toolbar agent-status-head">
                      <strong>CLI 认证</strong>
                      <button type="button" onClick={() => copyText('cli', 'orbit-cli.exe auth --client Codex')}>{copiedKey === 'cli' ? '已复制' : '复制'}</button>
                    </div>
                    <pre className="result-output">orbit-cli.exe auth --client Codex</pre>
                  </div>
                  <div className="agent-setup-row">
                    <div className="toolbar agent-status-head">
                      <strong>MCP 接入</strong>
                      <button type="button" onClick={() => copyText('mcp', 'orbit-cli.exe mcp --client Codex')}>{copiedKey === 'mcp' ? '已复制' : '复制'}</button>
                    </div>
                    <pre className="result-output">orbit-cli.exe mcp --client Codex</pre>
                  </div>
                </fieldset>
              </div>
            )}
          </>
        )}
      </section>
    )}
    {approval && <ModalScrim className="agent-approval" dismissible={false}><section className="dialog" role="dialog" aria-modal="true" aria-label="Agent 授权请求"><h2>{approvalTitle}</h2><p>客户端声明的名称：<strong>{approval.agentName}</strong></p>{approval.kind === 'admission' ? <p>批准后，此客户端可读取已开放服务器的列表并执行只读命令。写操作仍需单独授权。</p> : <><p>目标：{approval.targetName || servers.find(server => server.id === approval.serverId)?.name || approval.serverId}</p><pre className="result-output">{approval.command}</pre><p>{approval.kind === 'high_risk' ? '该操作属于高危能力，仅允许本次执行一次，不会记住会话免批。' : '批准后，该客户端在当前会话内获得此目标的写权限，可在 Agent 面板随时撤销。'}</p></>}{error && <p className="error">{error}</p>}<div className="dialog-actions"><button disabled={busy} onClick={() => void run('gateway_approve', { id: approval.requestId, approved: false })}>拒绝</button><button disabled={busy} className="primary" onClick={() => void run('gateway_approve', { id: approval.requestId, approved: true })}>{approval.kind === 'high_risk' ? '仅允许本次执行' : '批准'}</button></div></section></ModalScrim>}
  </>;
}
