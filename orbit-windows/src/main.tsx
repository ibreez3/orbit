import { useUpdates, UpdateDialog } from './Updates';
import React, { useEffect, useMemo, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Channel, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { open, save } from '@tauri-apps/plugin-dialog';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { SearchAddon } from '@xterm/addon-search';
import { collectPluginHighlights, readSettings, Settings, SettingsDialog, terminalTheme, uiColorScheme, uiThemePreset } from './Settings';
import '@xterm/xterm/css/xterm.css';
import './style.css';
import { Credential, request, Server } from './api';
import { Monitor, Batch } from './Operations';
import { ConnectionDialog, DatabaseConnection, Databases } from './Database';
import { extractSnippetParams, Forward, Forwards, resolveSnippetCommand, Snippets } from './Tools';
import { AIChat, AuditEvent } from './AI';
import { ActivePluginPanel, ActivePluginWorkspaceTab, isWorkspaceTabPanel, PluginCatalogResponse, PluginDrawerPanel, PluginWorkspaceTab } from './Plugins';
import { Agent } from './Agent';
import { ServerDialog, AssetManager, AssetManagerTab, ImportDialog, ImportSourceKind } from './Inventory';
import { actionFor, KeyAction, keyActions } from './keyboard';
import { ModalScrim } from './ModalScrim';
import { ContextMenu, ContextMenuState } from './ContextMenu';
import { Pane, layout, leaves, splitPane, removePane, resizePane } from './panes';
import { CommandPalette } from './CommandPalette';
import { AssetSidebar, Home, Icon, pluginIconName } from './WorkspaceChrome';
import { CodeEditorModal, EditorDoc } from './CodeEditorModal';
import { BroadcastBar, BroadcastTarget } from './BroadcastBar';

type Tab = { token: string; server: Server; temporary?: Record<string, unknown>; root: Pane; focused: string; paneServers?: Record<string, Server> };
type HostKey = { id: string; host: string; port: number; role: string; algorithm: string; fingerprint: string; previous_fingerprint: string | null };
type Entry = { name: string; path: string; is_dir: boolean; size: number; modified?: string; permissions: string };
type TerminalEvent = { kind: 'data'; bytes: number[] } | { kind: 'closed' };
const message = (error: unknown) => String(error);

function formatTrafficBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes}B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(1)}K`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(1)}M`;
  return `${(mb / 1024).toFixed(2)}G`;
}

function shortModified(raw?: string): string {
  if (!raw) return '—';
  if (raw.length >= 16 && raw.includes('T')) return raw.slice(0, 16).replace('T', ' ');
  return raw;
}

function isTextEntry(entry: Entry): boolean {
  if (entry.is_dir) return false;
  const name = entry.name.toLowerCase();
  const known = new Set(['makefile', 'dockerfile', 'vagrantfile', 'gemfile', 'rakefile', 'cmakelists.txt', 'changelog', 'contributing', 'license', 'readme']);
  if (known.has(name) || name.startsWith('readme')) return true;
  const dot = name.lastIndexOf('.');
  if (dot < 0) return false;
  const ext = name.slice(dot + 1);
  return new Set([
    'txt', 'md', 'json', 'xml', 'yaml', 'yml', 'toml', 'ini', 'cfg', 'conf', 'log', 'csv', 'tsv',
    'html', 'htm', 'css', 'scss', 'less', 'js', 'jsx', 'ts', 'tsx', 'py', 'rb', 'go', 'rs', 'java',
    'c', 'cpp', 'cc', 'h', 'hpp', 'sh', 'bash', 'zsh', 'fish', 'sql', 'env', 'gitignore', 'properties',
    'plist', 'lock', 'sum', 'svg', 'tex', 'rst', 'org', 'bashrc', 'zshrc', 'profile', 'vimrc', 'gitconfig',
  ]).has(ext);
}

function parseOsc7Directory(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  let pathPart = '';
  if (trimmed.toLowerCase().startsWith('file://')) {
    const rest = trimmed.slice(7);
    if (rest.startsWith('/')) pathPart = rest;
    else {
      const idx = rest.indexOf('/');
      if (idx < 0) return null;
      pathPart = rest.slice(idx);
    }
  } else if (trimmed.startsWith('/')) {
    pathPart = trimmed;
  } else {
    return null;
  }
  const cut = pathPart.search(/[?#]/);
  if (cut >= 0) pathPart = pathPart.slice(0, cut);
  try { pathPart = decodeURIComponent(pathPart); } catch { return null; }
  if (!pathPart.startsWith('/') || /[\x00-\x1f\x7f]/.test(pathPart)) return null;
  return pathPart.length > 1 ? pathPart.replace(/\/+$/, '') : pathPart;
}

function formatSpeed(bytesPerSec: number): string {
  if (!bytesPerSec || bytesPerSec <= 0) return '';
  const kb = bytesPerSec / 1024;
  return kb >= 1024 ? `${(kb / 1024).toFixed(1)} MB/s` : `${kb.toFixed(0)} KB/s`;
}

type TerminalHandle = {
  focus: () => void;
  find: () => void;
  clear: () => void;
  reconnect: () => void;
  paste: (text: string) => void;
  writeDirect: (text: string) => void;
  context: () => string;
  hasSelection: () => boolean;
  getSelection: () => string;
  selectAll: () => void;
};

function TerminalPane({
  tab,
  active,
  focused,
  broadcastTargeted,
  syncInputEnabled,
  broadcastBarOpen,
  focus,
  handles,
  settings,
  extraKeywords = [],
  style,
  saved,
  report,
  onDirectory,
  onMirrorInput,
  onSessionChange,
  onOpenSnippets,
  onToggleSyncInput,
  onToggleBroadcastBar,
  onOpenSftp,
}: {
  tab: Tab;
  active: boolean;
  focused: boolean;
  broadcastTargeted?: boolean;
  syncInputEnabled: boolean;
  broadcastBarOpen: boolean;
  focus: () => void;
  handles: React.MutableRefObject<Map<string, TerminalHandle>>;
  settings: Settings;
  extraKeywords?: { text: string; color: string; enabled: boolean }[];
  style?: React.CSSProperties;
  saved: () => void;
  report: (error: string) => void;
  onDirectory: (serverId: string, dir: string) => void;
  onMirrorInput: (paneId: string, text: string) => void;
  onSessionChange: (paneId: string, sessionId: string | null) => void;
  onOpenSnippets: () => void;
  onToggleSyncInput: () => void;
  onToggleBroadcastBar: () => void;
  onOpenSftp?: () => void;
}) {
  const element = useRef<HTMLDivElement>(null);
  const terminal = useRef<Terminal | null>(null);
  const fit = useRef<FitAddon | null>(null);
  const session = useRef<string | null>(null);
  const preferences = useRef(settings); preferences.current = settings;
  const focusState = useRef(false); focusState.current = active && focused;
  const mirrorRef = useRef(onMirrorInput); mirrorRef.current = onMirrorInput;
  const sessionChangeRef = useRef(onSessionChange); sessionChangeRef.current = onSessionChange;
  const reconnectTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const [status, setStatus] = useState('正在连接');
  const [attempt, setAttempt] = useState(0);
  const search = useRef<SearchAddon | null>(null);
  const [finding, setFinding] = useState(false);
  const [query, setQuery] = useState('');
  const [ctxMenu, setCtxMenu] = useState<ContextMenuState | null>(null);
  const [pendingPaste, setPendingPaste] = useState<string | null>(null);

  const resolvedTheme = useMemo(() => {
    const base = terminalTheme(settings);
    return settings.backgroundImage ? { ...base, background: 'rgba(0,0,0,0)' } : base;
  }, [settings]);

  const pasteWithGuard = (text: string) => {
    if (!text) return;
    const lines = text.split(/\r\n|\r|\n/).length;
    if (lines > 3) {
      setPendingPaste(text);
    } else {
      terminal.current?.paste(text);
    }
  };

  useEffect(() => {
    if (!element.current) return;
    let disposed = false;
    let ended = false;
    let input = Promise.resolve();
    const term = new Terminal({ fontFamily: settings.fontFamily, fontSize: settings.fontSize, allowProposedApi: true, allowTransparency: true, cursorStyle: settings.cursorStyle, cursorBlink: settings.cursorBlink, scrollback: settings.scrollback, theme: resolvedTheme });
    const addon = new FitAddon();
    terminal.current = term; fit.current = addon;
    const searchAddon = new SearchAddon(); search.current = searchAddon; term.loadAddon(searchAddon);
    term.loadAddon(addon); term.open(element.current); addon.fit();
    const token = `${tab.token}-${attempt}`;
    const channel = new Channel<TerminalEvent>();
    channel.onmessage = event => {
      if (disposed) return;
      if (event.kind === 'data') {
        term.write(new Uint8Array(event.bytes), () => {
          if (!disposed) void invoke('acknowledge', { token, bytes: event.bytes.length }).catch(report);
        });
      } else {
        ended = true;
        session.current = null;
        sessionChangeRef.current(tab.token, null);
        setStatus('连接已关闭');
        if (preferences.current.reconnect && tab.server.id !== '__local__') {
          reconnectTimer.current = setTimeout(() => { if (!disposed) setAttempt(value => value + 1); }, preferences.current.reconnectInterval * 1000);
        }
      }
    };
    let fitFrame = 0;
    let resizeTimer: ReturnType<typeof setTimeout> | undefined;
    let lastSent = '';
    const sendResize = (cols: number, rows: number, immediate = false) => {
      const id = session.current;
      if (!id) return;
      const sig = `${id}:${cols}x${rows}`;
      if (sig === lastSent && !immediate) return;
      clearTimeout(resizeTimer);
      const emit = () => {
        if (disposed || !session.current || session.current !== id) return;
        lastSent = sig;
        void invoke('resize', { id, cols, rows }).catch(error => { if (!disposed) report(message(error)); });
      };
      if (immediate) emit();
      else resizeTimer = setTimeout(emit, 100);
    };
    const resize = (immediate = false) => {
      if (!element.current?.offsetWidth) return;
      cancelAnimationFrame(fitFrame);
      const runFit = () => {
        if (disposed || !element.current?.offsetWidth) return;
        addon.fit();
        sendResize(term.cols, term.rows, immediate);
      };
      if (immediate) runFit();
      else fitFrame = requestAnimationFrame(runFit);
    };
    void Promise.all(['Maple Mono', 'Maple Mono Normal'].flatMap(family => [400, 700].flatMap(weight => ['normal', 'italic'].map(style => document.fonts.load(`${style} ${weight} ${settings.fontSize}px "${family}"`))))).then(() => { if (!disposed) { resize(false); term.refresh(0, term.rows - 1); } }).catch(error => { if (!disposed) report(message(error)); });
    const observer = new ResizeObserver(() => resize(false)); observer.observe(element.current);
    const dimensions = term.onResize(({ cols, rows }) => sendResize(cols, rows, false));
    const sendBytes = (text: string) => {
      const id = session.current;
      if (!id) return;
      input = input.then(() => invoke<void>('terminal_write', { id, bytes: Array.from(new TextEncoder().encode(text)) })).catch(error => { if (!disposed) report(message(error)); });
    };
    const subscription = term.onData(text => {
      sendBytes(text);
      mirrorRef.current(tab.token, text);
    });
    const hostEl = element.current;
    const onPasteCapture = (event: ClipboardEvent) => {
      const pasted = event.clipboardData?.getData('text/plain') || '';
      if (pasted && pasted.split(/\r\n|\r|\n/).length > 3) {
        event.preventDefault();
        event.stopPropagation();
        setPendingPaste(pasted);
      }
    };
    hostEl.addEventListener('paste', onPasteCapture, true);
    term.attachCustomKeyEventHandler(event => {
      if (event.type === 'keydown' && actionFor(event, preferences.current.bindings)) return false;
      if (event.type === 'keydown' && event.ctrlKey && event.shiftKey && event.code === 'KeyV') {
        void navigator.clipboard.readText().then(pasteWithGuard).catch(error => report(message(error)));
        return false;
      }
      if (event.type === 'keydown' && event.ctrlKey && event.shiftKey && event.code === 'KeyC') {
        void navigator.clipboard.writeText(term.getSelection()).catch(error => report(message(error)));
        return false;
      }
      return true;
    });
    handles.current.set(tab.token, {
      focus: () => term.focus(),
      find: () => setFinding(value => !value),
      clear: () => term.clear(),
      reconnect: () => setAttempt(value => value + 1),
      paste: text => term.paste(text),
      writeDirect: text => sendBytes(text),
      context: () => { const buffer = term.buffer.active; return Array.from({ length: Math.min(buffer.length, 80) }, (_, index) => buffer.getLine(Math.max(0, buffer.length - 80) + index)?.translateToString(true) || '').join('\n').slice(-16000); },
      hasSelection: () => term.hasSelection(),
      getSelection: () => term.getSelection(),
      selectAll: () => term.selectAll(),
    });
    const selection = term.onSelectionChange(() => { if (preferences.current.selectToCopy && term.hasSelection()) void navigator.clipboard.writeText(term.getSelection()).catch(() => {}); });
    let osc7Timer: ReturnType<typeof setTimeout> | undefined;
    const osc7Disposable = term.parser.registerOscHandler(7, data => {
      if (tab.server.id === '__local__' || !focusState.current) return false;
      const parsed = parseOsc7Directory(data);
      if (!parsed) return false;
      clearTimeout(osc7Timer);
      osc7Timer = setTimeout(() => { if (!disposed) onDirectory(tab.server.id, parsed); }, 250);
      return true;
    });
    setStatus('正在连接');
    void invoke<string>('connect', { token, serverId: tab.server.id, output: channel, temporary: tab.temporary || null }).then(id => {
      if (disposed || ended) { void invoke('disconnect', { token }).catch(() => {}); return; }
      session.current = id;
      sessionChangeRef.current(tab.token, id);
      setStatus('已连接');
      resize(true);
      if (focusState.current) term.focus();
    }).catch(error => { if (!disposed) { setStatus('连接失败'); report(message(error)); } });
    return () => {
      disposed = true;
      session.current = null;
      sessionChangeRef.current(tab.token, null);
      cancelAnimationFrame(fitFrame);
      clearTimeout(resizeTimer);
      clearTimeout(reconnectTimer.current);
      clearTimeout(osc7Timer);
      osc7Disposable.dispose();
      hostEl.removeEventListener('paste', onPasteCapture, true);
      handles.current.delete(tab.token);
      selection.dispose();
      observer.disconnect();
      subscription.dispose();
      dimensions.dispose();
      term.dispose();
      terminal.current = null;
      fit.current = null;
      void invoke('disconnect', { token }).catch(report);
    };
  }, [tab.token, attempt]);

  useEffect(() => { if (active) { fit.current?.fit(); if (focused) terminal.current?.focus(); } }, [active, focused]);
  useEffect(() => { if (terminal.current) { Object.assign(terminal.current.options, { fontSize: settings.fontSize, fontFamily: settings.fontFamily, cursorStyle: settings.cursorStyle, cursorBlink: settings.cursorBlink, scrollback: settings.scrollback, theme: resolvedTheme }); fit.current?.fit(); } }, [settings, resolvedTheme]);
  useEffect(() => {
    const term = terminal.current; if (!term) return;
    let decorations: { dispose: () => void }[] = []; let frame = 0;
    const highlight = () => {
      decorations.forEach(item => item.dispose()); decorations = [];
      const buffer = term.buffer.active;
      for (let y = buffer.viewportY; y < Math.min(buffer.length, buffer.viewportY + term.rows); y++) {
        const line = buffer.getLine(y); if (!line) continue;
        let text = ''; const cells: { start: number; end: number; column: number; width: number }[] = [];
        for (let x = 0; x < line.length; x++) { const cell = line.getCell(x); if (!cell || cell.getWidth() === 0) continue; const value = cell.getChars() || ' '; cells.push({ start: text.length, end: text.length + value.length, column: x, width: cell.getWidth() }); text += value; }
        for (const rule of [...settings.keywords, ...extraKeywords].filter(rule => rule.enabled && rule.text)) {
          let matches: RegExpMatchArray[]; try { matches = Array.from(text.matchAll(new RegExp(rule.text, 'gi'))).filter(match => match[0].length).slice(0, 100); } catch { continue; }
          for (const match of matches) {
            const index = match.index!; const first = cells.find(cell => cell.end > index), last = cells.find(cell => cell.end >= index + match[0].length);
            if (!first || !last) continue;
            const marker = term.registerMarker(y - buffer.baseY - buffer.cursorY); if (!marker) continue;
            const decoration = term.registerDecoration({ marker, x: first.column, width: last.column + last.width - first.column, foregroundColor: rule.color, layer: 'top' });
            decorations.push(marker); if (decoration) decorations.push(decoration);
          }
        }
      }
    };
    const schedule = () => { cancelAnimationFrame(frame); frame = requestAnimationFrame(highlight); };
    const writing = term.onWriteParsed(schedule), scrolling = term.onScroll(schedule), resizing = term.onResize(schedule); schedule();
    return () => { cancelAnimationFrame(frame); writing.dispose(); scrolling.dispose(); resizing.dispose(); decorations.forEach(item => item.dispose()); };
  }, [settings.keywords, extraKeywords, attempt]);

  const baseBg = terminalTheme(settings).background || '#14181e';
  const hasSelection = !!terminal.current?.hasSelection();
  const isRemoteSaved = tab.server.id !== '__local__' && !tab.temporary;
  const pendingLineCount = pendingPaste ? pendingPaste.split(/\r\n|\r|\n/).length : 0;

  return (
    <section
      className={`terminal-pane ${active ? 'active' : ''} ${broadcastTargeted ? 'broadcast-target' : ''}`}
      onPointerDown={focus}
      data-focused={focused}
      aria-hidden={!active}
      style={{ background: baseBg, ...style }}
    >
      {settings.backgroundImage && (
        <div className="terminal-wallpaper" aria-hidden="true">
          <img src={settings.backgroundImage} alt="" style={{ filter: `blur(${settings.backgroundBlurRadius ?? 6}px)` }} />
          <div className="terminal-wallpaper-scrim" style={{ background: baseBg, opacity: settings.backgroundDimming ?? 0.78 }} />
        </div>
      )}
      <div className="session-toolbar">
        <span><i className={status === '已连接' ? 'dot online' : 'dot'} />{status}</span>
        <code>{tab.server.id === '__local__' ? '本地 PowerShell' : `${tab.server.username}@${tab.server.host}:${tab.server.port}`}</code>
        {tab.temporary && (
          <button disabled={!session.current} onClick={() => { const name = window.prompt('保存服务器名称', tab.server.name); if (name?.trim() && session.current) void request('server.promote', { id: session.current, input: { connection: tab.temporary, name, folder_id: null, tag_ids: [] } }).then(saved).catch(error => report(message(error))); }}>保存服务器</button>
        )}
        <button onClick={() => setFinding(value => !value)}>搜索</button>
        <button onClick={() => terminal.current?.clear()}>清屏</button>
        <button onClick={() => setAttempt(value => value + 1)}>重新连接</button>
      </div>
      {finding && (
        <form className="terminal-search" onSubmit={event => { event.preventDefault(); search.current?.findNext(query); }}>
          <input aria-label="搜索终端文本" autoFocus value={query} onChange={event => { setQuery(event.target.value); search.current?.findNext(event.target.value, { incremental: true }); }} />
          <button type="button" onClick={() => search.current?.findPrevious(query)}>上一个</button>
          <button>下一个</button>
          <button type="button" onClick={() => setFinding(false)}>关闭搜索</button>
        </form>
      )}
      <div
        className="terminal"
        ref={element}
        onContextMenu={event => {
          event.preventDefault();
          focus();
          setCtxMenu({ x: event.clientX, y: event.clientY, label: '终端操作' });
        }}
      />

      <ContextMenu state={ctxMenu} onClose={() => setCtxMenu(null)}>
        <button role="menuitem" disabled={!hasSelection} onClick={() => { setCtxMenu(null); const text = terminal.current?.getSelection() || ''; if (text) void navigator.clipboard.writeText(text).catch(err => report(message(err))); }}>复制</button>
        <button role="menuitem" onClick={() => { setCtxMenu(null); void navigator.clipboard.readText().then(pasteWithGuard).catch(err => report(message(err))); }}>粘贴</button>
        <div className="asset-menu-divider" />
        <button role="menuitem" onClick={() => { setCtxMenu(null); terminal.current?.selectAll(); }}>全选</button>
        <button role="menuitem" onClick={() => { setCtxMenu(null); terminal.current?.clear(); }}>清屏</button>
        <button role="menuitem" onClick={() => { setCtxMenu(null); setFinding(v => !v); }}>搜索</button>
        <div className="asset-menu-divider" />
        <button role="menuitem" onClick={() => { setCtxMenu(null); onOpenSnippets(); }}>插入命令片段…</button>
        <button role="menuitem" onClick={() => { setCtxMenu(null); onToggleSyncInput(); }}>{syncInputEnabled ? '关闭实时同步输入' : '开启实时同步输入'}</button>
        <button role="menuitem" onClick={() => { setCtxMenu(null); onToggleBroadcastBar(); }}>{broadcastBarOpen ? '收起群发命令栏' : '打开群发命令栏'}</button>
        {isRemoteSaved && onOpenSftp && <button role="menuitem" onClick={() => { setCtxMenu(null); onOpenSftp(); }}>打开 SFTP</button>}
        <button role="menuitem" onClick={() => { setCtxMenu(null); setAttempt(v => v + 1); }}>重新连接</button>
      </ContextMenu>

      {pendingPaste !== null && (
        <ModalScrim dismissible onClose={() => setPendingPaste(null)}>
          <section className="dialog" role="dialog" aria-modal="true" aria-label="粘贴多行内容">
            <h2>粘贴多行内容</h2>
            <p className="muted">即将粘贴 {pendingLineCount} 行内容到终端，是否继续？</p>
            <pre className="result-output" style={{ maxHeight: 160 }}>{pendingPaste.slice(0, 800)}</pre>
            <div className="dialog-actions">
              <button type="button" onClick={() => setPendingPaste(null)}>取消</button>
              <button type="button" className="primary" onClick={() => { const text = pendingPaste; setPendingPaste(null); terminal.current?.paste(text); }}>粘贴</button>
            </div>
          </section>
        </ModalScrim>
      )}
    </section>
  );
}

function Files({
  server,
  close,
  visible,
  syncedDir,
  dockPlacement,
  onToggleDock,
  bottomHeight,
  onResizeBottom,
  dirCache,
  onCacheDir,
  onSendCd,
}: {
  server: Server;
  close: () => void;
  visible: boolean;
  syncedDir?: string;
  dockPlacement: 'right' | 'bottom';
  onToggleDock: () => void;
  bottomHeight: number;
  onResizeBottom: (height: number) => void;
  dirCache: Record<string, Entry[]>;
  onCacheDir: (key: string, entries: Entry[]) => void;
  onSendCd?: (dir: string) => void;
}) {
  const panel = useRef<HTMLElement>(null);
  const dropHandler = useRef<(paths: string[]) => void>(() => {});
  const [dropActive, setDropActive] = useState(false);
  const [path, setPath] = useState('.');
  const [pathHistory, setPathHistory] = useState<string[]>(['.']);
  const [entries, setEntries] = useState<Entry[]>([]);
  const [error, setError] = useState('');
  const [followDir, setFollowDir] = useState(true);
  const [editor, setEditor] = useState<EditorDoc | null>(null);
  const [tailOfferPath, setTailOfferPath] = useState<string | null>(null);
  const [hidden, setHidden] = useState(false);
  const [sort, setSort] = useState<'name' | 'size' | 'modified'>('name');
  const [sortAsc, setSortAsc] = useState(true);
  const [filter, setFilter] = useState('');
  const [selectedPath, setSelectedPath] = useState('');
  const [fileMenu, setFileMenu] = useState<(ContextMenuState & { entry: Entry }) | null>(null);
  type QueuedTransfer = { key: string; local: string; remote: string; upload: boolean; overwrite: boolean; isDir?: boolean; state: string; progress: string };
  const [queue, setQueue] = useState<QueuedTransfer[]>([]);
  const transferring = useRef(false);
  const activeTransfer = useRef<string | null>(null);
  const mounted = useRef(true);
  useEffect(() => () => { mounted.current = false; if (activeTransfer.current) void invoke('cancel_transfer', { id: activeTransfer.current }).catch(() => {}); }, []);
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState('');
  const [transferId, setTransferId] = useState<string | null>(null);

  async function load(next: string, forceFresh = false, recordHistory = true) {
    const cacheKey = `${server.id}::${next}`;
    const cached = !forceFresh ? dirCache[cacheKey] : undefined;
    if (recordHistory) {
      setPathHistory(prev => prev.at(-1) === next ? prev : [...prev.slice(-29), next]);
    }
    if (cached) {
      setEntries(cached);
      setPath(next);
      setError('');
      try {
        const fresh = await invoke<Entry[]>('files', { serverId: server.id, path: next });
        if (mounted.current) {
          onCacheDir(cacheKey, fresh);
          setEntries(fresh);
        }
      } catch {}
      return;
    }
    setBusy(true); setError('');
    try {
      const result = await invoke<Entry[]>('files', { serverId: server.id, path: next });
      onCacheDir(cacheKey, result);
      setEntries(result);
      setPath(next);
    } catch (error) { setError(message(error)); } finally { setBusy(false); }
  }

  function goBack() {
    if (pathHistory.length < 2) return;
    const nextHistory = pathHistory.slice(0, -1);
    const prev = nextHistory[nextHistory.length - 1];
    setPathHistory(nextHistory);
    void load(prev, false, false);
  }

  const breadcrumbs = useMemo(() => {
    if (!path || path === '.') return [{ label: '~', fullPath: '.' }];
    if (path === '/') return [{ label: '/', fullPath: '/' }];
    const parts = path.split('/').filter(Boolean);
    const segs = [{ label: '/', fullPath: '/' }];
    let acc = '';
    for (const part of parts) {
      acc += `/${part}`;
      segs.push({ label: part, fullPath: acc });
    }
    return segs;
  }, [path]);

  useEffect(() => { void load('.', false, false); setPathHistory(['.']); }, [server.id]);
  useEffect(() => { if (followDir && syncedDir && syncedDir !== path && !busy && !transferId) void load(syncedDir); }, [syncedDir, followDir]);
  useEffect(() => {
    if (transferring.current) return;
    const item = queue.find(item => item.state === '等待'); if (!item) return;
    transferring.current = true;
    const update = (state: string, progressText: string) => { if (mounted.current) setQueue(items => items.map(value => value.key === item.key ? { ...value, state, progress: progressText } : value)); };
    void (async () => {
      let lastBytes = 0;
      let lastTime = Date.now();
      try {
        update('传输中', item.isDir ? 'tar.gz 打包传输中…' : '准备传输…');
        const id = await invoke<string>('reserve_transfer'); activeTransfer.current = id; setTransferId(id);
        if (!mounted.current) { await invoke('cancel_transfer', { id }); return; }
        const channel = new Channel<[number, number]>();
        channel.onmessage = ([done, total]) => {
          const now = Date.now();
          const dt = (now - lastTime) / 1000;
          const speed = dt > 0.15 ? formatSpeed((done - lastBytes) / dt) : '';
          if (dt > 0.15) { lastBytes = done; lastTime = now; }
          const pct = total ? `${Math.round(done / total * 100)}% · ` : '';
          const sizeStr = `${(done / 1024).toFixed(0)} KB`;
          update('传输中', `${pct}${sizeStr}${speed ? ` · ${speed}` : ''}`);
        };
        if (item.isDir) {
          await invoke('transfer_dir_packed', { id, serverId: server.id, localPath: item.local, remotePath: item.remote, upload: item.upload, progress: channel });
        } else {
          await invoke('transfer', { request: { id, server_id: server.id, local_path: item.local, remote_path: item.remote, upload: item.upload, overwrite: item.overwrite }, progress: channel });
        }
        update('完成', '传输完成');
        if (mounted.current) await load(path, true, false);
      } catch (error) { update('未完成', message(error)); }
      finally { activeTransfer.current = null; transferring.current = false; if (mounted.current) { setTransferId(null); setQueue(items => [...items]); } }
    })();
  }, [queue]);

  function enqueue(paths: string[], upload: boolean, entry?: Entry, isDir = false) {
    const items: QueuedTransfer[] = [];
    for (const local of paths) {
      const name = local.split(/[\\/]/).pop()!;
      const remote = isDir
        ? (upload ? path : entry!.path)
        : (upload ? `${path.replace(/\/$/, '')}/${name}` : entry!.path);
      const overwrite = upload && !isDir ? entries.some(e => e.name === name) : true;
      if (upload && !isDir && overwrite && !window.confirm(`覆盖远程文件“${remote}”？`)) continue;
      items.push({ key: crypto.randomUUID(), local, remote, upload, overwrite, isDir, state: '等待', progress: '' });
    }
    setQueue(queue => [...queue, ...items]);
  }

  dropHandler.current = paths => { if (visible && !busy && !editor) enqueue(paths, true); };
  useEffect(() => {
    let disposed = false; const cleanup: (() => void)[] = [];
    const inside = (position: { x: number; y: number }) => { const box = panel.current?.getBoundingClientRect(); const x = position.x / window.devicePixelRatio, y = position.y / window.devicePixelRatio; return !!box && box.width > 0 && x >= box.left && x <= box.right && y >= box.top && y <= box.bottom; };
    const register = <T,>(name: string, callback: (payload: T) => void) => void listen<T>(name, event => callback(event.payload)).then(off => { if (disposed) off(); else cleanup.push(off); }).catch(error => setError(message(error)));
    register<{ position: { x: number; y: number } }>('tauri://drag-over', data => setDropActive(inside(data.position)));
    register<{ paths: string[]; position: { x: number; y: number } }>('tauri://drag-drop', data => { setDropActive(false); if (inside(data.position)) dropHandler.current(data.paths); });
    register('tauri://drag-leave', () => setDropActive(false));
    return () => { disposed = true; cleanup.forEach(off => off()); };
  }, []);

  async function transfer(upload: boolean, entry?: Entry, isDir = false) {
    setError('');
    try {
      const chosen = isDir
        ? await open({ multiple: false, directory: true })
        : (upload ? await open({ multiple: true, directory: false }) : await save({ defaultPath: entry?.name }));
      if (chosen) enqueue(Array.isArray(chosen) ? chosen : [chosen], upload, entry, isDir);
    } catch (error) { setError(message(error)); }
  }

  async function openTailPreview(targetPath: string) {
    setBusy(true); setError(''); setTailOfferPath(null);
    try {
      const content = await request<string>('sftp.read_tail', { server_id: server.id, path: targetPath, max_bytes: 256 * 1024 });
      setEditor({ path: targetPath, content, original: content, sha256: '', readOnlyTail: true });
    } catch (err) { setError(message(err)); } finally { setBusy(false); }
  }

  async function fileAction(action: string, entry?: Entry) {
    setError(''); setTailOfferPath(null);
    let args: Record<string, unknown> = { server_id: server.id, path: entry?.path || path };
    if (action === 'mkdir') { const name = window.prompt('新目录名称'); if (!name?.trim()) return; args.path = `${path.replace(/\/$/, '')}/${name}`; }
    if (action === 'rename') { const name = window.prompt('新的完整路径', entry?.path); if (!name?.trim() || name === entry?.path) return; args.new_path = name; }
    if (action === 'remove') { if (!window.confirm(entry?.is_dir ? `递归删除目录“${entry.path}”及其全部内容？` : `删除“${entry?.path}”？`)) return; args.is_dir = entry?.is_dir; }
    setBusy(true);
    try {
      if (action === 'read') {
        const doc = await request<{ path: string; content: string; sha256: string; permissions?: number }>('sftp.read_document', args);
        setEditor({ path: doc.path, content: doc.content, original: doc.content, sha256: doc.sha256, permissions: doc.permissions, conflict: false });
      } else {
        await request(`sftp.${action}`, args);
        await load(path, true, false);
      }
    } catch (err) {
      const msg = message(err);
      setError(msg);
      if (action === 'read' && entry && (msg.includes('过大') || msg.includes('2 MB') || msg.includes('limit'))) {
        setTailOfferPath(entry.path);
      }
    } finally { setBusy(false); }
  }

  async function saveEditor(force = false) {
    if (!editor) return;
    setBusy(true); setError('');
    try {
      const res = await request<{ status: 'saved' | 'conflict'; sha256?: string }>('sftp.save_document', { server_id: server.id, path: editor.path, content: editor.content, expected_sha256: force ? null : editor.sha256 });
      if (res.status === 'conflict') {
        setEditor({ ...editor, conflict: true });
        setError('远端文件已被其他进程修改，请选择重新加载或强制覆盖');
      } else {
        setEditor({ ...editor, original: editor.content, sha256: res.sha256 || editor.sha256, conflict: false });
        setProgress('文件已安全原子保存');
      }
    } catch (error) { setError(message(error)); } finally { setBusy(false); }
  }

  const bottomDrag = useRef<{ startY: number; startH: number } | null>(null);
  const bottomStyle: React.CSSProperties | undefined = dockPlacement === 'bottom'
    ? { height: bottomHeight, display: visible ? undefined : 'none' }
    : { display: visible ? undefined : 'none' };

  const visibleEntries = entries
    .filter(entry => (hidden || !entry.name.startsWith('.')) && entry.name.toLowerCase().includes(filter.toLowerCase()))
    .sort((a, b) => {
      if (a.is_dir !== b.is_dir) return Number(b.is_dir) - Number(a.is_dir);
      let cmp = 0;
      if (sort === 'size') cmp = a.size - b.size || a.name.localeCompare(b.name);
      else if (sort === 'modified') cmp = (a.modified || '').localeCompare(b.modified || '') || a.name.localeCompare(b.name);
      else cmp = a.name.localeCompare(b.name);
      return sortAsc ? cmp : -cmp;
    });

  return (
    <aside ref={panel} className={`files ${dockPlacement === 'bottom' ? 'bottom-dock' : ''} ${dropActive ? 'drop-active' : ''}`} style={bottomStyle}>
      {dockPlacement === 'bottom' && (
        <div
          className="sftp-bottom-resizer"
          role="separator"
          aria-label="调整底部 SFTP 高度"
          aria-orientation="horizontal"
          aria-valuenow={bottomHeight}
          aria-valuemin={220}
          aria-valuemax={540}
          tabIndex={0}
          onDoubleClick={() => onResizeBottom(280)}
          onKeyDown={e => {
            if (e.key === 'ArrowUp') { e.preventDefault(); onResizeBottom(bottomHeight + 20); }
            if (e.key === 'ArrowDown') { e.preventDefault(); onResizeBottom(bottomHeight - 20); }
          }}
          onPointerDown={e => {
            e.preventDefault();
            bottomDrag.current = { startY: e.clientY, startH: bottomHeight };
            e.currentTarget.setPointerCapture(e.pointerId);
          }}
          onPointerMove={e => {
            if (!e.currentTarget.hasPointerCapture(e.pointerId) || !bottomDrag.current) return;
            onResizeBottom(bottomDrag.current.startH + (bottomDrag.current.startY - e.clientY));
          }}
          onPointerUp={e => {
            bottomDrag.current = null;
            e.currentTarget.releasePointerCapture(e.pointerId);
          }}
        />
      )}
      <div className="dialog-heading">
        <h2>SFTP 文件</h2>
        <div className="toolbar">
          <button type="button" title={dockPlacement === 'right' ? '切换到底部停靠' : '切换到右侧停靠'} onClick={onToggleDock}>{dockPlacement === 'right' ? '底部停靠' : '右侧停靠'}</button>
          <button type="button" onClick={() => void load(path, true, false)} disabled={busy || !!transferId} title="刷新目录">刷新</button>
          <button type="button" onClick={close} aria-label="关闭文件面板">×</button>
        </div>
      </div>

      <div className="toolbar">
        <small className="muted">拖入本地文件可上传</small>
        <label className="check"><input type="checkbox" checked={followDir} onChange={e => setFollowDir(e.target.checked)} />跟随终端目录</label>
      </div>

      <div className="sftp-breadcrumbs" aria-label="路径面包屑">
        {breadcrumbs.map((seg, i) => (
          <React.Fragment key={seg.fullPath}>
            {i > 0 && <span className="crumb-sep">›</span>}
            <button type="button" disabled={busy || !!transferId} onClick={() => void load(seg.fullPath)}>{seg.label}</button>
          </React.Fragment>
        ))}
      </div>

      <form className="path" onSubmit={event => { event.preventDefault(); void load(path, true); }}>
        <input aria-label="远程目录" disabled={busy || !!transferId} value={path} onChange={event => setPath(event.target.value)} />
        <button disabled={busy || !!transferId}>前往</button>
      </form>

      <div className="file-actions">
        <button type="button" disabled={busy || !!transferId || pathHistory.length < 2} onClick={goBack}>后退</button>
        <button type="button" disabled={busy || !!transferId} onClick={() => void load(`${path}/..`)}>上一级</button>
        <button type="button" disabled={busy || !!transferId} onClick={() => void load('.')}>主目录</button>
        {onSendCd && <button type="button" disabled={busy} onClick={() => onSendCd(path)} title="在当前终端中 cd 到此目录">终端 cd</button>}
        <button type="button" disabled={busy} onClick={() => void transfer(true)}>上传文件</button>
        <button type="button" disabled={busy} onClick={() => void transfer(true, undefined, true)}>上传文件夹</button>
        <button type="button" disabled={busy || !!transferId} onClick={() => void fileAction('mkdir')}>新建目录</button>
      </div>

      <div className="toolbar">
        <label><input type="checkbox" checked={hidden} onChange={event => setHidden(event.target.checked)} />隐藏文件</label>
        <input aria-label="搜索文件" placeholder="搜索文件" value={filter} onChange={event => setFilter(event.target.value)} />
        <select aria-label="文件排序" value={sort} onChange={event => setSort(event.target.value as 'name' | 'size' | 'modified')}>
          <option value="name">名称</option>
          <option value="size">大小</option>
          <option value="modified">修改时间</option>
        </select>
        <button type="button" title={sortAsc ? '升序' : '降序'} aria-label="切换排序方向" onClick={() => setSortAsc(v => !v)}>{sortAsc ? '↑' : '↓'}</button>
      </div>

      {error && (
        <div className="error" role="alert">
          {error}
          {tailOfferPath && <div style={{ marginTop: 6 }}><button type="button" onClick={() => void openTailPreview(tailOfferPath)}>只读尾读 256KB 预览</button></div>}
        </div>
      )}

      {busy ? <p className="muted">读取目录中…</p> : (
        <div className="file-list">
          {visibleEntries.length === 0 && <p className="muted">此目录为空</p>}
          {visibleEntries.map(entry => {
            const isSelected = selectedPath === entry.path;
            return (
              <div
                key={entry.path}
                className={`file-item ${isSelected ? 'selected' : ''}`}
                onContextMenu={event => {
                  event.preventDefault();
                  setSelectedPath(entry.path);
                  setFileMenu({ x: event.clientX, y: event.clientY, label: `${entry.name} 操作`, entry });
                }}
              >
                <button
                  className="file-row"
                  aria-label={entry.is_dir ? `▸ ${entry.name} 目录` : `↓ ${entry.name}`}
                  disabled={busy || !!transferId}
                  onClick={() => {
                    setSelectedPath(entry.path);
                    if (entry.is_dir) void load(entry.path);
                  }}
                  onDoubleClick={() => {
                    if (entry.is_dir) void load(entry.path);
                    else if (isTextEntry(entry)) void fileAction('read', entry);
                    else void transfer(false, entry);
                  }}
                >
                  <span className="file-name">{entry.is_dir ? '▸' : '↓'} {entry.name}</span>
                  <span className="file-meta">
                    <small>{entry.is_dir ? '目录' : `${(entry.size / 1024).toFixed(1)} KB`}</small>
                    {dockPlacement === 'bottom' && <small>{shortModified(entry.modified)}</small>}
                    {entry.permissions && <small className="mono">{entry.permissions}</small>}
                  </span>
                </button>
                <div className="file-controls hover-actions">
                  {entry.is_dir ? (
                    <>
                      {onSendCd && <button type="button" disabled={busy} onClick={() => onSendCd(entry.path)}>cd</button>}
                      <button type="button" disabled={busy} onClick={() => void transfer(false, entry, true)}>打包下载</button>
                    </>
                  ) : (
                    <>
                      {isTextEntry(entry) && <button type="button" disabled={busy || !!transferId} onClick={() => void fileAction('read', entry)}>编辑</button>}
                      <button type="button" disabled={busy} onClick={() => void transfer(false, entry)}>下载</button>
                    </>
                  )}
                  <button type="button" disabled={busy || !!transferId} onClick={() => void fileAction('rename', entry)}>重命名</button>
                  <button type="button" disabled={busy || !!transferId} onClick={() => void fileAction('remove', entry)}>删除</button>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {!!queue.length && (
        <details className="transfer-queue" open>
          <summary>传输队列 · {queue.filter(item => item.state === '完成').length}/{queue.length}</summary>
          {queue.map(item => (
            <div className="row" key={item.key}>
              <span>
                {item.upload ? '↑' : '↓'} {item.isDir ? `${item.local.split(/[\\/]/).pop() || item.remote}` : item.remote.split('/').pop()}
                {item.isDir && <span className="stat-badge" style={{ marginLeft: 5 }}>tar.gz</span>}
                <small>{item.state} · {item.progress}</small>
              </span>
              {item.state === '未完成' && <button onClick={() => setQueue(items => items.map(value => value.key === item.key ? { ...value, state: '等待', progress: '' } : value))}>重试</button>}
              {item.state === '等待' && <button onClick={() => setQueue(items => items.filter(value => value.key !== item.key))}>移除</button>}
            </div>
          ))}
          <button onClick={() => setQueue(items => items.filter(item => ['等待', '传输中'].includes(item.state)))}>清理已结束传输</button>
        </details>
      )}

      <footer>
        {progress}
        {transferId && <button onClick={() => void invoke('cancel_transfer', { id: transferId }).catch(error => setError(message(error)))}>取消传输</button>}
      </footer>

      <ContextMenu state={fileMenu} onClose={() => setFileMenu(null)}>
        {fileMenu && (
          <>
            {fileMenu.entry.is_dir ? (
              <>
                <button role="menuitem" onClick={() => { const e = fileMenu.entry; setFileMenu(null); void load(e.path); }}>打开目录</button>
                {onSendCd && <button role="menuitem" onClick={() => { const e = fileMenu.entry; setFileMenu(null); onSendCd(e.path); }}>在终端中 cd 到此目录</button>}
                <button role="menuitem" onClick={() => { const e = fileMenu.entry; setFileMenu(null); void transfer(false, e, true); }}>打包下载 (tar.gz)</button>
              </>
            ) : (
              <>
                <button role="menuitem" onClick={() => { const e = fileMenu.entry; setFileMenu(null); void fileAction('read', e); }}>编辑文本</button>
                <button role="menuitem" onClick={() => { const e = fileMenu.entry; setFileMenu(null); void transfer(false, e); }}>下载文件</button>
              </>
            )}
            <div className="asset-menu-divider" />
            <button role="menuitem" onClick={() => { const p = fileMenu.entry.path; setFileMenu(null); void navigator.clipboard.writeText(p).then(() => setProgress('已复制完整路径')); }}>复制完整路径</button>
            <button role="menuitem" disabled={busy || !!transferId} onClick={() => { const e = fileMenu.entry; setFileMenu(null); void fileAction('rename', e); }}>重命名</button>
            <div className="asset-menu-divider" />
            <button role="menuitem" className="danger-item" disabled={busy || !!transferId} onClick={() => { const e = fileMenu.entry; setFileMenu(null); void fileAction('remove', e); }}>删除</button>
          </>
        )}
      </ContextMenu>

      {visible && editor && (
        <CodeEditorModal
          editor={editor}
          busy={busy}
          error={error}
          onChange={content => setEditor({ ...editor, content })}
          onSave={force => void saveEditor(force)}
          onReload={() => void fileAction('read', { name: editor.path.split('/').pop() || '', path: editor.path, is_dir: false, size: 0, permissions: '' })}
          onClose={() => setEditor(null)}
        />
      )}
    </aside>
  );
}

function App() {
  const databaseContexts = useRef(new Map<string, string>());
  const [databaseTabs, setDatabaseTabs] = useState<{ id: string; name: string }[]>([]);
  const [pluginTabs, setPluginTabs] = useState<ActivePluginWorkspaceTab[]>([]);
  const [servers, setServers] = useState<Server[]>([]);
  const [tabs, setTabs] = useState<Tab[]>([]);
  const [active, setActive] = useState('');
  const [liveSessions, setLiveSessions] = useState<Record<string, string>>({});
  const [sshTraffic, setSshTraffic] = useState<{ read: number; written: number } | null>(null);
  const [pendingCloseTab, setPendingCloseTab] = useState<Tab | null>(null);
  const [tabMenu, setTabMenu] = useState<(ContextMenuState & { kind: 'terminal' | 'database' | 'plugin'; id: string }) | null>(null);
  const [quick, setQuick] = useState('');
  const [quickOpen, setQuickOpen] = useState(false);
  const [adding, setAdding] = useState(false);
  const [error, setError] = useState('');
  const [fileServer, setFileServer] = useState<Server | null>(null);
  const [fileContexts, setFileContexts] = useState<Server[]>([]);
  const [syncedDirs, setSyncedDirs] = useState<Record<string, string>>({});
  const [dirCache, setDirCache] = useState<Record<string, Entry[]>>({});
  const clampSftpBottomHeight = (h: number) => {
    const max = Math.min(540, Math.max(220, window.innerHeight - 280));
    return Math.round(Math.min(max, Math.max(220, h)));
  };
  const quickRef = useRef<HTMLDivElement>(null);
  const [sftpDock, setSftpDock] = useState<'right' | 'bottom'>(() => (localStorage.getItem('orbit-sftp-dock') === 'bottom' ? 'bottom' : 'right'));
  const [sftpBottomHeight, setSftpBottomHeight] = useState<number>(() => clampSftpBottomHeight(Number(localStorage.getItem('orbit-sftp-bottom-height')) || 280));
  const [broadcastBarOpen, setBroadcastBarOpen] = useState(false);
  const [syncInputEnabled, setSyncInputEnabled] = useState(false);
  const [broadcastTargetIds, setBroadcastTargetIds] = useState<string[]>([]);
  const [pluginPopoverOpen, setPluginPopoverOpen] = useState(false);
  const [editingDatabase, setEditingDatabase] = useState<DatabaseConnection | null>(null);
  const [editingCredential, setEditingCredential] = useState<Credential | null>(null);

  useEffect(() => { if (fileServer) setFileContexts(items => items.some(item => item.id === fileServer.id) ? items : [...items, fileServer]); }, [fileServer]);
  const [hostKeys, setHostKeys] = useState<HostKey[]>([]);
  const [settings, setSettings] = useState<Settings>(readSettings);
  const [settingsCategory, setSettingsCategory] = useState<string | null>(null);
  const updates = useUpdates(settings.autoUpdate);
  const handles = useRef(new Map<string, TerminalHandle>());
  const [palette, setPalette] = useState(false);
  const [credentialCreating, setCredentialCreating] = useState(false);
  const [paletteSnippets, setPaletteSnippets] = useState<{ id: string; name: string; command: string; group: string; description?: string; tags?: string[] }[]>([]);
  useEffect(() => { if (palette) { try { setPaletteSnippets(JSON.parse(localStorage.getItem('orbit-snippets') || '[]')); } catch { setPaletteSnippets([]); } } }, [palette]);
  const [ready, setReady] = useState(false);
  const [tool, setTool] = useState<'monitor' | 'database' | 'batch' | 'forwards' | 'snippets' | 'ai' | 'agent' | 'logs' | null>(null);
  const [aiConfigRequest, setAIConfigRequest] = useState({ id: '', serial: 0 });
  const [pluginCatalog, setPluginCatalog] = useState<PluginCatalogResponse | null>(null);
  const [activePluginPanel, setActivePluginPanel] = useState<ActivePluginPanel | null>(null);
  useEffect(() => { void request<PluginCatalogResponse>('plugins.list').then(setPluginCatalog).catch(() => {}); }, []);
  const [audit, setAudit] = useState<Record<string, AuditEvent[]>>({});
  const [aiContexts, setAIContexts] = useState<string[]>([]);
  useEffect(() => { if (tool === 'ai') setAIContexts(value => value.includes(active || 'home') ? value : [...value, active || 'home']); }, [tool, active]);
  const [openedTools, setOpenedTools] = useState<string[]>([]);
  useEffect(() => { if (tool) setOpenedTools(value => value.includes(tool) ? value : [...value, tool]); }, [tool]);
  const [forwards, setForwards] = useState<Forward[]>([]);
  const [temporaryOpen, setTemporaryOpen] = useState(false);
  const [connectionDefaults, setConnectionDefaults] = useState<Partial<Server>>({});
  const [managingTab, setManagingTab] = useState<AssetManagerTab | null>(null);
  const [editing, setEditing] = useState<Server | undefined>();
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [sidebarWidth, setSidebarWidth] = useState(() => Math.min(480, Math.max(180, Number(localStorage.getItem('orbit-sidebar-width')) || 245)));
  const [aiWidth, setAIWidth] = useState(() => Math.min(720, Math.max(300, Number(localStorage.getItem('orbit-ai-width')) || 420)));
  const [importSource, setImportSource] = useState<ImportSourceKind | null>(null);
  const current = tabs.find(tab => tab.token === active);
  const colorScheme = uiColorScheme(settings);
  const themePreset = uiThemePreset(settings);
  const ligatures = settings.fontLigatures ? 'on' : 'off';

  useEffect(() => {
    const root = document.documentElement;
    root.dataset.scheme = colorScheme;
    root.dataset.ligatures = ligatures;
    if (themePreset) root.dataset.theme = themePreset;
    else delete root.dataset.theme;
  }, [colorScheme, themePreset, ligatures]);

  const allBroadcastTargets = useMemo<BroadcastTarget[]>(() => {
    const out: BroadcastTarget[] = [];
    for (const tab of tabs) {
      const paneIds = leaves(tab.root);
      paneIds.forEach((paneId, idx) => {
        const srv = tab.paneServers?.[paneId] || tab.server;
        out.push({ paneId, label: paneIds.length > 1 ? `${srv.name} #${idx + 1}` : srv.name, serverId: srv.id });
      });
    }
    return out;
  }, [tabs]);

  useEffect(() => {
    const validIds = new Set(allBroadcastTargets.map(t => t.paneId));
    setBroadcastTargetIds(prev => {
      const kept = prev.filter(id => validIds.has(id));
      if (kept.length > 0) return kept;
      return allBroadcastTargets.map(t => t.paneId);
    });
    if (allBroadcastTargets.length === 0) {
      setBroadcastBarOpen(false);
      setSyncInputEnabled(false);
    }
  }, [allBroadcastTargets]);

  const activeSessionId = current ? liveSessions[current.focused] : undefined;
  const activeFocusedServer = current ? (current.paneServers?.[current.focused] || current.server) : undefined;
  const isRemoteLiveSession = !!(activeSessionId && activeFocusedServer && activeFocusedServer.id !== '__local__');

  useEffect(() => {
    if (!isRemoteLiveSession || !activeSessionId) {
      setSshTraffic(null);
      return;
    }
    let cancelled = false;
    const poll = () => {
      void request<{ read: number; written: number }>('ssh.traffic', { id: activeSessionId })
        .then(data => { if (!cancelled && data) setSshTraffic(data); })
        .catch(() => {});
    };
    poll();
    const timer = setInterval(poll, 2000);
    return () => { cancelled = true; clearInterval(timer); };
  }, [isRemoteLiveSession, activeSessionId]);

  const refresh = () => { void invoke<Server[]>('servers').then(value => { setServers(value); window.dispatchEvent(new Event('orbit-assets-changed')); }).catch(error => setError(message(error))); };
  useEffect(() => {
    let disposed = false; let unlisten: (() => void) | undefined;
    void listen<HostKey>('host-key', event => setHostKeys(keys => keys.some(key => key.id === event.payload.id) ? keys : [...keys, event.payload])).then(off => { if (disposed) off(); else { unlisten = off; setReady(true); refresh(); } }).catch(error => setError(message(error)));
    return () => { disposed = true; unlisten?.(); };
  }, []);

  function connect(server: Server, _splitFrom?: string, temporary?: Record<string, unknown>) {
    const token = crypto.randomUUID();
    setTabs(tabs => [...tabs, { token, server, temporary, root: token, focused: token }]);
    setActive(token);
    setTool(null);
  }
  function openDatabase(connection: { id: string; name: string }) {
    setDatabaseTabs(items => items.some(item => item.id === connection.id) ? items : [...items, connection]);
    setActive(`db:${connection.id}`);
    setTool(null);
  }
  const pluginTabKey = (pluginId: string, panelId: string) => `plugin:${pluginId}:${panelId}`;
  function openPluginWorkspaceTab(tab: ActivePluginWorkspaceTab) {
    const key = pluginTabKey(tab.pluginId, tab.panelId);
    setPluginTabs(items => items.some(item => pluginTabKey(item.pluginId, item.panelId) === key) ? items : [...items, tab]);
    setActive(key);
    setTool(null);
  }
  function closePluginTab(idKey: string) {
    setPluginTabs(items => {
      const next = items.filter(item => pluginTabKey(item.pluginId, item.panelId) !== idKey);
      if (active === idKey) {
        setActive(
          tabs.at(-1)?.token
          || (databaseTabs.at(-1) ? `db:${databaseTabs.at(-1)!.id}` : '')
          || (next.at(-1) ? pluginTabKey(next.at(-1)!.pluginId, next.at(-1)!.panelId) : ''),
        );
      }
      return next;
    });
  }
  function handlePluginCatalogChanged(next: PluginCatalogResponse) {
    setPluginCatalog(next);
    const activeIds = new Set(next.installed.filter(p => p.enabled && !p.loadError).map(p => p.id));
    setPluginTabs(prev => {
      const kept = prev.filter(t => activeIds.has(t.pluginId));
      if (kept.length !== prev.length && active.startsWith('plugin:')) {
        const stillOpen = kept.some(t => pluginTabKey(t.pluginId, t.panelId) === active);
        if (!stillOpen) {
          setActive(
            tabs.at(-1)?.token
            || (databaseTabs.at(-1) ? `db:${databaseTabs.at(-1)!.id}` : '')
            || (kept.at(-1) ? pluginTabKey(kept.at(-1)!.pluginId, kept.at(-1)!.panelId) : ''),
          );
        }
      }
      return kept;
    });
    setActivePluginPanel(prev => (prev && !activeIds.has(prev.pluginId) ? null : prev));
  }
  function closeDatabase(id: string) {
    setDatabaseTabs(items => {
      const next = items.filter(item => item.id !== id);
      if (active === `db:${id}`) {
        setActive(
          tabs.at(-1)?.token
          || (next.at(-1) ? `db:${next.at(-1)!.id}` : '')
          || (pluginTabs.at(-1) ? pluginTabKey(pluginTabs.at(-1)!.pluginId, pluginTabs.at(-1)!.panelId) : ''),
        );
      }
      return next;
    });
  }
  function returnToTerminal() {
    setTool(null);
    if (active.startsWith('db:')) setActive(tabs.at(-1)?.token || '');
  }
  function performCloseTab(token: string) {
    const remaining = tabs.filter(tab => tab.token !== token);
    setTabs(remaining);
    if (active === token) {
      setActive(
        remaining.at(-1)?.token
        || (databaseTabs.at(-1) ? `db:${databaseTabs.at(-1)!.id}` : '')
        || (pluginTabs.at(-1) ? pluginTabKey(pluginTabs.at(-1)!.pluginId, pluginTabs.at(-1)!.panelId) : ''),
      );
    }
  }
  function closeTab(token: string) {
    const target = tabs.find(tab => tab.token === token);
    if (!target) return;
    const isRemote = target.server.id !== '__local__';
    const hasLive = leaves(target.root).some(pid => !!liveSessions[pid]);
    if (settings.confirmCloseTab && isRemote && hasLive) {
      setPendingCloseTab(target);
      return;
    }
    performCloseTab(token);
  }
  function closeOtherTabs(keepKind: 'terminal' | 'database' | 'plugin', keepId: string) {
    if (keepKind === 'terminal') {
      setTabs(prev => prev.filter(t => t.token === keepId));
      setDatabaseTabs([]);
      setPluginTabs([]);
      setActive(keepId);
    } else if (keepKind === 'database') {
      setTabs([]);
      setDatabaseTabs(prev => prev.filter(t => t.id === keepId));
      setPluginTabs([]);
      setActive(`db:${keepId}`);
    } else {
      setTabs([]);
      setDatabaseTabs([]);
      setPluginTabs(prev => prev.filter(t => pluginTabKey(t.pluginId, t.panelId) === keepId));
      setActive(keepId);
    }
  }
  function closeTabsToRight(kind: 'terminal' | 'database' | 'plugin', id: string) {
    const all = [
      ...tabs.map(t => ({ kind: 'terminal' as const, id: t.token })),
      ...databaseTabs.map(d => ({ kind: 'database' as const, id: d.id })),
      ...pluginTabs.map(p => ({ kind: 'plugin' as const, id: pluginTabKey(p.pluginId, p.panelId) })),
    ];
    const idx = all.findIndex(item => item.kind === kind && item.id === id);
    if (idx < 0) return;
    const keepTerminals = new Set(all.slice(0, idx + 1).filter(i => i.kind === 'terminal').map(i => i.id));
    const keepDbs = new Set(all.slice(0, idx + 1).filter(i => i.kind === 'database').map(i => i.id));
    const keepPlugins = new Set(all.slice(0, idx + 1).filter(i => i.kind === 'plugin').map(i => i.id));
    setTabs(prev => prev.filter(t => keepTerminals.has(t.token)));
    setDatabaseTabs(prev => prev.filter(d => keepDbs.has(d.id)));
    setPluginTabs(prev => prev.filter(p => keepPlugins.has(pluginTabKey(p.pluginId, p.panelId))));
    const activeKey = active.startsWith('db:')
      ? { kind: 'database' as const, id: active.slice(3) }
      : active.startsWith('plugin:')
        ? { kind: 'plugin' as const, id: active }
        : { kind: 'terminal' as const, id: active };
    if (
      (activeKey.kind === 'terminal' && !keepTerminals.has(activeKey.id))
      || (activeKey.kind === 'database' && !keepDbs.has(activeKey.id))
      || (activeKey.kind === 'plugin' && !keepPlugins.has(activeKey.id))
    ) {
      setActive(kind === 'database' ? `db:${id}` : id);
    }
  }

  async function trust(accepted: boolean) {
    try {
      await invoke('resolve_host_key', { id: hostKeys[0].id, trust: accepted });
      setHostKeys(keys => keys.slice(1));
      if (accepted) setError('主机指纹已保存，请点击终端上的“重新连接”。');
    } catch (error) { setError(message(error)); }
  }

  const localServer: Server = { id: '__local__', name: 'PowerShell', host: 'localhost', port: 0, username: '', auth_type: '', jump_server_id: '' };

  function splitCurrent(vertical: boolean, targetServer?: Server) {
    if (!current) return;
    const next = crypto.randomUUID();
    setTabs(value => value.map(tab => {
      if (tab.token !== active) return tab;
      const paneServers = targetServer ? { ...(tab.paneServers || {}), [next]: targetServer } : tab.paneServers;
      return { ...tab, root: splitPane(tab.root, tab.focused, next, vertical), focused: next, paneServers };
    }));
  }
  function focusPane(id: string) { setTabs(value => value.map(tab => tab.token === active && tab.focused !== id ? { ...tab, focused: id } : tab)); }
  function closePane() {
    if (!current) return;
    const root = removePane(current.root, current.focused);
    if (!root) closeTab(current.token);
    else setTabs(value => value.map(tab => tab.token === active ? { ...tab, root, focused: leaves(root)[0] } : tab));
  }
  function changeRatio(id: string, ratio: number) { setTabs(value => value.map(tab => tab.token === active ? { ...tab, root: resizePane(tab.root, id, ratio) } : tab)); }
  function mirrorInput(sourcePaneId: string, text: string) {
    if (!syncInputEnabled) return;
    const targets = broadcastTargetIds.length ? broadcastTargetIds : allBroadcastTargets.map(t => t.paneId);
    for (const paneId of targets) {
      if (paneId === sourcePaneId) continue;
      handles.current.get(paneId)?.writeDirect(text);
    }
  }
  function sendBroadcast(command: string, targetIds: string[]) {
    for (const paneId of targetIds) {
      handles.current.get(paneId)?.writeDirect(command);
    }
  }
  function sendCdToActiveTerminal(dir: string) {
    if (!current) return;
    const escaped = dir.replaceAll("'", "'\\''");
    handles.current.get(current.focused)?.writeDirect(`cd '${escaped}'\r`);
  }
  function handleSessionChange(paneId: string, sessionId: string | null) {
    setLiveSessions(prev => {
      if (sessionId) {
        if (prev[paneId] === sessionId) return prev;
        return { ...prev, [paneId]: sessionId };
      }
      if (!(paneId in prev)) return prev;
      const next = { ...prev };
      delete next[paneId];
      return next;
    });
  }
  function toggleSftpDock() {
    setSftpDock(prev => {
      const next = prev === 'right' ? 'bottom' : 'right';
      localStorage.setItem('orbit-sftp-dock', next);
      return next;
    });
  }
  function resizeSftpBottom(height: number) {
    const next = clampSftpBottomHeight(height);
    setSftpBottomHeight(next);
    localStorage.setItem('orbit-sftp-bottom-height', String(next));
  }
  function resizeAI(width: number) {
    const next = Math.round(Math.min(720, Math.max(300, width)));
    setAIWidth(next);
    localStorage.setItem('orbit-ai-width', String(next));
  }
  function resizeSidebar(width: number) {
    const next = Math.round(Math.min(480, Math.max(180, width)));
    setSidebarWidth(next);
    localStorage.setItem('orbit-sidebar-width', String(next));
  }
  function cacheDir(key: string, entries: Entry[]) {
    setDirCache(prev => {
      const next = { ...prev, [key]: entries };
      const keys = Object.keys(next);
      if (keys.length > 60) delete next[keys[0]];
      return next;
    });
  }

  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      if (document.querySelector('.scrim')) return;
      const allTabIds = [
        ...tabs.map(t => t.token),
        ...databaseTabs.map(d => `db:${d.id}`),
        ...pluginTabs.map(p => pluginTabKey(p.pluginId, p.panelId)),
      ];
      if (event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey && /^[1-9]$/.test(event.key) && allTabIds.length > 0) {
        event.preventDefault();
        const num = Number(event.key);
        const idx = num === 9 ? allTabIds.length - 1 : Math.min(num - 1, allTabIds.length - 1);
        setActive(allTabIds[idx]);
        if (allTabIds[idx].startsWith('db:') || allTabIds[idx].startsWith('plugin:')) setTool(null);
        return;
      }
      if (event.ctrlKey && !event.altKey && !event.metaKey && event.key === 'Tab' && allTabIds.length > 1) {
        event.preventDefault();
        const curIdx = Math.max(0, allTabIds.indexOf(active));
        const nextIdx = (curIdx + (event.shiftKey ? -1 : 1) + allTabIds.length) % allTabIds.length;
        setActive(allTabIds[nextIdx]);
        if (allTabIds[nextIdx].startsWith('db:') || allTabIds[nextIdx].startsWith('plugin:')) setTool(null);
        return;
      }
      const action = actionFor(event, settings.bindings);
      if (!action) return;
      event.preventDefault();
      const terminal = current && handles.current.get(current.focused);
      if (action === 'newTerminal') connect(localServer);
      if (action === 'closePane') closePane();
      if (action === 'commandPalette') setPalette(value => !value);
      if (action === 'settings') setSettingsCategory('外观');
      if (action === 'quickConnect') document.querySelector<HTMLInputElement>('[aria-label="快速连接"]')?.focus();
      if (action === 'toggleSftp' && current && current.server.id !== '__local__' && !current.temporary) setFileServer(fileServer?.id === current.server.id ? null : current.server);
      if (action === 'findInTerminal') terminal?.find();
      if (action === 'clearScreen') terminal?.clear();
      if (action === 'reconnect') terminal?.reconnect();
      if (action === 'splitHorizontal' || action === 'splitVertical') splitCurrent(action === 'splitVertical');
      if (current && (action === 'navPrevPane' || action === 'navNextPane')) { const ids = leaves(current.root); focusPane(ids[(ids.indexOf(current.focused) + (action === 'navNextPane' ? 1 : ids.length - 1)) % ids.length]); }
      if (current && typeof current.root !== 'string' && (action === 'growPane' || action === 'shrinkPane')) changeRatio(current.root.id, current.root.ratio + (action === 'growPane' ? 5 : -5));
    };
    window.addEventListener('keydown', handler);
    return () => window.removeEventListener('keydown', handler);
  }, [active, tabs, databaseTabs, pluginTabs, settings.bindings, settings.confirmCloseTab, fileServer, liveSessions]);

  useEffect(() => { void request('settings.connection', { timeout: settings.timeout, keepalive: settings.keepalive }).catch(error => setError(message(error))); }, [settings.timeout, settings.keepalive]);
  useEffect(() => {
    const onResize = () => setSftpBottomHeight(prev => clampSftpBottomHeight(prev));
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);
  useEffect(() => {
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Element | null;
      const keep = target?.closest('details.workspace-menu');
      document.querySelectorAll<HTMLDetailsElement>('details.workspace-menu[open]').forEach(el => {
        if (el !== keep) el.open = false;
      });
      if (!target?.closest('.plugin-center-anchor')) setPluginPopoverOpen(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      document.querySelectorAll<HTMLDetailsElement>('details.workspace-menu[open]').forEach(el => { el.open = false; });
      setPluginPopoverOpen(false);
    };
    const onToggle = (event: Event) => {
      const el = event.target as HTMLDetailsElement | null;
      if (!el?.matches('details.workspace-menu[open]')) return;
      document.querySelectorAll<HTMLDetailsElement>('details.workspace-menu[open]').forEach(other => {
        if (other !== el) other.open = false;
      });
    };
    const onWindowBlur = () => setPluginPopoverOpen(false);
    window.addEventListener('pointerdown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('toggle', onToggle, true);
    window.addEventListener('blur', onWindowBlur);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('toggle', onToggle, true);
      window.removeEventListener('blur', onWindowBlur);
    };
  }, []);
  useEffect(() => {
    if (!quickOpen) return;
    const onPointerDown = (event: PointerEvent) => {
      if (quickRef.current && !quickRef.current.contains(event.target as Node)) setQuickOpen(false);
    };
    window.addEventListener('pointerdown', onPointerDown);
    return () => window.removeEventListener('pointerdown', onPointerDown);
  }, [quickOpen]);

  const key = hostKeys[0];
  const hasRemoteSession = !!current && current.server.id !== '__local__' && !current.temporary;
  useEffect(() => {
    if (fileServer) {
      if (hasRemoteSession && current) {
        if (fileServer.id !== current.server.id) setFileServer(current.server);
      } else {
        setFileServer(null);
      }
    }
    if (tool === 'monitor' && !hasRemoteSession) setTool(null);
  }, [active, current?.server.id, hasRemoteSession]);

  const shortcutHint = (action: KeyAction) => (settings.bindings[action] ?? keyActions[action][1]).replace(/\+/g, ' ');
  const toggleWindowMaximize = async () => { try { await getCurrentWindow().toggleMaximize(); } catch {} };

  const pluginHighlights = useMemo(
    () => collectPluginHighlights(pluginCatalog, settings.disabledPluginKeywordIds || []),
    [pluginCatalog, settings.disabledPluginKeywordIds],
  );

  const pluginSnippets = useMemo(() => {
    const out: { id: string; name: string; command: string; group: string; description: string; tags: string[]; readonly: boolean; pluginName: string }[] = [];
    for (const p of pluginCatalog?.installed || []) {
      if (!p.enabled || p.loadError) continue;
      for (const [idx, s] of (p.manifest.contributes.snippets || []).entries()) {
        out.push({
          id: `plugin:${p.id}:${idx}`,
          name: `[${p.manifest.name}] ${s.name}`,
          command: s.command,
          group: p.manifest.name,
          description: s.description || '',
          tags: [...(s.tags || []), 'plugin'],
          readonly: true,
          pluginName: p.manifest.name,
        });
      }
    }
    return out;
  }, [pluginCatalog]);

  const enabledPluginPanels = useMemo(() => {
    const out: { pluginId: string; pluginName: string; panelId: string; title: string; icon: string; location: string; renderer: string; entry: string; permissions: string[]; pinned: boolean; enabled: boolean }[] = [];
    for (const p of pluginCatalog?.installed || []) {
      if (!p.enabled || p.loadError) continue;
      for (const panel of p.manifest.contributes.panels || []) {
        out.push({
          pluginId: p.id,
          pluginName: p.manifest.name,
          panelId: panel.id,
          title: panel.title,
          icon: panel.icon,
          location: panel.location,
          renderer: panel.renderer || 'declarative',
          entry: panel.entry || 'ui/index.html',
          permissions: p.manifest.permissions || [],
          pinned: p.pinned,
          enabled: p.enabled,
        });
      }
    }
    return out;
  }, [pluginCatalog]);

  const workspaceTabPluginEntries = useMemo(
    () => enabledPluginPanels.filter(entry => isWorkspaceTabPanel(entry)),
    [enabledPluginPanels],
  );

  const menuTab = tabMenu?.kind === 'terminal' ? tabs.find(t => t.token === tabMenu.id) : null;
  const totalTabCount = tabs.length + databaseTabs.length + pluginTabs.length;
  const tabMenuGlobalIdx = tabMenu
    ? [
        ...tabs.map(t => ({ kind: 'terminal', id: t.token })),
        ...databaseTabs.map(d => ({ kind: 'database', id: d.id })),
        ...pluginTabs.map(p => ({ kind: 'plugin', id: pluginTabKey(p.pluginId, p.panelId) })),
      ].findIndex(i => i.kind === tabMenu.kind && i.id === tabMenu.id)
    : -1;

  return (
    <div className="app" data-scheme={colorScheme} data-theme={themePreset} data-ligatures={ligatures}>
      <UpdateDialog updates={updates} />
      <header className="global-toolbar">
        <div
          className={`topbar-brand ${sidebarCollapsed ? 'collapsed' : ''}`}
          style={sidebarCollapsed ? undefined : { width: sidebarWidth }}
          data-tauri-drag-region
          onDoubleClick={event => {
            if ((event.target as Element).closest('button')) return;
            void toggleWindowMaximize();
          }}
        >
          <span className="brand-badge" aria-hidden="true">O</span>
          {!sidebarCollapsed && <span className="brand-title">Hostwren</span>}
          <button type="button" className="sidebar-toggle" title={sidebarCollapsed ? '展开资产栏' : '折叠资产栏'} aria-label={sidebarCollapsed ? '展开资产栏' : '折叠资产栏'} onClick={() => setSidebarCollapsed(v => !v)}><Icon name="sidebar" /></button>
        </div>
        <div className="topbar-main">
          <div className="tabbar">
            <div className="tabs" role="tablist">
              {tabs.map(tab => {
                const targeted = syncInputEnabled && leaves(tab.root).some(pid => broadcastTargetIds.includes(pid));
                return (
                  <div
                    className={`tab ${active === tab.token ? 'selected' : ''}`}
                    key={tab.token}
                    onContextMenu={event => {
                      event.preventDefault();
                      setTabMenu({ x: event.clientX, y: event.clientY, label: `${tab.server.name} 标签操作`, kind: 'terminal', id: tab.token });
                    }}
                  >
                    <i className={`dot ${targeted ? 'broadcast' : 'online'}`} />
                    <button role="tab" aria-selected={active === tab.token} onClick={() => setActive(tab.token)}>{tab.server.name}</button>
                    <button className="tab-close" aria-label={`关闭 ${tab.server.name}`} onClick={() => closeTab(tab.token)}>×</button>
                  </div>
                );
              })}
              {databaseTabs.map(tab => (
                <div
                  className={`tab tab-database ${active === `db:${tab.id}` ? 'selected' : ''}`}
                  key={tab.id}
                  onContextMenu={event => {
                    event.preventDefault();
                    setTabMenu({ x: event.clientX, y: event.clientY, label: `${tab.name} 标签操作`, kind: 'database', id: tab.id });
                  }}
                >
                  <Icon name="database" />
                  <button role="tab" aria-selected={active === `db:${tab.id}`} onClick={() => { setActive(`db:${tab.id}`); setTool(null); }}>{tab.name}</button>
                  <button className="tab-close" aria-label={`关闭数据库 ${tab.name}`} onClick={() => closeDatabase(tab.id)}>×</button>
                </div>
              ))}
              {pluginTabs.map(tab => {
                const key = pluginTabKey(tab.pluginId, tab.panelId);
                return (
                  <div
                    className={`tab tab-plugin ${active === key ? 'selected' : ''}`}
                    key={key}
                    onContextMenu={event => {
                      event.preventDefault();
                      setTabMenu({ x: event.clientX, y: event.clientY, label: `${tab.title} 标签操作`, kind: 'plugin', id: key });
                    }}
                  >
                    <Icon name={pluginIconName(tab.icon)} />
                    <button role="tab" aria-selected={active === key} onClick={() => { setActive(key); setTool(null); }}>{tab.title}</button>
                    <button className="tab-close" aria-label={`关闭 ${tab.title}`} onClick={() => closePluginTab(key)}>×</button>
                  </div>
                );
              })}
            </div>
            <details className="workspace-menu new-menu">
              <summary aria-label="新增" title="新增"><Icon name="plus" /></summary>
              <div onClick={event => { const menu = event.currentTarget.closest('details'); if (menu) menu.open = false; }}>
                <button onClick={() => setTemporaryOpen(true)}>临时连接</button>
                <button onClick={() => connect(localServer)}>本地终端</button>
                <button onClick={() => setAdding(true)}>添加服务器</button>
                <button onClick={() => setImportSource('xshell')}>导入 Xshell / SSH…</button>
                <button onClick={() => setCredentialCreating(true)}>新建凭据组</button>
                {workspaceTabPluginEntries.map(entry => (
                  <button
                    key={`${entry.pluginId}:${entry.panelId}`}
                    onClick={() => openPluginWorkspaceTab({
                      pluginId: entry.pluginId,
                      panelId: entry.panelId,
                      title: entry.title,
                      icon: entry.icon,
                      entry: entry.entry,
                      permissions: entry.permissions,
                      pluginName: entry.pluginName,
                    })}
                  >
                    {`打开${entry.title}`}
                  </button>
                ))}
              </div>
            </details>
          </div>
          <div className="topbar-spacer" data-tauri-drag-region onDoubleClick={() => void toggleWindowMaximize()} />
          <div className="quick-connect" ref={quickRef}>
            <Icon name="search" />
            <input aria-label="快速连接" placeholder="快速连接或搜索…" value={quick} onFocus={() => setQuickOpen(true)} onChange={event => setQuick(event.target.value)} onKeyDown={event => { if (event.key === 'Escape') { setQuickOpen(false); event.currentTarget.blur(); } if (event.key === 'Enter') { const trimmed = quick.trim(); if (!trimmed) return; const match = /^([^@\s]+)@([^:\s]+)(?::(\d+))?$/.exec(trimmed); if (match && Number(match[3] || 22) <= 65535 && Number(match[3] || 22) > 0) { setConnectionDefaults({ name: match[2], username: match[1], host: match[2], port: Number(match[3] || 22) }); setTemporaryOpen(true); setQuickOpen(false); } else { const found = servers.find(server => `${server.name} ${server.host}`.toLowerCase().includes(trimmed.toLowerCase())); if (found) { connect(found); setQuickOpen(false); setQuick(''); } } } }} />
            {!quick && !quickOpen && <kbd className="quick-kbd">{shortcutHint('quickConnect')}</kbd>}
            {quickOpen && <div className="quick-results">{servers.filter(server => `${server.name} ${server.host}`.toLowerCase().includes(quick.toLowerCase())).map(server => <button key={server.id} onClick={() => { connect(server); setQuickOpen(false); setQuick(''); }}><Icon name="server" /><span>{server.name}<small>{server.username}@{server.host}:{server.port}</small></span></button>)}<button onClick={() => { setTemporaryOpen(true); setQuickOpen(false); }}>临时连接</button><button onClick={() => setQuickOpen(false)}>关闭</button></div>}
          </div>
          <div className="global-actions">
            <details className="workspace-menu">
              <summary aria-label="工作区操作" title="工作区操作"><Icon name="more" /></summary>
              <div onClick={event => { const menu = event.currentTarget.closest('details'); if (menu) menu.open = false; }}>
                <button onClick={() => setTool('agent')}>Agent</button>
                <button onClick={() => setTool('batch')}>批量执行</button>
                <button onClick={() => setTool('forwards')}>转发</button>
                <button onClick={() => setImportSource('xshell')}>导入 Xshell / SSH…</button>
                {current && <><button onClick={() => splitCurrent(false)}>左右分屏</button><button onClick={() => splitCurrent(true)}>上下分屏</button></>}
              </div>
            </details>
            <button title="设置" aria-label="设置" onClick={() => setSettingsCategory('外观')}><Icon name="settings" /></button>
          </div>
        </div>
      </header>

      <div className="workbench">
        <AssetSidebar
          collapsed={sidebarCollapsed}
          onExpand={() => setSidebarCollapsed(false)}
          width={sidebarWidth}
          onResize={resizeSidebar}
          changed={refresh}
          edit={server => { setEditing(server); setAdding(true); }}
          servers={servers}
          connected={tabs.map(tab => tab.server.id)}
          connectedDatabases={databaseTabs.map(tab => tab.id)}
          remove={server => { if (window.confirm(`删除服务器“${server.name}”？`)) void invoke('delete_server', { id: server.id }).then(refresh).catch(error => setError(message(error))); }}
          current={current?.server.id}
          ready={ready}
          connect={server => connect(server)}
          add={() => setAdding(true)}
          manage={(tab = 'servers') => setManagingTab(tab)}
          database={connection => connection ? openDatabase(connection) : setTool('database')}
          snippets={() => setTool('snippets')}
          activeTerminal={!!current}
          openSplit={(srv, vertical) => splitCurrent(vertical, srv)}
          openSftp={srv => {
            if (current?.server.id !== srv.id) connect(srv);
            setFileServer(srv);
          }}
          openMonitor={srv => {
            if (current?.server.id !== srv.id) connect(srv);
            setTool('monitor');
          }}
          editDatabase={conn => setEditingDatabase(conn)}
          databaseRemoved={closeDatabase}
          editCredential={cred => setEditingCredential(cred)}
          insertSnippet={snippet => {
            if (!current) { setTool('snippets'); return; }
            if (extractSnippetParams(snippet.command).length > 0) { setTool('snippets'); return; }
            handles.current.get(current.focused)?.paste(resolveSnippetCommand(snippet.command, current.server));
          }}
          pluginSnippets={pluginSnippets}
        />
        <main>
          {error && <div className="notice" role="alert"><span>{error}</span><button aria-label="关闭提示" onClick={() => setError('')}>×</button></div>}
          <div className="workspace" data-tool={tool || (activePluginPanel ? 'plugin' : '')}>
            {activePluginPanel && (
              <PluginDrawerPanel
                key={`${activePluginPanel.pluginId}::${activePluginPanel.panelId}`}
                activePanel={activePluginPanel}
                catalog={pluginCatalog}
                sessionContext={{ kind: active.startsWith('db:') ? 'database' : 'terminal', serverId: current && !current.server.id.startsWith('local') && !current.server.id.startsWith('temporary:') ? current.server.id : undefined, serverName: current?.server.name, host: current?.server.host }}
                close={() => setActivePluginPanel(null)}
                onInsert={text => { if (current) handles.current.get(current.focused)?.paste(text); }}
                onSynced={() => void refresh()}
                onOpenSettings={() => setSettingsCategory('插件')}
              />
            )}
            <Agent servers={servers} visible={tool === 'agent'} close={() => setTool(null)} />
            {aiContexts.filter(id => id === 'home' || tabs.some(tab => tab.token === id) || databaseTabs.some(tab => `db:${tab.id}` === id)).map(id => {
              const target = tabs.find(tab => tab.token === id);
              return (
                <AIChat
                  width={aiWidth}
                  onResize={resizeAI}
                  configRequest={aiConfigRequest.id === id ? aiConfigRequest.serial : 0}
                  key={id}
                  audit={event => setAudit(value => ({ ...value, [id]: [...(value[id] || []).slice(-99), event] }))}
                  servers={servers}
                  visible={tool === 'ai' && (active || 'home') === id}
                  contextLabel={id.startsWith('db:') ? '附加当前数据库上下文' : '附加当前终端最近输出'}
                  context={() => target ? handles.current.get(target.focused)?.context() || '' : databaseContexts.current.get(id.slice(3)) || ''}
                  insert={text => { if (target) { handles.current.get(target.focused)?.paste(text); setTool(null); } else setError('请先打开终端'); }}
                  close={() => setTool(null)}
                />
              );
            })}
            {tool === 'logs' && (
              <section className="tool-panel audit-panel">
                <div className="dialog-heading"><h2>执行日志</h2><button onClick={() => setTool(null)}>关闭</button></div>
                <p className="muted">当前会话的 AI 命令执行记录</p>
                {!(audit[active || 'home'] || []).length && <p className="muted">暂无执行记录</p>}
                {(audit[active || 'home'] || []).slice().reverse().map(event => <details key={event.id}><summary>{event.success ? '成功' : '失败'} · {event.server} · {new Date(event.time).toLocaleTimeString()}</summary><pre className="result-output">$ {event.command}{'\n'}{event.output}</pre></details>)}
              </section>
            )}
            {tool === 'snippets' && (
              <Snippets
                server={current?.server}
                pluginSnippets={pluginSnippets}
                insert={text => { if (current) { handles.current.get(current.focused)?.paste(text); setTool(null); } else setError('请先打开终端'); }}
                close={() => setTool(null)}
              />
            )}
            {tool === 'forwards' && <Forwards servers={servers} forwards={forwards} setForwards={setForwards} close={() => setTool(null)} />}
            {openedTools.includes('database') && <Databases context={(id, text) => databaseContexts.current.set(id, text)} servers={servers} settings={settings} visible={tool === 'database'} openConnection={openDatabase} removed={closeDatabase} close={returnToTerminal} />}
            {databaseTabs.map(tab => <Databases context={(id, text) => databaseContexts.current.set(id, text)} key={tab.id} connectionId={tab.id} servers={servers} settings={settings} visible={active === `db:${tab.id}` && tool !== 'database'} openConnection={openDatabase} removed={closeDatabase} close={returnToTerminal} />)}
            {pluginTabs.map(tab => {
              const key = pluginTabKey(tab.pluginId, tab.panelId);
              return (
                <PluginWorkspaceTab
                  key={key}
                  tab={tab}
                  visible={active === key}
                  colorScheme={colorScheme}
                  themeKey={`${settings.theme}:${settings.customTheme.length}`}
                />
              );
            })}
            {openedTools.includes('batch') && <Batch servers={servers} visible={tool === 'batch'} close={() => setTool(null)} />}
            {tool === 'monitor' && hasRemoteSession && current && <Monitor settings={settings} key={current.server.id} server={current.server} close={() => setTool(null)} />}
            {tabs.length ? tabs.flatMap(tab => layout(tab.root).panes.map(pane => {
              const paneServer = tab.paneServers?.[pane.id] || tab.server;
              const isTargeted = syncInputEnabled && broadcastTargetIds.includes(pane.id);
              return (
                <TerminalPane
                  key={pane.id}
                  tab={{ ...tab, server: paneServer, token: pane.id }}
                  active={tab.token === active}
                  focused={tab.focused === pane.id}
                  broadcastTargeted={isTargeted}
                  syncInputEnabled={syncInputEnabled}
                  broadcastBarOpen={broadcastBarOpen}
                  focus={() => focusPane(pane.id)}
                  handles={handles}
                  settings={settings}
                  extraKeywords={pluginHighlights}
                  saved={refresh}
                  onDirectory={(sid, dir) => setSyncedDirs(prev => prev[sid] === dir ? prev : { ...prev, [sid]: dir })}
                  onMirrorInput={mirrorInput}
                  onSessionChange={handleSessionChange}
                  onOpenSnippets={() => setTool('snippets')}
                  onToggleSyncInput={() => setSyncInputEnabled(v => !v)}
                  onToggleBroadcastBar={() => setBroadcastBarOpen(v => !v)}
                  onOpenSftp={paneServer.id !== '__local__' && !tab.temporary ? () => setFileServer(paneServer) : undefined}
                  style={{ top: `${pane.rect.top}%`, left: `${pane.rect.left}%`, width: `${pane.rect.width}%`, height: `${pane.rect.height}%`, bottom: 'auto', right: 'auto' }}
                  report={setError}
                />
              );
            })) : (
              <Home
                servers={servers}
                connect={server => connect(server)}
                local={() => connect(localServer)}
                add={() => setAdding(true)}
                palette={() => setPalette(true)}
                openImport={src => setImportSource(src)}
                edit={server => { setEditing(server); setAdding(true); }}
                remove={server => { if (window.confirm(`删除服务器“${server.name}”？`)) void invoke('delete_server', { id: server.id }).then(refresh).catch(error => setError(message(error))); }}
                changed={refresh}
              />
            )}
            {current && layout(current.root).dividers.map(({ node, rect }) => (
              <div
                key={node.id}
                role="separator"
                aria-label="调整分屏"
                aria-orientation={node.vertical ? 'horizontal' : 'vertical'}
                aria-valuenow={node.ratio}
                aria-valuemin={10}
                aria-valuemax={90}
                tabIndex={0}
                className={`pane-divider ${node.vertical ? 'horizontal' : 'vertical'}`}
                style={node.vertical ? { left: `${rect.left}%`, width: `${rect.width}%`, top: `${rect.top + rect.height * node.ratio / 100}%` } : { top: `${rect.top}%`, height: `${rect.height}%`, left: `${rect.left + rect.width * node.ratio / 100}%` }}
                onKeyDown={event => { if (['ArrowLeft', 'ArrowUp', 'ArrowRight', 'ArrowDown'].includes(event.key)) { event.preventDefault(); changeRatio(node.id, node.ratio + (['ArrowLeft', 'ArrowUp'].includes(event.key) ? -5 : 5)); } }}
                onPointerDown={event => { event.preventDefault(); event.currentTarget.setPointerCapture(event.pointerId); }}
                onPointerMove={event => { if (!event.currentTarget.hasPointerCapture(event.pointerId)) return; const box = event.currentTarget.parentElement!.getBoundingClientRect(); const position = node.vertical ? (event.clientY - box.top) / box.height * 100 : (event.clientX - box.left) / box.width * 100; changeRatio(node.id, (position - (node.vertical ? rect.top : rect.left)) / (node.vertical ? rect.height : rect.width) * 100); }}
                onPointerUp={event => event.currentTarget.releasePointerCapture(event.pointerId)}
              />
            ))}
            {current && leaves(current.root).length > 1 && <button className="merge-panes" onClick={() => setTabs(value => value.map(tab => tab.token === active ? { ...tab, root: tab.focused } : tab))}>合并视图</button>}
            {sftpDock === 'right' && fileContexts.map(server => (
              <Files
                key={server.id}
                server={server}
                syncedDir={syncedDirs[server.id]}
                visible={fileServer?.id === server.id}
                close={() => setFileServer(null)}
                dockPlacement="right"
                onToggleDock={toggleSftpDock}
                bottomHeight={sftpBottomHeight}
                onResizeBottom={resizeSftpBottom}
                dirCache={dirCache}
                onCacheDir={cacheDir}
                onSendCd={current ? sendCdToActiveTerminal : undefined}
              />
            ))}
          </div>
          {sftpDock === 'bottom' && fileContexts.map(server => (
            <Files
              key={server.id}
              server={server}
              syncedDir={syncedDirs[server.id]}
              visible={fileServer?.id === server.id}
              close={() => setFileServer(null)}
              dockPlacement="bottom"
              onToggleDock={toggleSftpDock}
              bottomHeight={sftpBottomHeight}
              onResizeBottom={resizeSftpBottom}
              dirCache={dirCache}
              onCacheDir={cacheDir}
              onSendCd={current ? sendCdToActiveTerminal : undefined}
            />
          ))}
          {broadcastBarOpen && allBroadcastTargets.length > 0 && (
            <BroadcastBar
              targets={allBroadcastTargets}
              selectedIds={broadcastTargetIds}
              onChangeSelected={setBroadcastTargetIds}
              onSend={sendBroadcast}
              onClose={() => setBroadcastBarOpen(false)}
              activeServerId={current?.server.id}
              activeDir={current ? syncedDirs[current.server.id] : undefined}
              dirCache={dirCache}
              onCacheDir={cacheDir}
            />
          )}
          <footer className="statusbar">
            <div className="statusbar-left">
              <span>{current && `${tabs.length} 个终端`}</span>
              {current && syncedDirs[current.server.id] && (
                <button
                  type="button"
                  className="status-cwd-btn"
                  title="点击打开 SFTP"
                  onClick={() => hasRemoteSession && setFileServer(current.server)}
                >
                  <code>{syncedDirs[current.server.id]}</code>
                </button>
              )}
              {allBroadcastTargets.length > 0 && (
                <>
                  <button type="button" className={broadcastBarOpen ? 'status-active' : ''} onClick={() => setBroadcastBarOpen(v => !v)}>群发命令</button>
                  <button type="button" className={syncInputEnabled ? 'status-active' : ''} onClick={() => setSyncInputEnabled(v => !v)}>{syncInputEnabled ? '同步输入: 开' : '同步输入'}</button>
                </>
              )}
            </div>
            <div className="statusbar-right">
              {sshTraffic && (
                <span className="status-traffic" title="当前 SSH 通道累计收发流量">
                  ↑ {formatTrafficBytes(sshTraffic.written)} · ↓ {formatTrafficBytes(sshTraffic.read)}
                </span>
              )}
              <button onClick={() => setPalette(true)}>{`${shortcutHint('commandPalette')} 命令面板`}</button>
            </div>
          </footer>
        </main>

        <aside className="tool-dock" aria-label="会话工具">
          {([
            { name: '文件', icon: 'folder', value: 'files' },
            { name: '监控', icon: 'monitor', value: 'monitor' },
            { name: '片段', icon: 'snippets', value: 'snippets' },
            { name: '隧道', icon: 'tunnels', value: 'forwards' },
            { name: 'AI', icon: 'ai', value: 'ai' },
          ] as const).map(item => (
            <button
              key={item.value}
              title={item.name}
              aria-label={item.name}
              aria-pressed={item.value === 'files' ? !!fileServer : tool === item.value}
              disabled={['files', 'monitor'].includes(item.value) && !hasRemoteSession}
              onClick={() => { if (item.value === 'files') setFileServer(fileServer?.id === current!.server.id ? null : current!.server); else setTool(tool === item.value ? null : item.value); }}
            >
              <Icon name={item.icon} />
            </button>
          ))}
          <div className="dock-divider" />
          <button title="日志" aria-label="日志" aria-pressed={tool === 'logs'} onClick={() => setTool(tool === 'logs' ? null : 'logs')}><Icon name="logs" /></button>
          <button title="批量执行命令" aria-label="批量执行命令" aria-pressed={tool === 'batch'} disabled={servers.length === 0} onClick={() => setTool(tool === 'batch' ? null : 'batch')}><Icon name="batch" /></button>
          <div className="dock-divider" />
          {(pluginCatalog?.installed || []).filter(p => p.enabled && p.pinned && p.manifest.contributes.panels.length > 0).slice(0, 4).map(plugin => {
            const panel = plugin.manifest.contributes.panels[0];
            const wsPanel = isWorkspaceTabPanel(panel);
            const wsKey = pluginTabKey(plugin.id, panel.id);
            const isActive = wsPanel
              ? active === wsKey
              : (activePluginPanel?.pluginId === plugin.id && activePluginPanel?.panelId === panel.id);
            return (
              <button
                key={`${plugin.id}:${panel.id}`}
                title={panel.title}
                aria-label={panel.title}
                aria-pressed={isActive}
                onClick={() => {
                  setTool(null);
                  if (wsPanel) {
                    openPluginWorkspaceTab({
                      pluginId: plugin.id,
                      panelId: panel.id,
                      title: panel.title,
                      icon: panel.icon,
                      entry: panel.entry || 'ui/index.html',
                      permissions: plugin.manifest.permissions || [],
                      pluginName: plugin.manifest.name,
                    });
                  } else {
                    setActivePluginPanel(isActive ? null : { pluginId: plugin.id, panelId: panel.id, title: panel.title });
                  }
                }}
              >
                <Icon name={pluginIconName(panel.icon)} />
              </button>
            );
          })}
          <div className="plugin-center-anchor">
            <button
              title="插件扩展中心"
              aria-label="插件扩展中心"
              aria-expanded={pluginPopoverOpen}
              aria-pressed={pluginPopoverOpen || !!activePluginPanel}
              onClick={() => setPluginPopoverOpen(v => !v)}
            >
              <Icon name="puzzle" />
            </button>
            {pluginPopoverOpen && (
              <div className="plugin-center-popover" role="dialog" aria-label="插件扩展中心">
                <div className="plugin-center-head">
                  <strong>插件扩展中心</strong>
                  <button type="button" onClick={() => { setPluginPopoverOpen(false); setSettingsCategory('插件'); }}>管理插件</button>
                </div>
                {enabledPluginPanels.length === 0 ? (
                  <div className="plugin-center-empty">
                    <p className="muted">尚未安装面板类插件，可在「设置 → 插件」中安装官方或自定义插件。</p>
                    <button type="button" className="primary" onClick={() => { setPluginPopoverOpen(false); setSettingsCategory('插件'); }}>前往安装官方插件</button>
                  </div>
                ) : (
                  <div className="plugin-center-list">
                    {enabledPluginPanels.map(entry => {
                      const wsPanel = isWorkspaceTabPanel(entry);
                      const wsKey = pluginTabKey(entry.pluginId, entry.panelId);
                      const isActive = wsPanel
                        ? active === wsKey
                        : (activePluginPanel?.pluginId === entry.pluginId && activePluginPanel?.panelId === entry.panelId);
                      return (
                        <div key={`${entry.pluginId}:${entry.panelId}`} className={`plugin-center-item ${isActive ? 'active' : ''}`}>
                          <button
                            type="button"
                            className="plugin-center-open"
                            onClick={() => {
                              setPluginPopoverOpen(false);
                              setTool(null);
                              if (wsPanel) {
                                openPluginWorkspaceTab({
                                  pluginId: entry.pluginId,
                                  panelId: entry.panelId,
                                  title: entry.title,
                                  icon: entry.icon,
                                  entry: entry.entry,
                                  permissions: entry.permissions,
                                  pluginName: entry.pluginName,
                                });
                              } else {
                                setActivePluginPanel({ pluginId: entry.pluginId, panelId: entry.panelId, title: entry.title });
                              }
                            }}
                          >
                            <strong>{entry.title}</strong>
                            <small>{entry.pluginName}{wsPanel ? ' · 工作台' : ''}</small>
                          </button>
                          <button
                            type="button"
                            className="plugin-center-pin"
                            title={entry.pinned ? '取消固定' : '固定到右侧栏'}
                            onClick={() => {
                              void request<PluginCatalogResponse>('plugins.set_state', { plugin_id: entry.pluginId, enabled: entry.enabled, pinned: !entry.pinned })
                                .then(handlePluginCatalogChanged)
                                .catch(err => setError(message(err)));
                            }}
                          >
                            {entry.pinned ? '已固定' : '固定'}
                          </button>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            )}
          </div>
        </aside>
      </div>

      <ContextMenu state={tabMenu} onClose={() => setTabMenu(null)}>
        {tabMenu && (
          <>
            {menuTab && menuTab.server.id !== '__local__' && !menuTab.temporary && (
              <>
                <button role="menuitem" onClick={() => { const t = menuTab; setTabMenu(null); setActive(t.token); setFileServer(t.server); }}>打开 SFTP</button>
                <button role="menuitem" onClick={() => { const t = menuTab; setTabMenu(null); setActive(t.token); setTool('monitor'); }}>打开监控</button>
                <button role="menuitem" onClick={() => { const t = menuTab; setTabMenu(null); setActive(t.token); handles.current.get(t.focused)?.reconnect(); }}>重新连接</button>
                <button role="menuitem" onClick={() => { const t = menuTab; setTabMenu(null); setActive(t.token); setTimeout(() => splitCurrent(false), 0); }}>左右分屏</button>
                <button role="menuitem" onClick={() => { const t = menuTab; setTabMenu(null); setActive(t.token); setTimeout(() => splitCurrent(true), 0); }}>上下分屏</button>
                <div className="asset-menu-divider" />
              </>
            )}
            <button role="menuitem" onClick={() => { const tm = tabMenu; setTabMenu(null); if (tm.kind === 'terminal') closeTab(tm.id); else if (tm.kind === 'database') closeDatabase(tm.id); else closePluginTab(tm.id); }}>关闭标签页</button>
            {totalTabCount > 1 && (
              <button role="menuitem" onClick={() => { const tm = tabMenu; setTabMenu(null); closeOtherTabs(tm.kind, tm.id); }}>关闭其他标签页</button>
            )}
            {tabMenuGlobalIdx >= 0 && tabMenuGlobalIdx + 1 < totalTabCount && (
              <button role="menuitem" onClick={() => { const tm = tabMenu; setTabMenu(null); closeTabsToRight(tm.kind, tm.id); }}>关闭右侧标签页</button>
            )}
          </>
        )}
      </ContextMenu>

      {pendingCloseTab && (
        <ModalScrim dismissible onClose={() => setPendingCloseTab(null)}>
          <section className="dialog" role="dialog" aria-modal="true" aria-label="关闭终端确认">
            <h2>关闭「{pendingCloseTab.server.name}」的终端？</h2>
            <p className="muted">SSH 连接将断开，正在运行的交互命令可能中止。</p>
            <div className="dialog-actions">
              <button type="button" onClick={() => setPendingCloseTab(null)}>取消</button>
              <button type="button" className="danger-btn" onClick={() => { const token = pendingCloseTab.token; setPendingCloseTab(null); performCloseTab(token); }}>关闭终端</button>
            </div>
          </section>
        </ModalScrim>
      )}

      {temporaryOpen && <ServerDialog servers={servers} initial={connectionDefaults} close={() => { setTemporaryOpen(false); setConnectionDefaults({}); }} created={refresh} temporary={input => { const server: Server = { id: `temporary:${crypto.randomUUID()}`, name: String(input.name || input.host), host: String(input.host), port: Number(input.port), username: String(input.username), auth_type: String(input.auth_type), jump_server_id: String(input.jump_server_id || '') }; connect(server, undefined, input); }} />}
      {settingsCategory && <SettingsDialog initialCategory={settingsCategory} pluginCatalog={pluginCatalog} checkUpdates={() => void updates.checkNow()} onPluginsChanged={handlePluginCatalogChanged} onOpenPluginPanel={panel => { setTool(null); setActivePluginPanel(panel); }} onOpenWorkspaceTab={openPluginWorkspaceTab} onOpenImport={src => setImportSource(src)} openPanel={panel => { setSettingsCategory(null); if (panel === 'ai') setAIConfigRequest(value => ({ id: active || 'home', serial: value.serial + 1 })); setTool(panel); }} imported={refresh} settings={settings} close={() => setSettingsCategory(null)} save={settings => { setSettings(settings); localStorage.setItem('orbit-settings', JSON.stringify(settings)); }} />}
      {importSource && <ImportDialog initialSource={importSource} close={() => setImportSource(null)} imported={refresh} />}
      {palette && (
        <CommandPalette
          close={() => setPalette(false)}
          actions={[
            ...workspaceTabPluginEntries.map(entry => ({
              id: `plugin-ws-${entry.pluginId}-${entry.panelId}`,
              name: `打开${entry.title}`,
              detail: `${entry.pluginName} · ${entry.pluginId} · 工作台`,
              run: () => openPluginWorkspaceTab({
                pluginId: entry.pluginId,
                panelId: entry.panelId,
                title: entry.title,
                icon: entry.icon,
                entry: entry.entry,
                permissions: entry.permissions,
                pluginName: entry.pluginName,
              }),
            })),
            { id: 'local', name: '新建本地终端', run: () => connect(localServer) },
            { id: 'add', name: '添加服务器', run: () => setAdding(true) },
            { id: 'import-xshell', name: '导入 Xshell 会话 (.xsh / .xts)', run: () => setImportSource('xshell') },
            { id: 'import-ssh-config', name: '导入 SSH Config (~/.ssh/config)', run: () => setImportSource('ssh_config') },
            { id: 'temporary', name: '临时连接', run: () => setTemporaryOpen(true) },
            { id: 'credentials', name: '新建凭据组', run: () => setCredentialCreating(true) },
            { id: 'settings', name: '打开设置', run: () => setSettingsCategory('外观') },
            { id: 'database', name: '数据库', run: () => setTool('database') },
            { id: 'batch', name: '批量执行', run: () => setTool('batch') },
            { id: 'broadcast', name: '群发命令栏', disabled: !allBroadcastTargets.length, run: () => setBroadcastBarOpen(v => !v) },
            { id: 'forwards', name: '端口转发', run: () => setTool('forwards') },
            { id: 'snippets', name: '管理命令片段', run: () => setTool('snippets') },
            { id: 'agent', name: 'AI Agent 授权与审计', run: () => setTool('agent') },
            { id: 'split', name: '左右分屏', disabled: !current, run: () => splitCurrent(false) },
            { id: 'vertical', name: '上下分屏', disabled: !current, run: () => splitCurrent(true) },
            ...servers.map(server => ({ id: server.id, name: `连接 ${server.name}`, detail: `${server.username}@${server.host}:${server.port}`, run: () => connect(server) })),
            ...[...paletteSnippets, ...pluginSnippets].map(snippet => ({ id: `snippet-${snippet.id}`, name: snippet.name, detail: `${snippet.group} · ${snippet.command} · ${snippet.description || ''} ${(snippet.tags || []).join(' ')}`, disabled: !current, run: () => handles.current.get(current!.focused)?.paste(snippet.command) })),
          ]}
        />
      )}
      {credentialCreating && <ServerDialog servers={servers} credentialsOnly close={() => setCredentialCreating(false)} created={() => window.dispatchEvent(new Event('orbit-assets-changed'))} />}
      {editingCredential && <ServerDialog servers={servers} credential={editingCredential} credentialsOnly close={() => setEditingCredential(null)} created={() => window.dispatchEvent(new Event('orbit-assets-changed'))} />}
      {editingDatabase && <ConnectionDialog servers={servers} connection={editingDatabase} close={() => setEditingDatabase(null)} saved={() => window.dispatchEvent(new Event('orbit-assets-changed'))} />}
      {managingTab && <AssetManager initialTab={managingTab} servers={servers} changed={refresh} close={() => setManagingTab(null)} edit={server => { setEditing(server); setAdding(true); }} />}
      {adding && <ServerDialog servers={servers} server={editing} close={() => { setAdding(false); setEditing(undefined); }} created={refresh} />}
      {key && <ModalScrim dismissible={false}><div className="dialog" role="dialog" aria-modal="true" aria-labelledby="trust-title"><small>SSH 主机验证 · {key.role}</small><h2 id="trust-title">{key.previous_fingerprint ? '主机指纹发生变化' : '确认服务器身份'}</h2><p>{key.host}:{key.port} · {key.algorithm}</p><label>当前指纹<code className="fingerprint">{key.fingerprint}</code></label>{key.previous_fingerprint && <label>此前指纹<code className="fingerprint">{key.previous_fingerprint}</code></label>}<p className="muted">请与服务器管理员提供的指纹核对，确认一致后再信任。</p><div className="dialog-actions"><button onClick={() => void trust(false)}>拒绝</button><button className="primary" onClick={() => void trust(true)}>信任此指纹</button></div></div></ModalScrim>}
    </div>
  );
}

createRoot(document.getElementById('root')!).render(<App />);
