import React, { useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

export type BroadcastTarget = { paneId: string; label: string; serverId: string };
type CachedFileEntry = { name: string; path: string; is_dir: boolean; size: number; permissions: string };

const PRESET_COMMANDS = [
  'ls -la',
  'df -h',
  'free -m',
  'top -bn1 | head -20',
  'ss -tulpn',
  'docker ps',
  'systemctl status',
  'tail -n 100 -f',
  'ps aux --sort=-%cpu | head -20',
];

function readHistory(): string[] {
  try { return JSON.parse(localStorage.getItem('orbit-cmd-history') || '[]'); } catch { return []; }
}

function recordHistory(cmd: string) {
  const trimmed = cmd.trim();
  if (!trimmed) return;
  const next = [trimmed, ...readHistory().filter(item => item !== trimmed)].slice(0, 60);
  localStorage.setItem('orbit-cmd-history', JSON.stringify(next));
}

export function BroadcastBar({
  targets,
  selectedIds,
  onChangeSelected,
  onSend,
  onClose,
  activeServerId,
  activeDir,
  dirCache,
  onCacheDir,
}: {
  targets: BroadcastTarget[];
  selectedIds: string[];
  onChangeSelected: (ids: string[]) => void;
  onSend: (command: string, targetIds: string[]) => void;
  onClose: () => void;
  activeServerId?: string;
  activeDir?: string;
  dirCache: Record<string, CachedFileEntry[]>;
  onCacheDir: (key: string, entries: CachedFileEntry[]) => void;
}) {
  const [command, setCommand] = useState('');
  const [history, setHistory] = useState<string[]>(readHistory);
  const [fileEntries, setFileEntries] = useState<CachedFileEntry[]>([]);
  const [loadingFiles, setLoadingFiles] = useState(false);

  const atMatch = /(?:^|\s)@([^\s]*)$/.exec(command);
  const atQuery = atMatch ? atMatch[1].toLowerCase() : null;

  useEffect(() => {
    if (atQuery === null || !activeServerId || activeServerId === '__local__') return;
    const path = activeDir || '.';
    const cacheKey = `${activeServerId}::${path}`;
    const cached = dirCache[cacheKey];
    if (cached) {
      setFileEntries(cached);
      return;
    }
    let cancelled = false;
    setLoadingFiles(true);
    void invoke<CachedFileEntry[]>('files', { serverId: activeServerId, path })
      .then(entries => {
        if (!cancelled) {
          onCacheDir(cacheKey, entries || []);
          setFileEntries(entries || []);
        }
      })
      .catch(() => {})
      .finally(() => { if (!cancelled) setLoadingFiles(false); });
    return () => { cancelled = true; };
  }, [atQuery !== null, activeServerId, activeDir]);

  const suggestions = useMemo(() => {
    const q = command.trim().toLowerCase();
    if (!q || atQuery !== null) return [];
    const merged = Array.from(new Set([...history, ...PRESET_COMMANDS]));
    return merged.filter(item => item.toLowerCase().includes(q) && item.toLowerCase() !== q).slice(0, 6);
  }, [command, history, atQuery]);

  const matchingFiles = useMemo(() => {
    if (atQuery === null) return [];
    return fileEntries
      .filter(entry => !atQuery || entry.name.toLowerCase().includes(atQuery))
      .slice(0, 10);
  }, [atQuery, fileEntries]);

  function insertFile(entry: CachedFileEntry) {
    const quoted = /[\s"'$`\\]/.test(entry.path) ? `'${entry.path.replace(/'/g, `'\\''`)}'` : entry.path;
    setCommand(prev => prev.replace(/@[^\s]*$/, `${quoted} `));
  }

  function submit(event: React.FormEvent) {
    event.preventDefault();
    if (!command.trim() || !selectedIds.length) return;
    recordHistory(command);
    setHistory(readHistory());
    onSend(`${command}\r`, selectedIds);
    setCommand('');
  }

  return (
    <div className="broadcast-bar" aria-label="群发命令栏">
      <div className="broadcast-targets">
        <small className="muted">群发目标:</small>
        <button type="button" className="preset-chip" onClick={() => onChangeSelected(targets.map(t => t.paneId))}>全选 ({targets.length})</button>
        {targets.map(target => {
          const active = selectedIds.includes(target.paneId);
          return (
            <button
              key={target.paneId}
              type="button"
              className={`preset-chip ${active ? 'active' : ''}`}
              onClick={() => onChangeSelected(active ? selectedIds.filter(id => id !== target.paneId) : [...selectedIds, target.paneId])}
            >
              {target.label}
            </button>
          );
        })}
        <button type="button" className="broadcast-close" aria-label="关闭群发命令栏" onClick={onClose}>×</button>
      </div>

      {atQuery !== null && (
        <div className="assist-strip">
          <small className="muted">@ 远端文件 ({activeDir || '.'}):</small>
          {loadingFiles ? <small className="muted">加载中…</small> : matchingFiles.length === 0 ? <small className="muted">无匹配文件</small> : matchingFiles.map(entry => (
            <button key={entry.path} type="button" className="preset-chip" onClick={() => insertFile(entry)}>
              {entry.is_dir ? '▸ ' : ''}{entry.name}
            </button>
          ))}
        </div>
      )}

      {!!suggestions.length && (
        <div className="assist-strip">
          <small className="muted">历史/建议:</small>
          {suggestions.map(cmd => (
            <button key={cmd} type="button" className="preset-chip" onClick={() => setCommand(cmd)}>{cmd}</button>
          ))}
        </div>
      )}

      <form className="broadcast-form" onSubmit={submit}>
        <input
          aria-label="群发命令输入"
          placeholder="输入命令群发到已选终端（支持历史补全，输入 @ 选择远端文件）"
          value={command}
          onChange={e => setCommand(e.target.value)}
        />
        <button type="submit" className="primary" disabled={!command.trim() || !selectedIds.length}>
          发送至 {selectedIds.length} 个会话
        </button>
      </form>
    </div>
  );
}
