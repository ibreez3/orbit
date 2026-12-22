import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Organization, Server, request } from './api';

export function Icon({ name }: { name: string }) {
  const paths: Record<string, React.ReactNode> = {
    search: <><circle cx="10" cy="10" r="6" /><path d="m15 15 5 5" /></>,
    server: <><rect x="3" y="4" width="18" height="13" rx="2" /><path d="M8 21h8m-4-4v4" /></>,
    folder: <path d="M3 7V5.5A1.5 1.5 0 0 1 4.5 4h4.8l2 2H19.5A1.5 1.5 0 0 1 21 7.5v11A1.5 1.5 0 0 1 19.5 20h-15A1.5 1.5 0 0 1 3 18.5Z" />,
    folderPlus: <><path d="M3 7V5.5A1.5 1.5 0 0 1 4.5 4h4.8l2 2H19.5A1.5 1.5 0 0 1 21 7.5v11A1.5 1.5 0 0 1 19.5 20h-15A1.5 1.5 0 0 1 3 18.5Z" /><path d="M12 10.5v5M9.5 13h5" /></>,
    clock: <><circle cx="12" cy="12" r="9" /><path d="M12 6.5V12l3.5 2" /></>,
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
    check: <path d="m5 12.5 4.5 4.5L19 7.5" />,
  };
  return <svg className="ui-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">{paths[name] || paths.terminal}</svg>;
}

export function AssetSidebar({ servers, current, ready, connect, add, manage, database, snippets, remove, connected, edit, changed, collapsed = false, onExpand, width = 245, onResize }: {
  edit: (server: Server) => void;
  changed: () => void;
  servers: Server[];
  current?: string;
  ready: boolean;
  connected: string[];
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
}) {
  const [menu, setMenu] = useState<{ kind: 'server' | 'folder'; id: string; x: number; y: number; anchorTop?: number } | null>(null);
  const [menuPos, setMenuPos] = useState({ top: 0, left: 0 });
  const [folderTagInput, setFolderTagInput] = useState('');
  const [folderModal, setFolderModal] = useState<{ parentId: string } | null>(null);
  const [newFolderName, setNewFolderName] = useState('');
  const [newFolderParentId, setNewFolderParentId] = useState('');
  const menuRef = useRef<HTMLDivElement>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState('');

  const openMenu = (kind: 'server' | 'folder', id: string, x: number, y: number, anchorTop?: number) => {
    setMenuPos({ top: y, left: x });
    setFolderTagInput('');
    setMenu({ kind, id, x, y, anchorTop });
  };

  useLayoutEffect(() => {
    if (!menu || !menuRef.current) return;
    const { offsetWidth: w, offsetHeight: h } = menuRef.current;
    const left = Math.max(8, Math.min(menu.x, window.innerWidth - w - 8));
    const top = menu.y + h <= window.innerHeight - 8
      ? menu.y
      : Math.max(8, (menu.anchorTop ?? menu.y) - h - 4);
    setMenuPos({ top, left });
  }, [menu]);

  useEffect(() => {
    if (!menu) return;
    const dismiss = (event: PointerEvent) => {
      const target = event.target as Element | null;
      if (!target?.closest('.asset-menu') && !target?.closest('.asset-delete')) setMenu(null);
    };
    const escape = (event: KeyboardEvent) => { if (event.key === 'Escape') setMenu(null); };
    const onResize = () => setMenu(null);
    const onScroll = (event: Event) => {
      if ((event.target as Element | null)?.closest?.('.asset-menu')) return;
      setMenu(null);
    };
    window.addEventListener('pointerdown', dismiss);
    window.addEventListener('keydown', escape);
    window.addEventListener('resize', onResize);
    window.addEventListener('scroll', onScroll, true);
    return () => {
      window.removeEventListener('pointerdown', dismiss);
      window.removeEventListener('keydown', escape);
      window.removeEventListener('resize', onResize);
      window.removeEventListener('scroll', onScroll, true);
    };
  }, [menu]);

  async function operate(action: string, args: Record<string, unknown>, success: string) {
    setBusy(true);
    setNotice('');
    try {
      await request(action, args);
      changed();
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
  const [databases, setDatabases] = useState<{ id: string; name: string; engine: string }[]>([]);
  const [credentials, setCredentials] = useState<{ id: string; name: string }[]>([]);
  const [savedSnippets, setSavedSnippets] = useState<{ id: string; name: string }[]>([]);

  useEffect(() => {
    const refresh = () => {
      void request<typeof databases>('database.list').then(value => setDatabases(value || [])).catch(() => {});
      void request<typeof credentials>('credentials.list').then(value => setCredentials(value || [])).catch(() => {});
      try { setSavedSnippets(JSON.parse(localStorage.getItem('orbit-snippets') || '[]')); } catch { setSavedSnippets([]); }
    };
    refresh();
    window.addEventListener('orbit-assets-changed', refresh);
    return () => window.removeEventListener('orbit-assets-changed', refresh);
  }, [servers]);

  const [expanded, setExpanded] = useState<string[]>(['databases']);
  useEffect(() => {
    const refreshOrg = () => { void request<Organization>('organization.list').then(value => { if (value) setOrg(value); }).catch(() => {}); };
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

  const matches = (server: Server) => `${server.name} ${server.host} ${server.username}`.toLowerCase().includes(query.toLowerCase());
  const row = (server: Server) => {
    const isLive = connected.includes(server.id);
    const isSelected = current === server.id;
    return (
      <div className="asset-entry" key={server.id} onContextMenu={event => { event.preventDefault(); openMenu('server', server.id, event.clientX, event.clientY); }}>
        <button className={`asset-server ${isSelected ? 'selected' : ''}`} disabled={!ready} aria-label={`${server.name} ${server.username}@${server.host}`} onClick={() => connect(server)}>
          <i className={`status-dot ${isLive ? 'online' : ''}`} aria-hidden="true" />
          <span>
            <span className="asset-server-name">{server.is_pinned ? '★ ' : ''}{server.name}</span>
            <small>{server.username}@{server.host}</small>
          </span>
        </button>
        <button className="asset-delete" aria-label={`服务器操作 ${server.name}`} aria-expanded={menu?.kind === 'server' && menu.id === server.id} onClick={event => {
          if (menu?.kind === 'server' && menu.id === server.id) { setMenu(null); return; }
          const rect = event.currentTarget.getBoundingClientRect();
          openMenu('server', server.id, rect.right - 160, rect.bottom + 4, rect.top);
        }}>⋯</button>
      </div>
    );
  };

  const folder = (id: string, ancestry: string[] = []): React.ReactNode => {
    const item = org.folders.find(item => item.id === id);
    if (!item || ancestry.includes(id)) return null;
    const items = servers.filter(server => server.folder_id === id && matches(server));
    const open = expanded.includes(id) || !!query;
    return (
      <div className="asset-folder" key={id}>
        <button
          className="asset-row"
          aria-expanded={open}
          onClick={() => setExpanded(value => value.includes(id) ? value.filter(value => value !== id) : [...value, id])}
          onContextMenu={event => { event.preventDefault(); openMenu('folder', id, event.clientX, event.clientY); }}
        >
          <span className={`disclosure ${open ? 'open' : ''}`}>›</span>
          <Icon name="folder" />
          <strong>{item.name}</strong>
          <small>{items.length}</small>
        </button>
        {open && <div className="folder-children">{org.folders.filter(child => child.parent_id === id).map(child => folder(child.id, [...ancestry, id]))}{items.map(row)}</div>}
      </div>
    );
  };

  const visible = [...servers]
    .sort((a, b) => (filter === 'recent' ? (b.last_connected_at || '').localeCompare(a.last_connected_at || '') : 0) || Number(!!b.is_pinned) - Number(!!a.is_pinned) || (a.pin_order || 0) - (b.pin_order || 0))
    .filter(matches)
    .filter(server => filter === 'recent' ? !!server.last_connected_at : filter.startsWith('tag:') ? org.tag_links.some(link => link.server_id === server.id && link.tag_id === filter.slice(4)) : !server.folder_id);
  const collectFolderServerIds = (folderId: string): string[] => {
    const ids = new Set([folderId]);
    const queue = [folderId];
    while (queue.length) {
      const current = queue.pop()!;
      for (const item of org.folders) {
        if (item.parent_id === current && !ids.has(item.id)) {
          ids.add(item.id);
          queue.push(item.id);
        }
      }
    }
    return servers.filter(server => server.folder_id && ids.has(server.folder_id)).map(server => server.id);
  };

  const applyNewTagToFolder = async (folderId: string, serverIds: string[]) => {
    const trimmed = folderTagInput.trim();
    if (!trimmed || !serverIds.length) return;
    setBusy(true);
    setNotice('');
    try {
      const existing = org.tags.find(tag => tag.name.toLowerCase() === trimmed.toLowerCase());
      const tag = existing || await request<{ id: string; name: string }>('tag.create', { name: trimmed });
      await request('server.batch_tags', { server_ids: serverIds, add_tag_ids: [tag.id], remove_tag_ids: [] });
      changed();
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
  const menuFolderServerIds = menuFolder ? collectFolderServerIds(menuFolder.id) : [];
  const recentCount = servers.filter(server => server.last_connected_at).length;
  const allExpanded = filter === 'all' && (allOpen || !!query);

  const folderDepth = (folderId: string) => {
    const byId = new Map(org.folders.map(f => [f.id, f]));
    let depth = 0;
    const visited = new Set<string>();
    let current = byId.get(folderId);
    while (current && !visited.has(current.id)) {
      visited.add(current.id);
      depth += 1;
      current = current.parent_id ? byId.get(current.parent_id) : undefined;
    }
    return depth || 1;
  };

  const folderPath = (folderId: string) => {
    const byId = new Map(org.folders.map(f => [f.id, f]));
    const folder = byId.get(folderId);
    if (!folder) return '';
    const parts = [folder.name];
    const visited = new Set([folder.id]);
    let current = folder;
    while (current.parent_id && byId.has(current.parent_id) && !visited.has(current.parent_id)) {
      const parent = byId.get(current.parent_id)!;
      visited.add(parent.id);
      parts.push(parent.name);
      current = parent;
    }
    return parts.reverse().join(' / ');
  };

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
        <div className="asset-tree-root">
          <button
            className={`asset-row ${filter === 'recent' ? 'selected' : ''}`}
            aria-expanded={filter === 'recent'}
            onClick={() => {
              if (filter === 'recent') {
                setFilter('all');
                setAllOpen(true);
              } else {
                setFilter('recent');
              }
            }}
          >
            <span className={`disclosure ${filter === 'recent' ? 'open' : ''}`}>›</span>
            <Icon name="clock" />
            <span>最近连接</span>
            <small>{recentCount}</small>
          </button>
          {filter === 'recent' && (
            <div className="folder-children">
              {visible.map(row)}
            </div>
          )}
        </div>
        <div className="asset-tree-root">
          <button
            className={`asset-row ${filter === 'all' ? 'selected' : ''}`}
            aria-expanded={allExpanded}
            onClick={() => {
              if (filter === 'all') {
                setAllOpen(open => !open);
              } else {
                setFilter('all');
                setAllOpen(true);
              }
            }}
          >
            <span className={`disclosure ${allExpanded ? 'open' : ''}`}>›</span>
            <Icon name="server" />
            <span>全部服务器</span>
            <small>{servers.length}</small>
          </button>
          {allExpanded && (
            <div className="folder-children">
              {org.folders.filter(item => !item.parent_id).map(item => folder(item.id))}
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
                      if (selected) {
                        setFilter('all');
                        setAllOpen(true);
                      } else {
                        setFilter(`tag:${tag.id}`);
                      }
                    }}
                  >
                    <span className={`disclosure ${selected ? 'open' : ''}`}>›</span>
                    <Icon name="tag" />
                    <span>{tag.name}</span>
                    <small>{org.tag_links.filter(link => link.tag_id === tag.id).length}</small>
                  </button>
                  {selected && (
                    <div className="folder-children">
                      {visible.map(row)}
                    </div>
                  )}
                </div>
              );
            })}
          </>
        )}

        {([
          { id: 'databases', name: '数据库', icon: 'database', empty: '暂无数据库连接，点击 + 创建', items: databases, add: () => database(), select: (item: { id: string; name: string }) => database(item) },
          { id: 'credentials', name: '凭据组', icon: 'key', empty: '暂无凭据组', items: credentials, add: () => manage('credentials'), select: () => manage('credentials') },
          { id: 'snippets', name: '命令片段', icon: 'snippets', empty: '暂无命令片段，点击 + 创建', items: savedSnippets, add: snippets, select: snippets },
        ]).map(section => (
          <div className={`asset-group section-${section.id}`} key={section.id}>
            <div className="asset-section">
              <button aria-label={`展开${section.name}`} aria-expanded={expanded.includes(section.id)} onClick={() => setExpanded(items => items.includes(section.id) ? items.filter(id => id !== section.id) : [...items, section.id])}>
                <span className={`disclosure ${expanded.includes(section.id) ? 'open' : ''}`}>›</span>
                <Icon name={section.icon} />
                <strong>{section.name}</strong>
              </button>
              <button className="section-plus" aria-label={`管理${section.name}`} onClick={section.add}><Icon name="plus" /></button>
              <small>{section.items.length}</small>
            </div>
            {expanded.includes(section.id) && (
              section.items.length === 0
                ? <p className="asset-empty-hint">{section.empty}</p>
                : section.items
                    .filter(item => item.name.toLowerCase().includes(query.toLowerCase()))
                    .map(item => <button className="asset-row sub-item" key={item.id} onClick={() => section.select(item)}><Icon name={section.icon} /><span>{item.name}</span></button>)
            )}
          </div>
        ))}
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
      {menuServer && createPortal(
        <div
          ref={menuRef}
          className="asset-menu"
          role="menu"
          aria-label={`${menuServer.name} 操作`}
          style={{ top: menuPos.top, left: menuPos.left }}
        >
          <button role="menuitem" onClick={() => { setMenu(null); connect(menuServer); }}>连接</button>
          <button role="menuitem" onClick={() => { setMenu(null); edit(menuServer); }}>编辑连接</button>
          <button role="menuitem" disabled={busy} onClick={() => void operate('server.duplicate', { id: menuServer.id, name: `${menuServer.name} 副本` }, '已复制服务器')}>复制服务器</button>
          <button role="menuitem" disabled={busy} onClick={() => void operate('server.test', { id: menuServer.id }, '连接测试成功')}>测试连接</button>
          <button role="menuitem" disabled={busy} onClick={() => void operate('server.pin', { id: menuServer.id, is_pinned: !menuServer.is_pinned }, menuServer.is_pinned ? '已取消置顶' : '已置顶')}>{menuServer.is_pinned ? '取消置顶' : '置顶'}</button>
          <button role="menuitem" onClick={() => void navigator.clipboard.writeText(`${menuServer.username}@${menuServer.host}:${menuServer.port}`).then(() => { setMenu(null); setNotice('已复制连接地址'); }).catch(error => setNotice(String(error)))}>复制连接地址</button>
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
        </div>,
        document.querySelector('.app') || document.body,
      )}
      {menuFolder && createPortal(
        <div
          ref={menuRef}
          className="asset-menu"
          role="menu"
          aria-label={`${menuFolder.name} 批量操作`}
          style={{ top: menuPos.top, left: menuPos.left }}
        >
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
              <form
                className="asset-menu-inline-form"
                onSubmit={event => { event.preventDefault(); void applyNewTagToFolder(menuFolder.id, menuFolderServerIds); }}
              >
                <input
                  aria-label="新建标签并打到此目录"
                  placeholder="新建标签打到此目录"
                  value={folderTagInput}
                  onChange={event => setFolderTagInput(event.target.value)}
                />
                <button type="submit" disabled={busy || !folderTagInput.trim()}>应用</button>
              </form>
            </>
          )}
          <div className="asset-menu-divider" />
          <button role="menuitem" onClick={() => { setMenu(null); manage('servers'); }}>批量/管理标签…</button>
        </div>,
        document.querySelector('.app') || document.body,
      )}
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
              <select
                aria-label="上级目录"
                value={newFolderParentId}
                onChange={event => setNewFolderParentId(event.target.value)}
              >
                <option value="">根目录（一级目录）</option>
                {org.folders
                  .filter(item => folderDepth(item.id) < 3)
                  .sort((a, b) => folderPath(a.id).localeCompare(folderPath(b.id)))
                  .map(item => (
                    <option key={item.id} value={item.id}>{folderPath(item.id)}</option>
                  ))}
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
    </aside>
  );
}

export function Home({ servers, connect, local, add, palette, openImport }: {
  servers: Server[];
  connect: (server: Server) => void;
  local: () => void;
  add: () => void;
  palette: () => void;
  openImport: (source: 'xshell' | 'ssh_config') => void;
}) {
  const [showAll, setShowAll] = useState(false);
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
              <button key={server.id} onClick={() => connect(server)}>
                <i className={`dot ${server.last_connection_result === 'failed' ? 'failed' : ''}`} />
                <span className="recent-meta">
                  <span className="recent-title-row">
                    <strong>{server.name}</strong>
                    {server.group_name && <em>{server.group_name}</em>}
                  </span>
                  <code>{server.host}:{server.port}</code>
                </span>
                <small>{server.last_connected_at ? new Date(server.last_connected_at).toLocaleDateString() : '尚未连接'}</small>
              </button>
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
    </div>
  );
}
