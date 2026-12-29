import { useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import {
  ChevronDown,
  ChevronRight,
  Copy,
  Folder,
  FolderInput,
  FolderOpen,
  FolderPlus,
  GitBranch,
  Link,
  Pencil,
  Plus,
  Send,
  Settings2,
  Terminal,
  Trash2,
  X,
} from 'lucide-react';
import { copyText } from '../bridge';
import {
  buildApiFolderTree,
  expandFolderPrefixes,
  methodColor,
  normalizeFolderPath,
  parentFolderPath,
  type ApiFolderNode,
  type ApiRequestSpec,
} from '../types';
import { ContextMenu, type ContextMenuEntry } from './ContextMenu';

const REQ_DRAG_MIME = 'application/x-hostwren-req';
const REQ_DRAG_PREFIX = 'hostwren-req:';

type TreeMovePayload =
  | { kind: 'req'; id: string; label: string; method: string; currentFolder: string }
  | { kind: 'folder'; path: string; label: string };

type FolderModalState =
  | { mode: 'create'; parentPath: string; moveReqId?: string }
  | { mode: 'rename'; targetPath: string };

type ContextMenuState =
  | { kind: 'req'; req: ApiRequestSpec; x: number; y: number }
  | { kind: 'folder'; node: ApiFolderNode; x: number; y: number }
  | { kind: 'canvas_req'; req: ApiRequestSpec; x: number; y: number };

interface PointerDragSession {
  payload: TreeMovePayload;
  startX: number;
  startY: number;
  x: number;
  y: number;
  active: boolean;
}

interface BaseProps {
  requests: ApiRequestSpec[];
  apiFolders?: string[];
  searchQuery?: string;
}

interface ManageProps extends BaseProps {
  mode: 'manage';
  activeRequestId?: string | null;
  onSelectRequest: (id: string) => void;
  onDeleteRequest: (id: string) => void;
  onDuplicateRequest: (id: string) => void;
  onRenameRequest: (id: string, newName: string) => void;
  onAddToFlow?: (req: ApiRequestSpec) => void;
  onCopyRequestCurl?: (req: ApiRequestSpec) => void;
  onSendRequestNow?: (req: ApiRequestSpec) => void;
  onCreateRequestInFolder: (folderPath: string) => void;
  onCreateFolder: (folderPath: string) => void;
  onRenameFolder: (oldPath: string, newPath: string) => void;
  onDeleteFolder: (folderPath: string, deleteRequests: boolean) => void;
  onMoveRequestToFolder: (reqId: string, targetFolder: string) => void;
  onMoveFolder: (sourcePath: string, targetParentPath: string) => void;
  onEditFolderDefaults?: (folderPath: string) => void;
  createFolderSignal?: number;
  defaultCreateParent?: string;
}

interface CanvasProps extends BaseProps {
  mode: 'canvas';
  onDragStartRequest: (reqId: string) => void;
  onDragEndRequest: () => void;
  onClickRequest: (req: ApiRequestSpec) => void;
  canvasGroups?: { id: string; title: string; key: string }[];
  onAddRequestToCanvas?: (req: ApiRequestSpec, groupId: string | null) => void;
}

interface SelectProps extends BaseProps {
  mode: 'select';
  checkedIds: string[];
  onChangeCheckedIds: (ids: string[]) => void;
}

type Props = ManageProps | CanvasProps | SelectProps;

function FolderCheckbox({
  allIds,
  checkedIds,
  onToggle,
}: {
  allIds: string[];
  checkedIds: string[];
  onToggle: (ids: string[], nextChecked: boolean) => void;
}) {
  const ref = useRef<HTMLInputElement | null>(null);
  const selectedCount = allIds.filter((id) => checkedIds.includes(id)).length;
  const allChecked = allIds.length > 0 && selectedCount === allIds.length;
  const partial = selectedCount > 0 && selectedCount < allIds.length;

  useEffect(() => {
    if (ref.current) ref.current.indeterminate = partial;
  }, [partial]);

  return (
    <input
      ref={ref}
      type="checkbox"
      checked={allChecked}
      disabled={allIds.length === 0}
      onClick={(e) => e.stopPropagation()}
      onChange={(e) => onToggle(allIds, e.target.checked)}
    />
  );
}

function collectAllFolderPaths(nodes: ApiFolderNode[], out: string[] = []): string[] {
  for (const n of nodes) {
    out.push(n.path);
    collectAllFolderPaths(n.children, out);
  }
  return out;
}

function canDropOnFolder(payload: TreeMovePayload | null, targetPath: string): boolean {
  if (!payload) return false;
  const dst = normalizeFolderPath(targetPath);
  if (payload.kind === 'req') {
    return normalizeFolderPath(payload.currentFolder) !== dst;
  }
  const src = normalizeFolderPath(payload.path);
  if (!src || src === dst) return false;
  if (dst && dst.startsWith(`${src}/`)) return false;
  if (parentFolderPath(src) === dst) return false;
  return true;
}

export function ApiDirectoryTree(props: Props) {
  const { requests, apiFolders, searchQuery = '' } = props;
  const [collapsedPaths, setCollapsedPaths] = useState<Record<string, boolean>>({});
  const [folderModal, setFolderModal] = useState<FolderModalState | null>(null);
  const [modalParent, setModalParent] = useState('');
  const [modalName, setModalName] = useState('');
  const [deleteTarget, setDeleteTarget] = useState<ApiFolderNode | null>(null);
  const [renameReqTarget, setRenameReqTarget] = useState<ApiRequestSpec | null>(null);
  const [renameReqText, setRenameReqText] = useState('');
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
    () => buildApiFolderTree(requests, apiFolders, searchQuery),
    [apiFolders, requests, searchQuery],
  );

  const allPaths = useMemo(() => {
    const seen = new Set<string>();
    const out: string[] = [];
    for (const raw of apiFolders ?? []) {
      for (const prefix of expandFolderPrefixes(raw)) {
        if (!seen.has(prefix)) {
          seen.add(prefix);
          out.push(prefix);
        }
      }
    }
    for (const p of collectAllFolderPaths(tree.folders)) {
      if (!seen.has(p)) {
        seen.add(p);
        out.push(p);
      }
    }
    out.sort((a, b) => a.localeCompare(b, 'zh-CN'));
    return out;
  }, [apiFolders, tree.folders]);

  const forceExpanded = searchQuery.trim().length > 0;
  const allCollapsed =
    allPaths.length > 0 && allPaths.every((p) => Boolean(collapsedPaths[p]));

  const lastSignalRef = useRef<number>(props.mode === 'manage' ? props.createFolderSignal ?? 0 : 0);
  useEffect(() => {
    if (props.mode !== 'manage') return;
    const sig = props.createFolderSignal ?? 0;
    if (sig !== lastSignalRef.current) {
      lastSignalRef.current = sig;
      setModalParent(normalizeFolderPath(props.defaultCreateParent || ''));
      setModalName('');
      setFolderModal({ mode: 'create', parentPath: normalizeFolderPath(props.defaultCreateParent || '') });
    }
  }, [props]);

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

      const scrollEl = rootRef.current?.closest('.sidebar-list') as HTMLElement | null;
      if (scrollEl) {
        const rect = scrollEl.getBoundingClientRect();
        if (e.clientY < rect.top + 28) scrollEl.scrollTop -= 12;
        else if (e.clientY > rect.bottom - 28) scrollEl.scrollTop += 12;
      }

      const el = document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null;
      const dropHost = el?.closest('[data-folder-drop-path]') as HTMLElement | null;
      const rawTarget = dropHost ? dropHost.getAttribute('data-folder-drop-path') ?? '' : null;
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
        if (cur.mode === 'manage' && target !== null && canDropOnFolder(payload, target)) {
          if (payload.kind === 'req') {
            cur.onMoveRequestToFolder(payload.id, target);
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
    if (props.mode !== 'manage' || e.button !== 0) return;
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

  const openCreateModal = (parentPath: string, moveReqId?: string) => {
    const norm = normalizeFolderPath(parentPath);
    setModalParent(norm);
    setModalName('');
    setFolderModal({ mode: 'create', parentPath: norm, moveReqId });
  };

  const openRenameModal = (node: ApiFolderNode) => {
    setModalParent(parentFolderPath(node.path));
    setModalName(node.name);
    setFolderModal({ mode: 'rename', targetPath: node.path });
  };

  const submitFolderModal = () => {
    if (props.mode !== 'manage' || !folderModal) return;
    const trimmedName = normalizeFolderPath(modalName);
    if (!trimmedName) return;
    if (folderModal.mode === 'create') {
      const combined = normalizeFolderPath(
        modalParent ? `${modalParent}/${trimmedName}` : trimmedName,
      );
      if (!combined) return;
      props.onCreateFolder(combined);
      if (folderModal.moveReqId) {
        props.onMoveRequestToFolder(folderModal.moveReqId, combined);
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

  const submitRenameRequest = () => {
    if (props.mode !== 'manage' || !renameReqTarget) return;
    const nextName = renameReqText.trim();
    if (!nextName) return;
    props.onRenameRequest(renameReqTarget.id, nextName);
    setRenameReqTarget(null);
  };

  const toggleSelectBatch = (ids: string[], nextChecked: boolean) => {
    if (props.mode !== 'select') return;
    if (nextChecked) {
      const merged = Array.from(new Set([...props.checkedIds, ...ids]));
      props.onChangeCheckedIds(merged);
    } else {
      const removeSet = new Set(ids);
      props.onChangeCheckedIds(props.checkedIds.filter((id) => !removeSet.has(id)));
    }
  };

  const buildContextMenuItems = (): ContextMenuEntry[] => {
    if (!contextMenu) return [];
    if (contextMenu.kind === 'canvas_req' && props.mode === 'canvas') {
      const req = contextMenu.req;
      const groups = props.canvasGroups ?? [];
      const entries: ContextMenuEntry[] = [
        {
          label: '添加到画布顶层',
          icon: <Plus size={12} />,
          onSelect: () => {
            if (props.onAddRequestToCanvas) props.onAddRequestToCanvas(req, null);
            else props.onClickRequest(req);
          },
        },
      ];
      if (groups.length > 0) {
        entries.push({
          label: '添加到并行准备组',
          icon: <FolderInput size={12} />,
          children: groups.map((g) => ({
            label: `${g.title} [${g.key}]`,
            onSelect: () => props.onAddRequestToCanvas?.(req, g.id),
          })),
        });
      }
      return entries;
    }

    if (props.mode !== 'manage') return [];

    if (contextMenu.kind === 'req') {
      const req = contextMenu.req;
      const currentFolder = normalizeFolderPath(req.folder);
      const moveChildren: ContextMenuEntry[] = [
        {
          label: '根目录（未分类）',
          checked: currentFolder === '',
          onSelect: () => {
            if (currentFolder !== '') props.onMoveRequestToFolder(req.id, '');
          },
        },
        ...allPaths.map<ContextMenuEntry>((fp) => ({
          label: fp,
          checked: currentFolder === fp,
          onSelect: () => {
            if (currentFolder !== fp) {
              props.onMoveRequestToFolder(req.id, fp);
              expandFolder(fp);
            }
          },
        })),
        { kind: 'divider' },
        {
          label: '新建目录并移入…',
          icon: <FolderPlus size={12} />,
          onSelect: () => openCreateModal(currentFolder, req.id),
        },
      ];

      const items: ContextMenuEntry[] = [
        {
          label: '打开接口',
          icon: <FolderOpen size={12} />,
          onSelect: () => props.onSelectRequest(req.id),
        },
      ];
      if (props.onSendRequestNow) {
        items.push({
          label: '立即发送请求',
          icon: <Send size={12} />,
          onSelect: () => props.onSendRequestNow?.(req),
        });
      }
      if (props.onAddToFlow) {
        items.push({
          label: '加入功能编排画布',
          icon: <GitBranch size={12} />,
          onSelect: () => props.onAddToFlow?.(req),
        });
      }
      items.push(
        { kind: 'divider' },
        {
          label: '重命名接口…',
          icon: <Pencil size={12} />,
          onSelect: () => {
            setRenameReqTarget(req);
            setRenameReqText(req.name || '');
          },
        },
        {
          label: '克隆接口副本',
          icon: <Copy size={12} />,
          onSelect: () => props.onDuplicateRequest(req.id),
        },
        {
          label: '移动到目录',
          icon: <FolderInput size={12} />,
          children: moveChildren,
        },
        { kind: 'divider' },
      );
      if (props.onCopyRequestCurl) {
        items.push({
          label: '复制为 cURL',
          icon: <Terminal size={12} />,
          onSelect: () => props.onCopyRequestCurl?.(req),
        });
      }
      items.push(
        {
          label: '复制接口 URL',
          icon: <Link size={12} />,
          onSelect: () => copyText(req.url || ''),
        },
        { kind: 'divider' },
        {
          label: '删除接口',
          icon: <Trash2 size={12} />,
          danger: true,
          onSelect: () => props.onDeleteRequest(req.id),
        },
      );
      return items;
    }

    if (contextMenu.kind === 'folder') {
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
      const items: ContextMenuEntry[] = [
        {
          label: '在此目录新建接口',
          icon: <Plus size={12} />,
          onSelect: () => {
            expandFolder(node.path);
            props.onCreateRequestInFolder(node.path);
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
      ];
      if (props.onEditFolderDefaults) {
        items.push({
          label: '配置目录公共 Auth / Header / 脚本',
          icon: <Settings2 size={12} />,
          onSelect: () => props.onEditFolderDefaults?.(node.path),
        });
      }
      items.push(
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
            if (node.allRequestIds.length === 0) {
              props.onDeleteFolder(node.path, false);
            } else {
              setDeleteTarget(node);
            }
          },
        },
      );
      return items;
    }

    return [];
  };

  const renderRequestItem = (req: ApiRequestSpec, depth: number) => {
    const indentPx = props.mode === 'canvas' ? depth * 12 : 6 + depth * 13;

    if (props.mode === 'canvas') {
      return (
        <div
          key={req.id}
          draggable
          className="draggable-api-item"
          style={{ marginLeft: indentPx, width: `calc(100% - ${indentPx}px)` }}
          title="拖拽到画布或并行组容器内；点击或右键加入"
          onDragStart={(e) => {
            props.onDragStartRequest(req.id);
            e.dataTransfer.setData(REQ_DRAG_MIME, req.id);
            e.dataTransfer.setData('text/plain', `${REQ_DRAG_PREFIX}${req.id}`);
            e.dataTransfer.effectAllowed = 'copy';
          }}
          onDragEnd={() => props.onDragEndRequest()}
          onClick={() => props.onClickRequest(req)}
          onContextMenu={(e) => {
            e.preventDefault();
            e.stopPropagation();
            setContextMenu({ kind: 'canvas_req', req, x: e.clientX, y: e.clientY });
          }}
        >
          <span className="method-badge" style={{ color: methodColor(req.method), minWidth: 28, fontSize: 9.5 }}>
            {req.method}
          </span>
          <span className="list-item-title">{req.name}</span>
        </div>
      );
    }

    if (props.mode === 'select') {
      const checked = props.checkedIds.includes(req.id);
      return (
        <label
          key={req.id}
          className={`list-item ${checked ? 'active' : ''}`}
          style={{ marginBottom: 1, paddingLeft: indentPx }}
        >
          <input
            type="checkbox"
            checked={checked}
            onChange={(e) => toggleSelectBatch([req.id], e.target.checked)}
          />
          <span className="method-badge" style={{ color: methodColor(req.method), minWidth: 32, fontSize: 9.5 }}>
            {req.method}
          </span>
          <span className="list-item-title">{req.name}</span>
        </label>
      );
    }

    const isDraggingThis = activeDrag?.payload.kind === 'req' && activeDrag.payload.id === req.id;

    return (
      <div
        key={req.id}
        className={`list-item ${props.activeRequestId === req.id ? 'active' : ''} ${isDraggingThis ? 'dragging-source' : ''}`}
        style={{ paddingLeft: indentPx }}
        onPointerDown={(e) =>
          startPointerDrag(e, {
            kind: 'req',
            id: req.id,
            label: req.name || req.url || '未命名请求',
            method: req.method,
            currentFolder: normalizeFolderPath(req.folder),
          })
        }
        onClick={() => {
          if (suppressClickRef.current) return;
          props.onSelectRequest(req.id);
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          setContextMenu({ kind: 'req', req, x: e.clientX, y: e.clientY });
        }}
      >
        <span className="method-badge" style={{ color: methodColor(req.method) }}>
          {req.method}
        </span>
        <span className="list-item-title">{req.name || req.url || '未命名请求'}</span>
        <button
          type="button"
          className="btn btn-ghost btn-xs tree-row-action"
          onClick={(e) => {
            e.stopPropagation();
            props.onDeleteRequest(req.id);
          }}
          title="删除接口"
        >
          <Trash2 size={11} />
        </button>
      </div>
    );
  };

  const renderFolder = (node: ApiFolderNode): React.ReactNode => {
    const collapsed = !forceExpanded && Boolean(collapsedPaths[node.path]);
    const isDropOver = props.mode === 'manage' && dropOverPath === node.path;
    const isDraggingThis = activeDrag?.payload.kind === 'folder' && activeDrag.payload.path === node.path;
    const indentPx = props.mode === 'canvas' ? node.depth * 12 : 6 + node.depth * 13;

    return (
      <div key={node.path} data-folder-drop-path={props.mode === 'manage' ? node.path : undefined}>
        <div
          className={`folder-row ${isDropOver ? 'drop-over' : ''} ${isDraggingThis ? 'dragging-source' : ''}`}
          style={{ paddingLeft: indentPx }}
          title={node.path}
          onPointerDown={
            props.mode === 'manage'
              ? (e) =>
                  startPointerDrag(e, {
                    kind: 'folder',
                    path: node.path,
                    label: node.name,
                  })
              : undefined
          }
          onClick={() => {
            if (suppressClickRef.current) return;
            toggleFolder(node.path);
          }}
          onContextMenu={
            props.mode === 'manage'
              ? (e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  setContextMenu({ kind: 'folder', node, x: e.clientX, y: e.clientY });
                }
              : undefined
          }
        >
          {props.mode === 'select' && (
            <FolderCheckbox
              allIds={node.allRequestIds}
              checkedIds={props.checkedIds}
              onToggle={toggleSelectBatch}
            />
          )}
          <span className="folder-chevron">
            {collapsed ? <ChevronRight size={12} /> : <ChevronDown size={12} />}
          </span>
          <span className="folder-icon">
            {collapsed ? <Folder size={12} /> : <FolderOpen size={12} />}
          </span>
          <span className="list-item-title" style={{ fontWeight: 600 }}>
            {node.name}
          </span>
          {props.mode === 'manage' && (
            <div className="folder-actions" onClick={(e) => e.stopPropagation()}>
              <button
                type="button"
                className="btn btn-ghost btn-xs"
                style={{ padding: '1px 3px' }}
                title="在此目录新建接口"
                onClick={() => {
                  expandFolder(node.path);
                  props.onCreateRequestInFolder(node.path);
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
              {props.onEditFolderDefaults && (
                <button
                  type="button"
                  className="btn btn-ghost btn-xs"
                  style={{ padding: '1px 3px' }}
                  title="配置此目录公共 Auth / Header / 前后置脚本"
                  onClick={() => props.onEditFolderDefaults?.(node.path)}
                >
                  <Settings2 size={10} />
                </button>
              )}
              <button
                type="button"
                className="btn btn-ghost btn-xs"
                style={{ padding: '1px 3px' }}
                title="删除目录"
                onClick={() => {
                  if (node.allRequestIds.length === 0) {
                    props.onDeleteFolder(node.path, false);
                  } else {
                    setDeleteTarget(node);
                  }
                }}
              >
                <Trash2 size={10} />
              </button>
            </div>
          )}
          <span className="folder-badge">{node.allRequestIds.length}</span>
        </div>
        {!collapsed && (
          <div className="folder-children">
            {node.children.map((child) => renderFolder(child))}
            {node.requests.map((req) => renderRequestItem(req, node.depth + 1))}
          </div>
        )}
      </div>
    );
  };

  return (
    <div ref={rootRef}>
      {allPaths.length > 0 && (props.mode === 'canvas' || props.mode === 'select') && (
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

      {tree.folders.length === 0 && tree.rootRequests.length === 0 ? (
        <div style={{ color: 'var(--orbit-subtext)', fontSize: 11.5, padding: 12, textAlign: 'center' }}>
          暂无匹配的接口或目录
        </div>
      ) : (
        <div className="tree-stack">
          {tree.folders.map((folder) => renderFolder(folder))}
          {tree.rootRequests.map((req) => renderRequestItem(req, 0))}
        </div>
      )}

      {props.mode === 'manage' && activeDrag && (
        <div
          className={`tree-root-dropzone-bottom ${dropOverPath === '' ? 'drop-over' : ''}`}
          data-folder-drop-path=""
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
            {activeDrag.payload.kind === 'req' ? (
              <span className="method-badge" style={{ color: methodColor(activeDrag.payload.method), minWidth: 28, fontSize: 9.5 }}>
                {activeDrag.payload.method}
              </span>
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

      {props.mode === 'manage' && renameReqTarget && (
        <div className="modal-backdrop" onClick={() => setRenameReqTarget(null)}>
          <div className="modal-card" style={{ width: 'min(420px, 90vw)' }} onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <span>重命名接口</span>
              <button type="button" className="btn btn-ghost btn-xs" onClick={() => setRenameReqTarget(null)}>
                <X size={15} />
              </button>
            </div>
            <div className="modal-body" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <input
                className="field-input"
                autoFocus
                value={renameReqText}
                placeholder="输入新的接口名称"
                onChange={(e) => setRenameReqText(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') submitRenameRequest();
                }}
              />
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn btn-xs" onClick={() => setRenameReqTarget(null)}>
                  取消
                </button>
                <button
                  type="button"
                  className="btn btn-primary btn-xs"
                  disabled={!renameReqText.trim()}
                  onClick={submitRenameRequest}
                >
                  保存
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

      {props.mode === 'manage' && folderModal && (
        <div className="modal-backdrop" onClick={() => setFolderModal(null)}>
          <div className="modal-card" style={{ width: 'min(420px, 90vw)' }} onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <span>
                {folderModal.mode === 'create'
                  ? folderModal.moveReqId
                    ? '新建目录并移入接口'
                    : '新建接口目录 / 子目录'
                  : '重命名接口目录'}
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
                    ? '目录名称（可用 / 一次创建多级，如 订单中心/支付）'
                    : '新目录名称'}
                </span>
                <input
                  className="field-input"
                  autoFocus
                  value={modalName}
                  placeholder={folderModal.mode === 'create' ? '例如：06 业务拓展/合约管理' : '输入新名称'}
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

      {props.mode === 'manage' && deleteTarget && (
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
                该目录（含子目录）内共有 {deleteTarget.allRequestIds.length} 个 API 接口，请选择处理方式：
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
                  仅删除目录（接口移至{parentFolderPath(deleteTarget.path) || '根目录'}）
                </button>
                <button
                  type="button"
                  className="btn btn-danger"
                  onClick={() => {
                    props.onDeleteFolder(deleteTarget.path, true);
                    setDeleteTarget(null);
                  }}
                >
                  连同目录下 {deleteTarget.allRequestIds.length} 个接口一并删除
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
