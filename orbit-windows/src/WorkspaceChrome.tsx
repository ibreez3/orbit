import React, { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { Credential, Folder, Organization, Server, request } from './api';
import { DatabaseConnection } from './Database';
import { ContextMenu, ContextMenuState } from './ContextMenu';
import { ModalScrim } from './ModalScrim';

type SnippetItem = { id: string; name: string; command: string; group?: string; description?: string; tags?: string[]; readonly?: boolean; pluginName?: string };

export function pluginIconName(rawIcon?: string): string {
  const raw = (rawIcon || '').toLowerCase();
  if (raw.includes('flask') || raw.includes('testtube')) return 'flask';
  if (raw.includes('cube') || raw.includes('shippingbox')) return 'cube';
  if (raw.includes('cloud')) return 'cloud';
  if (raw.includes('terminal')) return 'terminal';
  if (raw.includes('cylinder') || raw.includes('database')) return 'database';
  if (raw.includes('network') || raw.includes('point.topleft')) return 'tunnels';
  if (raw.includes('globe')) return 'globe';
  if (raw.includes('gauge') || raw.includes('waveform') || raw.includes('activity')) return 'monitor';
  if (raw.includes('doc') || raw.includes('list')) return 'logs';
  return 'puzzle';
}

export function Icon({ name }: { name: string }) {
  const paths: Record<string, React.ReactNode> = {
    search: <><circle cx="10" cy="10" r="6" /><path d="m15 15 5 5" /></>,
    server: <><rect x="3" y="4" width="18" height="13" rx="2" /><path d="M8 21h8m-4-4v4" /></>,
    folder: <path d="M3 7V5.5A1.5 1.5 0 0 1 4.5 4h4.8l2 2H19.5A1.5 1.5 0 0 1 21 7.5v11A1.5 1.5 0 0 1 19.5 20h-15A1.5 1.5 0 0 1 3 18.5Z" />,
    folderPlus: <><path d="M3 7V5.5A1.5 1.5 0 0 1 4.5 4h4.8l2 2H19.5A1.5 1.5 0 0 1 21 7.5v11A1.5 1.5 0 0 1 19.5 20h-15A1.5 1.5 0 0 1 3 18.5Z" /><path d="M12 10.5v5M9.5 13h5" /></>,
    clock: <><circle cx="12" cy="12" r="9" /><path d="M12 6.5V12l3.5 2" /></>,
    pin: <><path d="M12 17v5M9 3h6l-1 6 3 3H7l3-3Z" /></>,
    tag: <><path d="m3 12 9-9h8v8l-9 10z" /><circle cx="16.5" cy="7.5" r="1.2" /></>,
    database: <><ellipse cx="12" cy="5.5" rx="8" ry="2.8" /><path d="M4 5.5v13c0 1.6 3.6 2.8 8 2.8s8-1.2 8-2.8v-13M4 12c0 1.6 3.6 2.8 8 2.8s8-1.2 8-2.8" /></>,
    key: <><path d="m12 2.5 7.5 3.5v6c0 4.5-3.2 8.1-7.5 9.5-4.3-1.4-7.5-5-7.5-9.5V6z" /><circle cx="12" cy="10" r="2" /><path d="M12 12v4" /></>,
    snippets: <path d="M3 7h5m-3-3 3 3-3 3M12 5h9M12 10h9M3 15h18M3 20h18" />,
    monitor: <path d="M2 12h4.5l2.8-8 4.4 16 2.8-8H22" />,
    ai: <path d="m12 3 2.4 6.2L20.5 12l-6.1 2.4L12 20.5l-2.4-6.1L3.5 12l6.1-2.8zM19.5 3v3.5m-1.75-1.75h3.5" />,
    settings: <><path d="m10 2 4 0 1 3 3 1 3 1v4l-2 1v3l2 2-2 3-3-1-2 1-1 2h-4l-1-3-3-1-2-1v-4l2-1V9L3 7l2-3 3 1z" /><circle cx="12" cy="12" r="3" /></>,
    terminal: <><rect x="2.5" y="4" width="19" height="16" rx="2.5" /><path d="m7 9 3.5 3L7 15m5.5 0h4.5" /></>,
    logs: <><rect x="3" y="3.5" width="18" height="17" rx="2" /><path d="M7 8.5h1m3 0h6M7 12h1m3 0h6M7 15.5h1m3 0h6" /></>,
    more: <><circle cx="5" cy="12" r="1.2" /><circle cx="12" cy="12" r="1.2" /><circle cx="19" cy="12" r="1.2" /></>,
    plus: <path d="M12 4v16M4 12h16" />,
    tunnels: <><circle cx="12" cy="12" r="9" /><path d="M8 10h8l-2-2m2 6H8l2 2" /></>,
    batch: <><rect x="3" y="4" width="18" height="5" rx="1.2" /><rect x="3" y="11" width="18" height="5" rx="1.2" /><path d="M5 20h14" /></>,
    sidebar: <><rect x="3" y="4" width="18" height="16" rx="2" /><path d="M9 4v16" /></>,
    import: <><path d="M12 3v12m0 0-4-4m4 4 4-4M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2" /></>,
    eye: <><path d="M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6-10-6-10-6Z" /><circle cx="12" cy="12" r="2.5" /></>,
    eyeOff: <><path d="M3 3l18 18M10.6 10.6a2.5 2.5 0 0 0 3.5 3.5M9.9 5.2A10.7 10.7 0 0 1 12 5c6.5 0 10 7 10 7a16.8 16.8 0 0 1-3.2 4.3M6.7 6.7C3.9 8.5 2 12 2 12s3.5 7 10 7c1.7 0 3.3-.4 4.7-1" /></>,
    puzzle: <path d="M9 4.5a2 2 0 1 1 4 0V6h4.5A1.5 1.5 0 0 1 19 7.5V11h-1.5a2 2 0 1 0 0 4H19v3.5A1.5 1.5 0 0 1 17.5 20H14v-1.5a2 2 0 1 0-4 0V20H6.5A1.5 1.5 0 0 1 5 18.5V15h1.5a2 2 0 1 0 0-4H5V7.5A1.5 1.5 0 0 1 6.5 6H9Z" />,
    flask: <><path d="M9 3h6m-5 0v5.5L4.8 18A2 2 0 0 0 6.5 21h11a2 2 0 0 0 1.7-3L14 8.5V3" /><path d="M7.5 15h9" /></>,
    cube: <><path d="M12 2.5 20 7v10l-8 4.5L4 17V7l8-4.5Z" /><path d="M12 12 20 7M12 12v9.5M12 12 4 7" /></>,
    cloud: <path d="M6.5 19h11a4 4 0 0 0 .8-7.9A5.5 5.5 0 0 0 7.6 9.3 3.8 3.8 0 0 0 6.5 19Z" />,
    globe: <><circle cx="12" cy="12" r="9" /><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18" /></>,
    check: <path d="m5 12.5 4.5 4.5L19 7.5" />,
  };
  return <svg className="ui-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">{paths[name] || paths.terminal}</svg>;
}

export function AssetSidebar({
  servers,
  current,
  ready,
  connect,
  add,
  manage,
  database,
  snippets,
  remove,
  connected,
  connectedDatabases = [],
  edit,
  changed,
  collapsed = false,
  onExpand,
  width = 245,
  onResize,
  activeTerminal = false,
  openSplit,
  openSftp,
  openMonitor,
  editDatabase,
  databaseRemoved,
  editCredential,
  insertSnippet,
  pluginSnippets = [],
}: {
  edit: (server: Server) => void;
  changed: () => void;
  servers: Server[];
  current?: string;
  ready: boolean;
  connected: string[];
  connectedDatabases?: string[];
  remove: (server: Server) => void;
  connect: (server: Server) => void;
  add: () => void;
  manage: (tab?: 'servers' | 'folders' | 'tags' | 'credentials') => void;
  database: (connection?: { id: string; name: string }) => void;
  snippets: () => void;
  collapsed?: boolean;
  onExpand?: () => void;
  width?: number;
  onResize?: (width: number) => void;
  activeTerminal?: boolean;
  openSplit?: (server: Server, vertical: boolean) => void;
  openSftp?: (server: Server) => void;
  openMonitor?: (server: Server) => void;
  editDatabase?: (connection: DatabaseConnection) => void;
  databaseRemoved?: (id: string) => void;
  editCredential?: (credential: Credential) => void;
  insertSnippet?: (snippet: SnippetItem) => void;
  pluginSnippets?: SnippetItem[];
}) {
  type SidebarMenu = ContextMenuState & {
    kind: 'server' | 'folder' | 'tag' | 'database' | 'credential' | 'snippet';
    id: string;
  };
  const [menu, setMenu] = useState<SidebarMenu | null>(null);
  const [showMoveSub, setShowMoveSub] = useState(false);
  const [folderTagInput, setFolderTagInput] = useState('');
  const [folderModal, setFolderModal] = useState<{ parentId: string } | null>(null);
  const [newFolderName, setNewFolderName] = useState('');
  const [newFolderParentId, setNewFolderParentId] = useState('');
  const [deletingFolder, setDeletingFolder] = useState<Folder | null>(null);
  const [deleteDestId, setDeleteDestId] = useState('');
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState('');
  const [dropTarget, setDropTarget] = useState<string | null>(null);

  const openMenu = (kind: SidebarMenu['kind'], id: string, label: string, x: number, y: number, anchorTop?: number) => {
    setShowMoveSub(false);
    setFolderTagInput('');
    setMenu({ kind, id, label, x, y, anchorTop });
  };

  async function operate(action: string, args: Record<string, unknown>, success: string) {
    setBusy(true);
    setNotice('');
    try {
      await request(action, args);
      changed();
      window.dispatchEvent(new Event('orbit-assets-changed'));
      setNotice(success);
      setMenu(null);
    } catch (error) {
      setNotice(String(error));
    } finally {
      setBusy(false);
    }
  }

  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState('all');
  const [allOpen, setAllOpen] = useState(true);
  const [org, setOrg] = useState<Organization>({ folders: [], tags: [], tag_links: [] });
  const [databases, setDatabases] = useState<DatabaseConnection[]>([]);
  const [credentials, setCredentials] = useState<Credential[]>([]);
  const [savedSnippets, setSavedSnippets] = useState<SnippetItem[]>([]);
  const [expanded, setExpanded] = useState<string[]>(['databases']);

  useEffect(() => {
    const refresh = () => {
      void request<DatabaseConnection[]>('database.list').then(value => setDatabases(value || [])).catch(() => {});
      void request<Credential[]>('credentials.list').then(value => setCredentials(value || [])).catch(() => {});
      try { setSavedSnippets(JSON.parse(localStorage.getItem('orbit-snippets') || '[]')); } catch { setSavedSnippets([]); }
    };
    refresh();
    window.addEventListener('orbit-assets-changed', refresh);
    return () => window.removeEventListener('orbit-assets-changed', refresh);
  }, [servers]);

  useEffect(() => {
    const refreshOrg = () => {
      void request<Organization>('organization.list').then(value => {
        if (value) setOrg(value);
      }).catch(() => {});
    };
    refreshOrg();
    window.addEventListener('orbit-assets-changed', refreshOrg);
    return () => window.removeEventListener('orbit-assets-changed', refreshOrg);
  }, [servers]);

  if (collapsed) {
    return (
      <aside className="sidebar collapsed" aria-label="资产侧栏">
        <button type="button" className="rail-btn" title="服务器" aria-label="展开服务器列表" onClick={() => { setFilter('all'); setAllOpen(true); onExpand?.(); }}><Icon name="server" /></button>
        <button type="button" className="rail-btn" title="数据库" aria-label="展开数据库列表" onClick={() => { if (!expanded.includes('databases')) setExpanded(v => [...v, 'databases']); onExpand?.(); }}><Icon name="database" /></button>
        <button type="button" className="rail-btn" title="凭据组" aria-label="展开凭据组" onClick={() => { if (!expanded.includes('credentials')) setExpanded(v => [...v, 'credentials']); onExpand?.(); }}><Icon name="key" /></button>
        <button type="button" className="rail-btn" title="命令片段" aria-label="展开命令片段" onClick={() => { if (!expanded.includes('snippets')) setExpanded(v => [...v, 'snippets']); onExpand?.(); }}><Icon name="snippets" /></button>
      </aside>
    );
  }

  const collectSubtreeIds = (folderId: string): Set<string> => {
    const ids = new Set([folderId]);
    const queue = [folderId];
    while (queue.length) {
      const id = queue.pop()!;
      for (const item of org.folders) {
        if (item.parent_id === id && !ids.has(item.id)) {
          ids.add(item.id);
          queue.push(item.id);
        }
      }
    }
    return ids;
  };

  const collectFolderServerIds = (folderId: string): string[] => {
    const ids = collectSubtreeIds(folderId);
    return servers.filter(server => server.folder_id && ids.has(server.folder_id)).map(server => server.id);
  };

  const folderDepth = (folderId: string) => {
    const byId = new Map(org.folders.map(f => [f.id, f]));
    let depth = 0;
    const visited = new Set<string>();
    let cur = byId.get(folderId);
    while (cur && !visited.has(cur.id)) {
      visited.add(cur.id);
      depth += 1;
      cur = cur.parent_id ? byId.get(cur.parent_id) : undefined;
    }
    return depth || 1;
  };

  const folderSubtreeHeight = (folderId: string, seen = new Set<string>()): number => {
    if (seen.has(folderId)) return 0;
    seen.add(folderId);
    const children = org.folders.filter(f => f.parent_id === folderId);
    if (!children.length) return 1;
    return 1 + Math.max(...children.map(c => folderSubtreeHeight(c.id, new Set(seen))));
  };

  const folderPath = (folderId: string) => {
    const byId = new Map(org.folders.map(f => [f.id, f]));
    const item = byId.get(folderId);
    if (!item) return '';
    const parts = [item.name];
    const visited = new Set([item.id]);
    let cur = item;
    while (cur.parent_id && byId.has(cur.parent_id) && !visited.has(cur.parent_id)) {
      const parent = byId.get(cur.parent_id)!;
      visited.add(parent.id);
      parts.push(parent.name);
      cur = parent;
    }
    return parts.reverse().join(' / ');
  };

  const handleDrop = async (payload: string, targetFolderId: string | null) => {
    setDropTarget(null);
    if (payload.startsWith('server:')) {
      const sid = payload.slice(7);
      const target = servers.find(s => s.id === sid);
      if (!target || (target.folder_id || null) === targetFolderId) return;
      await operate('server.move', { id: sid, folder_id: targetFolderId }, '已移动服务器');
    } else if (payload.startsWith('folder:')) {
      const fid = payload.slice(7);
      if (targetFolderId && collectSubtreeIds(fid).has(targetFolderId)) return;
      const targetDepth = targetFolderId ? folderDepth(targetFolderId) : 0;
      if (targetDepth + folderSubtreeHeight(fid) > 3) {
        setNotice('目录层级最多 3 级');
        return;
      }
      await operate('folder.move', { id: fid, input: { parent_id: targetFolderId, sort_order: null } }, '已移动目录');
    }
  };

  const sortedSiblings = (parentId: string | null) =>
    [...org.folders]
      .filter(f => (f.parent_id || null) === parentId)
      .sort((a, b) => a.sort_order - b.sort_order || a.name.localeCompare(b.name));

  const reorderFolder = async (folderItem: Folder, direction: -1 | 1) => {
    const siblings = sortedSiblings(folderItem.parent_id || null);
    const idx = siblings.findIndex(f => f.id === folderItem.id);
    const swapIdx = idx + direction;
    if (idx < 0 || swapIdx < 0 || swapIdx >= siblings.length) return;
    setMenu(null);
    setBusy(true);
    try {
      await request('folder.move', { id: folderItem.id, input: { parent_id: folderItem.parent_id || null, sort_order: swapIdx } });
      await request('folder.move', { id: siblings[swapIdx].id, input: { parent_id: folderItem.parent_id || null, sort_order: idx } });
      changed();
      window.dispatchEvent(new Event('orbit-assets-changed'));
      setNotice('已调整目录顺序');
    } catch (err) {
      setNotice(String(err));
    } finally {
      setBusy(false);
    }
  };

  const requestDeleteFolder = (folderItem: Folder) => {
    setMenu(null);
    const sub = collectSubtreeIds(folderItem.id);
    const hasContent = sub.size > 1 || servers.some(s => s.folder_id && sub.has(s.folder_id));
    if (!hasContent) {
      if (window.confirm(`删除空目录「${folderItem.name}」？`)) {
        void operate('folder.delete', { id: folderItem.id, input: { destination_folder_id: null, delete_servers: false } }, `已删除目录「${folderItem.name}」`);
      }
      return;
    }
    setDeleteDestId('');
    setDeletingFolder(folderItem);
  };

  const matches = (server: Server) => `${server.name} ${server.host} ${server.username}`.toLowerCase().includes(query.toLowerCase());
  const row = (server: Server) => {
    const isLive = connected.includes(server.id);
    const isSelected = current === server.id;
    return (
      <div
        className="asset-entry"
        key={server.id}
        draggable
        onDragStart={event => {
          event.dataTransfer.setData('text/plain', `server:${server.id}`);
          event.dataTransfer.effectAllowed = 'move';
        }}
        onContextMenu={event => {
          event.preventDefault();
          openMenu('server', server.id, `${server.name} 操作`, event.clientX, event.clientY);
        }}
      >
        <button className={`asset-server ${isSelected ? 'selected' : ''}`} disabled={!ready} aria-label={`${server.name} ${server.username}@${server.host}`} onClick={() => connect(server)}>
          <i className={`status-dot ${isLive ? 'online' : ''}`} aria-hidden="true" />
          <span>
            <span className="asset-server-name">{server.is_pinned ? '★ ' : ''}{server.name}</span>
            <small>{server.username}@{server.host}</small>
          </span>
        </button>
        <button
          className="asset-delete"
          aria-label={`服务器操作 ${server.name}`}
          aria-expanded={menu?.kind === 'server' && menu.id === server.id}
          onClick={event => {
            if (menu?.kind === 'server' && menu.id === server.id) { setMenu(null); return; }
            const rect = event.currentTarget.getBoundingClientRect();
            openMenu('server', server.id, `${server.name} 操作`, rect.right - 160, rect.bottom + 4, rect.top);
          }}
        >
          ⋯
        </button>
      </div>
    );
  };

  const renderFolder = (id: string, ancestry: string[] = []): React.ReactNode => {
    const item = org.folders.find(item => item.id === id);
    if (!item || ancestry.includes(id)) return null;
    const items = servers.filter(server => server.folder_id === id && matches(server));
    const open = expanded.includes(id) || !!query;
    const children = sortedSiblings(id);
    return (
      <div className="asset-folder" key={id}>
        <button
          className={`asset-row ${dropTarget === id ? 'drop-over' : ''}`}
          aria-expanded={open}
          draggable
          onDragStart={event => {
            event.dataTransfer.setData('text/plain', `folder:${id}`);
            event.dataTransfer.effectAllowed = 'move';
          }}
          onDragOver={event => {
            event.preventDefault();
            setDropTarget(id);
          }}
          onDragLeave={() => setDropTarget(prev => prev === id ? null : prev)}
          onDrop={event => {
            event.preventDefault();
            const payload = event.dataTransfer.getData('text/plain');
            if (payload) void handleDrop(payload, id);
          }}
          onClick={() => setExpanded(value => value.includes(id) ? value.filter(v => v !== id) : [...value, id])}
          onContextMenu={event => {
            event.preventDefault();
            openMenu('folder', id, `${item.name} 批量操作`, event.clientX, event.clientY);
          }}
        >
          <span className={`disclosure ${open ? 'open' : ''}`}>›</span>
          <Icon name="folder" />
          <strong>{item.name}</strong>
          <small>{items.length}</small>
        </button>
        {open && (
          <div className="folder-children">
            {children.map(child => renderFolder(child.id, [...ancestry, id]))}
            {items.map(row)}
          </div>
        )}
      </div>
    );
  };

  const visible = [...servers]
    .sort((a, b) => (filter === 'recent' ? (b.last_connected_at || '').localeCompare(a.last_connected_at || '') : 0) || Number(!!b.is_pinned) - Number(!!a.is_pinned) || (a.pin_order || 0) - (b.pin_order || 0))
    .filter(matches)
    .filter(server =>
      filter === 'recent'
        ? !!server.last_connected_at
        : filter === 'pinned'
          ? !!server.is_pinned
          : filter.startsWith('tag:')
            ? org.tag_links.some(link => link.server_id === server.id && link.tag_id === filter.slice(4))
            : !server.folder_id,
    );

  const applyNewTagToFolder = async (serverIds: string[]) => {
    const trimmed = folderTagInput.trim();
    if (!trimmed || !serverIds.length) return;
    setBusy(true);
    setNotice('');
    try {
      const existing = org.tags.find(tag => tag.name.toLowerCase() === trimmed.toLowerCase());
      const tag = existing || await request<{ id: string; name: string }>('tag.create', { name: trimmed });
      await request('server.batch_tags', { server_ids: serverIds, add_tag_ids: [tag.id], remove_tag_ids: [] });
      changed();
      window.dispatchEvent(new Event('orbit-assets-changed'));
      setFolderTagInput('');
      setNotice(`已为目录内 ${serverIds.length} 台主机添加标签「${tag.name}」`);
      setMenu(null);
    } catch (error) {
      setNotice(String(error));
    } finally {
      setBusy(false);
    }
  };

  const menuServer = menu?.kind === 'server' ? servers.find(s => s.id === menu.id) : null;
  const menuFolder = menu?.kind === 'folder' ? org.folders.find(f => f.id === menu.id) : null;
  const menuTag = menu?.kind === 'tag' ? org.tags.find(t => t.id === menu.id) : null;
  const menuDatabase = menu?.kind === 'database' ? databases.find(d => d.id === menu.id) : null;
  const menuCredential = menu?.kind === 'credential' ? credentials.find(c => c.id === menu.id) : null;
  const allSnippets = [...savedSnippets, ...pluginSnippets];
  const menuSnippet = menu?.kind === 'snippet' ? allSnippets.find(s => s.id === menu.id) : null;
  const menuFolderServerIds = menuFolder ? collectFolderServerIds(menuFolder.id) : [];
  const menuFolderSiblings = menuFolder ? sortedSiblings(menuFolder.parent_id || null) : [];
  const menuFolderIdx = menuFolder ? menuFolderSiblings.findIndex(f => f.id === menuFolder.id) : -1;

  const recentCount = servers.filter(server => server.last_connected_at).length;
  const pinnedCount = servers.filter(server => server.is_pinned).length;
  const allExpanded = filter === 'all' && (allOpen || !!query);

  const openCreateFolder = (parentId = '') => {
    setNewFolderName('');
    setNewFolderParentId(parentId);
    setFolderModal({ parentId });
    setMenu(null);
  };

  const submitCreateFolder = async () => {
    const trimmed = newFolderName.trim();
    if (!trimmed) return;
    setBusy(true);
    setNotice('');
    try {
      await request('folder.create', { input: { name: trimmed, parent_id: newFolderParentId || null } });
      changed();
      window.dispatchEvent(new Event('orbit-assets-changed'));
      setFolderModal(null);
      setNewFolderName('');
      setNotice(`已创建目录「${trimmed}」`);
    } catch (error) {
      setNotice(String(error));
    } finally {
      setBusy(false);
    }
  };

  const dbSubtitle = (conn: DatabaseConnection) => {
    if (conn.engine === 'remote_sqlite') return conn.sqlite_path || 'Remote SQLite';
    const endpoint = conn.host ? `${conn.host}:${conn.port}` : conn.engine;
    return conn.database_name ? `${endpoint}/${conn.database_name}` : endpoint;
  };

  const renderDatabaseRow = (conn: DatabaseConnection) => {
    const isLive = connectedDatabases.includes(conn.id);
    return (
      <div
        className="asset-entry"
        key={conn.id}
        onContextMenu={event => {
          event.preventDefault();
          openMenu('database', conn.id, `${conn.name} 操作`, event.clientX, event.clientY);
        }}
      >
        <button className="asset-server sub-item" aria-label={conn.name} onClick={() => database({ id: conn.id, name: conn.name })}>
          <i className={`status-dot ${isLive ? 'online' : ''}`} aria-hidden="true" />
          <span>
            <span className="asset-server-name">{conn.name}</span>
            <small>{dbSubtitle(conn)}</small>
          </span>
        </button>
        <button
          className="asset-delete"
          aria-label={`数据库操作 ${conn.name}`}
          onClick={event => {
            const rect = event.currentTarget.getBoundingClientRect();
            openMenu('database', conn.id, `${conn.name} 操作`, rect.right - 160, rect.bottom + 4, rect.top);
          }}
        >
          ⋯
        </button>
      </div>
    );
  };

  const filteredDatabases = databases.filter(item =>
    `${item.name} ${item.group_name || ''} ${item.host || ''} ${item.database_name || ''} ${item.sqlite_path || ''}`.toLowerCase().includes(query.toLowerCase()),
  );
  const groupedDbMap = new Map<string, DatabaseConnection[]>();
  const ungroupedDbs: DatabaseConnection[] = [];
  for (const conn of filteredDatabases) {
    const g = (conn.group_name || '').trim();
    if (!g) ungroupedDbs.push(conn);
    else {
      const list = groupedDbMap.get(g) || [];
      list.push(conn);
      groupedDbMap.set(g, list);
    }
  }

  return (
    <aside className="sidebar" style={{ width }}>
      <label className="asset-search">
        <Icon name="search" />
        <input aria-label="搜索服务器" placeholder="筛选左侧资产…" value={query} onChange={event => setQuery(event.target.value)} />
        {query && <button type="button" className="search-clear" aria-label="清除搜索" onClick={() => setQuery('')}>×</button>}
      </label>
      <nav>
        <div className="asset-heading">
          <Icon name="server" />
          <strong>服务器</strong>
          <button type="button" title="添加服务器" aria-label="添加服务器" onClick={add}><Icon name="plus" /></button>
          <button type="button" title="新建目录" aria-label="新建目录" onClick={() => openCreateFolder('')}><Icon name="folderPlus" /></button>
          <button type="button" title="管理标签" aria-label="管理标签" onClick={() => manage('tags')}><Icon name="tag" /></button>
          <button type="button" title="资产与凭据管理" aria-label="资产与凭据管理" onClick={() => manage('servers')}><Icon name="folder" /></button>
          <small>{servers.length}</small>
        </div>

        {pinnedCount > 0 && (
          <div className="asset-tree-root">
            <button
              className={`asset-row ${filter === 'pinned' ? 'selected' : ''}`}
              aria-expanded={filter === 'pinned'}
              onClick={() => {
                if (filter === 'pinned') { setFilter('all'); setAllOpen(true); }
                else setFilter('pinned');
              }}
            >
              <span className={`disclosure ${filter === 'pinned' ? 'open' : ''}`}>›</span>
              <Icon name="pin" />
              <span>置顶</span>
              <small>{pinnedCount}</small>
            </button>
            {filter === 'pinned' && <div className="folder-children">{visible.map(row)}</div>}
          </div>
        )}

        <div className="asset-tree-root">
          <button
            className={`asset-row ${filter === 'recent' ? 'selected' : ''}`}
            aria-expanded={filter === 'recent'}
            onClick={() => {
              if (filter === 'recent') { setFilter('all'); setAllOpen(true); }
              else setFilter('recent');
            }}
          >
            <span className={`disclosure ${filter === 'recent' ? 'open' : ''}`}>›</span>
            <Icon name="clock" />
            <span>最近连接</span>
            <small>{recentCount}</small>
          </button>
          {filter === 'recent' && <div className="folder-children">{visible.map(row)}</div>}
        </div>

        <div className="asset-tree-root">
          <button
            className={`asset-row ${filter === 'all' ? 'selected' : ''} ${dropTarget === '__root__' ? 'drop-over' : ''}`}
            aria-expanded={allExpanded}
            onDragOver={event => { event.preventDefault(); setDropTarget('__root__'); }}
            onDragLeave={() => setDropTarget(prev => prev === '__root__' ? null : prev)}
            onDrop={event => {
              event.preventDefault();
              const payload = event.dataTransfer.getData('text/plain');
              if (payload) void handleDrop(payload, null);
            }}
            onClick={() => {
              if (filter === 'all') setAllOpen(open => !open);
              else { setFilter('all'); setAllOpen(true); }
            }}
          >
            <span className={`disclosure ${allExpanded ? 'open' : ''}`}>›</span>
            <Icon name="server" />
            <span>全部服务器</span>
            <small>{servers.length}</small>
          </button>
          {allExpanded && (
            <div className="folder-children">
              {sortedSiblings(null).map(item => renderFolder(item.id))}
              {visible.map(row)}
            </div>
          )}
        </div>

        {!!org.tags.length && (
          <>
            <div className="asset-label">标签</div>
            {org.tags.map(tag => {
              const selected = filter === `tag:${tag.id}`;
              return (
                <div className="asset-tree-root" key={tag.id}>
                  <button
                    className={`asset-row ${selected ? 'selected' : ''}`}
                    aria-expanded={selected}
                    onClick={() => {
                      if (selected) { setFilter('all'); setAllOpen(true); }
                      else setFilter(`tag:${tag.id}`);
                    }}
                    onContextMenu={event => {
                      event.preventDefault();
                      openMenu('tag', tag.id, `${tag.name} 标签操作`, event.clientX, event.clientY);
                    }}
                  >
                    <span className={`disclosure ${selected ? 'open' : ''}`}>›</span>
                    <Icon name="tag" />
                    <span>{tag.name}</span>
                    <small>{org.tag_links.filter(link => link.tag_id === tag.id).length}</small>
                  </button>
                  {selected && <div className="folder-children">{visible.map(row)}</div>}
                </div>
              );
            })}
          </>
        )}

        <div className="asset-group section-databases">
          <div className="asset-section">
            <button aria-label="展开数据库" aria-expanded={expanded.includes('databases')} onClick={() => setExpanded(items => items.includes('databases') ? items.filter(id => id !== 'databases') : [...items, 'databases'])}>
              <span className={`disclosure ${expanded.includes('databases') ? 'open' : ''}`}>›</span>
              <Icon name="database" />
              <strong>数据库</strong>
            </button>
            <button className="section-plus" aria-label="管理数据库" onClick={() => database()}><Icon name="plus" /></button>
            <small>{databases.length}</small>
          </div>
          {expanded.includes('databases') && (
            filteredDatabases.length === 0
              ? <p className="asset-empty-hint">暂无数据库连接，点击 + 创建</p>
              : (
                <>
                  {Array.from(groupedDbMap.entries()).sort(([a], [b]) => a.localeCompare(b)).map(([groupName, conns]) => {
                    const gKey = `dbgrp:${groupName}`;
                    const gOpen = expanded.includes(gKey) || !!query;
                    return (
                      <div key={gKey} className="asset-folder">
                        <button className="asset-row sub-item" aria-expanded={gOpen} onClick={() => setExpanded(items => items.includes(gKey) ? items.filter(id => id !== gKey) : [...items, gKey])}>
                          <span className={`disclosure ${gOpen ? 'open' : ''}`}>›</span>
                          <Icon name="folder" />
                          <strong>{groupName}</strong>
                          <small>{conns.length}</small>
                        </button>
                        {gOpen && <div className="folder-children">{conns.map(renderDatabaseRow)}</div>}
                      </div>
                    );
                  })}
                  {ungroupedDbs.map(renderDatabaseRow)}
                </>
              )
          )}
        </div>

        <div className="asset-group section-credentials">
          <div className="asset-section">
            <button aria-label="展开凭据组" aria-expanded={expanded.includes('credentials')} onClick={() => setExpanded(items => items.includes('credentials') ? items.filter(id => id !== 'credentials') : [...items, 'credentials'])}>
              <span className={`disclosure ${expanded.includes('credentials') ? 'open' : ''}`}>›</span>
              <Icon name="key" />
              <strong>凭据组</strong>
            </button>
            <button className="section-plus" aria-label="管理凭据组" onClick={() => manage('credentials')}><Icon name="plus" /></button>
            <small>{credentials.length}</small>
          </div>
          {expanded.includes('credentials') && (
            credentials.length === 0
              ? <p className="asset-empty-hint">暂无凭据组</p>
              : credentials
                  .filter(item => item.name.toLowerCase().includes(query.toLowerCase()))
                  .map(item => (
                    <button
                      className="asset-row sub-item"
                      key={item.id}
                      onClick={() => manage('credentials')}
                      onDoubleClick={() => editCredential?.(item)}
                      onContextMenu={event => {
                        event.preventDefault();
                        openMenu('credential', item.id, `${item.name} 操作`, event.clientX, event.clientY);
                      }}
                    >
                      <Icon name="key" />
                      <span>{item.name}</span>
                    </button>
                  ))
          )}
        </div>

        <div className="asset-group section-snippets">
          <div className="asset-section">
            <button aria-label="展开命令片段" aria-expanded={expanded.includes('snippets')} onClick={() => setExpanded(items => items.includes('snippets') ? items.filter(id => id !== 'snippets') : [...items, 'snippets'])}>
              <span className={`disclosure ${expanded.includes('snippets') ? 'open' : ''}`}>›</span>
              <Icon name="snippets" />
              <strong>命令片段</strong>
            </button>
            <button className="section-plus" aria-label="管理命令片段" onClick={snippets}><Icon name="plus" /></button>
            <small>{allSnippets.length}</small>
          </div>
          {expanded.includes('snippets') && (
            allSnippets.length === 0
              ? <p className="asset-empty-hint">暂无命令片段，点击 + 创建</p>
              : allSnippets
                  .filter(item => `${item.name} ${item.command} ${item.pluginName || ''}`.toLowerCase().includes(query.toLowerCase()))
                  .map(item => (
                    <button
                      className="asset-row sub-item"
                      key={item.id}
                      onClick={() => insertSnippet ? insertSnippet(item) : snippets()}
                      onContextMenu={event => {
                        event.preventDefault();
                        openMenu('snippet', item.id, `${item.name} 操作`, event.clientX, event.clientY);
                      }}
                    >
                      <Icon name="snippets" />
                      <span>{item.name}</span>
                      {item.readonly && <span className="asset-tag">插件</span>}
                    </button>
                  ))
          )}
        </div>
      </nav>

      {notice && <p className="asset-notice" role="status">{notice}</p>}

      <div
        className="sidebar-resizer"
        role="separator"
        aria-label="调整资产栏宽度"
        aria-orientation="vertical"
        tabIndex={0}
        aria-valuenow={width}
        aria-valuemin={180}
        aria-valuemax={480}
        onKeyDown={event => {
          if (event.key === 'ArrowLeft') onResize?.(width - 20);
          if (event.key === 'ArrowRight') onResize?.(width + 20);
        }}
        onPointerDown={event => {
          event.preventDefault();
          event.currentTarget.setPointerCapture(event.pointerId);
        }}
        onPointerMove={event => {
          if (event.currentTarget.hasPointerCapture(event.pointerId)) {
            onResize?.(event.clientX - event.currentTarget.parentElement!.getBoundingClientRect().left);
          }
        }}
        onPointerUp={event => event.currentTarget.releasePointerCapture(event.pointerId)}
      />

      <ContextMenu state={menu} onClose={() => setMenu(null)}>
        {menuServer && (
          <>
            <button role="menuitem" onClick={() => { setMenu(null); connect(menuServer); }}>连接</button>
            {activeTerminal && openSplit && (
              <>
                <button role="menuitem" onClick={() => { setMenu(null); openSplit(menuServer, false); }}>在右侧分屏打开</button>
                <button role="menuitem" onClick={() => { setMenu(null); openSplit(menuServer, true); }}>在下方分屏打开</button>
              </>
            )}
            {openSftp && <button role="menuitem" onClick={() => { setMenu(null); openSftp(menuServer); }}>打开 SFTP</button>}
            {openMonitor && <button role="menuitem" onClick={() => { setMenu(null); openMonitor(menuServer); }}>打开监控</button>}
            <div className="asset-menu-divider" />
            <button role="menuitem" onClick={() => { setMenu(null); edit(menuServer); }}>编辑连接</button>
            <button role="menuitem" disabled={busy} onClick={() => void operate('server.duplicate', { id: menuServer.id, name: `${menuServer.name} 副本` }, '已复制服务器')}>复制服务器</button>
            <button role="menuitem" disabled={busy} onClick={() => void operate('server.test', { id: menuServer.id }, '连接测试成功')}>测试连接</button>
            <button role="menuitem" disabled={busy} onClick={() => void operate('server.pin', { id: menuServer.id, is_pinned: !menuServer.is_pinned }, menuServer.is_pinned ? '已取消置顶' : '已置顶')}>{menuServer.is_pinned ? '取消置顶' : '置顶'}</button>
            <button role="menuitem" onClick={() => void navigator.clipboard.writeText(`${menuServer.username}@${menuServer.host}:${menuServer.port}`).then(() => { setMenu(null); setNotice('已复制连接地址'); }).catch(error => setNotice(String(error)))}>复制连接地址</button>
            <div className="asset-menu-divider" />
            <button role="menuitem" onClick={() => setShowMoveSub(v => !v)}>{showMoveSub ? '▾ ' : '▸ '}移动到目录…</button>
            {showMoveSub && (
              <div className="asset-menu-sub">
                <button role="menuitem" disabled={busy || !menuServer.folder_id} onClick={() => void operate('server.move', { id: menuServer.id, folder_id: null }, '已移动到未分类')}>未分类</button>
                {org.folders.map(f => (
                  <button key={f.id} role="menuitem" disabled={busy || menuServer.folder_id === f.id} onClick={() => void operate('server.move', { id: menuServer.id, folder_id: f.id }, `已移动到「${f.name}」`)}>
                    {folderPath(f.id)}
                  </button>
                ))}
              </div>
            )}
            <div className="asset-menu-divider" />
            <div className="asset-menu-label">标签</div>
            {org.tags.map(tag => {
              const hasTag = org.tag_links.some(link => link.server_id === menuServer.id && link.tag_id === tag.id);
              return (
                <button
                  key={tag.id}
                  role="menuitem"
                  disabled={busy}
                  onClick={() => void operate(
                    'server.batch_tags',
                    { server_ids: [menuServer.id], add_tag_ids: hasTag ? [] : [tag.id], remove_tag_ids: hasTag ? [tag.id] : [] },
                    hasTag ? `已移除标签「${tag.name}」` : `已添加标签「${tag.name}」`,
                  )}
                >
                  {hasTag ? '✓ ' : ''}{tag.name}
                </button>
              );
            })}
            <button role="menuitem" onClick={() => { setMenu(null); manage(); }}>批量/管理标签…</button>
            <div className="asset-menu-divider" />
            <button role="menuitem" className="danger-item" disabled={busy || connected.includes(menuServer.id)} onClick={() => { setMenu(null); remove(menuServer); }}>删除服务器</button>
          </>
        )}

        {menuFolder && (
          <>
            <div className="asset-menu-label">目录：{menuFolder.name}（{menuFolderServerIds.length} 台）</div>
            {folderDepth(menuFolder.id) < 3 && (
              <button role="menuitem" onClick={() => openCreateFolder(menuFolder.id)}>新建子目录</button>
            )}
            <button
              role="menuitem"
              onClick={() => {
                const target = menuFolder;
                setMenu(null);
                const next = window.prompt('目录名称', target.name);
                if (next?.trim()) void operate('folder.rename', { id: target.id, input: { name: next.trim() } }, '已重命名目录');
              }}
            >
              重命名目录
            </button>
            <button role="menuitem" disabled={busy || menuFolderIdx <= 0} onClick={() => void reorderFolder(menuFolder, -1)}>上移</button>
            <button role="menuitem" disabled={busy || menuFolderIdx < 0 || menuFolderIdx >= menuFolderSiblings.length - 1} onClick={() => void reorderFolder(menuFolder, 1)}>下移</button>
            <div className="asset-menu-divider" />
            {menuFolderServerIds.length === 0 ? (
              <div className="asset-menu-label">此目录暂无主机</div>
            ) : (
              <>
                {org.tags.map(tag => {
                  const count = menuFolderServerIds.filter(sid => org.tag_links.some(link => link.server_id === sid && link.tag_id === tag.id)).length;
                  const allHave = count === menuFolderServerIds.length;
                  return (
                    <button
                      key={tag.id}
                      role="menuitem"
                      disabled={busy}
                      onClick={() => void operate(
                        'server.batch_tags',
                        { server_ids: menuFolderServerIds, add_tag_ids: allHave ? [] : [tag.id], remove_tag_ids: allHave ? [tag.id] : [] },
                        allHave ? `已从目录移除标签「${tag.name}」` : `已为目录添加标签「${tag.name}」`,
                      )}
                    >
                      {allHave ? '✓ ' : ''}{tag.name} ({count}/{menuFolderServerIds.length})
                    </button>
                  );
                })}
                <form className="asset-menu-inline-form" onSubmit={event => { event.preventDefault(); void applyNewTagToFolder(menuFolderServerIds); }}>
                  <input aria-label="新建标签并打到此目录" placeholder="新建标签打到此目录" value={folderTagInput} onChange={event => setFolderTagInput(event.target.value)} />
                  <button type="submit" disabled={busy || !folderTagInput.trim()}>应用</button>
                </form>
              </>
            )}
            <div className="asset-menu-divider" />
            <button role="menuitem" onClick={() => { setMenu(null); manage('servers'); }}>批量/管理标签…</button>
            <div className="asset-menu-divider" />
            <button role="menuitem" className="danger-item" disabled={busy} onClick={() => requestDeleteFolder(menuFolder)}>删除目录</button>
          </>
        )}

        {menuTag && (
          <>
            <button role="menuitem" onClick={() => { setFilter(`tag:${menuTag.id}`); setMenu(null); }}>筛选此标签</button>
            <button role="menuitem" onClick={() => { setMenu(null); manage('tags'); }}>批量/管理标签…</button>
            <div className="asset-menu-divider" />
            <button
              role="menuitem"
              className="danger-item"
              disabled={busy}
              onClick={() => {
                const target = menuTag;
                setMenu(null);
                if (window.confirm(`确定删除标签「${target.name}」？此操作不会删除主机。`)) {
                  void operate('tag.delete', { id: target.id }, `已删除标签「${target.name}」`);
                }
              }}
            >
              删除标签
            </button>
          </>
        )}

        {menuDatabase && (
          <>
            <button role="menuitem" onClick={() => { setMenu(null); database({ id: menuDatabase.id, name: menuDatabase.name }); }}>打开数据库</button>
            <button role="menuitem" disabled={busy} onClick={() => void operate('database.test', { id: menuDatabase.id }, '数据库连接测试成功')}>测试连接</button>
            <button role="menuitem" disabled={busy} onClick={() => void operate('database.backup', { id: menuDatabase.id }, '数据库备份完成')}>备份数据库</button>
            <div className="asset-menu-divider" />
            <button role="menuitem" onClick={() => { const d = menuDatabase; setMenu(null); if (editDatabase) editDatabase(d); else database({ id: d.id, name: d.name }); }}>编辑连接</button>
            <div className="asset-menu-divider" />
            <button
              role="menuitem"
              className="danger-item"
              disabled={busy}
              onClick={() => {
                const d = menuDatabase;
                setMenu(null);
                if (window.confirm(`删除数据库连接「${d.name}」？`)) {
                  void operate('database.delete', { id: d.id }, `已删除连接「${d.name}」`).then(() => databaseRemoved?.(d.id));
                }
              }}
            >
              删除连接
            </button>
          </>
        )}

        {menuCredential && (
          <>
            <button role="menuitem" onClick={() => { const c = menuCredential; setMenu(null); if (editCredential) editCredential(c); else manage('credentials'); }}>编辑凭据组</button>
            <div className="asset-menu-divider" />
            <button
              role="menuitem"
              className="danger-item"
              disabled={busy}
              onClick={() => {
                const c = menuCredential;
                setMenu(null);
                if (window.confirm(`删除凭据组「${c.name}」？`)) {
                  void operate('credentials.delete', { id: c.id }, `已删除凭据组「${c.name}」`);
                }
              }}
            >
              删除凭据组
            </button>
          </>
        )}

        {menuSnippet && (
          <>
            <button role="menuitem" disabled={!activeTerminal} onClick={() => { const s = menuSnippet; setMenu(null); if (insertSnippet) insertSnippet(s); else snippets(); }}>插入到终端</button>
            <button role="menuitem" onClick={() => { const cmd = menuSnippet.command; setMenu(null); void navigator.clipboard.writeText(cmd).then(() => setNotice('已复制命令片段')); }}>复制命令</button>
            {!menuSnippet.readonly && (
              <>
                <button role="menuitem" onClick={() => { setMenu(null); snippets(); }}>编辑片段</button>
                <div className="asset-menu-divider" />
                <button
                  role="menuitem"
                  className="danger-item"
                  onClick={() => {
                    const s = menuSnippet;
                    setMenu(null);
                    if (window.confirm(`删除命令片段「${s.name}」？`)) {
                      const next = savedSnippets.filter(item => item.id !== s.id);
                      localStorage.setItem('orbit-snippets', JSON.stringify(next));
                      setSavedSnippets(next);
                      window.dispatchEvent(new Event('orbit-assets-changed'));
                    }
                  }}
                >
                  删除片段
                </button>
              </>
            )}
          </>
        )}
      </ContextMenu>

      {folderModal && createPortal(
        <div className="scrim" onPointerDown={event => { if (event.target === event.currentTarget && !busy) setFolderModal(null); }}>
          <section className="dialog" role="dialog" aria-modal="true" aria-label="新建目录">
            <div className="dialog-heading">
              <h2>新建目录</h2>
              <button type="button" disabled={busy} onClick={() => setFolderModal(null)}>关闭</button>
            </div>
            <label>
              目录名称
              <input
                autoFocus
                aria-label="目录名称"
                placeholder="输入目录名称"
                value={newFolderName}
                onChange={event => setNewFolderName(event.target.value)}
                onKeyDown={event => {
                  if (event.key === 'Enter' && newFolderName.trim()) {
                    event.preventDefault();
                    void submitCreateFolder();
                  }
                }}
              />
            </label>
            <label>
              上级目录
              <select aria-label="上级目录" value={newFolderParentId} onChange={event => setNewFolderParentId(event.target.value)}>
                <option value="">根目录（一级目录）</option>
                {org.folders
                  .filter(item => folderDepth(item.id) < 3)
                  .sort((a, b) => folderPath(a.id).localeCompare(folderPath(b.id)))
                  .map(item => <option key={item.id} value={item.id}>{folderPath(item.id)}</option>)}
              </select>
            </label>
            <div className="dialog-actions">
              <button type="button" disabled={busy} onClick={() => setFolderModal(null)}>取消</button>
              <button type="button" className="primary" disabled={busy || !newFolderName.trim()} onClick={() => void submitCreateFolder()}>创建</button>
            </div>
          </section>
        </div>,
        document.querySelector('.app') || document.body,
      )}

      {deletingFolder && (
        <ModalScrim dismissible={!busy} onClose={() => setDeletingFolder(null)}>
          <section className="dialog" role="dialog" aria-modal="true" aria-label="删除非空目录">
            <div className="dialog-heading">
              <h2>删除非空目录「{deletingFolder.name}」</h2>
              <button type="button" disabled={busy} onClick={() => setDeletingFolder(null)}>取消</button>
            </div>
            <p className="muted">请选择目录内服务器的目标归属，或连同服务器一起删除。</p>
            <label>
              移动服务器到
              <select value={deleteDestId} onChange={e => setDeleteDestId(e.target.value)}>
                <option value="">未分类</option>
                {org.folders
                  .filter(f => !collectSubtreeIds(deletingFolder.id).has(f.id))
                  .map(f => <option key={f.id} value={f.id}>{folderPath(f.id)}</option>)}
              </select>
            </label>
            <div className="dialog-actions">
              <button
                type="button"
                className="danger-btn"
                disabled={busy}
                onClick={() => {
                  const target = deletingFolder;
                  if (!window.confirm(`确认连同「${target.name}」下的全部服务器一起删除？此操作不可撤销。`)) return;
                  setDeletingFolder(null);
                  void operate('folder.delete', { id: target.id, input: { destination_folder_id: null, delete_servers: true } }, `已删除目录「${target.name}」及服务器`);
                }}
              >
                连同服务器删除
              </button>
              <span className="spacer" />
              <button type="button" disabled={busy} onClick={() => setDeletingFolder(null)}>取消</button>
              <button
                type="button"
                className="primary"
                disabled={busy}
                onClick={() => {
                  const target = deletingFolder;
                  const dest = deleteDestId || null;
                  setDeletingFolder(null);
                  void operate('folder.delete', { id: target.id, input: { destination_folder_id: dest, delete_servers: false } }, `已删除目录「${target.name}」`);
                }}
              >
                移动并删除目录
              </button>
            </div>
          </section>
        </ModalScrim>
      )}
    </aside>
  );
}

export function Home({
  servers,
  connect,
  local,
  add,
  palette,
  openImport,
  edit,
  remove,
  changed,
}: {
  servers: Server[];
  connect: (server: Server) => void;
  local: () => void;
  add: () => void;
  palette: () => void;
  openImport: (source: 'xshell' | 'ssh_config') => void;
  edit?: (server: Server) => void;
  remove?: (server: Server) => void;
  changed?: () => void;
}) {
  const [showAll, setShowAll] = useState(false);
  const [homeMenu, setHomeMenu] = useState<(ContextMenuState & { server: Server }) | null>(null);
  const recent = servers
    .filter(server => server.last_connected_at)
    .sort((a, b) => (b.last_connected_at || '').localeCompare(a.last_connected_at || ''))
    .slice(0, 8);
  const items = showAll ? servers : recent;

  return (
    <div className="home">
      <div className="home-content">
        <header>
          <h2>{showAll ? `全部服务器 (${servers.length})` : '最近连接'}</h2>
          {servers.length > 0 && (
            <button type="button" className="home-link" onClick={() => setShowAll(v => !v)}>
              {showAll ? '返回最近连接' : `查看全部 (${servers.length})`}
            </button>
          )}
        </header>

        {items.length > 0 ? (
          <div className="recent-list">
            {items.map(server => (
              <div
                key={server.id}
                className="recent-row-wrap"
                onContextMenu={event => {
                  event.preventDefault();
                  setHomeMenu({ x: event.clientX, y: event.clientY, label: `${server.name} 操作`, server });
                }}
              >
                <button onClick={() => connect(server)}>
                  <i className={`dot ${server.last_connection_result === 'failed' ? 'failed' : ''}`} />
                  <span className="recent-meta">
                    <span className="recent-title-row">
                      <strong>{server.is_pinned ? '★ ' : ''}{server.name}</strong>
                      {server.group_name && <em>{server.group_name}</em>}
                    </span>
                    <code>{server.host}:{server.port}</code>
                  </span>
                  <small>{server.last_connected_at ? new Date(server.last_connected_at).toLocaleDateString() : '尚未连接'}</small>
                </button>
                <button
                  type="button"
                  className="recent-more"
                  aria-label={`更多操作 ${server.name}`}
                  onClick={event => {
                    const rect = event.currentTarget.getBoundingClientRect();
                    setHomeMenu({ x: rect.right - 160, y: rect.bottom + 4, anchorTop: rect.top, label: `${server.name} 操作`, server });
                  }}
                >
                  ⋯
                </button>
              </div>
            ))}
          </div>
        ) : (
          <div className="home-empty">
            <Icon name="server" />
            <p>{servers.length ? '暂无连接记录' : '暂无服务器'}</p>
            <small>{servers.length ? '从左侧双击或点击「查看全部」连接服务器，或从 Xshell / SSH Config 批量导入。' : '添加服务器、导入 Xshell / SSH 配置或打开本地终端，开始工作。'}</small>
          </div>
        )}

        <div className="home-actions">
          <button className="primary" aria-label="首页添加服务器" onClick={add}><Icon name="plus" />{servers.length ? '添加服务器' : '添加第一台服务器'}</button>
          <button onClick={local}><Icon name="terminal" />本地终端</button>
          <button onClick={() => openImport('xshell')}><Icon name="import" />导入 Xshell / SSH</button>
          <button onClick={palette}><Icon name="search" />命令面板</button>
        </div>
      </div>

      <ContextMenu state={homeMenu} onClose={() => setHomeMenu(null)}>
        {homeMenu && (
          <>
            <button role="menuitem" onClick={() => { const s = homeMenu.server; setHomeMenu(null); connect(s); }}>连接</button>
            {edit && <button role="menuitem" onClick={() => { const s = homeMenu.server; setHomeMenu(null); edit(s); }}>编辑连接</button>}
            <button
              role="menuitem"
              onClick={() => {
                const s = homeMenu.server;
                setHomeMenu(null);
                void request('server.pin', { id: s.id, is_pinned: !s.is_pinned }).then(() => changed?.()).catch(() => {});
              }}
            >
              {homeMenu.server.is_pinned ? '取消置顶' : '置顶'}
            </button>
            <button
              role="menuitem"
              onClick={() => {
                const s = homeMenu.server;
                setHomeMenu(null);
                void navigator.clipboard.writeText(`${s.username}@${s.host}:${s.port}`).catch(() => {});
              }}
            >
              复制连接地址
            </button>
            {remove && (
              <>
                <div className="asset-menu-divider" />
                <button role="menuitem" className="danger-item" onClick={() => { const s = homeMenu.server; setHomeMenu(null); remove(s); }}>删除服务器</button>
              </>
            )}
          </>
        )}
      </ContextMenu>
    </div>
  );
}
