import { useEffect, useState } from 'react';
import { getVersion } from '@tauri-apps/api/app';
import { invoke } from '@tauri-apps/api/core';
import { open, save as saveFile } from '@tauri-apps/plugin-dialog';
import { request } from './api';
import { chord, keyActions } from './keyboard';
import { Icon } from './WorkspaceChrome';
import type { ITheme } from '@xterm/xterm';

export type Settings = { autoUpdate: boolean; theme: string; fontFamily: string; fontSize: number; scrollback: number; cursorBlink: boolean; timeout: number; keepalive: number; customTheme: string; cursorStyle: 'block' | 'bar' | 'underline'; selectToCopy: boolean; reconnect: boolean; reconnectInterval: number; monitorInterval: number; monitorHistory: number; diskThreshold: number; dbLimit: number; dbTimeout: number; dbReadOnly: boolean; dbAutoLimit: boolean; bindings: Record<string, string>; keywords: { text: string; color: string; enabled: boolean }[] };
export const defaults: Settings = { autoUpdate: true, theme: 'dark', fontFamily: 'Maple Mono Normal, Cascadia Mono, Consolas, monospace', fontSize: 14, scrollback: 10000, cursorBlink: true, timeout: 15, keepalive: 30, customTheme: '', cursorStyle: 'bar', selectToCopy: true, reconnect: true, reconnectInterval: 3, monitorInterval: 3, monitorHistory: 60, diskThreshold: 80, dbLimit: 200, dbTimeout: 30, dbReadOnly: true, dbAutoLimit: true, bindings: {}, keywords: [{ text: 'ERROR', color: '#ff4444', enabled: true }, { text: 'WARN(ING)?', color: '#ffaa00', enabled: true }, { text: 'fail(ed|ure)?', color: '#ff6644', enabled: true }, { text: 'success(ful(ly)?)?', color: '#44dd44', enabled: true }, { text: 'FATAL|panic', color: '#ff0044', enabled: true }] };
const themes = import.meta.glob('../../orbit-app/Orbit/Themes/*.orbit-theme', { eager: true, query: '?raw', import: 'default' }) as Record<string, string>;
export const themeNames = Object.keys(themes).map(path => path.split('/').pop()!.replace('.orbit-theme', ''));
export function terminalTheme(settings: Settings): ITheme {
  const source = settings.theme === 'custom' ? settings.customTheme : Object.entries(themes).find(([path]) => path.endsWith(`/${settings.theme}.orbit-theme`))?.[1] || '';
  const values: Record<string, string> = {}; let section = '';
  for (const line of source.split(/\r?\n/)) {
    const header = /^\s*\[([^\]]+)\]/.exec(line); if (header) { section = header[1]; continue; }
    const field = /^\s*([^=#]+)\s*=\s*(#[\da-fA-F]{6})\s*$/.exec(line);
    if (field) values[`${section}.${field[1].trim()}`] = field[2];
  }
  const theme: ITheme = { background: values['palette.background'] || '#14181e', foreground: values['palette.foreground'] || '#dce2eb', cursor: values['cursor.color'] || '#c8d7b2' };
  const keys = ['black', 'red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white', 'brightBlack', 'brightRed', 'brightGreen', 'brightYellow', 'brightBlue', 'brightMagenta', 'brightCyan', 'brightWhite'] as const;
  keys.forEach((key, index) => { if (values[`palette.ansi-${index}`]) theme[key] = values[`palette.ansi-${index}`]; });
  return theme;
}
export function readSettings(): Settings {
  try { const saved = JSON.parse(localStorage.getItem('orbit-settings') || '{}'); if (saved.fontFamily === 'Cascadia Mono, Consolas, monospace') delete saved.fontFamily; return { ...defaults, ...saved }; } catch { return defaults; }
}
export function SettingsDialog({ settings, save, close, imported, openPanel, checkUpdates }: { settings: Settings; checkUpdates: () => void; imported: () => void; save: (settings: Settings) => void; close: () => void; openPanel: (panel: 'ai' | 'agent' | 'forwards') => void }) {
  const [category, setCategory] = useState('外观');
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
      const path = exporting ? await saveFile({ defaultPath: 'orbit-config.json', filters: [{ name: 'Orbit 配置', extensions: ['json'] }] }) : await open({ multiple: false, filters: [{ name: 'Orbit 配置', extensions: ['json'] }] });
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
    { title: '扩展工具', items: [{ name: '监控', icon: 'monitor' }, { name: '数据库', icon: 'database' }] },
    { title: '数据与系统', items: [{ name: '备份与同步', icon: 'folder' }, { name: '导入导出', icon: 'folder' }, { name: '关于', icon: 'terminal' }] },
  ];
  return <div className="scrim"><form className="dialog settings-dialog" role="dialog" aria-label="设置" onSubmit={event => { event.preventDefault(); try { draft.keywords.forEach(rule => new RegExp(rule.text)); save(draft); close(); } catch { setError('关键词正则表达式无效，请检查后保存'); } }}><div className="dialog-heading"><h2>设置</h2><button type="button" onClick={close}>关闭</button></div>
    <div className="settings-layout"><nav className="settings-nav">{navGroups.map(group => <div key={group.title} className="settings-nav-group"><div className="settings-nav-heading">{group.title}</div>{group.items.map(item => <button key={item.name} type="button" aria-pressed={category === item.name} onClick={() => setCategory(item.name)}><Icon name={item.icon} />{item.name}</button>)}</div>)}</nav><div className="settings-content"><h2>{category}</h2><section hidden={category !== '外观'} className="settings-section"><p className="muted">选择终端主题配色</p><div className="theme-grid">{themeNames.map(name => { const preview = terminalTheme({ ...draft, theme: name }); return <button key={name} type="button" className={`theme-card ${draft.theme === name ? 'selected' : ''}`} aria-label={`选择主题 ${name}`} aria-pressed={draft.theme === name} onClick={() => setDraft({ ...draft, theme: name })}><div style={{ background: preview.background, color: preview.foreground }}><code><span style={{ color: preview.green }}>user@host</span> ~<br />$ ls -la<br /><span style={{ color: preview.blue }}>Documents</span>  README.md</code><span className="theme-colors">{[preview.red, preview.green, preview.yellow, preview.blue, preview.magenta, preview.cyan].map((color, index) => <i key={index} style={{ background: color }} />)}</span></div><span>{name}</span></button>; })}</div>
    <label>终端主题<select value={draft.theme} onChange={event => setDraft({ ...draft, theme: event.target.value })}>{themeNames.map(name => <option key={name}>{name}</option>)}<option value="custom">自定义主题</option></select></label>
    <label>导入 .orbit-theme<input type="file" accept=".orbit-theme" onChange={event => { const file = event.target.files?.[0]; if (file) void file.text().then(text => { if (!text.includes('[palette]')) throw new Error('缺少 palette 配置'); setDraft({ ...draft, theme: 'custom', customTheme: text }); }).catch(error => setError(String(error))); }} /></label>
    </section><section hidden={category !== '终端'} className="settings-section"><label>终端字体<input list="terminal-fonts" required value={draft.fontFamily} onChange={event => setDraft({ ...draft, fontFamily: event.target.value })} /></label>
    <datalist id="terminal-fonts"><option value="Maple Mono Normal, Cascadia Mono, Consolas, monospace" /><option value="Cascadia Mono, Consolas, monospace" /><option value="Consolas, monospace" /></datalist><p className="muted">内置 Maple Mono Normal，与 macOS 终端字体保持一致；也可填写其他已安装的等宽字体。</p><div className="fields"><label>字号<input type="number" min="10" max="40" required value={draft.fontSize} onChange={event => setDraft({ ...draft, fontSize: Number(event.target.value) })} /></label><label>回滚行数<input type="number" min="100" max="100000" required value={draft.scrollback} onChange={event => setDraft({ ...draft, scrollback: Number(event.target.value) })} /></label></div>
    <label>光标样式<select value={draft.cursorStyle} onChange={event => setDraft({ ...draft, cursorStyle: event.target.value as Settings['cursorStyle'] })}><option value="bar">竖线</option><option value="block">方块</option><option value="underline">下划线</option></select></label><label className="check"><input type="checkbox" checked={draft.selectToCopy} onChange={event => setDraft({ ...draft, selectToCopy: event.target.checked })} />选中即复制</label><label className="check"><input type="checkbox" checked={draft.cursorBlink} onChange={event => setDraft({ ...draft, cursorBlink: event.target.checked })} />光标闪烁</label>
    </section><section hidden={category !== '连接'} className="settings-section"><div className="fields"><label>连接超时（秒）<input type="number" min="1" max="300" required value={draft.timeout} onChange={event => setDraft({ ...draft, timeout: Number(event.target.value) })} /></label><label>保活间隔（秒）<input type="number" min="0" max="300" required value={draft.keepalive} onChange={event => setDraft({ ...draft, keepalive: Number(event.target.value) })} /></label></div>
    <label className="check"><input type="checkbox" checked={draft.reconnect} onChange={event => setDraft({ ...draft, reconnect: event.target.checked })} />断线自动重连</label><label>重连间隔（秒）<input type="number" min="1" max="60" value={draft.reconnectInterval} onChange={event => setDraft({ ...draft, reconnectInterval: Number(event.target.value) })} /></label></section><section hidden={category !== '导入导出'} className="settings-section"><fieldset disabled={busy}><legend>配置导入 / 导出</legend><label className="check"><input type="checkbox" checked={includeSecrets} onChange={event => setIncludeSecrets(event.target.checked)} />导出时包含密码和私钥</label><label className="check"><input type="checkbox" checked={overwrite} onChange={event => setOverwrite(event.target.checked)} />导入时覆盖重复服务器和凭据组</label><div className="toolbar"><button type="button" onClick={() => void configuration(true)}>导出配置</button><button type="button" onClick={() => void configuration(false)}>导入配置</button></div>{status && <p role="status">{status}</p>}</fieldset><fieldset disabled={busy}><legend>从 ~/.ssh/config 导入</legend><div className="toolbar"><button type="button" onClick={() => void previewSshConfig()}>扫描默认 ~/.ssh/config</button><button type="button" onClick={() => void open({ multiple: false }).then(p => { if (typeof p === 'string') void previewSshConfig(p); })}>选择自定义文件…</button></div>{sshPreview && <div className="stack"><p className="muted">文件：{sshPreview.sourcePath}（{sshPreview.candidates.length} 项）</p>{sshPreview.warnings.map((w, i) => <p key={i} className="muted">⚠ {w}</p>)}{sshPreview.candidates.map(c => <div className="row" key={c.candidateKey}><label className="check"><input type="checkbox" disabled={c.status === 'unsupported'} checked={!!sshSelected[c.candidateKey]} onChange={e => setSshSelected({ ...sshSelected, [c.candidateKey]: e.target.checked })} /><span><strong>{c.alias}</strong> ({c.username}@{c.host}:{c.port}){c.proxyJumpDisplay ? ` · 跳板:${c.proxyJumpDisplay}` : ''} [{c.status}]</span></label>{c.status === 'conflict_existing' && <select value={sshConflict[c.candidateKey] || 'skip'} onChange={e => { const v = e.target.value as 'skip' | 'import_as_copy' | 'update_non_secret_fields'; setSshConflict({ ...sshConflict, [c.candidateKey]: v }); setSshSelected({ ...sshSelected, [c.candidateKey]: v !== 'skip' }); }}><option value="skip">跳过</option><option value="import_as_copy">作为副本导入</option><option value="update_non_secret_fields">更新非密钥字段</option></select>}</div>)}<button type="button" className="primary" onClick={() => void applySshConfig()}>开始导入已选主机</button></div>}</fieldset></section><section hidden={category !== '备份与同步'} className="settings-section"><fieldset disabled={busy}><legend>离线加密备份 (.hostwrenbak)</legend><label>备份口令<input type="password" value={bakPass} onChange={e => setBakPass(e.target.value)} placeholder="PBKDF2 + AES-256-GCM 端到端加密口令" /></label><div className="toolbar"><button type="button" onClick={() => void encryptedBackup(true)}>导出加密备份</button><button type="button" onClick={() => void encryptedBackup(false)}>从加密备份恢复</button></div></fieldset><fieldset disabled={busy}><legend>WebDAV / S3 跨设备同步</legend><label>存储类型<select value={syncProvider} onChange={e => setSyncProvider(e.target.value as 'webdav' | 's3')}><option value="webdav">WebDAV</option><option value="s3">S3 兼容存储</option></select></label><label>端点 URL<input value={syncUrl} onChange={e => setSyncUrl(e.target.value)} placeholder="https://dav.example.com/orbit" /></label><label>远端路径<input value={syncRemotePath} onChange={e => setSyncRemotePath(e.target.value)} /></label>{syncProvider === 'webdav' ? <><label>用户名<input value={syncUser} onChange={e => setSyncUser(e.target.value)} /></label><label>密码<input type="password" value={syncSecret} onChange={e => setSyncSecret(e.target.value)} /></label></> : <><div className="fields"><label>Region<input value={syncRegion} onChange={e => setSyncRegion(e.target.value)} /></label><label>Bucket<input value={syncBucket} onChange={e => setSyncBucket(e.target.value)} /></label></div><label>Access Key<input value={syncAccessKey} onChange={e => setSyncAccessKey(e.target.value)} /></label><label>Secret Key<input type="password" value={syncSecret} onChange={e => setSyncSecret(e.target.value)} /></label></>}<label>独立同步口令 (ORBSYNC1)<input type="password" value={syncPass} onChange={e => setSyncPass(e.target.value)} /></label><label className="check"><input type="checkbox" checked={syncInsecureHttp} onChange={e => setSyncInsecureHttp(e.target.checked)} />允许局域网 HTTP（数据仍在本机端到端加密）</label><button type="button" className="primary" disabled={!syncUrl.trim() || !syncPass} onClick={() => void runRemoteSync()}>立即同步</button>{status && <p role="status">{status}</p>}</fieldset></section><section hidden={category !== '快捷键'} className="settings-section"><p className="muted">点击输入框后按下新的组合键。快捷键必须包含 Ctrl 或 Alt。</p>{Object.entries(keyActions).map(([action, [label, defaultKey]]) => <label className="binding-row" key={action}>{label}<input aria-label={`${label}快捷键`} readOnly value={draft.bindings[action] ?? defaultKey} onKeyDown={event => { event.preventDefault(); const value = chord(event.nativeEvent); if (!value || (!event.ctrlKey && !event.altKey)) return; const conflict = Object.entries(keyActions).find(([key, [, fallback]]) => key !== action && (draft.bindings[key] ?? fallback).toLowerCase() === value.toLowerCase()); if (conflict) { setError(`该快捷键已用于“${conflict[1][0]}”`); return; } setError(''); setDraft({ ...draft, bindings: { ...draft.bindings, [action]: value } }); }} /></label>)}<button type="button" onClick={() => setDraft({ ...draft, bindings: {} })}>恢复默认快捷键</button></section><section hidden={category !== '监控'} className="settings-section"><label>刷新间隔（秒）<input type="number" min="1" max="10" value={draft.monitorInterval} onChange={event => setDraft({ ...draft, monitorInterval: Number(event.target.value) })} /></label><label>历史数据点<input type="number" min="10" max="300" value={draft.monitorHistory} onChange={event => setDraft({ ...draft, monitorHistory: Number(event.target.value) })} /></label><label>磁盘告警阈值（%）<input type="number" min="50" max="99" value={draft.diskThreshold} onChange={event => setDraft({ ...draft, diskThreshold: Number(event.target.value) })} /></label></section><section hidden={category !== '数据库'} className="settings-section"><label className="check"><input type="checkbox" checked={draft.dbAutoLimit} onChange={event => setDraft({ ...draft, dbAutoLimit: event.target.checked })} />自动添加 LIMIT</label><label>默认 LIMIT<input type="number" min="10" max="1000" value={draft.dbLimit} onChange={event => setDraft({ ...draft, dbLimit: Number(event.target.value) })} /></label><label>查询超时（秒）<input type="number" min="5" max="120" value={draft.dbTimeout} onChange={event => setDraft({ ...draft, dbTimeout: Number(event.target.value) })} /></label><label className="check"><input type="checkbox" checked={draft.dbReadOnly} onChange={event => setDraft({ ...draft, dbReadOnly: event.target.checked })} />默认只读查询</label></section><section hidden={category !== '关键词高亮'} className="settings-section">{draft.keywords.map((rule, index) => <div className="toolbar" key={index}><input aria-label={`启用关键词 ${index + 1}`} type="checkbox" checked={rule.enabled} onChange={event => setDraft({ ...draft, keywords: draft.keywords.map((item, i) => i === index ? { ...item, enabled: event.target.checked } : item) })} /><input aria-label={`关键词 ${index + 1}`} value={rule.text} maxLength={100} onChange={event => setDraft({ ...draft, keywords: draft.keywords.map((item, i) => i === index ? { ...item, text: event.target.value } : item) })} /><input aria-label={`关键词颜色 ${index + 1}`} type="color" value={rule.color} onChange={event => setDraft({ ...draft, keywords: draft.keywords.map((item, i) => i === index ? { ...item, color: event.target.value } : item) })} /><button type="button" onClick={() => setDraft({ ...draft, keywords: draft.keywords.filter((_, i) => i !== index) })}>删除关键词</button></div>)}<button type="button" onClick={() => setDraft({ ...draft, keywords: [...draft.keywords, { text: '', color: '#ff5252', enabled: true }] })}>添加关键词</button></section>{([{ name: 'AI 助手', panel: 'ai', description: '配置模型 API、模型名称和密钥。' }, { name: 'AI Agent', panel: 'agent', description: '管理本机客户端授权、开放服务器和执行审计。' }, { name: '端口转发', panel: 'forwards', description: '管理 SSH 本地端口转发。关闭面板会保留转发。' }] as const).map(item => <section key={item.panel} hidden={category !== item.name} className="settings-section"><p className="muted">{item.description}</p><button type="button" onClick={() => openPanel(item.panel)}>打开{item.name}设置</button></section>)}<section hidden={category !== '关于'} className="settings-section"><h2>Orbit {version}</h2><p>Windows · Tauri / WebView2</p><label className="check"><input type="checkbox" checked={draft.autoUpdate} onChange={event => setDraft({ ...draft, autoUpdate: event.target.checked })} />启动时自动检查更新</label><button type="button" onClick={checkUpdates}>检查更新</button><p className="muted">凭据使用 AES-256-GCM 加密，密钥保存在本机应用数据目录。</p></section></div></div>
    {error && <p className="error">{error}</p>}<button className="primary" disabled={busy}>保存设置</button>
  </form></div>;
}
