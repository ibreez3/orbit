import React, { useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { message, request } from './api';
import { AIMarkdown } from './AI';

export type PluginConfigOption = { label: string; value: string };
export type PluginConfigField = {
  key: string;
  label: string;
  type: string;
  default?: unknown;
  placeholder?: string;
  options: PluginConfigOption[];
  required?: boolean;
};
export type PluginSecretField = { key: string; label: string; placeholder?: string; required?: boolean };
export type PluginPanelContribution = { id: string; title: string; icon: string; location: string; scope: string; renderer?: string; entry?: string };
export type PluginInventoryProvider = { id: string; title: string; icon: string; syncIntervalSec: number };

export function isWorkspaceTabPanel(panel?: { location?: string; renderer?: string }): boolean {
  return Boolean(panel && (panel.location === 'workspace_tab' || panel.renderer === 'webview'));
}

export function hasPluginPermission(permissions: string[], required: string): boolean {
  return permissions.some(perm => {
    const trimmed = perm.trim();
    if (trimmed === required) return true;
    const colon = trimmed.indexOf(':');
    return colon >= 0 && trimmed.slice(0, colon).trim() === required;
  });
}

export type InstalledPluginView = {
  id: string;
  path: string;
  enabled: boolean;
  pinned: boolean;
  pinOrder: number;
  config: Record<string, unknown>;
  configuredSecrets: string[];
  loadError?: string;
  manifest: {
    apiVersion: string;
    id: string;
    name: string;
    version: string;
    author: string;
    description: string;
    runtime: { type: string; command?: string; args: string[]; timeoutMs: number; lifecycle?: string };
    configSchema: PluginConfigField[];
    secrets: PluginSecretField[];
    permissions: string[];
    contributes: {
      inventoryProvider?: PluginInventoryProvider;
      panels: PluginPanelContribution[];
      highlights: { id: string; pattern: string; colorHex: string }[];
      snippets: { name: string; command: string; description: string; tags: string[] }[];
    };
  };
};

export type PluginCatalogResponse = {
  pluginsDir: string;
  installed: InstalledPluginView[];
};

export type PluginRegistrySource = {
  name: string;
  url: string;
  builtin: boolean;
};

export type OnlinePluginItem = {
  id: string;
  name: string;
  version: string;
  minOrbitVersion?: string;
  author: string;
  category: string;
  runtimeType: string;
  description: string;
  icon: string;
  homepage?: string;
  permissions: string[];
  downloadUrl: string;
  sha256?: string;
  size: number;
  official: boolean;
  sourceName: string;
  sourceUrl: string;
  installed: boolean;
  installedVersion?: string;
  updateAvailable: boolean;
};

export type PluginRegistryResponse = {
  sources: PluginRegistrySource[];
  plugins: OnlinePluginItem[];
  errors: string[];
  fetchedAt: string;
};

export type ActivePluginPanel = {
  pluginId: string;
  panelId: string;
  title: string;
};

export type ActivePluginWorkspaceTab = {
  pluginId: string;
  panelId: string;
  title: string;
  icon: string;
  entry: string;
  permissions: string[];
  pluginName: string;
};

export function buildPluginEntryUrl(pluginId: string, entry: string, token: string): { url: string; origin: string } {
  const cleanEntry = entry.replace(/^\/+/, '');
  const encodedPlugin = encodeURIComponent(pluginId);
  const encodedToken = encodeURIComponent(token);
  const isTauriCustomScheme = window.location.protocol === 'tauri:' && !/windows/i.test(navigator.userAgent);
  if (isTauriCustomScheme) {
    const origin = `orbit-plugin://${encodedPlugin}`;
    return { origin, url: `${origin}/${cleanEntry}?__orbit_token=${encodedToken}` };
  }
  const proto = window.location.protocol === 'https:' ? 'https:' : 'http:';
  const origin = `${proto}//orbit-plugin.localhost`;
  return { origin, url: `${origin}/${encodedPlugin}/${cleanEntry}?__orbit_token=${encodedToken}` };
}

export function readHostThemePayload(colorScheme: 'light' | 'dark'): Record<string, string> {
  const root = document.querySelector('.app') || document.documentElement;
  const styles = getComputedStyle(root);
  const pick = (name: string, fallback: string) => styles.getPropertyValue(name).trim() || fallback;
  const isDark = colorScheme === 'dark';
  return {
    colorScheme,
    '--orbit-bg': pick('--bg-app', isDark ? '#141416' : '#f5f5f7'),
    '--orbit-surface': pick('--bg-sidebar', isDark ? '#1b1b1e' : '#f6f6f8'),
    '--orbit-card': pick('--bg-card', isDark ? '#242437' : '#f2f3f5'),
    '--orbit-elevated': pick('--bg-elevated', isDark ? '#232327' : '#ffffff'),
    '--orbit-input': pick('--bg-input', isDark ? '#17171a' : '#ffffff'),
    '--orbit-border': pick('--border', isDark ? 'rgba(255,255,255,0.10)' : 'rgba(15,23,42,0.10)'),
    '--orbit-border-strong': pick('--border-strong', isDark ? 'rgba(255,255,255,0.18)' : 'rgba(15,23,42,0.18)'),
    '--orbit-accent': pick('--accent', isDark ? '#0a84ff' : '#007aff'),
    '--orbit-on-accent': pick('--accent-fg', '#ffffff'),
    '--orbit-text': pick('--text', isDark ? '#f3f4f6' : '#1d1d1f'),
    '--orbit-subtext': pick('--text-secondary', isDark ? '#a1a1aa' : '#6e6e73'),
    '--orbit-success': pick('--success', isDark ? '#30d158' : '#1b8f48'),
    '--orbit-warning': pick('--warn', isDark ? '#ff9f0a' : '#c77716'),
    '--orbit-danger': pick('--danger', isDark ? '#ff453a' : '#e5484d'),
  };
}

type PluginActionSpec = {
  id: string;
  label: string;
  style?: string;
  payload?: Record<string, unknown>;
  confirm?: { title: string; message: string };
};

type PluginUIBlock = {
  type: string;
  title?: string;
  message?: string;
  content?: string;
  language?: string;
  code?: string;
  searchable?: boolean;
  items?: { label?: string; value: string; tone?: string; key?: string; mono?: boolean }[];
  actions?: PluginActionSpec[];
  action?: PluginActionSpec;
  columns?: { key: string; title: string }[];
  rows?: { id: string; cells: Record<string, string>; rowActions?: PluginActionSpec[]; selectable?: boolean }[];
  bulkActions?: PluginActionSpec[];
  fields?: {
    key: string;
    label: string;
    type?: string;
    default?: unknown;
    placeholder?: string;
    options?: PluginConfigOption[];
    multiple?: boolean;
    extensions?: string[];
  }[];
  submitAction?: string;
  submitLabel?: string;
};

type PluginPanelDocument = {
  title: string;
  subtitle?: string;
  refreshAction?: string;
  autoRefreshSec?: number;
  blocks: PluginUIBlock[];
};

function defaultString(f: { default?: unknown }): string {
  return typeof f.default === 'boolean' ? String(f.default) : String(f.default ?? '');
}

type PluginRpcOutcome = {
  result: unknown;
  toasts: { level: string; message: string }[];
};

export function PluginSettingsSection({ onCatalogChanged, onSynced, onOpenPanel, onOpenWorkspaceTab }: {
  onCatalogChanged: (catalog: PluginCatalogResponse) => void;
  onSynced: () => void;
  onOpenPanel?: (panel: ActivePluginPanel) => void;
  onOpenWorkspaceTab?: (tab: ActivePluginWorkspaceTab) => void;
}) {
  const [catalog, setCatalog] = useState<PluginCatalogResponse | null>(null);
  const [registry, setRegistry] = useState<PluginRegistryResponse | null>(null);
  const [loadingRegistry, setLoadingRegistry] = useState(false);
  const [marketQuery, setMarketQuery] = useState('');
  const [marketCategory, setMarketCategory] = useState('全部');
  const [customUrl, setCustomUrl] = useState('');
  const [localPath, setLocalPath] = useState('');
  const [sourceName, setSourceName] = useState('');
  const [sourceUrl, setSourceUrl] = useState('');
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [draftConfigs, setDraftConfigs] = useState<Record<string, Record<string, unknown>>>({});
  const [draftSecrets, setDraftSecrets] = useState<Record<string, Record<string, string>>>({});
  const [logs, setLogs] = useState<Record<string, string[]>>({});
  const [status, setStatus] = useState('');
  const [error, setError] = useState('');
  const [busyId, setBusyId] = useState<string | null>(null);

  async function refreshCatalog() {
    try {
      const next = await request<PluginCatalogResponse>('plugins.list');
      setCatalog(next);
      onCatalogChanged(next);
      setError('');
    } catch (err) {
      setError(message(err));
    }
  }

  async function refreshRegistry() {
    setLoadingRegistry(true);
    try {
      const next = await request<PluginRegistryResponse>('plugins.fetch_registry');
      setRegistry(next);
    } catch {
      /* registry optional when offline or mocked */
    } finally {
      setLoadingRegistry(false);
    }
  }

  useEffect(() => {
    void refreshCatalog();
    void refreshRegistry();
  }, []);

  async function installOnline(item: OnlinePluginItem) {
    setBusyId(item.id); setError(''); setStatus('');
    try {
      const next = await request<PluginCatalogResponse>('plugins.install_remote', { url: item.downloadUrl, sha256: item.sha256 || '' });
      setCatalog(next); onCatalogChanged(next);
      void refreshRegistry();
      setStatus(`已安装 ${item.name} v${item.version}`);
    } catch (err) { setError(message(err)); }
    finally { setBusyId(null); }
  }

  async function installFromCustomUrl() {
    const trimmed = customUrl.trim();
    if (!trimmed) return;
    setBusyId('__url__'); setError(''); setStatus('');
    try {
      const next = await request<PluginCatalogResponse>('plugins.install_remote', { url: trimmed });
      setCatalog(next); onCatalogChanged(next);
      setCustomUrl('');
      void refreshRegistry();
      setStatus('自定义插件安装成功');
    } catch (err) { setError(message(err)); }
    finally { setBusyId(null); }
  }

  async function installFromLocalPath() {
    const trimmed = localPath.trim();
    if (!trimmed) return;
    setBusyId('__local__'); setError(''); setStatus('');
    try {
      const next = await request<PluginCatalogResponse>('plugins.install_local', { path: trimmed });
      setCatalog(next); onCatalogChanged(next);
      setLocalPath('');
      void refreshRegistry();
      setStatus('本地自定义插件导入成功');
    } catch (err) { setError(message(err)); }
    finally { setBusyId(null); }
  }

  async function addSource() {
    const trimmed = sourceUrl.trim();
    if (!trimmed) return;
    setBusyId('__source__'); setError(''); setStatus('');
    try {
      await request<PluginRegistrySource[]>('plugins.add_registry', { name: sourceName.trim() || '自定义插件源', url: trimmed });
      setSourceName(''); setSourceUrl('');
      await refreshRegistry();
      setStatus('已添加自定义插件源并同步索引');
    } catch (err) { setError(message(err)); }
    finally { setBusyId(null); }
  }

  async function removeSource(url: string) {
    setError(''); setStatus('');
    try {
      await request<PluginRegistrySource[]>('plugins.remove_registry', { url });
      await refreshRegistry();
      setStatus('已移除自定义插件源');
    } catch (err) { setError(message(err)); }
  }

  const onlineById = Object.fromEntries((registry?.plugins || []).map(p => [p.id, p]));
  const categories = ['全部', ...Array.from(new Set((registry?.plugins || []).map(p => p.category)))];
  const filteredMarket = (registry?.plugins || []).filter(item => {
    const catOk = marketCategory === '全部' || item.category === marketCategory;
    const q = marketQuery.trim().toLowerCase();
    const qOk = !q || item.name.toLowerCase().includes(q) || item.id.toLowerCase().includes(q) || item.description.toLowerCase().includes(q) || item.author.toLowerCase().includes(q);
    return catOk && qOk;
  });

  async function setState(plugin: InstalledPluginView, enabled: boolean, pinned: boolean) {
    setError('');
    try {
      const next = await request<PluginCatalogResponse>('plugins.set_state', { plugin_id: plugin.id, enabled, pinned });
      setCatalog(next); onCatalogChanged(next);
    } catch (err) { setError(message(err)); }
  }

  async function saveConfig(plugin: InstalledPluginView) {
    setBusyId(plugin.id); setError(''); setStatus('');
    try {
      const cfg = draftConfigs[plugin.id] ?? plugin.config ?? {};
      const secs = Object.fromEntries(Object.entries(draftSecrets[plugin.id] || {}).filter(([, v]) => v.length > 0));
      const next = await request<PluginCatalogResponse>('plugins.save_config', { plugin_id: plugin.id, config: cfg, secrets: secs });
      setCatalog(next); onCatalogChanged(next);
      setDraftSecrets(prev => ({ ...prev, [plugin.id]: {} }));
      setStatus(`已保存 ${plugin.manifest.name} 配置与加密凭据`);
    } catch (err) { setError(message(err)); }
    finally { setBusyId(null); }
  }

  async function uninstall(pluginId: string) {
    setError('');
    try {
      const next = await request<PluginCatalogResponse>('plugins.uninstall', { plugin_id: pluginId });
      setCatalog(next); onCatalogChanged(next);
      if (expandedId === pluginId) setExpandedId(null);
      setStatus(`已卸载插件 ${pluginId}`);
    } catch (err) { setError(message(err)); }
  }

  async function syncInventory(pluginId: string) {
    setBusyId(pluginId); setError(''); setStatus('');
    try {
      const res = await request<{ created: number; updated: number; total: number }>('plugins.sync_inventory', { plugin_id: pluginId });
      onSynced();
      setStatus(`资产同步完成：新增 ${res.created} 台，更新 ${res.updated} 台（共 ${res.total} 台）`);
    } catch (err) { setError(message(err)); }
    finally { setBusyId(null); }
  }

  async function toggleExpand(plugin: InstalledPluginView) {
    if (expandedId === plugin.id) { setExpandedId(null); return; }
    setExpandedId(plugin.id);
    setDraftConfigs(prev => ({ ...prev, [plugin.id]: { ...(plugin.config || {}) } }));
    try {
      const lines = await request<string[]>('plugins.logs', { plugin_id: plugin.id });
      setLogs(prev => ({ ...prev, [plugin.id]: lines }));
    } catch { /* ignore */ }
  }

  return (
    <div className="plugin-settings">
      <div className="toolbar">
        <p className="muted" style={{ flex: 1 }}>OPP v1.0 跨平台插件宿主：连接 GitHub 在线插件市场，支持 SHA-256 校验更新、企业私有源及自定义插件导入。</p>
        <button type="button" onClick={() => { void refreshCatalog(); void refreshRegistry(); }}>重新扫描</button>
      </div>
      {status && <p className="plugin-status-ok" role="status">{status}</p>}
      {error && <p className="error" role="alert">{error}</p>}

      <h3>在线插件市场 ({filteredMarket.length})</h3>
      <div className="toolbar" style={{ flexWrap: 'wrap' }}>
        <input aria-label="搜索在线插件" placeholder="搜索在线插件名称、ID 或作者..." value={marketQuery} onChange={e => setMarketQuery(e.target.value)} style={{ flex: 1, minWidth: 180 }} />
        <select aria-label="插件分类" value={marketCategory} onChange={e => setMarketCategory(e.target.value)}>
          {categories.map(c => <option key={c} value={c}>{c}</option>)}
        </select>
        <button type="button" disabled={loadingRegistry} onClick={() => void refreshRegistry()}>{loadingRegistry ? '拉取中...' : '刷新市场'}</button>
      </div>
      {(registry?.errors || []).map((errMsg, idx) => <p className="error" key={idx}>{errMsg}</p>)}
      {filteredMarket.length > 0 ? (
        <div className="plugin-template-grid">
          {filteredMarket.map(item => (
            <div className="plugin-template-card" key={item.id}>
              <div>
                <strong>{item.name}</strong> <small>v{item.version}</small>
                {item.official && <span className="plugin-tag">官方</span>}
                <span className="plugin-tag">{item.category}</span>
              </div>
              <p className="muted">{item.description}</p>
              {item.permissions.length > 0 && (
                <div className="plugin-perms">
                  {item.permissions.map(p => <code key={p}>{p}</code>)}
                </div>
              )}
              <div className="toolbar">
                <small>{item.updateAvailable ? `已装 v${item.installedVersion} → v${item.version}` : item.id}</small>
                <button type="button" className={item.installed && !item.updateAvailable ? '' : 'primary'} disabled={busyId === item.id} onClick={() => void installOnline(item)}>
                  {busyId === item.id ? '处理中...' : (item.updateAvailable ? `更新至 v${item.version}` : (item.installed ? '重装' : '在线安装'))}
                </button>
              </div>
            </div>
          ))}
        </div>
      ) : (!loadingRegistry && registry && (
        <p className="muted">暂无匹配的在线插件，可点击「刷新市场」或在下方通过 GitHub / 本地导入安装。</p>
      ))}

      <h3>自定义插件与市场源</h3>
      <div className="plugin-card">
        <div className="toolbar" style={{ flexWrap: 'wrap' }}>
          <input aria-label="自定义插件 URL" placeholder="输入 GitHub 仓库地址或 .tar.gz / .zip 直链" value={customUrl} onChange={e => setCustomUrl(e.target.value)} style={{ flex: 1, minWidth: 220 }} />
          <button type="button" className="primary" disabled={!customUrl.trim() || busyId === '__url__'} onClick={() => void installFromCustomUrl()}>从 URL 安装</button>
        </div>
        <div className="toolbar" style={{ flexWrap: 'wrap', marginTop: 8 }}>
          <input aria-label="本地插件路径" placeholder="输入本地插件目录或 .tar.gz / .zip 路径" value={localPath} onChange={e => setLocalPath(e.target.value)} style={{ flex: 1, minWidth: 220 }} />
          <button
            type="button"
            onClick={() => {
              void open({ directory: true, multiple: false }).then(picked => {
                if (typeof picked === 'string') setLocalPath(picked);
              }).catch(err => setError(message(err)));
            }}
          >
            选择目录…
          </button>
          <button
            type="button"
            onClick={() => {
              void open({ multiple: false, filters: [{ name: '插件压缩包', extensions: ['zip', 'gz', 'tgz'] }] }).then(picked => {
                if (typeof picked === 'string') setLocalPath(picked);
              }).catch(err => setError(message(err)));
            }}
          >
            选择压缩包…
          </button>
          <button type="button" disabled={!localPath.trim() || busyId === '__local__'} onClick={() => void installFromLocalPath()}>本地导入</button>
        </div>
        <div className="toolbar" style={{ flexWrap: 'wrap', marginTop: 8 }}>
          <input aria-label="插件源名称" placeholder="源名称（如 公司内网源）" value={sourceName} onChange={e => setSourceName(e.target.value)} style={{ width: 160 }} />
          <input aria-label="插件源 URL" placeholder="https://.../registry.json" value={sourceUrl} onChange={e => setSourceUrl(e.target.value)} style={{ flex: 1, minWidth: 200 }} />
          <button type="button" disabled={!sourceUrl.trim() || busyId === '__source__'} onClick={() => void addSource()}>添加源</button>
        </div>
        {(registry?.sources || []).length > 0 && (
          <div style={{ marginTop: 8 }}>
            {(registry?.sources || []).map(src => (
              <div className="toolbar" key={src.url} style={{ justifyContent: 'space-between', marginTop: 4 }}>
                <small><strong>{src.name}</strong> {src.builtin && '(官方默认)'} · <code>{src.url}</code></small>
                {!src.builtin && <button type="button" onClick={() => void removeSource(src.url)}>移除</button>}
              </div>
            ))}
          </div>
        )}
      </div>

      <h3>已安装插件 ({catalog?.installed.length ?? 0})</h3>
      {(catalog?.installed || []).length === 0 && (
        <p className="muted">尚未安装插件。可从上方在线市场一键安装，或导入自定义插件。</p>
      )}
      {(catalog?.installed || []).map(plugin => {
        const expanded = expandedId === plugin.id;
        const firstPanel = plugin.manifest.contributes.panels[0];
        const remote = onlineById[plugin.id];
        return (
          <div className="plugin-card" key={plugin.id}>
            <div className="plugin-card-head">
              <div>
                <strong>{plugin.manifest.name}</strong> <small>v{plugin.manifest.version}</small>
                {remote?.updateAvailable && (
                  <button type="button" className="primary" style={{ marginLeft: 6 }} disabled={busyId === remote.id} onClick={() => void installOnline(remote)}>
                    更新至 v{remote.version}
                  </button>
                )}
                <span className="plugin-tag">{plugin.manifest.runtime.lifecycle === 'daemon' ? '守护进程' : (plugin.manifest.runtime.type === 'process' ? 'JSON-RPC' : 'L1 声明式')}</span>
                {plugin.manifest.contributes.panels.some(isWorkspaceTabPanel) && (
                  <span className="plugin-tag">工作台</span>
                )}
                <p className="muted">{plugin.loadError || plugin.manifest.description}</p>
              </div>
              <div className="toolbar">
                {firstPanel && plugin.enabled && isWorkspaceTabPanel(firstPanel) && onOpenWorkspaceTab && (
                  <button
                    type="button"
                    className="primary"
                    onClick={() => onOpenWorkspaceTab({
                      pluginId: plugin.id,
                      panelId: firstPanel.id,
                      title: firstPanel.title,
                      icon: firstPanel.icon,
                      entry: firstPanel.entry || 'ui/index.html',
                      permissions: plugin.manifest.permissions || [],
                      pluginName: plugin.manifest.name,
                    })}
                  >
                    打开工作台
                  </button>
                )}
                {firstPanel && plugin.enabled && !isWorkspaceTabPanel(firstPanel) && onOpenPanel && (
                  <button type="button" onClick={() => onOpenPanel({ pluginId: plugin.id, panelId: firstPanel.id, title: firstPanel.title })}>打开面板</button>
                )}
                {firstPanel && plugin.enabled && !isWorkspaceTabPanel(firstPanel) && (
                  <button type="button" onClick={() => void setState(plugin, plugin.enabled, !plugin.pinned)}>
                    {plugin.pinned ? '取消固定' : '固定右侧栏'}
                  </button>
                )}
                {plugin.manifest.contributes.inventoryProvider && plugin.enabled && (
                  <button type="button" disabled={busyId === plugin.id} onClick={() => void syncInventory(plugin.id)}>同步资产</button>
                )}
                <button type="button" onClick={() => void toggleExpand(plugin)}>{expanded ? '收起' : '配置与权限'}</button>
                <label className="check">
                  <input type="checkbox" checked={plugin.enabled} onChange={e => void setState(plugin, e.target.checked, e.target.checked ? plugin.pinned : false)} />
                  启用
                </label>
              </div>
            </div>

            {expanded && (
              <div className="plugin-card-detail">
                {plugin.manifest.permissions.length > 0 && (
                  <div className="plugin-perms">
                    <small>已声明权限：</small>
                    {plugin.manifest.permissions.map(p => <code key={p}>{p}</code>)}
                  </div>
                )}
                {(plugin.manifest.contributes.highlights.length > 0 || plugin.manifest.contributes.snippets.length > 0) && (
                  <p className="muted">
                    贡献：{plugin.manifest.contributes.highlights.length} 条高亮规则 · {plugin.manifest.contributes.snippets.length} 条命令片段
                  </p>
                )}
                {plugin.manifest.configSchema.map(field => {
                  const val = (draftConfigs[plugin.id] ?? plugin.config)?.[field.key] ?? field.default ?? '';
                  return (
                    <label key={field.key}>
                      {field.label}
                      {field.type === 'select' ? (
                        <select value={String(val)} onChange={e => setDraftConfigs(prev => ({ ...prev, [plugin.id]: { ...(prev[plugin.id] || plugin.config), [field.key]: e.target.value } }))}>
                          {field.options.map(opt => <option key={opt.value} value={opt.value}>{opt.label}</option>)}
                        </select>
                      ) : field.type === 'boolean' ? (
                        <input type="checkbox" checked={Boolean(val)} onChange={e => setDraftConfigs(prev => ({ ...prev, [plugin.id]: { ...(prev[plugin.id] || plugin.config), [field.key]: e.target.checked } }))} />
                      ) : (
                        <input value={String(val)} placeholder={field.placeholder || ''} onChange={e => setDraftConfigs(prev => ({ ...prev, [plugin.id]: { ...(prev[plugin.id] || plugin.config), [field.key]: field.type === 'number' ? Number(e.target.value) : e.target.value } }))} />
                      )}
                    </label>
                  );
                })}
                {plugin.manifest.secrets.map(secret => {
                  const saved = plugin.configuredSecrets.includes(secret.key);
                  return (
                    <label key={secret.key}>
                      {secret.label} {saved && <small style={{ color: '#1b7f44' }}>（已加密保存，留空不变）</small>}
                      <input
                        type="password"
                        value={draftSecrets[plugin.id]?.[secret.key] || ''}
                        placeholder={secret.placeholder || (saved ? '••••••••' : '请输入')}
                        onChange={e => setDraftSecrets(prev => ({ ...prev, [plugin.id]: { ...(prev[plugin.id] || {}), [secret.key]: e.target.value } }))}
                      />
                    </label>
                  );
                })}
                <div className="toolbar">
                  {(plugin.manifest.configSchema.length > 0 || plugin.manifest.secrets.length > 0) && (
                    <button type="button" className="primary" disabled={busyId === plugin.id} onClick={() => void saveConfig(plugin)}>保存配置</button>
                  )}
                  <button type="button" onClick={() => void uninstall(plugin.id)}>卸载插件</button>
                </div>
                {(logs[plugin.id] || []).length > 0 && (
                  <pre className="ai-step-output">{(logs[plugin.id] || []).slice(-20).join('\n')}</pre>
                )}
              </div>
            )}
          </div>
        );
      })}

      {catalog?.pluginsDir && <p className="muted">插件目录：<code>{catalog.pluginsDir}</code></p>}
    </div>
  );
}

export function PluginDrawerPanel({ activePanel, catalog, sessionContext, close, onInsert, onSynced, onOpenSettings }: {
  activePanel: ActivePluginPanel;
  catalog: PluginCatalogResponse | null;
  sessionContext: { serverId?: string; serverName?: string; host?: string; kind: string };
  close: () => void;
  onInsert: (cmd: string) => void;
  onSynced: () => void;
  onOpenSettings: () => void;
}) {
  const [doc, setDoc] = useState<PluginPanelDocument | null>(null);
  const [docOwnerKey, setDocOwnerKey] = useState<string>('');
  const [loading, setLoading] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const [error, setError] = useState('');
  const [toast, setToast] = useState<{ level: string; message: string } | null>(null);
  const [queries, setQueries] = useState<Record<number, string>>({});
  const [selectedRows, setSelectedRows] = useState<Record<number, string[]>>({});
  const [formState, setFormState] = useState<Record<number, Record<string, string>>>({});
  const panelKey = `${activePanel.pluginId}::${activePanel.panelId}`;
  const requestSeqRef = useRef(0);
  const activeKeyRef = useRef(panelKey);
  const mountedRef = useRef(true);
  activeKeyRef.current = panelKey;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      requestSeqRef.current += 1;
    };
  }, []);

  const plugin = catalog?.installed.find(p => p.id === activePanel.pluginId);
  const visibleDoc = docOwnerKey === panelKey ? doc : null;

  async function loadPanel(target = activePanel) {
    const targetKey = `${target.pluginId}::${target.panelId}`;
    const seq = ++requestSeqRef.current;
    setLoading(true); setError('');
    try {
      const outcome = await request<PluginRpcOutcome>('plugins.call', {
        plugin_id: target.pluginId,
        method: 'panel.render',
        params: { panelId: target.panelId, sessionContext }
      });
      if (!mountedRef.current || requestSeqRef.current !== seq || activeKeyRef.current !== targetKey) return;
      setDoc(outcome.result as PluginPanelDocument);
      setDocOwnerKey(targetKey);
      if (outcome.toasts?.length) setToast(outcome.toasts[outcome.toasts.length - 1]);
    } catch (err) {
      if (!mountedRef.current || requestSeqRef.current !== seq || activeKeyRef.current !== targetKey) return;
      setError(message(err));
    } finally {
      if (mountedRef.current && requestSeqRef.current === seq && activeKeyRef.current === targetKey) {
        setLoading(false);
      }
    }
  }

  useEffect(() => {
    setDoc(null);
    setDocOwnerKey('');
    setToast(null);
    setError('');
    setQueries({});
    setSelectedRows({});
    setFormState({});
    setSyncing(false);
    void loadPanel(activePanel);
  }, [activePanel.pluginId, activePanel.panelId, sessionContext.serverId]);

  useEffect(() => {
    const sec = visibleDoc?.autoRefreshSec ?? 0;
    if (sec < 3 || loading) return;
    const timer = window.setTimeout(() => {
      void loadPanel(activePanel);
    }, sec * 1000);
    return () => window.clearTimeout(timer);
  }, [visibleDoc, loading, panelKey]);

  async function runAction(action: PluginActionSpec, extra?: Record<string, unknown>) {
    if (action.confirm) {
      const countStr = String((extra?.count as number | undefined) ?? '');
      const title = action.confirm.title.replace(/\{\{count\}\}/g, countStr);
      const msg = action.confirm.message.replace(/\{\{count\}\}/g, countStr);
      if (!window.confirm(`${title}\n\n${msg}`)) return;
    }
    const target = activePanel;
    const targetKey = `${target.pluginId}::${target.panelId}`;
    const seq = ++requestSeqRef.current;
    setLoading(true); setError('');
    try {
      const outcome = await request<PluginRpcOutcome>('plugins.call', {
        plugin_id: target.pluginId,
        method: 'panel.action',
        params: {
          panelId: target.panelId,
          actionId: action.id,
          payload: { ...(action.payload || {}), ...(extra || {}) },
          sessionContext
        }
      });
      if (!mountedRef.current || requestSeqRef.current !== seq || activeKeyRef.current !== targetKey) return;
      const res = (outcome.result || {}) as { toast?: { level: string; message: string }; panel?: PluginPanelDocument; insertCommand?: string; openPath?: string };
      if (res.panel) {
        setDoc(res.panel);
        setDocOwnerKey(targetKey);
      }
      if (res.toast) setToast(res.toast);
      else if (outcome.toasts?.length) setToast(outcome.toasts[outcome.toasts.length - 1]);
      if (res.insertCommand) onInsert(res.insertCommand);
      if (res.openPath) void invoke('open_local_path', { path: res.openPath }).catch(err => setError(message(err)));
    } catch (err) {
      if (!mountedRef.current || requestSeqRef.current !== seq || activeKeyRef.current !== targetKey) return;
      setError(message(err));
    } finally {
      if (mountedRef.current && requestSeqRef.current === seq && activeKeyRef.current === targetKey) {
        setLoading(false);
      }
    }
  }

  async function syncInventory() {
    const target = activePanel;
    const targetKey = `${target.pluginId}::${target.panelId}`;
    const seq = requestSeqRef.current;
    setSyncing(true); setError('');
    try {
      const summary = await request<{ created: number; updated: number; total: number }>('plugins.sync_inventory', { plugin_id: target.pluginId });
      if (!mountedRef.current || activeKeyRef.current !== targetKey) return;
      setToast({ level: 'success', message: `同步完成：新增 ${summary.created} 台，更新 ${summary.updated} 台（共 ${summary.total} 台）` });
      onSynced();
      if (requestSeqRef.current === seq) {
        await loadPanel(target);
      }
    } catch (err) {
      if (!mountedRef.current || activeKeyRef.current !== targetKey) return;
      setError(message(err));
    } finally {
      if (mountedRef.current && activeKeyRef.current === targetKey) {
        setSyncing(false);
      }
    }
  }

  return (
    <section className="tool-panel plugin-drawer-panel" aria-label={activePanel.title}>
      <div className="dialog-heading">
        <h2>{visibleDoc?.title || activePanel.title}</h2>
        <div className="toolbar">
          {plugin?.manifest.contributes.inventoryProvider && (
            <button type="button" className="primary" disabled={syncing || loading} onClick={() => void syncInventory()}>
              {syncing ? '同步中...' : '同步资产'}
            </button>
          )}
          <button type="button" disabled={loading} onClick={() => void loadPanel(activePanel)}>刷新</button>
          <button type="button" onClick={onOpenSettings}>插件配置</button>
          <button type="button" onClick={close}>关闭</button>
        </div>
      </div>

      {toast && <div className={`plugin-toast level-${toast.level}`}>{toast.message}</div>}
      {error && <p className="error" role="alert">{error}</p>}
      {loading && !visibleDoc && <p className="muted">正在加载插件视图...</p>}

      {visibleDoc && (
        <div className="plugin-blocks">
          {visibleDoc.blocks.map((block, idx) => {
            if (block.type === 'stats_row') {
              return (
                <div className="plugin-stats-row" key={idx}>
                  {(block.items || []).map((it, sIdx) => (
                    <div className={`plugin-stat tone-${it.tone || 'default'}`} key={sIdx}>
                      <small>{it.label}</small>
                      <strong>{it.value}</strong>
                    </div>
                  ))}
                </div>
              );
            }
            if (block.type === 'action_bar') {
              return (
                <div className="toolbar" style={{ flexWrap: 'wrap' }} key={idx}>
                  {(block.actions || []).map((act, aIdx) => (
                    <button key={`${act.id}-${aIdx}`} type="button" className={act.style === 'primary' ? 'primary' : ''} disabled={loading} onClick={() => void runAction(act)}>
                      {act.label}
                    </button>
                  ))}
                </div>
              );
            }
            if (block.type === 'table') {
              const q = (queries[idx] || '').trim().toLowerCase();
              const allRows = block.rows || [];
              const rows = allRows.filter(r => !q || Object.values(r.cells).some(v => v.toLowerCase().includes(q)));
              const hasActions = allRows.some(r => (r.rowActions || []).length > 0);
              const bulkActions = block.bulkActions || [];
              const hasBulk = bulkActions.length > 0;
              const validIds = new Set(allRows.filter(r => r.selectable !== false).map(r => r.id));
              const selectedSet = new Set((selectedRows[idx] || []).filter(id => validIds.has(id)));
              const selectableFiltered = rows.filter(r => r.selectable !== false).map(r => r.id);
              const allFilteredSelected = selectableFiltered.length > 0 && selectableFiltered.every(id => selectedSet.has(id));
              const orderedSelected = allRows.filter(r => selectedSet.has(r.id)).map(r => r.id);
              return (
                <div className="plugin-table-section" key={idx}>
                  <div className="toolbar">
                    {block.title && <strong>{block.title} ({rows.length})</strong>}
                    {block.searchable && (
                      <input value={queries[idx] || ''} placeholder="筛选..." onChange={e => setQueries(prev => ({ ...prev, [idx]: e.target.value }))} style={{ marginLeft: 'auto', width: 160 }} />
                    )}
                  </div>
                  {hasBulk && orderedSelected.length > 0 && (
                    <div className="toolbar" style={{ flexWrap: 'wrap', marginTop: 6, marginBottom: 6 }}>
                      <strong>已选 {orderedSelected.length} 项</strong>
                      {bulkActions.map((act, bIdx) => (
                        <button
                          key={`${act.id}-${bIdx}`}
                          type="button"
                          className={act.style === 'primary' ? 'primary' : ''}
                          disabled={loading}
                          onClick={() => {
                            setSelectedRows(prev => ({ ...prev, [idx]: [] }));
                            void runAction(act, { ids: orderedSelected, count: orderedSelected.length });
                          }}
                        >
                          {act.label}
                        </button>
                      ))}
                      <button type="button" onClick={() => setSelectedRows(prev => ({ ...prev, [idx]: [] }))}>取消选择</button>
                    </div>
                  )}
                  <div className="md-table-wrap">
                    <table className="md-table">
                      <thead>
                        <tr>
                          {hasBulk && (
                            <th style={{ width: 28 }}>
                              <input
                                type="checkbox"
                                aria-label={`全选 ${block.title || '列表'}`}
                                checked={allFilteredSelected}
                                disabled={selectableFiltered.length === 0}
                                onChange={e => {
                                  const next = new Set(selectedSet);
                                  if (e.target.checked) selectableFiltered.forEach(id => next.add(id));
                                  else selectableFiltered.forEach(id => next.delete(id));
                                  setSelectedRows(prev => ({ ...prev, [idx]: Array.from(next) }));
                                }}
                              />
                            </th>
                          )}
                          {(block.columns || []).map(c => <th key={c.key}>{c.title}</th>)}
                          {hasActions && <th>操作</th>}
                        </tr>
                      </thead>
                      <tbody>
                        {rows.map(row => {
                          const canSelect = row.selectable !== false;
                          const checked = selectedSet.has(row.id);
                          return (
                            <tr key={row.id}>
                              {hasBulk && (
                                <td>
                                  <input
                                    type="checkbox"
                                    aria-label={`选择 ${row.id}`}
                                    disabled={!canSelect}
                                    checked={checked}
                                    onChange={e => {
                                      const next = new Set(selectedSet);
                                      if (e.target.checked) next.add(row.id);
                                      else next.delete(row.id);
                                      setSelectedRows(prev => ({ ...prev, [idx]: Array.from(next) }));
                                    }}
                                  />
                                </td>
                              )}
                              {(block.columns || []).map(c => <td key={c.key} title={row.cells[c.key] ?? ''}>{row.cells[c.key] ?? '-'}</td>)}
                              {hasActions && (
                                <td>
                                  <div className="toolbar" style={{ flexWrap: 'wrap' }}>
                                    {(row.rowActions || []).map((act, aIdx) => (
                                      <button key={`${act.id}-${aIdx}`} type="button" className={act.style === 'primary' ? 'primary' : ''} disabled={loading} onClick={() => void runAction(act)}>
                                        {act.label}
                                      </button>
                                    ))}
                                  </div>
                                </td>
                              )}
                            </tr>
                          );
                        })}
                      </tbody>
                    </table>
                  </div>
                </div>
              );
            }
            if (block.type === 'key_value') {
              return (
                <div className="plugin-kv" key={idx}>
                  {block.title && <strong>{block.title}</strong>}
                  {(block.items || []).map((it, kIdx) => (
                    <div className="plugin-kv-row" key={kIdx}><span>{it.key}</span><code>{it.value}</code></div>
                  ))}
                </div>
              );
            }
            if (block.type === 'code_block') {
              return (
                <div className="ai-code-card" key={idx}>
                  <div className="ai-code-head">
                    <span>{block.title || (block.language || 'TEXT').toUpperCase()}</span>
                    <button type="button" onClick={() => void navigator.clipboard.writeText(block.code || '')}>复制</button>
                  </div>
                  <pre><code>{block.code || ''}</code></pre>
                </div>
              );
            }
            if (block.type === 'markdown') {
              return <AIMarkdown key={idx} text={block.content || ''} canRun={false} onInsert={onInsert} />;
            }
            if (block.type === 'form') {
              const fields = block.fields || [];
              return (
                <form className="stack" key={idx} onSubmit={e => {
                  e.preventDefault();
                  if (!block.submitAction) return;
                  const payload: Record<string, string> = {};
                  for (const f of fields) {
                    payload[f.key] = formState[idx]?.[f.key] ?? defaultString(f);
                  }
                  void runAction({ id: block.submitAction, label: block.submitLabel || '提交' }, payload);
                }}>
                  {block.title && <strong>{block.title}</strong>}
                  {fields.map(f => {
                    const val = formState[idx]?.[f.key] ?? defaultString(f);
                    const update = (next: string) => setFormState(prev => ({ ...prev, [idx]: { ...(prev[idx] || {}), [f.key]: next } }));
                    const ftype = (f.type || 'text').toLowerCase();
                    if (ftype === 'select') {
                      return (
                        <label key={f.key}>
                          {f.label}
                          <select aria-label={f.label} value={val} onChange={e => update(e.target.value)}>
                            {(f.options || []).map(opt => <option key={opt.value} value={opt.value}>{opt.label}</option>)}
                          </select>
                        </label>
                      );
                    }
                    if (ftype === 'boolean') {
                      const checked = val.toLowerCase() === 'true' || val === '1';
                      return (
                        <label className="check" key={f.key}>
                          <input type="checkbox" aria-label={f.label} checked={checked} onChange={e => update(e.target.checked ? 'true' : 'false')} />
                          {f.label}
                        </label>
                      );
                    }
                    if (ftype === 'textarea') {
                      return (
                        <label key={f.key}>
                          {f.label}
                          <textarea aria-label={f.label} rows={4} value={val} placeholder={f.placeholder || ''} onChange={e => update(e.target.value)} />
                        </label>
                      );
                    }
                    if (ftype === 'file') {
                      return (
                        <label key={f.key}>
                          {f.label}
                          <div className="toolbar">
                            <input readOnly aria-label={f.label} value={val.split('\n').filter(Boolean).join('；')} placeholder={f.placeholder || '未选择文件'} style={{ flex: 1 }} />
                            <button
                              type="button"
                              onClick={() => {
                                void open({
                                  multiple: Boolean(f.multiple),
                                  filters: f.extensions && f.extensions.length > 0 ? [{ name: f.label, extensions: f.extensions }] : undefined,
                                }).then(picked => {
                                  if (Array.isArray(picked)) update(picked.join('\n'));
                                  else if (typeof picked === 'string') update(picked);
                                }).catch(err => setError(message(err)));
                              }}
                            >
                              选择…
                            </button>
                            {val && <button type="button" onClick={() => update('')}>清除</button>}
                          </div>
                        </label>
                      );
                    }
                    return (
                      <label key={f.key}>
                        {f.label}
                        <input
                          type={ftype === 'number' ? 'number' : 'text'}
                          aria-label={f.label}
                          value={val}
                          placeholder={f.placeholder || ''}
                          onChange={e => update(e.target.value)}
                        />
                      </label>
                    );
                  })}
                  <button className="primary">{block.submitLabel || '提交'}</button>
                </form>
              );
            }
            if (block.type === 'empty_state') {
              return (
                <div className="plugin-empty" key={idx}>
                  <strong>{block.title}</strong>
                  <p className="muted">{block.message}</p>
                  {block.action && <button type="button" className="primary" onClick={() => void runAction(block.action!)}>{block.action.label}</button>}
                </div>
              );
            }
            return null;
          })}
        </div>
      )}
    </section>
  );
}

export function PluginWorkspaceTab({
  tab,
  visible,
  colorScheme,
  themeKey,
}: {
  tab: ActivePluginWorkspaceTab;
  visible: boolean;
  colorScheme: 'light' | 'dark';
  themeKey: string;
}) {
  const iframeRef = useRef<HTMLIFrameElement | null>(null);
  const token = useMemo(() => crypto.randomUUID(), [tab.pluginId, tab.panelId]);
  const { url, origin } = useMemo(
    () => buildPluginEntryUrl(tab.pluginId, tab.entry, token),
    [tab.pluginId, tab.entry, token],
  );

  const postToPlugin = (payload: Record<string, unknown>) => {
    const target = iframeRef.current?.contentWindow;
    if (!target) return;
    target.postMessage({ __orbitBridge: true, token, ...payload }, origin);
  };

  const pushTheme = () => {
    postToPlugin({ kind: 'theme', theme: readHostThemePayload(colorScheme) });
  };

  useEffect(() => {
    pushTheme();
  }, [colorScheme, themeKey]);

  useEffect(() => {
    const onMessage = (event: MessageEvent) => {
      const frameWin = iframeRef.current?.contentWindow;
      if (!frameWin || event.source !== frameWin || event.origin !== origin) return;
      const data = event.data as Record<string, unknown> | null;
      if (!data || data.__orbitBridge !== true || data.token !== token) return;
      const kind = String(data.kind || '');
      if (kind === 'ready') {
        pushTheme();
        return;
      }
      if (kind === 'open_external') {
        const targetUrl = String(data.url || '');
        if (/^https?:\/\//i.test(targetUrl)) {
          void invoke('open_external_url', { url: targetUrl }).catch(() => {});
        }
        return;
      }
      const id = typeof data.id === 'string' ? data.id : '';
      if (!id) return;
      if (kind === 'clipboard_write') {
        if (!hasPluginPermission(tab.permissions, 'clipboard.write')) {
          postToPlugin({ kind: 'resolve', id, ok: false, payload: `插件 ${tab.pluginId} 未声明 clipboard.write 权限` });
          return;
        }
        const text = String(data.text || '');
        void navigator.clipboard.writeText(text).then(
          () => postToPlugin({ kind: 'resolve', id, ok: true, payload: true }),
          err => postToPlugin({ kind: 'resolve', id, ok: false, payload: message(err) }),
        );
        return;
      }
      if (kind === 'clipboard_read') {
        if (!hasPluginPermission(tab.permissions, 'clipboard.read')) {
          postToPlugin({ kind: 'resolve', id, ok: false, payload: `插件 ${tab.pluginId} 未声明 clipboard.read 权限` });
          return;
        }
        void navigator.clipboard.readText().then(
          text => postToPlugin({ kind: 'resolve', id, ok: true, payload: text }),
          err => postToPlugin({ kind: 'resolve', id, ok: false, payload: message(err) }),
        );
        return;
      }
      if (kind === 'rpc') {
        const method = String(data.method || '');
        const params = (data.params && typeof data.params === 'object') ? data.params : {};
        void request<PluginRpcOutcome>('plugins.call', {
          plugin_id: tab.pluginId,
          method,
          params,
        }).then(
          outcome => postToPlugin({ kind: 'resolve', id, ok: true, payload: outcome.result }),
          err => postToPlugin({ kind: 'resolve', id, ok: false, payload: message(err) }),
        );
      }
    };
    window.addEventListener('message', onMessage);
    return () => window.removeEventListener('message', onMessage);
  }, [tab.pluginId, tab.permissions, origin, token, colorScheme, themeKey]);

  return (
    <section
      className={`plugin-workspace-tab ${visible ? 'active' : ''}`}
      hidden={!visible}
      aria-label={tab.title}
    >
      <iframe
        ref={iframeRef}
        className="plugin-workspace-frame"
        title={tab.title}
        src={url}
        sandbox="allow-scripts allow-same-origin allow-forms allow-downloads"
        onLoad={pushTheme}
      />
    </section>
  );
}
