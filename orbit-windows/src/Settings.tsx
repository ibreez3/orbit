import { useEffect, useState } from 'react';
import { getVersion } from '@tauri-apps/api/app';
import { invoke } from '@tauri-apps/api/core';
import { open, save as saveFile } from '@tauri-apps/plugin-dialog';
import { request } from './api';
import { chord, keyActions } from './keyboard';
import { Icon } from './WorkspaceChrome';
import { ModalScrim } from './ModalScrim';
import { ActivePluginPanel, ActivePluginWorkspaceTab, PluginCatalogResponse, PluginSettingsSection } from './Plugins';
import type { ITheme } from '@xterm/xterm';

export type KeywordRule = { id?: string; text: string; color: string; enabled: boolean };

export type PluginHighlightView = {
  id: string;
  pluginId: string;
  pluginName: string;
  text: string;
  color: string;
  enabled: boolean;
};

export const KEYWORD_PRESET_COLORS = [
  '#ff4444', '#ff0044', '#ff9f0a', '#ffd60a',
  '#32d74b', '#22d3ee', '#38bdf8', '#a78bfa',
];

export function validateKeywordPattern(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return '请输入关键词或正则表达式';
  let regex: RegExp;
  try {
    regex = new RegExp(trimmed, 'i');
  } catch {
    return '正则表达式语法无效';
  }
  if (regex.test('')) {
    return '正则表达式不能匹配空字符串（例如多余的 | 或 .*）';
  }
  return null;
}

export function collectPluginHighlights(
  catalog: PluginCatalogResponse | null,
  disabledIds: string[] = [],
): PluginHighlightView[] {
  const disabledSet = new Set(disabledIds);
  const out: PluginHighlightView[] = [];
  for (const plugin of catalog?.installed || []) {
    if (!plugin.enabled || plugin.loadError) continue;
    for (const rule of plugin.manifest.contributes.highlights || []) {
      const id = `plugin:${plugin.id}:${rule.id}`;
      out.push({
        id,
        pluginId: plugin.id,
        pluginName: plugin.manifest.name,
        text: rule.pattern,
        color: rule.colorHex || '#ffaa00',
        enabled: !disabledSet.has(id),
      });
    }
  }
  return out;
}

export type Settings = {
  autoUpdate: boolean;
  theme: string;
  fontFamily: string;
  fontSize: number;
  fontLigatures: boolean;
  scrollback: number;
  cursorBlink: boolean;
  timeout: number;
  keepalive: number;
  customTheme: string;
  cursorStyle: 'block' | 'bar' | 'underline';
  selectToCopy: boolean;
  confirmCloseTab: boolean;
  reconnect: boolean;
  reconnectInterval: number;
  monitorInterval: number;
  monitorHistory: number;
  diskThreshold: number;
  dbLimit: number;
  dbTimeout: number;
  dbReadOnly: boolean;
  dbAutoLimit: boolean;
  bindings: Record<string, string>;
  keywords: KeywordRule[];
  seededKeywordIds?: string[];
  disabledPluginKeywordIds?: string[];
  backgroundImage?: string;
  backgroundDimming?: number;
  backgroundBlurRadius?: number;
};

const LEGACY_KEYWORD_IDS = ['err', 'warn', 'fail', 'success', 'fatal'];

export const defaultKeywords: KeywordRule[] = [
  { id: 'err', text: 'ERROR', color: '#ff4444', enabled: true },
  { id: 'warn', text: 'WARN(ING)?', color: '#ffaa00', enabled: true },
  { id: 'fail', text: 'fail(ed|ure)?', color: '#ff6644', enabled: true },
  { id: 'success', text: 'success(ful(ly)?)?', color: '#44dd44', enabled: true },
  { id: 'fatal', text: 'FATAL|panic', color: '#ff0044', enabled: true },
  { id: 'critical', text: '\\b(CRITICAL|EMERG|ALERT)\\b', color: '#ff0044', enabled: true },
  { id: 'exception', text: 'Exception\\b|\\bTraceback\\b', color: '#ff5555', enabled: true },
  { id: 'denied', text: '\\b(denied|refused|unauthorized|forbidden)\\b', color: '#ff6b6b', enabled: true },
  { id: 'timeout', text: '\\b(timeout|timed out|unreachable)\\b', color: '#ff9f0a', enabled: true },
  { id: 'notfound', text: '\\b(not found|no such file)\\b', color: '#ff9f0a', enabled: true },
  { id: 'info', text: '\\bINFO\\b', color: '#38bdf8', enabled: true },
  { id: 'debug', text: '\\b(DEBUG|TRACE)\\b', color: '#a78bfa', enabled: true },
  { id: 'ok', text: '\\b(OK|PASSED|CONNECTED|ONLINE)\\b', color: '#32d74b', enabled: true },
  { id: 'ipv4', text: '\\b(?:\\d{1,3}\\.){3}\\d{1,3}\\b', color: '#22d3ee', enabled: true },
];

const defaultKeywordIds = new Set(defaultKeywords.map(rule => rule.id!));
const defaultKeywordPatterns = new Set(defaultKeywords.map(rule => rule.text.toLowerCase()));

export const defaults: Settings = {
  autoUpdate: true,
  theme: 'catppuccin-mocha',
  fontFamily: "'Maple Mono', 'Maple Mono Normal', 'Cascadia Mono', Consolas, monospace",
  fontSize: 14,
  fontLigatures: true,
  scrollback: 10000,
  cursorBlink: true,
  timeout: 15,
  keepalive: 30,
  customTheme: '',
  cursorStyle: 'bar',
  selectToCopy: true,
  confirmCloseTab: true,
  reconnect: true,
  reconnectInterval: 3,
  monitorInterval: 3,
  monitorHistory: 60,
  diskThreshold: 80,
  dbLimit: 200,
  dbTimeout: 30,
  dbReadOnly: true,
  dbAutoLimit: true,
  bindings: {},
  keywords: defaultKeywords,
  seededKeywordIds: defaultKeywords.map(rule => rule.id!),
  disabledPluginKeywordIds: [],
  backgroundImage: '',
  backgroundDimming: 0.78,
  backgroundBlurRadius: 6,
};

const themes = import.meta.glob('../../orbit-app/Orbit/Themes/*.orbit-theme', { eager: true, query: '?raw', import: 'default' }) as Record<string, string>;
export const themeNames = Object.keys(themes).map(path => path.split('/').pop()!.replace('.orbit-theme', '')).sort();

export function convertExternalThemeToOrbit(content: string, fileName: string): string {
  if (content.includes('[palette]')) return content;
  const baseName = fileName.replace(/\.[^.]+$/, '') || 'Custom';
  if (fileName.toLowerCase().endsWith('.itermcolors') || content.includes('<plist')) {
    const parser = new DOMParser();
    const doc = parser.parseFromString(content, 'application/xml');
    const rootDict = doc.querySelector('plist > dict');
    if (!rootDict) throw new Error('无效的 .itermcolors 文件');
    const colors: Record<string, string> = {};
    const children = Array.from(rootDict.children);
    for (let i = 0; i < children.length - 1; i += 2) {
      if (children[i].tagName !== 'key' || children[i + 1].tagName !== 'dict') continue;
      const key = children[i].textContent?.trim() || '';
      const dictKids = Array.from(children[i + 1].children);
      let r = 0, g = 0, b = 0;
      for (let j = 0; j < dictKids.length - 1; j += 2) {
        const ck = dictKids[j].textContent?.trim();
        const cv = Number(dictKids[j + 1].textContent?.trim() || '0');
        if (ck === 'Red Component') r = Math.round(Math.min(1, Math.max(0, cv)) * 255);
        if (ck === 'Green Component') g = Math.round(Math.min(1, Math.max(0, cv)) * 255);
        if (ck === 'Blue Component') b = Math.round(Math.min(1, Math.max(0, cv)) * 255);
      }
      const hex = `#${[r, g, b].map(v => v.toString(16).padStart(2, '0')).join('')}`;
      if (key === 'Background Color') colors['background'] = hex;
      else if (key === 'Foreground Color') colors['foreground'] = hex;
      else if (key === 'Cursor Color') colors['cursor'] = hex;
      else {
        const m = /^Ansi (\d+) Color$/.exec(key);
        if (m) colors[`ansi-${m[1]}`] = hex;
      }
    }
    if (!colors['background'] && !colors['foreground']) throw new Error('未在 .itermcolors 中找到颜色定义');
    const lines = [`name = ${baseName}`, '', '[palette]'];
    if (colors['background']) lines.push(`background = ${colors['background']}`);
    if (colors['foreground']) lines.push(`foreground = ${colors['foreground']}`);
    for (let i = 0; i < 16; i++) if (colors[`ansi-${i}`]) lines.push(`ansi-${i} = ${colors[`ansi-${i}`]}`);
    if (colors['cursor']) lines.push('', '[cursor]', `color = ${colors['cursor']}`);
    return lines.join('\n');
  }
  const palette: Record<string, string> = {};
  let cursor = '';
  for (const rawLine of content.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#')) continue;
    const eq = line.indexOf('=');
    if (eq < 0) continue;
    const key = line.slice(0, eq).trim();
    const val = line.slice(eq + 1).trim();
    if (key === 'background' || key === 'foreground') palette[key] = val.startsWith('#') ? val : `#${val}`;
    else if (key === 'cursor-color') cursor = val.startsWith('#') ? val : `#${val}`;
    else if (key === 'palette') {
      const m = /^(\d+)\s*=\s*(#?[\da-fA-F]{6})$/.exec(val);
      if (m) palette[`ansi-${m[1]}`] = m[2].startsWith('#') ? m[2] : `#${m[2]}`;
    }
  }
  if (!palette.background && !palette.foreground) throw new Error('不支持的主题格式（支持 .orbit-theme / Ghostty / .itermcolors）');
  const lines = [`name = ${baseName}`, '', '[palette]'];
  if (palette.background) lines.push(`background = ${palette.background}`);
  if (palette.foreground) lines.push(`foreground = ${palette.foreground}`);
  for (let i = 0; i < 16; i++) if (palette[`ansi-${i}`]) lines.push(`ansi-${i} = ${palette[`ansi-${i}`]}`);
  if (cursor) lines.push('', '[cursor]', `color = ${cursor}`);
  return lines.join('\n');
}

export type CatppuccinThemeMeta = {
  id: 'catppuccin-latte' | 'catppuccin-frappe' | 'catppuccin-macchiato' | 'catppuccin-mocha';
  name: string;
  badge: string;
  mantle: string;
  base: string;
  accent: string;
  onAccent: string;
  text: string;
  cursorAccent: string;
  selectionBackground: string;
};

export const CATPPUCCIN_THEMES: CatppuccinThemeMeta[] = [
  { id: 'catppuccin-latte', name: 'Catppuccin Latte', badge: '浅色', mantle: '#e6e9ef', base: '#eff1f5', accent: '#8839ef', onAccent: '#eff1f5', text: '#4c4f69', cursorAccent: '#eff1f5', selectionBackground: '#acb0be80' },
  { id: 'catppuccin-frappe', name: 'Catppuccin Frappé', badge: '深色', mantle: '#292c3c', base: '#303446', accent: '#ca9ee6', onAccent: '#232634', text: '#c6d0f5', cursorAccent: '#303446', selectionBackground: '#62688080' },
  { id: 'catppuccin-macchiato', name: 'Catppuccin Macchiato', badge: '深色', mantle: '#1e2030', base: '#24273a', accent: '#c6a0f6', onAccent: '#181926', text: '#cad3f5', cursorAccent: '#24273a', selectionBackground: '#5b607880' },
  { id: 'catppuccin-mocha', name: 'Catppuccin Mocha', badge: '深色', mantle: '#181825', base: '#1e1e2e', accent: '#cba6f7', onAccent: '#11111b', text: '#cdd6f4', cursorAccent: '#1e1e2e', selectionBackground: '#585b7080' },
];

const catppuccinIds = new Set<string>(CATPPUCCIN_THEMES.map(item => item.id));

export function uiThemePreset(settings: Settings): CatppuccinThemeMeta['id'] | undefined {
  const normalized = settings.theme.trim().toLowerCase().replace(/[-_]/g, '');
  return CATPPUCCIN_THEMES.find(item => item.id.replace(/-/g, '') === normalized)?.id;
}

export function terminalTheme(settings: Settings): ITheme {
  const source = settings.theme === 'custom' ? settings.customTheme : Object.entries(themes).find(([path]) => path.endsWith(`/${settings.theme}.orbit-theme`))?.[1] || '';
  const values: Record<string, string> = {}; let section = '';
  for (const line of source.split(/\r?\n/)) {
    const header = /^\s*\[([^\]]+)\]/.exec(line); if (header) { section = header[1]; continue; }
    const field = /^\s*([^=#]+)\s*=\s*(#[\da-fA-F]{6})\s*$/.exec(line);
    if (field) values[`${section}.${field[1].trim()}`] = field[2];
  }
  const theme: ITheme = { background: values['palette.background'] || '#14181e', foreground: values['palette.foreground'] || '#dce2eb', cursor: values['cursor.color'] || '#c8d7b2' };
  const preset = uiThemePreset(settings);
  if (preset) {
    const meta = CATPPUCCIN_THEMES.find(item => item.id === preset);
    if (meta) {
      theme.cursorAccent = meta.cursorAccent;
      theme.selectionBackground = meta.selectionBackground;
    }
  }
  const keys = ['black', 'red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white', 'brightBlack', 'brightRed', 'brightGreen', 'brightYellow', 'brightBlue', 'brightMagenta', 'brightCyan', 'brightWhite'] as const;
  keys.forEach((key, index) => { if (values[`palette.ansi-${index}`]) theme[key] = values[`palette.ansi-${index}`]; });
  return theme;
}

export function uiColorScheme(settings: Settings): 'light' | 'dark' {
  const bg = terminalTheme(settings).background || '#1c1c1e';
  const m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(bg.trim());
  if (!m) return 'dark';
  const r = parseInt(m[1], 16) / 255;
  const g = parseInt(m[2], 16) / 255;
  const b = parseInt(m[3], 16) / 255;
  const luminance = 0.299 * r + 0.587 * g + 0.114 * b;
  return luminance > 0.5 ? 'light' : 'dark';
}

export function readSettings(): Settings {
  try {
    const saved = JSON.parse(localStorage.getItem('orbit-settings') || '{}');
    if (saved.fontFamily === 'Cascadia Mono, Consolas, monospace') delete saved.fontFamily;
    const merged: Settings = { ...defaults, ...saved };
    if (Array.isArray(saved.keywords)) {
      const savedKeywords = (saved.keywords as KeywordRule[]).map(rule => {
        if (rule.id) return rule;
        const matchedDefault = defaultKeywords.find(d => d.text.toLowerCase() === (rule.text || '').toLowerCase());
        return matchedDefault ? { ...rule, id: matchedDefault.id } : rule;
      });
      const hasSeededIds = Array.isArray(saved.seededKeywordIds);
      const knownSeeded = new Set<string>(hasSeededIds ? saved.seededKeywordIds : LEGACY_KEYWORD_IDS);
      const existingIds = new Set(savedKeywords.map(rule => rule.id).filter(Boolean) as string[]);
      const existingPatterns = new Set(savedKeywords.map(rule => (rule.text || '').toLowerCase()));
      const missingDefaults = defaultKeywords.filter(
        rule => !knownSeeded.has(rule.id!)
          && !existingIds.has(rule.id!)
          && !existingPatterns.has(rule.text.toLowerCase()),
      );
      defaultKeywords.forEach(rule => knownSeeded.add(rule.id!));
      merged.keywords = missingDefaults.length > 0 ? [...savedKeywords, ...missingDefaults] : savedKeywords;
      merged.seededKeywordIds = Array.from(knownSeeded);
      if (!hasSeededIds || missingDefaults.length > 0) {
        localStorage.setItem('orbit-settings', JSON.stringify({ ...saved, keywords: merged.keywords, seededKeywordIds: merged.seededKeywordIds }));
      }
    }
    return merged;
  } catch {
    return defaults;
  }
}

export function SettingsDialog({ settings, save, close, imported, openPanel, checkUpdates, onPluginsChanged, onOpenPluginPanel, onOpenWorkspaceTab, onOpenImport, initialCategory, pluginCatalog }: { settings: Settings; checkUpdates: () => void; imported: () => void; save: (settings: Settings) => void; close: () => void; openPanel: (panel: 'ai' | 'agent' | 'forwards') => void; onPluginsChanged?: (catalog: PluginCatalogResponse) => void; onOpenPluginPanel?: (panel: ActivePluginPanel) => void; onOpenWorkspaceTab?: (tab: ActivePluginWorkspaceTab) => void; onOpenImport?: (source: 'xshell' | 'ssh_config') => void; initialCategory?: string; pluginCatalog?: PluginCatalogResponse | null }) {
  const [category, setCategory] = useState(initialCategory || '外观');
  const [localCatalog, setLocalCatalog] = useState<PluginCatalogResponse | null>(pluginCatalog ?? null);
  useEffect(() => { if (initialCategory) setCategory(initialCategory); }, [initialCategory]);
  useEffect(() => { if (pluginCatalog) setLocalCatalog(pluginCatalog); }, [pluginCatalog]);
  const [version, setVersion] = useState('');
  useEffect(() => { void getVersion().then(setVersion).catch(() => {}); }, []);
  const [draft, setDraft] = useState(settings); const [error, setError] = useState('');
  const [includeSecrets, setIncludeSecrets] = useState(false); const [overwrite, setOverwrite] = useState(false); const [busy, setBusy] = useState(false); const [status, setStatus] = useState('');
  type SshCand = { candidateKey: string; alias: string; host: string; port: number; username: string; authType: string; proxyJumpDisplay?: string; status: 'new' | 'conflict_existing' | 'unsupported'; defaultSelected: boolean; warnings: string[] };
  type SshPreview = { sourcePath: string; candidates: SshCand[]; warnings: string[] };
  const [sshPreview, setSshPreview] = useState<SshPreview | null>(null);
  const [sshSelected, setSshSelected] = useState<Record<string, boolean>>({});
  const [sshConflict, setSshConflict] = useState<Record<string, 'skip' | 'import_as_copy' | 'update_non_secret_fields'>>({});
  const [bakPass, setBakPass] = useState('');
  const [syncProvider, setSyncProvider] = useState<'webdav' | 's3'>('webdav');
  const [syncUrl, setSyncUrl] = useState(''); const [syncRemotePath, setSyncRemotePath] = useState('sync-vault.orbsync');
  const [syncUser, setSyncUser] = useState(''); const [syncSecret, setSyncSecret] = useState('');
  const [syncAccessKey, setSyncAccessKey] = useState(''); const [syncRegion, setSyncRegion] = useState('us-east-1');
  const [syncBucket, setSyncBucket] = useState(''); const [syncPass, setSyncPass] = useState('');
  const [syncInsecureHttp, setSyncInsecureHttp] = useState(false);
  async function encryptedBackup(exporting: boolean) {
    setError(''); setStatus('');
    if (!bakPass) { setError('请先输入加密备份口令'); return; }
    try {
      const path = exporting ? await saveFile({ defaultPath: 'hostwren-vault.hostwrenbak', filters: [{ name: 'Hostwren 加密备份', extensions: ['hostwrenbak'] }] }) : await open({ multiple: false, filters: [{ name: 'Hostwren 加密备份', extensions: ['hostwrenbak'] }] });
      if (typeof path !== 'string') return;
      setBusy(true);
      if (exporting) {
        const res = await request<{ exportedCount: number }>('sync.export_backup', { path, passphrase: bakPass });
        setStatus(`已导出加密备份（共 ${res.exportedCount} 项资产）`);
      } else {
        const rep = await request<{ appliedUpserts: number; appliedDeletes: number }>('sync.import_backup', { path, passphrase: bakPass });
        imported();
        setStatus(`加密备份恢复完成：更新 ${rep.appliedUpserts} 项，删除 ${rep.appliedDeletes} 项`);
      }
    } catch (e) { setError(String(e)); } finally { setBusy(false); }
  }
  async function runRemoteSync() {
    setError(''); setStatus(''); setBusy(true);
    try {
      const config = { provider: syncProvider, endpointUrl: syncUrl, remotePath: syncRemotePath, username: syncUser, passwordOrSecret: syncSecret, accessKey: syncAccessKey, region: syncRegion, bucket: syncBucket, allowInsecureHttp: syncInsecureHttp };
      const res = await invoke<{ report: { appliedUpserts: number; appliedDeletes: number }; pushed: boolean }>('sync_remote', { config, passphrase: syncPass });
      imported();
      setStatus(`同步完成：更新 ${res.report.appliedUpserts} 项，删除 ${res.report.appliedDeletes} 项，${res.pushed ? '已推送本地变更' : '远端已是最新'}`);
    } catch (e) { setError(String(e)); } finally { setBusy(false); }
  }
  async function previewSshConfig(custom?: string) {
    setError(''); setStatus(''); setBusy(true);
    try {
      const res = await request<SshPreview>('ssh_config.preview', custom ? { path: custom } : {});
      setSshPreview(res);
      const sel: Record<string, boolean> = {}; const act: Record<string, 'skip' | 'import_as_copy' | 'update_non_secret_fields'> = {};
      for (const c of res.candidates) { sel[c.candidateKey] = c.defaultSelected; act[c.candidateKey] = 'skip'; }
      setSshSelected(sel); setSshConflict(act);
    } catch (e) { setError(String(e)); } finally { setBusy(false); }
  }
  async function applySshConfig() {
    if (!sshPreview) return;
    setError(''); setStatus(''); setBusy(true);
    try {
      const selections = sshPreview.candidates.map(c => ({ candidateKey: c.candidateKey, selected: !!sshSelected[c.candidateKey], conflictAction: sshConflict[c.candidateKey] || 'skip' }));
      const res = await request<{ importedCount: number; updatedCount: number; skippedCount: number }>('ssh_config.apply', { input: { sourcePath: sshPreview.sourcePath, selections, createFolderName: 'SSH Config 导入', tagName: 'ssh-config' } });
      imported();
      setStatus(`SSH Config 导入完成：新增 ${res.importedCount} 台，更新 ${res.updatedCount} 台，跳过 ${res.skippedCount} 台`);
      await previewSshConfig(sshPreview.sourcePath);
    } catch (e) { setError(String(e)); } finally { setBusy(false); }
  }
  async function configuration(exporting: boolean) {
    setError(''); setStatus('');
    if (exporting && includeSecrets && !window.confirm('导出文件将包含明文密码和私钥，确认导出？')) return;
    try {
      const path = exporting ? await saveFile({ defaultPath: 'hostwren-config.json', filters: [{ name: 'Hostwren 配置', extensions: ['json'] }] }) : await open({ multiple: false, filters: [{ name: 'Hostwren 配置', extensions: ['json'] }] });
      if (typeof path !== 'string') return;
      if (!exporting && !window.confirm(`导入配置？重复服务器将${overwrite ? '覆盖' : '跳过'}。`)) return;
      setBusy(true);
      if (exporting) { await request('config.export', { path, include_secrets: includeSecrets }); setStatus('配置已导出'); }
      else { const count = await request<number>('config.import', { path, overwrite }); imported(); setStatus(`已导入 ${count} 项服务器/凭据组`); }
    } catch (error) { setError(String(error)); if (!exporting) imported(); } finally { setBusy(false); }
  }
  const navGroups = [
    { title: '工作台', items: [{ name: '外观', icon: 'ai' }, { name: '终端', icon: 'terminal' }, { name: '快捷键', icon: 'snippets' }, { name: '关键词高亮', icon: 'snippets' }] },
    { title: '连接与网络', items: [{ name: '连接', icon: 'server' }, { name: '端口转发', icon: 'server' }] },
    { title: 'AI 与 Agent', items: [{ name: 'AI 助手', icon: 'ai' }, { name: 'AI Agent', icon: 'terminal' }] },
    { title: '扩展工具', items: [{ name: '监控', icon: 'monitor' }, { name: '数据库', icon: 'database' }, { name: '插件', icon: 'snippets' }] },
    { title: '数据与系统', items: [{ name: '备份与同步', icon: 'folder' }, { name: '导入导出', icon: 'folder' }, { name: '关于', icon: 'terminal' }] },
  ];
  const keywordEntries = draft.keywords.map((rule, index) => ({ rule, index }));
  const isBuiltInKeyword = (rule: KeywordRule) => Boolean(rule.id && defaultKeywordIds.has(rule.id));
  const customKeywordEntries = keywordEntries.filter(({ rule }) => !isBuiltInKeyword(rule));
  const builtInKeywordEntries = keywordEntries.filter(({ rule }) => isBuiltInKeyword(rule));
  const pluginKeywordRules = collectPluginHighlights(localCatalog, draft.disabledPluginKeywordIds || []);

  const renderKeywordRow = (rule: KeywordRule, index: number, showSwatches: boolean) => {
    const inlineError = rule.text.trim().length > 0 ? validateKeywordPattern(rule.text) : null;
    return (
      <div className="keyword-row-wrap" key={rule.id || `custom-${index}`}>
        <div className="keyword-row">
          <input
            aria-label={`启用关键词 ${index + 1}`}
            type="checkbox"
            checked={rule.enabled}
            onChange={event => setDraft({ ...draft, keywords: draft.keywords.map((item, i) => i === index ? { ...item, enabled: event.target.checked } : item) })}
          />
          <input
            aria-label={`关键词颜色 ${index + 1}`}
            type="color"
            value={rule.color}
            onChange={event => setDraft({ ...draft, keywords: draft.keywords.map((item, i) => i === index ? { ...item, color: event.target.value } : item) })}
          />
          <input
            className="keyword-pattern-input"
            aria-label={`关键词 ${index + 1}`}
            placeholder="关键词或正则表达式"
            value={rule.text}
            title={rule.text}
            maxLength={200}
            onChange={event => setDraft({ ...draft, keywords: draft.keywords.map((item, i) => i === index ? { ...item, text: event.target.value } : item) })}
          />
          <span className="keyword-preview" style={{ color: rule.color }} title={rule.text}>
            {rule.text.trim() || '预览'}
          </span>
          <button
            type="button"
            onClick={() => setDraft({ ...draft, keywords: draft.keywords.filter((_, i) => i !== index) })}
          >
            删除关键词
          </button>
        </div>
        {showSwatches && (
          <div className="keyword-swatches" aria-label="快捷颜色">
            {KEYWORD_PRESET_COLORS.map(hex => (
              <button
                key={hex}
                type="button"
                className={`keyword-swatch ${rule.color.toLowerCase() === hex ? 'selected' : ''}`}
                style={{ background: hex }}
                title={hex}
                aria-label={`选择颜色 ${hex}`}
                onClick={() => setDraft({ ...draft, keywords: draft.keywords.map((item, i) => i === index ? { ...item, color: hex } : item) })}
              />
            ))}
          </div>
        )}
        {inlineError && <p className="keyword-inline-error">{inlineError}</p>}
      </div>
    );
  };

  return <ModalScrim dismissible={!busy} onClose={close}><form className="dialog settings-dialog" role="dialog" aria-label="设置" onSubmit={event => { event.preventDefault(); const cleaned = draft.keywords.map(rule => ({ ...rule, text: rule.text.trim() })).filter(rule => rule.text.length > 0); for (const rule of cleaned) { const validationError = validateKeywordPattern(rule.text); if (validationError) { setError(`${validationError}：${rule.text}`); return; } } setError(''); save({ ...draft, keywords: cleaned, seededKeywordIds: defaultKeywords.map(item => item.id!) }); close(); }}><div className="dialog-heading"><h2>设置</h2><button type="button" onClick={close}>关闭</button></div>
    <div className="settings-layout"><nav className="settings-nav">{navGroups.map(group => <div key={group.title} className="settings-nav-group"><div className="settings-nav-heading">{group.title}</div>{group.items.map(item => <button key={item.name} type="button" aria-pressed={category === item.name} onClick={() => setCategory(item.name)}><Icon name={item.icon} />{item.name}</button>)}</div>)}</nav><div className="settings-content"><h2>{category}</h2><section hidden={category !== '外观'} className="settings-section"><p className="muted">内置 {themeNames.length} 套终端配色方案，Catppuccin 四套支持全界面 Mauve 定制皮肤，并支持导入 Ghostty / iTerm2 主题</p>
    <div className="theme-section-label">Catppuccin 定制系列（全界面皮肤）</div>
    <div className="catppuccin-grid">{CATPPUCCIN_THEMES.map(meta => { const preview = terminalTheme({ ...draft, theme: meta.id }); const isSelected = uiThemePreset(draft) === meta.id; return <button key={meta.id} type="button" className={`theme-card catppuccin-card ${isSelected ? 'selected' : ''}`} aria-label={`选择主题 ${meta.id}`} aria-pressed={isSelected} onClick={() => setDraft({ ...draft, theme: meta.id })}><div className="theme-swatch catppuccin-swatch" style={{ background: meta.base, color: meta.text }}><div className="catppuccin-card-bar" style={{ background: meta.mantle }}><span className="catppuccin-badge" style={{ background: meta.accent, color: meta.onAccent }}>{meta.badge}</span></div>{isSelected && <span className="theme-check" style={{ background: meta.accent, color: meta.onAccent }} aria-hidden="true">✓</span>}<span className="theme-dots">{[preview.red, preview.yellow, preview.green, preview.cyan, preview.blue, meta.accent, preview.magenta].map((color, index) => <i key={index} style={{ background: color }} />)}</span></div><span className="theme-name">{meta.name}</span></button>; })}</div>
    <div className="theme-section-label">其他内置配色</div>
    <div className="theme-grid">{themeNames.filter(name => !catppuccinIds.has(name)).map(name => { const preview = terminalTheme({ ...draft, theme: name }); const isSelected = draft.theme === name; return <button key={name} type="button" className={`theme-card ${isSelected ? 'selected' : ''}`} aria-label={`选择主题 ${name}`} aria-pressed={isSelected} onClick={() => setDraft({ ...draft, theme: name })}><div className="theme-swatch" style={{ background: preview.background, color: preview.foreground }}>{isSelected && <span className="theme-check" aria-hidden="true">✓</span>}<span className="theme-dots">{[preview.black || preview.background, preview.red, preview.green, preview.yellow, preview.blue, preview.magenta, preview.cyan, preview.white || preview.foreground].map((color, index) => <i key={index} style={{ background: color }} />)}</span></div><span className="theme-name">{name}</span></button>; })}</div>
    <label>终端主题<select value={draft.theme} onChange={event => setDraft({ ...draft, theme: event.target.value })}>{themeNames.map(name => <option key={name}>{name}</option>)}<option value="custom">自定义主题</option></select></label>
    <label>导入主题 (.orbit-theme / Ghostty / .itermcolors)<input type="file" accept=".orbit-theme,.itermcolors,.conf,.txt,*" onChange={event => { const file = event.target.files?.[0]; if (file) void file.text().then(text => { const converted = convertExternalThemeToOrbit(text, file.name); setDraft({ ...draft, theme: 'custom', customTheme: converted }); setStatus(`已导入主题：${file.name}`); setError(''); }).catch(err => setError(String(err))); }} /></label>
    <fieldset><legend>终端背景图片</legend>
      <div className="toolbar">
        <label style={{ flex: 1 }}>选择背景图片<input type="file" accept="image/*" onChange={event => { const file = event.target.files?.[0]; if (!file) return; const reader = new FileReader(); reader.onload = () => setDraft(prev => ({ ...prev, backgroundImage: String(reader.result || '') })); reader.readAsDataURL(file); }} /></label>
        {draft.backgroundImage && <button type="button" onClick={() => setDraft({ ...draft, backgroundImage: '' })}>清除背景图</button>}
      </div>
      {draft.backgroundImage && <div className="fields">
        <label>遮罩暗度 ({Math.round((draft.backgroundDimming ?? 0.78) * 100)}%)<input type="range" min="0.2" max="0.95" step="0.02" value={draft.backgroundDimming ?? 0.78} onChange={e => setDraft({ ...draft, backgroundDimming: Number(e.target.value) })} /></label>
        <label>模糊半径 ({draft.backgroundBlurRadius ?? 6}px)<input type="range" min="0" max="24" step="1" value={draft.backgroundBlurRadius ?? 6} onChange={e => setDraft({ ...draft, backgroundBlurRadius: Number(e.target.value) })} /></label>
      </div>}
    </fieldset>
    </section><section hidden={category !== '终端'} className="settings-section"><label>终端字体<input list="terminal-fonts" required value={draft.fontFamily} onChange={event => setDraft({ ...draft, fontFamily: event.target.value })} /></label>
    <datalist id="terminal-fonts"><option value="'Maple Mono', 'Maple Mono Normal', 'Cascadia Mono', Consolas, monospace" /><option value="'Maple Mono Normal', 'Cascadia Mono', Consolas, monospace" /><option value="'Cascadia Mono', Consolas, monospace" /><option value="Consolas, monospace" /></datalist><p className="muted">内置 Maple Mono 与 Maple Mono Normal，与 macOS 端保持一致；也可填写其他已安装的等宽字体。</p><label className="check"><input type="checkbox" checked={draft.fontLigatures} onChange={event => setDraft({ ...draft, fontLigatures: event.target.checked })} />启用字体连字（=&gt; != -&gt;）</label><div className="font-preview" data-ligatures={draft.fontLigatures ? 'on' : 'off'} style={{ fontFamily: draft.fontFamily, fontSize: `${draft.fontSize}px` }}>user@host ~/workspace  ABC abc 012  =&gt; != -&gt; ===</div><div className="fields"><label>字号<input type="number" min="10" max="40" required value={draft.fontSize} onChange={event => setDraft({ ...draft, fontSize: Number(event.target.value) })} /></label><label>回滚行数<input type="number" min="100" max="100000" required value={draft.scrollback} onChange={event => setDraft({ ...draft, scrollback: Number(event.target.value) })} /></label></div>
    <label>光标样式<select value={draft.cursorStyle} onChange={event => setDraft({ ...draft, cursorStyle: event.target.value as Settings['cursorStyle'] })}><option value="bar">竖线</option><option value="block">方块</option><option value="underline">下划线</option></select></label><label className="check"><input type="checkbox" checked={draft.selectToCopy} onChange={event => setDraft({ ...draft, selectToCopy: event.target.checked })} />选中即复制</label><label className="check"><input type="checkbox" checked={draft.cursorBlink} onChange={event => setDraft({ ...draft, cursorBlink: event.target.checked })} />光标闪烁</label><label className="check"><input type="checkbox" checked={draft.confirmCloseTab} onChange={event => setDraft({ ...draft, confirmCloseTab: event.target.checked })} />关闭已连接 SSH 标签页前提示确认</label>
    </section><section hidden={category !== '连接'} className="settings-section"><div className="fields"><label>连接超时（秒）<input type="number" min="1" max="300" required value={draft.timeout} onChange={event => setDraft({ ...draft, timeout: Number(event.target.value) })} /></label><label>保活间隔（秒）<input type="number" min="0" max="300" required value={draft.keepalive} onChange={event => setDraft({ ...draft, keepalive: Number(event.target.value) })} /></label></div>
    <label className="check"><input type="checkbox" checked={draft.reconnect} onChange={event => setDraft({ ...draft, reconnect: event.target.checked })} />断线自动重连</label><label>重连间隔（秒）<input type="number" min="1" max="60" value={draft.reconnectInterval} onChange={event => setDraft({ ...draft, reconnectInterval: Number(event.target.value) })} /></label></section><section hidden={category !== '导入导出'} className="settings-section"><fieldset disabled={busy}><legend>配置导入 / 导出</legend><label className="check"><input type="checkbox" checked={includeSecrets} onChange={event => setIncludeSecrets(event.target.checked)} />导出时包含密码和私钥</label><label className="check"><input type="checkbox" checked={overwrite} onChange={event => setOverwrite(event.target.checked)} />导入时覆盖重复服务器和凭据组</label><div className="toolbar"><button type="button" onClick={() => void configuration(true)}>导出配置</button><button type="button" onClick={() => void configuration(false)}>导入配置</button></div>{status && <p role="status">{status}</p>}</fieldset><fieldset disabled={busy}><legend>从第三方终端 / SSH Config 导入</legend><p className="muted">支持批量导入 Xshell (.xsh / .xts / Sessions 目录) 与 OpenSSH (~/.ssh/config)，保留分组目录并自动识别重复主机。</p><div className="toolbar">{onOpenImport && <button type="button" className="primary" onClick={() => { close(); onOpenImport('xshell'); }}>从 Xshell 导入会话…</button>}{onOpenImport && <button type="button" onClick={() => { close(); onOpenImport('ssh_config'); }}>打开 SSH Config 导入向导…</button>}<button type="button" onClick={() => void previewSshConfig()}>扫描默认 ~/.ssh/config</button><button type="button" onClick={() => void open({ multiple: false }).then(p => { if (typeof p === 'string') void previewSshConfig(p); })}>选择自定义文件…</button></div>{sshPreview && <div className="stack"><p className="muted">文件：{sshPreview.sourcePath}（{sshPreview.candidates.length} 项）</p>{sshPreview.warnings.map((w, i) => <p key={i} className="muted">⚠ {w}</p>)}{sshPreview.candidates.map(c => <div className="row" key={c.candidateKey}><label className="check"><input type="checkbox" disabled={c.status === 'unsupported'} checked={!!sshSelected[c.candidateKey]} onChange={e => setSshSelected({ ...sshSelected, [c.candidateKey]: e.target.checked })} /><span><strong>{c.alias}</strong> ({c.username}@{c.host}:{c.port}){c.proxyJumpDisplay ? ` · 跳板:${c.proxyJumpDisplay}` : ''} [{c.status}]</span></label>{c.status === 'conflict_existing' && <select value={sshConflict[c.candidateKey] || 'skip'} onChange={e => { const v = e.target.value as 'skip' | 'import_as_copy' | 'update_non_secret_fields'; setSshConflict({ ...sshConflict, [c.candidateKey]: v }); setSshSelected({ ...sshSelected, [c.candidateKey]: v !== 'skip' }); }}><option value="skip">跳过</option><option value="import_as_copy">作为副本导入</option><option value="update_non_secret_fields">更新非密钥字段</option></select>}</div>)}<button type="button" className="primary" onClick={() => void applySshConfig()}>开始导入已选主机</button></div>}</fieldset></section><section hidden={category !== '备份与同步'} className="settings-section"><fieldset disabled={busy}><legend>离线加密备份 (.hostwrenbak)</legend><label>备份口令<input type="password" value={bakPass} onChange={e => setBakPass(e.target.value)} placeholder="PBKDF2 + AES-256-GCM 端到端加密口令" /></label><div className="toolbar"><button type="button" onClick={() => void encryptedBackup(true)}>导出加密备份</button><button type="button" onClick={() => void encryptedBackup(false)}>从加密备份恢复</button></div></fieldset><fieldset disabled={busy}><legend>WebDAV / S3 跨设备同步</legend><label>存储类型<select value={syncProvider} onChange={e => setSyncProvider(e.target.value as 'webdav' | 's3')}><option value="webdav">WebDAV</option><option value="s3">S3 兼容存储</option></select></label><label>端点 URL<input value={syncUrl} onChange={e => setSyncUrl(e.target.value)} placeholder="https://dav.example.com/orbit" /></label><label>远端路径<input value={syncRemotePath} onChange={e => setSyncRemotePath(e.target.value)} /></label>{syncProvider === 'webdav' ? <><label>用户名<input value={syncUser} onChange={e => setSyncUser(e.target.value)} /></label><label>密码<input type="password" value={syncSecret} onChange={e => setSyncSecret(e.target.value)} /></label></> : <><div className="fields"><label>Region<input value={syncRegion} onChange={e => setSyncRegion(e.target.value)} /></label><label>Bucket<input value={syncBucket} onChange={e => setSyncBucket(e.target.value)} /></label></div><label>Access Key<input value={syncAccessKey} onChange={e => setSyncAccessKey(e.target.value)} /></label><label>Secret Key<input type="password" value={syncSecret} onChange={e => setSyncSecret(e.target.value)} /></label></>}<label>独立同步口令 (ORBSYNC1)<input type="password" value={syncPass} onChange={e => setSyncPass(e.target.value)} /></label><label className="check"><input type="checkbox" checked={syncInsecureHttp} onChange={e => setSyncInsecureHttp(e.target.checked)} />允许局域网 HTTP（数据仍在本机端到端加密）</label><button type="button" className="primary" disabled={!syncUrl.trim() || !syncPass} onClick={() => void runRemoteSync()}>立即同步</button>{status && <p role="status">{status}</p>}</fieldset></section><section hidden={category !== '快捷键'} className="settings-section"><p className="muted">点击输入框后按下新的组合键。快捷键必须包含 Ctrl 或 Alt。</p>{Object.entries(keyActions).map(([action, [label, defaultKey]]) => <label className="binding-row" key={action}>{label}<input aria-label={`${label}快捷键`} readOnly value={draft.bindings[action] ?? defaultKey} onKeyDown={event => { if (event.key === 'Escape') return; event.preventDefault(); const value = chord(event.nativeEvent); if (!value || (!event.ctrlKey && !event.altKey)) return; const conflict = Object.entries(keyActions).find(([key, [, fallback]]) => key !== action && (draft.bindings[key] ?? fallback).toLowerCase() === value.toLowerCase()); if (conflict) { setError(`该快捷键已用于“${conflict[1][0]}”`); return; } setError(''); setDraft({ ...draft, bindings: { ...draft.bindings, [action]: value } }); }} /></label>)}<button type="button" onClick={() => setDraft({ ...draft, bindings: {} })}>恢复默认快捷键</button></section><section hidden={category !== '监控'} className="settings-section"><label>刷新间隔（秒）<input type="number" min="1" max="10" value={draft.monitorInterval} onChange={event => setDraft({ ...draft, monitorInterval: Number(event.target.value) })} /></label><label>历史数据点<input type="number" min="10" max="300" value={draft.monitorHistory} onChange={event => setDraft({ ...draft, monitorHistory: Number(event.target.value) })} /></label><label>磁盘告警阈值（%）<input type="number" min="50" max="99" value={draft.diskThreshold} onChange={event => setDraft({ ...draft, diskThreshold: Number(event.target.value) })} /></label></section><section hidden={category !== '数据库'} className="settings-section"><label className="check"><input type="checkbox" checked={draft.dbAutoLimit} onChange={event => setDraft({ ...draft, dbAutoLimit: event.target.checked })} />自动添加 LIMIT</label><label>默认 LIMIT<input type="number" min="10" max="1000" value={draft.dbLimit} onChange={event => setDraft({ ...draft, dbLimit: Number(event.target.value) })} /></label><label>查询超时（秒）<input type="number" min="5" max="120" value={draft.dbTimeout} onChange={event => setDraft({ ...draft, dbTimeout: Number(event.target.value) })} /></label><label className="check"><input type="checkbox" checked={draft.dbReadOnly} onChange={event => setDraft({ ...draft, dbReadOnly: event.target.checked })} />默认只读查询</label></section>{category === '插件' && <section className="settings-section"><PluginSettingsSection onCatalogChanged={catalog => { setLocalCatalog(catalog); onPluginsChanged?.(catalog); }} onSynced={imported} onOpenPanel={panel => { close(); onOpenPluginPanel?.(panel); }} onOpenWorkspaceTab={tab => { close(); onOpenWorkspaceTab?.(tab); }} /></section>}<section hidden={category !== '关键词高亮'} className="settings-section">
  <div className="keyword-header">
    <p className="muted">在终端输出中高亮匹配的关键词或正则表达式（忽略大小写），自定义规则优先匹配。</p>
    <div className="toolbar">
      <button type="button" onClick={() => {
        const custom = draft.keywords.filter(rule => !isBuiltInKeyword(rule) && !defaultKeywordPatterns.has((rule.text || '').trim().toLowerCase()));
        setDraft({ ...draft, keywords: [...custom, ...defaultKeywords], seededKeywordIds: defaultKeywords.map(item => item.id!) });
      }}>恢复默认关键词</button>
      <button type="button" className="primary" onClick={() => {
        const firstBuiltInIdx = draft.keywords.findIndex(isBuiltInKeyword);
        const newRule: KeywordRule = { id: `kw-${Date.now()}-${draft.keywords.length}`, text: '', color: '#ff4444', enabled: true };
        const nextKeywords = firstBuiltInIdx >= 0
          ? [...draft.keywords.slice(0, firstBuiltInIdx), newRule, ...draft.keywords.slice(firstBuiltInIdx)]
          : [...draft.keywords, newRule];
        setDraft({ ...draft, keywords: nextKeywords });
      }}>添加关键词</button>
    </div>
  </div>

  <div className="keyword-group">
    <div className="keyword-group-head">自定义关键词 ({customKeywordEntries.length})</div>
    {customKeywordEntries.length === 0
      ? <p className="muted">暂无自定义关键词，点击右上角「添加关键词」添加正则模式与颜色。</p>
      : customKeywordEntries.map(({ rule, index }) => renderKeywordRow(rule, index, true))}
  </div>

  <div className="keyword-group">
    <div className="keyword-group-head">默认关键词 ({builtInKeywordEntries.length})</div>
    {builtInKeywordEntries.length === 0
      ? <p className="muted">已移除全部默认关键词，可点击右上角「恢复默认关键词」还原。</p>
      : builtInKeywordEntries.map(({ rule, index }) => renderKeywordRow(rule, index, false))}
  </div>

  {pluginKeywordRules.length > 0 && (
    <div className="keyword-group">
      <div className="keyword-group-head">插件关键词 ({pluginKeywordRules.length})</div>
      {pluginKeywordRules.map(rule => {
        const disabledIds = draft.disabledPluginKeywordIds || [];
        return (
          <div className="keyword-row plugin-keyword-row" key={rule.id}>
            <input
              aria-label={`启用插件关键词 ${rule.text}`}
              type="checkbox"
              checked={rule.enabled}
              onChange={event => {
                const nextDisabled = event.target.checked
                  ? disabledIds.filter(id => id !== rule.id)
                  : Array.from(new Set([...disabledIds, rule.id]));
                setDraft({ ...draft, disabledPluginKeywordIds: nextDisabled });
              }}
            />
            <i className="keyword-color-dot" style={{ background: rule.color }} />
            <code className="keyword-pattern-readonly" title={rule.text}>{rule.text}</code>
            <span className="plugin-tag">{rule.pluginName}</span>
          </div>
        );
      })}
    </div>
  )}
</section>{([{ name: 'AI 助手', panel: 'ai', description: '配置模型 API、模型名称和密钥。' }, { name: 'AI Agent', panel: 'agent', description: '管理本机客户端授权、开放服务器和执行审计。' }, { name: '端口转发', panel: 'forwards', description: '管理 SSH 本地端口转发。关闭面板会保留转发。' }] as const).map(item => <section key={item.panel} hidden={category !== item.name} className="settings-section"><p className="muted">{item.description}</p><button type="button" onClick={() => openPanel(item.panel)}>打开{item.name}设置</button></section>)}<section hidden={category !== '关于'} className="settings-section"><h2>Hostwren {version}</h2><p>Windows · Tauri / WebView2</p><label className="check"><input type="checkbox" checked={draft.autoUpdate} onChange={event => setDraft({ ...draft, autoUpdate: event.target.checked })} />启动时自动检查更新</label><button type="button" onClick={checkUpdates}>检查更新</button><p className="muted">凭据使用 AES-256-GCM 加密，密钥保存在本机应用数据目录。</p></section></div></div>
    {error && <p className="error">{error}</p>}<button className="primary" disabled={busy}>保存设置</button>
  </form></ModalScrim>;
}
