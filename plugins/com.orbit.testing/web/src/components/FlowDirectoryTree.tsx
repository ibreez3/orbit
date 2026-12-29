import { useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import {
  ArrowDown,
  ArrowUp,
  Bell,
  ChevronDown,
  ChevronRight,
  Clock,
  Code2,
  Copy,
  Folder,
  FolderInput,
  FolderOpen,
  FolderPlus,
  GitBranch,
  History,
  Pencil,
  Play,
  Plus,
  Terminal,
  Trash2,
  X,
} from 'lucide-react';
import { copyText } from '../bridge';
import {
  buildFlowFolderTree,
  expandFolderPrefixes,
  normalizeFolderPath,
  parentFolderPath,
  type FlowFolderNode,
  type FlowRunSnapshot,
  type FunctionalFlow,
} from '../types';
import { ContextMenu, type ContextMenuEntry } from './ContextMenu';

type TreeMovePayload =
  | { kind: 'flow'; id: string; label: string; currentFolder: string }
  | { kind: 'folder'; path: string; label: string };

type FolderModalState =
  | { mode: 'create'; parentPath: string; moveFlowId?: string }
  | { mode: 'rename'; targetPath: string };

type ContextMenuState =
  | { kind: 'flow'; flow: FunctionalFlow; x: number; y: number }
  | { kind: 'folder'; node: FlowFolderNode; x: number; y: number };

interface PointerDragSession {
  payload: TreeMovePayload;
  startX: number;
  startY: number;
  x: number;
  y: number;
  active: boolean;
}

interface Props {
  projectName: string;
  flows: FunctionalFlow[];
  flowFolders?: string[];
  activeFlowId?: string | null;
  latestRuns: Record<string, FlowRunSnapshot>;
  searchQuery?: string;
  isRunningAny?: boolean;
  createFolderSignal?: number;
  defaultCreateParent?: string;
  onSelectFlow: (id: string) => void;
  onRunFlow: (flow: FunctionalFlow) => void;
  onCreateFlowInFolder: (folderPath: string) => void;
  onRenameFlow: (flowId: string, newName: string) => void;
  onDuplicateFlow: (flowId: string) => void;
  onDeleteFlow: (flow: FunctionalFlow) => void;
  onMoveFlowOrder: (flowId: string, direction: -1 | 1) => void;
  onOpenNotifyPolicy: (flowId: string) => void;
  onOpenSchedule: (flowId: string) => void;
  onOpenHistory: (flowId: string) => void;
  onCreateFolder: (folderPath: string) => void;
  onRenameFolder: (oldPath: string, newPath: string) => void;
  onDeleteFolder: (folderPath: string, deleteFlows: boolean) => void;
  onMoveFlowToFolder: (flowId: string, targetFolder: string) => void;
  onMoveFolder: (sourcePath: string, targetParentPath: string) => void;
  onToast: (msg: string) => void;
}

function collectAllFlowFolderPaths(nodes: FlowFolderNode[], out: string[] = []): string[] {
  for (const n of nodes) {
    out.push(n.path);
    collectAllFlowFolderPaths(n.children, out);
  }
  return out;
}

function canDropOnFolder(payload: TreeMovePayload | null, targetPath: string): boolean {
  if (!payload) return false;
  const dst = normalizeFolderPath(targetPath);
  if (payload.kind === 'flow') {
    return normalizeFolderPath(payload.currentFolder) !== dst;
  }
  const src = normalizeFolderPath(payload.path);
  if (!src || src === dst) return false;
  if (dst && dst.startsWith(`${src}/`)) return false;
  if (parentFolderPath(src) === dst) return false;
  return true;
}

function flowStatusTitle(status: FlowRunSnapshot['status']): string {
  switch (status) {
    case 'passed':
      return '最近一次运行：全部通过';
    case 'failed':
      return '最近一次运行：执行失败';
    case 'running':
      return '正在执行中…';
    case 'cancelled':
      return '最近一次运行：已取消';
  }
}

export function FlowDirectoryTree(props: Props) {
  const {
    projectName,
    flows,
    flowFolders,
    activeFlowId,
    latestRuns,
    searchQuery = '',
    isRunningAny = false,
  } = props;
  const [collapsedPaths, setCollapsedPaths] = useState<Record<string, boolean>>({});
  const [folderModal, setFolderModal] = useState<FolderModalState | null>(null);
  const [modalParent, setModalParent] = useState('');
  const [modalName, setModalName] = useState('');
  const [deleteTarget, setDeleteTarget] = useState<FlowFolderNode | null>(null);
  const [renameFlowTarget, setRenameFlowTarget] = useState<FunctionalFlow | null>(null);
  const [renameFlowText, setRenameFlowText] = useState('');
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);
  const [activeDrag, setActiveDrag] = useState<{ payload: TreeMovePayload; x: number; y: number } | null>(null);
  const [dropOverPath, setDropOverPath] = useState<string | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const dragSessionRef = useRef<PointerDragSession | null>(null);
  const dropOverPathRef = useRef<string | null>(null);
  const suppressClickRef = useRef(false);
  const collapsedRef = useRef<Record<string, boolean>>(collapsedPaths);
  const hoverExpandRef = useRef<{ path: string; timer: number } | null>(null);
  const propsRef = useRef<Props>(props);

  useEffect(() => {
    collapsedRef.current = collapsedPaths;
  }, [collapsedPaths]);

  useEffect(() => {
    propsRef.current = props;
  });

  const tree = useMemo(
    () => buildFlowFolderTree(flows, flowFolders, searchQuery),
    [flowFolders, flows, searchQuery],
  );

  const allPaths = useMemo(() => {
    const seen = new Set<string>();
    const out: string[] = [];
    for (const raw of flowFolders ?? []) {
      for (const prefix of expandFolderPrefixes(raw)) {
        if (!seen.has(prefix)) {
          seen.add(prefix);
          out.push(prefix);
        }
      }
    }
    for (const p of collectAllFlowFolderPaths(tree.folders)) {
      if (!seen.has(p)) {
        seen.add(p);
        out.push(p);
      }
    }
    out.sort((a, b) => a.localeCompare(b, 'zh-CN'));
    return out;
  }, [flowFolders, tree.folders]);

  const forceExpanded = searchQuery.trim().length > 0;
  const allCollapsed =
    allPaths.length > 0 && allPaths.every((p) => Boolean(collapsedPaths[p]));

  const lastSignalRef = useRef<number>(props.createFolderSignal ?? 0);
  useEffect(() => {
    const sig = props.createFolderSignal ?? 0;
    if (sig !== lastSignalRef.current) {
      lastSignalRef.current = sig;
      const parent = normalizeFolderPath(props.defaultCreateParent || '');
      setModalParent(parent);
      setModalName('');
      setFolderModal({ mode: 'create', parentPath: parent });
    }
  }, [props.createFolderSignal, props.defaultCreateParent]);

  const clearHoverExpand = () => {
    if (hoverExpandRef.current) {
      window.clearTimeout(hoverExpandRef.current.timer);
      hoverExpandRef.current = null;
    }
  };

  const expandFolder = (path: string) => {
    const prefixes = expandFolderPrefixes(path);
    if (prefixes.length === 0) return;
    setCollapsedPaths((prev) => {
      const next = { ...prev };
      for (const p of prefixes) next[p] = false;
      return next;
    });
  };

  const toggleFolder = (path: string) => {
    setCollapsedPaths((prev) => ({ ...prev, [path]: !prev[path] }));
  };

  const toggleAllFolders = () => {
    if (allCollapsed) {
      setCollapsedPaths({});
    } else {
      const next: Record<string, boolean> = {};
      for (const p of allPaths) next[p] = true;
      setCollapsedPaths(next);
    }
  };

  const cleanupPointerDrag = () => {
    dragSessionRef.current = null;
    dropOverPathRef.current = null;
    clearHoverExpand();
    setActiveDrag(null);
    setDropOverPath(null);
    document.body.style.cursor = '';
    document.body.style.userSelect = '';
  };

  useEffect(() => {
    const onPointerMove = (e: PointerEvent) => {
      const session = dragSessionRef.current;
      if (!session) return;
      const dist = Math.hypot(e.clientX - session.startX, e.clientY - session.startY);
      if (!session.active) {
        if (dist < 5) return;
        session.active = true;
        suppressClickRef.current = true;
        document.body.style.cursor = 'grabbing';
        document.body.style.userSelect = 'none';
      }
      session.x = e.clientX;
      session.y = e.clientY;
      setActiveDrag({ payload: session.payload, x: e.clientX, y: e.clientY });

      const scrollEl = rootRef.current?.closest('.sidebar-pane-scroll, .sidebar-list') as HTMLElement | null;
      if (scrollEl) {
        const rect = scrollEl.getBoundingClientRect();
        if (e.clientY < rect.top + 28) scrollEl.scrollTop -= 12;
        else if (e.clientY > rect.bottom - 28) scrollEl.scrollTop += 12;
      }

      const el = document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null;
      const dropHost = el?.closest('[data-flow-folder-drop-path]') as HTMLElement | null;
      const rawTarget = dropHost ? dropHost.getAttribute('data-flow-folder-drop-path') ?? '' : null;
      const validTarget =
        rawTarget !== null && canDropOnFolder(session.payload, rawTarget) ? rawTarget : null;
      if (validTarget !== dropOverPathRef.current) {
        dropOverPathRef.current = validTarget;
        setDropOverPath(validTarget);
      }

      if (validTarget && collapsedRef.current[validTarget]) {
        if (hoverExpandRef.current?.path !== validTarget) {
          clearHoverExpand();
          hoverExpandRef.current = {
            path: validTarget,
            timer: window.setTimeout(() => {
              expandFolder(validTarget);
              hoverExpandRef.current = null;
            }, 500),
          };
        }
      } else {
        clearHoverExpand();
      }
    };

    const onPointerUp = () => {
      const session = dragSessionRef.current;
      if (!session) return;
      const wasActive = session.active;
      const payload = session.payload;
      const target = dropOverPathRef.current;
      cleanupPointerDrag();
      if (wasActive) {
        window.setTimeout(() => {
          suppressClickRef.current = false;
        }, 0);
        const cur = propsRef.current;
        if (target !== null && canDropOnFolder(payload, target)) {
          if (payload.kind === 'flow') {
            cur.onMoveFlowToFolder(payload.id, target);
          } else {
            cur.onMoveFolder(payload.path, target);
          }
          if (target) expandFolder(target);
        }
      }
    };

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && dragSessionRef.current) {
        suppressClickRef.current = false;
        cleanupPointerDrag();
      }
    };

    window.addEventListener('pointermove', onPointerMove);
    window.addEventListener('pointerup', onPointerUp);
    window.addEventListener('pointercancel', onPointerUp);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('pointermove', onPointerMove);
      window.removeEventListener('pointerup', onPointerUp);
      window.removeEventListener('pointercancel', onPointerUp);
      window.removeEventListener('keydown', onKeyDown);
      clearHoverExpand();
    };
  }, []);

  const startPointerDrag = (e: React.PointerEvent, payload: TreeMovePayload) => {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement;
    if (target.closest('button, input, select, textarea')) return;
    dragSessionRef.current = {
      payload,
      startX: e.clientX,
      startY: e.clientY,
      x: e.clientX,
      y: e.clientY,
      active: false,
    };
  };

  const openCreateModal = (parentPath: string, moveFlowId?: string) => {
    const norm = normalizeFolderPath(parentPath);
    setModalParent(norm);
    setModalName('');
    setFolderModal({ mode: 'create', parentPath: norm, moveFlowId });
  };

  const openRenameModal = (node: FlowFolderNode) => {
    setModalParent(parentFolderPath(node.path));
    setModalName(node.name);
    setFolderModal({ mode: 'rename', targetPath: node.path });
  };

  const submitFolderModal = () => {
    if (!folderModal) return;
    const trimmedName = normalizeFolderPath(modalName);
    if (!trimmedName) return;
    if (folderModal.mode === 'create') {
      const combined = normalizeFolderPath(
        modalParent ? `${modalParent}/${trimmedName}` : trimmedName,
      );
      if (!combined) return;
      props.onCreateFolder(combined);
      if (folderModal.moveFlowId) {
        props.onMoveFlowToFolder(folderModal.moveFlowId, combined);
      }
      expandFolder(combined);
    } else {
      const parent = parentFolderPath(folderModal.targetPath);
      const nextPath = normalizeFolderPath(parent ? `${parent}/${trimmedName}` : trimmedName);
      if (!nextPath || nextPath === folderModal.targetPath) {
        setFolderModal(null);
        return;
      }
      if (nextPath.startsWith(`${folderModal.targetPath}/`)) return;
      props.onRenameFolder(folderModal.targetPath, nextPath);
      expandFolder(nextPath);
    }
    setFolderModal(null);
  };

  const submitRenameFlow = () => {
    if (!renameFlowTarget) return;
    const nextName = renameFlowText.trim();
    if (!nextName) return;
    props.onRenameFlow(renameFlowTarget.id, nextName);
    setRenameFlowTarget(null);
  };

  const buildContextMenuItems = (): ContextMenuEntry[] => {
    if (!contextMenu) return [];

    if (contextMenu.kind === 'flow') {
      const f = contextMenu.flow;
      const currentFolder = normalizeFolderPath(f.folder);
      const siblings = flows.filter((item) => normalizeFolderPath(item.folder) === currentFolder);
      const siblingIdx = siblings.findIndex((item) => item.id === f.id);
      const cliCmd = `"$HOME/Library/Application Support/orbit/plugins/com.orbit.testing/bin/orbit-testing-engine" run --project ${JSON.stringify(projectName)} --flow ${JSON.stringify(f.name)}`;

      const moveChildren: ContextMenuEntry[] = [
        {
          label: '根目录（未分类）',
          checked: currentFolder === '',
          onSelect: () => {
            if (currentFolder !== '') props.onMoveFlowToFolder(f.id, '');
          },
        },
        ...allPaths.map<ContextMenuEntry>((fp) => ({
          label: fp,
          checked: currentFolder === fp,
          onSelect: () => {
            if (currentFolder !== fp) {
              props.onMoveFlowToFolder(f.id, fp);
              expandFolder(fp);
            }
          },
        })),
        { kind: 'divider' },
        {
          label: '新建目录并移入…',
          icon: <FolderPlus size={12} />,
          onSelect: () => openCreateModal(currentFolder, f.id),
        },
      ];

      const items: ContextMenuEntry[] = [
        {
          label: '运行全链路',
          icon: <Play size={12} />,
          disabled: isRunningAny || latestRuns[f.id]?.status === 'running',
          onSelect: () => props.onRunFlow(f),
        },
        { kind: 'divider' },
        {
          label: '重命名编排…',
          icon: <Pencil size={12} />,
          onSelect: () => {
            setRenameFlowTarget(f);
            setRenameFlowText(f.name);
          },
        },
        {
          label: '克隆编排副本',
          icon: <Copy size={12} />,
          onSelect: () => props.onDuplicateFlow(f.id),
        },
        {
          label: '移动到目录',
          icon: <FolderInput size={12} />,
          children: moveChildren,
        },
        {
          label: '无人值守通知配置…',
          icon: <Bell size={12} />,
          onSelect: () => props.onOpenNotifyPolicy(f.id),
        },
        {
          label: '定时巡检 & CLI…',
          icon: <Clock size={12} />,
          onSelect: () => props.onOpenSchedule(f.id),
        },
        {
          label: '查看历史 & 报告…',
          icon: <History size={12} />,
          onSelect: () => props.onOpenHistory(f.id),
        },
        { kind: 'divider' },
        {
          label: '复制 CLI 运行命令',
          icon: <Terminal size={12} />,
          onSelect: () => {
            void copyText(cliCmd);
            props.onToast('已复制 CLI 运行命令');
          },
        },
        {
          label: '复制编排 JSON',
          icon: <Code2 size={12} />,
          onSelect: () => {
            void copyText(JSON.stringify(f, null, 2));
            props.onToast('已复制编排 JSON');
          },
        },
      ];
      if (siblings.length > 1) {
        items.push(
          {
            label: '上移',
            icon: <ArrowUp size={12} />,
            disabled: siblingIdx <= 0,
            onSelect: () => props.onMoveFlowOrder(f.id, -1),
          },
          {
            label: '下移',
            icon: <ArrowDown size={12} />,
            disabled: siblingIdx < 0 || siblingIdx >= siblings.length - 1,
            onSelect: () => props.onMoveFlowOrder(f.id, 1),
          },
        );
      }
      items.push(
        { kind: 'divider' },
        {
          label: '删除编排…',
          icon: <Trash2 size={12} />,
          danger: true,
          onSelect: () => props.onDeleteFlow(f),
        },
      );
      return items;
    }

    const node = contextMenu.node;
    const isCollapsed = Boolean(collapsedPaths[node.path]);
    const validFolderTargets = allPaths.filter(
      (fp) => fp !== node.path && !fp.startsWith(`${node.path}/`) && fp !== parentFolderPath(node.path),
    );
    const moveFolderChildren: ContextMenuEntry[] = [
      {
        label: '根目录（一级目录）',
        disabled: parentFolderPath(node.path) === '',
        onSelect: () => props.onMoveFolder(node.path, ''),
      },
      ...validFolderTargets.map<ContextMenuEntry>((fp) => ({
        label: fp,
        onSelect: () => {
          props.onMoveFolder(node.path, fp);
          expandFolder(fp);
        },
      })),
    ];
    return [
      {
        label: '在此目录新建编排',
        icon: <Plus size={12} />,
        onSelect: () => {
          expandFolder(node.path);
          props.onCreateFlowInFolder(node.path);
        },
      },
      {
        label: '新建子目录…',
        icon: <FolderPlus size={12} />,
        onSelect: () => openCreateModal(node.path),
      },
      {
        label: '重命名目录…',
        icon: <Pencil size={12} />,
        onSelect: () => openRenameModal(node),
      },
      {
        label: '移动目录到',
        icon: <FolderInput size={12} />,
        children: moveFolderChildren,
      },
      { kind: 'divider' },
      {
        label: isCollapsed ? '展开此目录' : '折叠此目录',
        icon: isCollapsed ? <FolderOpen size={12} /> : <Folder size={12} />,
        onSelect: () => toggleFolder(node.path),
      },
      {
        label: allCollapsed ? '全部展开' : '全部折叠',
        onSelect: toggleAllFolders,
      },
      { kind: 'divider' },
      {
        label: '删除目录…',
        icon: <Trash2 size={12} />,
        danger: true,
        onSelect: () => {
          if (node.allFlowIds.length === 0) {
            props.onDeleteFolder(node.path, false);
          } else {
            setDeleteTarget(node);
          }
        },
      },
    ];
  };

  const renderFlowItem = (f: FunctionalFlow, depth: number) => {
    const indentPx = 6 + depth * 13;
    const snap = latestRuns[f.id];
    const isDraggingThis = activeDrag?.payload.kind === 'flow' && activeDrag.payload.id === f.id;

    return (
      <div
        key={f.id}
        className={`list-item ${activeFlowId === f.id ? 'active' : ''} ${isDraggingThis ? 'dragging-source' : ''}`}
        style={{ paddingLeft: indentPx }}
        title={snap ? `${f.name} · ${flowStatusTitle(snap.status)}` : f.name}
        onPointerDown={(e) =>
          startPointerDrag(e, {
            kind: 'flow',
            id: f.id,
            label: f.name,
            currentFolder: normalizeFolderPath(f.folder),
          })
        }
        onClick={() => {
          if (suppressClickRef.current) return;
          props.onSelectFlow(f.id);
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          setContextMenu({ kind: 'flow', flow: f, x: e.clientX, y: e.clientY });
        }}
      >
        {snap && (
          <span
            className={`flow-status-dot ${snap.status}`}
            title={flowStatusTitle(snap.status)}
            aria-label={flowStatusTitle(snap.status)}
          />
        )}
        <span className="list-item-title">{f.name}</span>
        <button
          type="button"
          className="btn btn-ghost btn-xs tree-row-action"
          title="删除编排"
          onClick={(e) => {
            e.stopPropagation();
            props.onDeleteFlow(f);
          }}
        >
          <Trash2 size={11} />
        </button>
      </div>
    );
  };

  const renderFolder = (node: FlowFolderNode): React.ReactNode => {
    const collapsed = !forceExpanded && Boolean(collapsedPaths[node.path]);
    const isDropOver = dropOverPath === node.path;
    const isDraggingThis = activeDrag?.payload.kind === 'folder' && activeDrag.payload.path === node.path;
    const indentPx = 6 + node.depth * 13;

    return (
      <div key={node.path} data-flow-folder-drop-path={node.path}>
        <div
          className={`folder-row ${isDropOver ? 'drop-over' : ''} ${isDraggingThis ? 'dragging-source' : ''}`}
          style={{ paddingLeft: indentPx }}
          title={node.path}
          onPointerDown={(e) =>
            startPointerDrag(e, {
              kind: 'folder',
              path: node.path,
              label: node.name,
            })
          }
          onClick={() => {
            if (suppressClickRef.current) return;
            toggleFolder(node.path);
          }}
          onContextMenu={(e) => {
            e.preventDefault();
            e.stopPropagation();
            setContextMenu({ kind: 'folder', node, x: e.clientX, y: e.clientY });
          }}
        >
          <span className="folder-chevron">
            {collapsed ? <ChevronRight size={12} /> : <ChevronDown size={12} />}
          </span>
          <span className="folder-icon">
            {collapsed ? <Folder size={12} /> : <FolderOpen size={12} />}
          </span>
          <span className="list-item-title" style={{ fontWeight: 600 }}>
            {node.name}
          </span>
          <div className="folder-actions" onClick={(e) => e.stopPropagation()}>
            <button
              type="button"
              className="btn btn-ghost btn-xs"
              style={{ padding: '1px 3px' }}
              title="在此目录新建编排"
              onClick={() => {
                expandFolder(node.path);
                props.onCreateFlowInFolder(node.path);
              }}
            >
              <Plus size={11} />
            </button>
            <button
              type="button"
              className="btn btn-ghost btn-xs"
              style={{ padding: '1px 3px' }}
              title="新建子目录"
              onClick={() => openCreateModal(node.path)}
            >
              <FolderPlus size={11} />
            </button>
            <button
              type="button"
              className="btn btn-ghost btn-xs"
              style={{ padding: '1px 3px' }}
              title="重命名目录"
              onClick={() => openRenameModal(node)}
            >
              <Pencil size={10} />
            </button>
            <button
              type="button"
              className="btn btn-ghost btn-xs"
              style={{ padding: '1px 3px' }}
              title="删除目录"
              onClick={() => {
                if (node.allFlowIds.length === 0) {
                  props.onDeleteFolder(node.path, false);
                } else {
                  setDeleteTarget(node);
                }
              }}
            >
              <Trash2 size={10} />
            </button>
          </div>
          <span className="folder-badge">{node.allFlowIds.length}</span>
        </div>
        {!collapsed && (
          <div className="folder-children">
            {node.children.map((child) => renderFolder(child))}
            {node.flows.map((f) => renderFlowItem(f, node.depth + 1))}
          </div>
        )}
      </div>
    );
  };

  return (
    <div ref={rootRef}>
      {allPaths.length > 0 && (
        <div style={{ display: 'flex', justifyContent: 'flex-end', marginBottom: 4 }}>
          <button
            type="button"
            className="btn btn-ghost btn-xs"
            style={{ fontSize: 10.5 }}
            onClick={toggleAllFolders}
          >
            {allCollapsed ? '全部展开' : '全部折叠'}
          </button>
        </div>
      )}

      {tree.folders.length === 0 && tree.rootFlows.length === 0 ? (
        <div style={{ color: 'var(--orbit-subtext)', fontSize: 11.5, padding: 12, textAlign: 'center' }}>
          {searchQuery.trim() ? '暂无匹配的编排或目录' : '暂无功能编排，点击上方 + 新建'}
        </div>
      ) : (
        <div className="tree-stack">
          {tree.folders.map((folder) => renderFolder(folder))}
          {tree.rootFlows.map((f) => renderFlowItem(f, 0))}
        </div>
      )}

      {activeDrag && (
        <div
          className={`tree-root-dropzone-bottom ${dropOverPath === '' ? 'drop-over' : ''}`}
          data-flow-folder-drop-path=""
        >
          移至根目录（未分类）
        </div>
      )}

      {activeDrag &&
        createPortal(
          <div
            className="tree-drag-ghost"
            style={{
              left: Math.min(activeDrag.x + 14, window.innerWidth - 280),
              top: Math.min(activeDrag.y + 12, window.innerHeight - 40),
            }}
          >
            {activeDrag.payload.kind === 'flow' ? (
              <GitBranch size={12} color="var(--orbit-accent)" />
            ) : (
              <Folder size={12} color="var(--orbit-subtext)" />
            )}
            <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', maxWidth: 150 }}>
              {activeDrag.payload.label}
            </span>
            {dropOverPath !== null && (
              <span className="tree-drag-ghost-target">
                → {dropOverPath || '根目录'}
              </span>
            )}
          </div>,
          document.body,
        )}

      {contextMenu && (
        <ContextMenu
          x={contextMenu.x}
          y={contextMenu.y}
          items={buildContextMenuItems()}
          onClose={() => setContextMenu(null)}
        />
      )}

      {renameFlowTarget && (
        <div className="modal-backdrop" onClick={() => setRenameFlowTarget(null)}>
          <div className="modal-card" style={{ width: 'min(420px, 90vw)' }} onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <span>重命名功能编排</span>
              <button type="button" className="btn btn-ghost btn-xs" onClick={() => setRenameFlowTarget(null)}>
                <X size={15} />
              </button>
            </div>
            <div className="modal-body" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <input
                className="field-input"
                autoFocus
                value={renameFlowText}
                placeholder="输入新的编排名称"
                onChange={(e) => setRenameFlowText(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') submitRenameFlow();
                }}
              />
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn btn-xs" onClick={() => setRenameFlowTarget(null)}>
                  取消
                </button>
                <button
                  type="button"
                  className="btn btn-primary btn-xs"
                  disabled={!renameFlowText.trim()}
                  onClick={submitRenameFlow}
                >
                  保存
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

      {folderModal && (
        <div className="modal-backdrop" onClick={() => setFolderModal(null)}>
          <div className="modal-card" style={{ width: 'min(420px, 90vw)' }} onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <span>
                {folderModal.mode === 'create'
                  ? folderModal.moveFlowId
                    ? '新建目录并移入编排'
                    : '新建编排目录 / 子目录'
                  : '重命名编排目录'}
              </span>
              <button type="button" className="btn btn-ghost btn-xs" onClick={() => setFolderModal(null)}>
                <X size={15} />
              </button>
            </div>
            <div className="modal-body" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              {folderModal.mode === 'create' && (
                <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <span className="section-label" style={{ marginBottom: 0 }}>上级目录</span>
                  <select
                    className="field-select"
                    value={modalParent}
                    onChange={(e) => setModalParent(e.target.value)}
                  >
                    <option value="">根目录（一级目录）</option>
                    {allPaths.map((p) => (
                      <option key={p} value={p}>
                        {p}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                <span className="section-label" style={{ marginBottom: 0 }}>
                  {folderModal.mode === 'create'
                    ? '目录名称（可用 / 一次创建多级，如 核心业务/回归测试）'
                    : '新目录名称'}
                </span>
                <input
                  className="field-input"
                  autoFocus
                  value={modalName}
                  placeholder={folderModal.mode === 'create' ? '例如：回归验收/子流程' : '输入新名称'}
                  onChange={(e) => setModalName(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') submitFolderModal();
                  }}
                />
              </label>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, marginTop: 4 }}>
                <button type="button" className="btn btn-xs" onClick={() => setFolderModal(null)}>
                  取消
                </button>
                <button
                  type="button"
                  className="btn btn-primary btn-xs"
                  disabled={!normalizeFolderPath(modalName)}
                  onClick={submitFolderModal}
                >
                  {folderModal.mode === 'create' ? '创建' : '保存'}
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

      {deleteTarget && (
        <div className="modal-backdrop" onClick={() => setDeleteTarget(null)}>
          <div className="modal-card" style={{ width: 'min(440px, 90vw)' }} onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <span>删除目录「{deleteTarget.path}」</span>
              <button type="button" className="btn btn-ghost btn-xs" onClick={() => setDeleteTarget(null)}>
                <X size={15} />
              </button>
            </div>
            <div className="modal-body" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ fontSize: 12, color: 'var(--orbit-subtext)' }}>
                该目录（含子目录）内共有 {deleteTarget.allFlowIds.length} 个功能编排，请选择处理方式：
              </div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                <button
                  type="button"
                  className="btn"
                  onClick={() => {
                    props.onDeleteFolder(deleteTarget.path, false);
                    setDeleteTarget(null);
                  }}
                >
                  仅删除目录（编排移至{parentFolderPath(deleteTarget.path) || '根目录'}）
                </button>
                <button
                  type="button"
                  className="btn btn-danger"
                  onClick={() => {
                    props.onDeleteFolder(deleteTarget.path, true);
                    setDeleteTarget(null);
                  }}
                >
                  连同目录下 {deleteTarget.allFlowIds.length} 个编排一并删除
                </button>
                <button type="button" className="btn btn-ghost" onClick={() => setDeleteTarget(null)}>
                  取消
                </button>
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
