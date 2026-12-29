import { useEffect, useRef, useState } from 'react';
import {
  AlertTriangle,
  Copy,
  Cookie,
  Download,
  FolderPlus,
  GitBranch,
  Plus,
  RefreshCw,
  Send,
  Settings2,
  Square,
  Terminal,
  X,
} from 'lucide-react';
import { copyText, orbitCall } from '../bridge';
import {
  collectProjectFolders,
  createBlankRequest,
  expandFolderPrefixes,
  extractJsReturnFields,
  formatBytes,
  methodColor,
  normalizeFolderPath,
  parentFolderPath,
  statusColor,
  uid,
  type ApiRequestSpec,
  type ApiRunSnapshot,
  type ImportSummary,
  type JsScriptSpec,
  type OrbitServer,
  type SentRequestSnapshot,
  type TestProject,
  type WorkspaceState,
} from '../types';
import { ApiDirectoryTree } from './ApiDirectoryTree';
import { AssertionsEditor, ExtractorsEditor } from './AssertionsEditor';
import { ContextMenu } from './ContextMenu';
import { FolderSelectInput } from './FolderSelectInput';
import { KvEditor } from './KvEditor';
import { OpenApiImportModal } from './OpenApiImportModal';
import { ResizableSidebar } from './ResizableSidebar';
import { SentRequestPanel } from './SentRequestPanel';
import { SharedDefaultsModal } from './SharedDefaultsModal';
import { VariableInput } from './VariableInput';
import {
  buildBuiltinVariableOptions,
  buildEnvVariableOptions,
  buildJsVariableOptions,
} from '../variableOptions';

interface Props {
  project: TestProject;
  globalScripts: JsScriptSpec[];
  servers: OrbitServer[];
  sidebarWidth: number;
  onSidebarWidthChange: (width: number) => void;
  sidebarCollapsed: boolean;
  onSidebarCollapsedChange: (collapsed: boolean) => void;
  onUpdateProject: (updater: (p: TestProject) => TestProject) => void;
  onReplaceWorkspace?: (ws: WorkspaceState) => void;
  onAddToFlow: (req: ApiRequestSpec) => void;
  onToast: (msg: string) => void;
}

const METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS'];

type BuilderTab = 'params' | 'headers' | 'body' | 'scripts' | 'assert' | 'auth' | 'settings';
type RespTab = 'body' | 'headers' | 'request' | 'assertions' | 'extracted' | 'logs';

export function ApiWorkbench({
  project,
  globalScripts,
  servers,
  sidebarWidth,
  onSidebarWidthChange,
  sidebarCollapsed,
  onSidebarCollapsedChange,
  onUpdateProject,
  onReplaceWorkspace,
  onAddToFlow,
  onToast,
}: Props) {
  const [search, setSearch] = useState('');
  const [builderTab, setBuilderTab] = useState<BuilderTab>('params');
  const [respTab, setRespTab] = useState<RespTab>('body');
  const [runsByReq, setRunsByReq] = useState<Record<string, ApiRunSnapshot>>({});
  const [previewByReq, setPreviewByReq] = useState<Record<string, SentRequestSnapshot>>({});
  const [previewLoading, setPreviewLoading] = useState(false);
  const [sharedModalFolder, setSharedModalFolder] = useState<string | null>(null);
  const [importModalOpen, setImportModalOpen] = useState(false);
  const [syncingSpec, setSyncingSpec] = useState(false);
  const [createFolderSignal, setCreateFolderSignal] = useState(0);
  const [tabCtxMenu, setTabCtxMenu] = useState<{ reqId: string; x: number; y: number } | null>(null);
  const pollRef = useRef<number | null>(null);
  const runsByReqRef = useRef(runsByReq);
  runsByReqRef.current = runsByReq;
  const onUpdateProjectRef = useRef(onUpdateProject);
  onUpdateProjectRef.current = onUpdateProject;
  const onToastRef = useRef(onToast);
  onToastRef.current = onToast;

  const openIds = project.openRequestIds.filter((id) =>
    project.requests.some((r) => r.id === id),
  );
  const activeReq =
    project.requests.find((r) => r.id === project.activeRequestId) ||
    project.requests.find((r) => r.id === openIds[0]) ||
    null;
  const activeRun = activeReq ? runsByReq[activeReq.id] : undefined;
  const isRunning = activeRun?.status === 'running';

  const runningEntriesKey = Object.entries(runsByReq)
    .filter(([, snap]) => snap.status === 'running')
    .map(([reqId, snap]) => `${reqId}:${snap.runId}`)
    .sort()
    .join('|');

  useEffect(() => {
    if (!runningEntriesKey) {
      if (pollRef.current !== null) {
        window.clearTimeout(pollRef.current);
        pollRef.current = null;
      }
      return;
    }
    let disposed = false;

    const scheduleNext = () => {
      if (disposed) return;
      pollRef.current = window.setTimeout(() => {
        void pollOnce();
      }, 250);
    };

    const pollOnce = async () => {
      const runningEntries = Object.entries(runsByReqRef.current).filter(
        ([, snap]) => snap.status === 'running',
      );
      if (disposed || runningEntries.length === 0) return;
      let stillRunning = false;
      for (const [reqId, snap] of runningEntries) {
        if (disposed) return;
        try {
          const next = await orbitCall<ApiRunSnapshot>('api.getRun', { runId: snap.runId });
          if (disposed) return;
          if (next.status === 'running') {
            stillRunning = true;
          }
          setRunsByReq((prev) => {
            const cur = prev[reqId];
            if (cur && cur.status === next.status && cur.error === next.error && next.status === 'running') {
              return prev;
            }
            return { ...prev, [reqId]: next };
          });
          if (
            next.status === 'completed' &&
            next.output &&
            next.output.status < 400
          ) {
            const extracted = next.output.extracted ?? {};
            const envUpdates = next.output.envUpdates ?? {};
            const mergedKeys = [...Object.keys(extracted), ...Object.keys(envUpdates)];
            if (mergedKeys.length > 0) {
              onUpdateProjectRef.current((proj) => {
                const targetId = proj.activeEnvironmentId ?? proj.environments[0]?.id;
                if (!targetId) return proj;
                return {
                  ...proj,
                  environments: proj.environments.map((env) => {
                    if (env.id !== targetId) return env;
                    let vars = [...env.variables];
                    const applyVal = (k: string, strVal: string, desc: string) => {
                      const idx = vars.findIndex((item) => item.key === k);
                      if (idx >= 0) {
                        vars[idx] = { ...vars[idx], enabled: true, value: strVal };
                      } else {
                        vars.push({
                          id: `auto-${Date.now()}-${k}`,
                          enabled: true,
                          key: k,
                          value: strVal,
                          description: desc,
                        });
                      }
                    };
                    for (const [k, rawVal] of Object.entries(extracted)) {
                      const strVal =
                        typeof rawVal === 'string'
                          ? rawVal
                          : rawVal === null || rawVal === undefined
                            ? ''
                            : JSON.stringify(rawVal);
                      applyVal(k, strVal, '自动提取');
                    }
                    for (const [k, rawVal] of Object.entries(envUpdates)) {
                      if (rawVal === null || rawVal === undefined) {
                        vars = vars.filter((item) => item.key !== k);
                      } else {
                        applyVal(k, rawVal, '脚本写入');
                      }
                    }
                    return { ...env, variables: vars };
                  }),
                };
              });
              onToastRef.current(`已同步变量至当前环境: ${Array.from(new Set(mergedKeys)).join(', ')}`);
            }
          }
        } catch {
          stillRunning = true;
        }
      }
      if (stillRunning && !disposed) {
        scheduleNext();
      }
    };

    scheduleNext();
    return () => {
      disposed = true;
      if (pollRef.current !== null) {
        window.clearTimeout(pollRef.current);
        pollRef.current = null;
      }
    };
  }, [runningEntriesKey]);

  const updateActive = (patch: Partial<ApiRequestSpec>) => {
    if (!activeReq) return;
    onUpdateProject((proj) => ({
      ...proj,
      requests: proj.requests.map((r) => (r.id === activeReq.id ? { ...r, ...patch } : r)),
    }));
  };

  const createRequest = (folderPath?: string) => {
    const targetFolder = normalizeFolderPath(folderPath ?? activeReq?.folder ?? '');
    const next = createBlankRequest(`请求 ${project.requests.length + 1}`, targetFolder);
    onUpdateProject((proj) => {
      const mergedFolders = targetFolder
        ? Array.from(new Set([...(proj.apiFolders ?? []), ...expandFolderPrefixes(targetFolder)]))
        : proj.apiFolders ?? [];
      return {
        ...proj,
        apiFolders: mergedFolders,
        requests: [...proj.requests, next],
        openRequestIds: [...proj.openRequestIds, next.id],
        activeRequestId: next.id,
      };
    });
  };

  const createFolder = (folderPath: string) => {
    const norm = normalizeFolderPath(folderPath);
    if (!norm) return;
    onUpdateProject((proj) => ({
      ...proj,
      apiFolders: Array.from(
        new Set([...collectProjectFolders(proj), ...expandFolderPrefixes(norm)]),
      ),
    }));
    onToast(`已创建目录：${norm}`);
  };

  const renameFolder = (oldPath: string, newPath: string) => {
    const src = normalizeFolderPath(oldPath);
    const dst = normalizeFolderPath(newPath);
    if (!src || !dst || src === dst || dst.startsWith(`${src}/`)) return;
    const remap = (p: string) => {
      const norm = normalizeFolderPath(p);
      if (norm === src) return dst;
      if (norm.startsWith(`${src}/`)) return `${dst}${norm.slice(src.length)}`;
      return norm;
    };
    onUpdateProject((proj) => {
      const nextReqs = proj.requests.map((r) => ({ ...r, folder: remap(r.folder) }));
      const nextFolders = Array.from(
        new Set(
          [...collectProjectFolders(proj).map(remap), ...expandFolderPrefixes(dst)].flatMap(
            (item) => expandFolderPrefixes(item),
          ),
        ),
      );
      return { ...proj, apiFolders: nextFolders, requests: nextReqs };
    });
    onToast(`已重命名目录：${dst}`);
  };

  const deleteFolder = (folderPath: string, deleteRequests: boolean) => {
    const src = normalizeFolderPath(folderPath);
    if (!src) return;
    const fallbackParent = parentFolderPath(src);
    const inSubtree = (raw: string) => {
      const norm = normalizeFolderPath(raw);
      return norm === src || norm.startsWith(`${src}/`);
    };
    onUpdateProject((proj) => {
      const removedIds = new Set(
        deleteRequests ? proj.requests.filter((r) => inSubtree(r.folder)).map((r) => r.id) : [],
      );
      const nextReqs = deleteRequests
        ? proj.requests.filter((r) => !removedIds.has(r.id))
        : proj.requests.map((r) =>
            inSubtree(r.folder) ? { ...r, folder: fallbackParent } : r,
          );
      const nextOpen = deleteRequests
        ? proj.openRequestIds.filter((oid) => !removedIds.has(oid))
        : proj.openRequestIds;
      const nextActive =
        deleteRequests && proj.activeRequestId && removedIds.has(proj.activeRequestId)
          ? nextOpen[0] ?? nextReqs[0]?.id ?? null
          : proj.activeRequestId;
      const nextFolders = collectProjectFolders(proj).filter((p) => !inSubtree(p));
      return {
        ...proj,
        apiFolders: nextFolders,
        requests: nextReqs,
        openRequestIds: nextOpen,
        activeRequestId: nextActive,
      };
    });
    onToast(deleteRequests ? `已删除目录及其接口：${src}` : `已删除目录：${src}`);
  };

  const moveRequestToFolder = (reqId: string, targetFolder: string) => {
    const norm = normalizeFolderPath(targetFolder);
    onUpdateProject((proj) => ({
      ...proj,
      apiFolders: norm
        ? Array.from(new Set([...collectProjectFolders(proj), ...expandFolderPrefixes(norm)]))
        : proj.apiFolders ?? [],
      requests: proj.requests.map((r) => (r.id === reqId ? { ...r, folder: norm } : r)),
    }));
    onToast(`已移动接口至：${norm || '根目录（未分类）'}`);
  };

  const duplicateRequest = (id: string) => {
    const src = project.requests.find((r) => r.id === id);
    if (!src) return;
    const copy: ApiRequestSpec = JSON.parse(JSON.stringify(src));
    copy.id = uid('req');
    copy.name = `${src.name || '未命名请求'} (副本)`;
    onUpdateProject((proj) => {
      const idx = proj.requests.findIndex((r) => r.id === id);
      const nextReqs = [...proj.requests];
      if (idx >= 0) nextReqs.splice(idx + 1, 0, copy);
      else nextReqs.push(copy);
      return {
        ...proj,
        requests: nextReqs,
        openRequestIds: proj.openRequestIds.includes(copy.id)
          ? proj.openRequestIds
          : [...proj.openRequestIds, copy.id],
        activeRequestId: copy.id,
      };
    });
    onToast(`已克隆接口：${copy.name}`);
  };

  const renameRequest = (id: string, newName: string) => {
    const trimmed = newName.trim();
    if (!trimmed) return;
    onUpdateProject((proj) => ({
      ...proj,
      requests: proj.requests.map((r) => (r.id === id ? { ...r, name: trimmed } : r)),
    }));
    onToast(`已重命名接口：${trimmed}`);
  };

  const copyRequestCurl = async (req: ApiRequestSpec) => {
    try {
      const snap = await orbitCall<SentRequestSnapshot>('api.previewCurl', {
        projectId: project.id,
        request: req,
      });
      await copyText(snap.curlRedacted || snap.curl);
      onToast(
        snap.unreplacedVars.length > 0
          ? `已复制脱敏 cURL 命令（含 ${snap.unreplacedVars.length} 个未解析变量）`
          : '已复制脱敏 cURL 命令',
      );
    } catch (err) {
      onToast(`生成 cURL 失败: ${String(err)}`);
    }
  };

  const sendRequestById = async (req: ApiRequestSpec) => {
    openRequest(req.id);
    try {
      const res = await orbitCall<{ runId: string; snapshot: ApiRunSnapshot }>('api.start', {
        projectId: project.id,
        request: req,
      });
      setRunsByReq((prev) => ({ ...prev, [req.id]: res.snapshot }));
    } catch (err) {
      onToast(`发送失败: ${String(err)}`);
    }
  };

  const closeOtherTabs = (keepId: string) => {
    onUpdateProject((proj) => ({
      ...proj,
      openRequestIds: proj.openRequestIds.filter((oid) => oid === keepId),
      activeRequestId: keepId,
    }));
  };

  const closeTabsToRight = (targetId: string) => {
    onUpdateProject((proj) => {
      const idx = proj.openRequestIds.indexOf(targetId);
      if (idx < 0) return proj;
      const nextOpen = proj.openRequestIds.slice(0, idx + 1);
      const nextActive =
        proj.activeRequestId && nextOpen.includes(proj.activeRequestId)
          ? proj.activeRequestId
          : targetId;
      return { ...proj, openRequestIds: nextOpen, activeRequestId: nextActive };
    });
  };

  const closeAllTabs = () => {
    onUpdateProject((proj) => ({
      ...proj,
      openRequestIds: [],
      activeRequestId: null,
    }));
  };

  const moveFolder = (sourcePath: string, targetParentPath: string) => {
    const src = normalizeFolderPath(sourcePath);
    const parent = normalizeFolderPath(targetParentPath);
    if (!src) return;
    if (parent === src || parent.startsWith(`${src}/`)) return;
    const baseName = src.split('/').pop() || src;
    const nextPath = normalizeFolderPath(parent ? `${parent}/${baseName}` : baseName);
    if (nextPath === src) return;
    renameFolder(src, nextPath);
  };

  const commitActiveFolder = (rawFolder: string) => {
    if (!activeReq) return;
    const norm = normalizeFolderPath(rawFolder);
    onUpdateProject((proj) => ({
      ...proj,
      apiFolders: norm
        ? Array.from(new Set([...collectProjectFolders(proj), ...expandFolderPrefixes(norm)]))
        : proj.apiFolders ?? [],
      requests: proj.requests.map((r) => (r.id === activeReq.id ? { ...r, folder: norm } : r)),
    }));
  };

  const openRequest = (id: string) => {
    onUpdateProject((proj) => ({
      ...proj,
      openRequestIds: proj.openRequestIds.includes(id)
        ? proj.openRequestIds
        : [...proj.openRequestIds, id],
      activeRequestId: id,
    }));
  };

  const closeTab = (id: string) => {
    onUpdateProject((proj) => {
      const nextOpen = proj.openRequestIds.filter((oid) => oid !== id);
      const nextActive = proj.activeRequestId === id ? nextOpen[nextOpen.length - 1] ?? null : proj.activeRequestId;
      return { ...proj, openRequestIds: nextOpen, activeRequestId: nextActive };
    });
  };

  const deleteRequest = (id: string) => {
    onUpdateProject((proj) => {
      const nextReqs = proj.requests.filter((r) => r.id !== id);
      const nextOpen = proj.openRequestIds.filter((oid) => oid !== id);
      const nextActive =
        proj.activeRequestId === id ? nextOpen[0] ?? nextReqs[0]?.id ?? null : proj.activeRequestId;
      return { ...proj, requests: nextReqs, openRequestIds: nextOpen, activeRequestId: nextActive };
    });
  };

  const handleUrlPaste = async (e: React.ClipboardEvent<HTMLInputElement>) => {
    const text = e.clipboardData.getData('text').trim();
    if (!/^curl\s+/i.test(text) || !activeReq) return;
    e.preventDefault();
    try {
      const parsed = await orbitCall<ApiRequestSpec>('api.parseCurl', { curl: text });
      updateActive({
        name: parsed.name || activeReq.name,
        method: parsed.method,
        url: parsed.url,
        params: parsed.params,
        headers: parsed.headers,
        bodyMode: parsed.bodyMode,
        bodyText: parsed.bodyText,
        bodyForm: parsed.bodyForm,
        auth: parsed.auth,
        settings: { ...activeReq.settings, verifyTls: parsed.settings.verifyTls, followRedirects: parsed.settings.followRedirects },
      });
      onToast('已从 cURL 自动解析方法、参数、请求头与请求体');
    } catch (err) {
      onToast(`解析 cURL 失败: ${String(err)}`);
    }
  };

  const sendRequest = async () => {
    if (!activeReq) return;
    if (isRunning && activeRun) {
      await orbitCall('api.cancel', { runId: activeRun.runId }).catch(() => undefined);
      return;
    }
    try {
      const res = await orbitCall<{ runId: string; snapshot: ApiRunSnapshot }>('api.start', {
        projectId: project.id,
        request: activeReq,
      });
      setRunsByReq((prev) => ({ ...prev, [activeReq.id]: res.snapshot }));
    } catch (err) {
      onToast(`发送失败: ${String(err)}`);
    }
  };

  const previewCurl = async () => {
    if (!activeReq) return;
    setPreviewLoading(true);
    try {
      const snap = await orbitCall<SentRequestSnapshot>('api.previewCurl', {
        projectId: project.id,
        request: activeReq,
      });
      setPreviewByReq((prev) => ({ ...prev, [activeReq.id]: snap }));
      setRespTab('request');
      onToast(
        snap.unreplacedVars.length > 0
          ? `已生成 cURL 预览（含 ${snap.unreplacedVars.length} 个未解析变量）`
          : '已生成 cURL 预览',
      );
    } catch (err) {
      onToast(`生成 cURL 预览失败: ${String(err)}`);
    } finally {
      setPreviewLoading(false);
    }
  };

  const activePreview = activeReq ? previewByReq[activeReq.id] : undefined;
  const activeSentRequest = activeRun?.output?.sentRequest || activeRun?.sentRequest || activePreview || null;

  const projectFolders = collectProjectFolders(project);

  const activeEnv =
    project.environments.find((e) => e.id === project.activeEnvironmentId) ||
    project.environments[0];
  const apiVariableOptions = [
    ...buildBuiltinVariableOptions(),
    ...buildEnvVariableOptions(activeEnv),
    ...buildJsVariableOptions(project.scripts, globalScripts),
  ];

  const handleClearCookies = async () => {
    try {
      await orbitCall('api.clearCookies', { projectId: project.id });
      onToast('已清空当前项目的调试 Cookie Jar');
    } catch (err) {
      onToast(`清空 Cookie 失败: ${String(err)}`);
    }
  };

  const handleQuickSyncSpec = async () => {
    if (!project.openapiSource?.url || !onReplaceWorkspace) return;
    setSyncingSpec(true);
    try {
      const res = await orbitCall<{ workspace: WorkspaceState; summary: ImportSummary }>('api.importSpec', {
        projectId: project.id,
        url: project.openapiSource.url,
        egressServerId: project.openapiSource.egressServerId ?? null,
        mode: project.openapiSource.mergeMode || 'incremental',
        updateBaseUrl: true,
        saveSourceUrl: true,
      });
      onReplaceWorkspace(res.workspace);
      onToast(
        `同步完成 (${res.summary.detectedFormat})：新增 ${res.summary.added} / 更新 ${res.summary.updated} / 未变化 ${res.summary.unchanged}`,
      );
    } catch (err) {
      onToast(`同步接口失败: ${String(err)}`);
    } finally {
      setSyncingSpec(false);
    }
  };
  const envTokens = (activeEnv?.variables ?? [])
    .filter((v) => v.enabled && v.key.trim())
    .slice(0, 10)
    .map((v) => `{{inputs.env.${v.key.trim()}}}`);
  const jsTokens = [...project.scripts, ...globalScripts]
    .flatMap((s) => {
      const fields = extractJsReturnFields(s.code);
      if (fields.length === 0) return [`{{inputs.js.${s.key}}}`];
      return fields.slice(0, 3).map((f) => `{{inputs.js.${s.key}.${f}}}`);
    })
    .slice(0, 12);

  const insertToken = (tok: string) => {
    if (!activeReq) return;
    if (activeReq.bodyMode === 'json' || activeReq.bodyMode === 'raw') {
      updateActive({ bodyText: `${activeReq.bodyText}${tok}` });
    } else {
      updateActive({ url: `${activeReq.url}${tok}` });
    }
    onToast(`已插入 ${tok}`);
  };

  const formattedBody = (() => {
    const out = activeRun?.output;
    if (!out) return '';
    if (out.bodyIsBase64) return `[二进制 Base64]\n${out.bodyText}`;
    if (out.body !== null && out.body !== undefined) {
      try {
        return JSON.stringify(out.body, null, 2);
      } catch {
        return out.bodyText;
      }
    }
    return out.bodyText;
  })();

  return (
    <div className="workspace-body">
      <ResizableSidebar
        width={sidebarWidth}
        onWidthChange={onSidebarWidthChange}
        collapsed={sidebarCollapsed}
        onCollapsedChange={onSidebarCollapsedChange}
        collapseLabel="展开 API 接口库"
      >
        <div className="sidebar-section-header">
          <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
            API 接口库 ({project.requests.length})
          </span>
          <div style={{ display: 'flex', gap: 4, flexShrink: 0 }}>
            <button
              type="button"
              className="btn btn-xs"
              title="新建目录 / 多级子目录"
              onClick={() => setCreateFolderSignal((n) => n + 1)}
            >
              <FolderPlus size={12} /> 目录
            </button>
            <button type="button" className="btn btn-xs" onClick={() => createRequest()}>
              <Plus size={12} /> 接口
            </button>
          </div>
        </div>
        <div style={{ display: 'flex', gap: 4, padding: '0 8px 6px', flexWrap: 'wrap' }}>
          <button
            type="button"
            className="btn btn-xs"
            style={{ flex: 1 }}
            onClick={() => setImportModalOpen(true)}
            title="从 OpenAPI 3.x / Swagger 2.0 / Postman v2.1 导入或增量同步"
          >
            <Download size={11} /> 导入 / Swagger
          </button>
          <button
            type="button"
            className="btn btn-xs"
            onClick={() => setSharedModalFolder('__root__')}
            title="配置项目级或目录级公共请求头、Auth 与前后置脚本"
          >
            <Settings2 size={11} /> 公共
          </button>
          {project.openapiSource?.url && onReplaceWorkspace && (
            <button
              type="button"
              className="btn btn-xs"
              disabled={syncingSpec}
              onClick={handleQuickSyncSpec}
              title={`从 ${project.openapiSource.url} 增量同步`}
            >
              <RefreshCw size={11} /> {syncingSpec ? '…' : '同步'}
            </button>
          )}
        </div>
        <input
          className="sidebar-search"
          value={search}
          placeholder="搜索目录 / 名称 / URL / 方法…"
          onChange={(e) => setSearch(e.target.value)}
        />
        <div className="sidebar-list">
          <ApiDirectoryTree
            mode="manage"
            requests={project.requests}
            apiFolders={project.apiFolders}
            searchQuery={search}
            activeRequestId={activeReq?.id}
            onSelectRequest={openRequest}
            onDeleteRequest={deleteRequest}
            onDuplicateRequest={duplicateRequest}
            onRenameRequest={renameRequest}
            onAddToFlow={onAddToFlow}
            onCopyRequestCurl={copyRequestCurl}
            onSendRequestNow={sendRequestById}
            onCreateRequestInFolder={(folderPath) => createRequest(folderPath)}
            onCreateFolder={createFolder}
            onRenameFolder={renameFolder}
            onDeleteFolder={deleteFolder}
            onMoveRequestToFolder={moveRequestToFolder}
            onMoveFolder={moveFolder}
            onEditFolderDefaults={(folderPath) => setSharedModalFolder(folderPath)}
            createFolderSignal={createFolderSignal}
            defaultCreateParent={activeReq?.folder ?? ''}
          />
        </div>
      </ResizableSidebar>

      <div className="main-pane">
        <div className="subtab-bar">
          {openIds.map((id) => {
            const req = project.requests.find((r) => r.id === id);
            if (!req) return null;
            return (
              <div
                key={id}
                className={`req-tab ${activeReq?.id === id ? 'active' : ''}`}
                onClick={() => openRequest(id)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  setTabCtxMenu({ reqId: id, x: e.clientX, y: e.clientY });
                }}
              >
                <span className="method-badge" style={{ color: methodColor(req.method), minWidth: 28 }}>
                  {req.method}
                </span>
                <span className="list-item-title">{req.name || '未命名'}</span>
                <button
                  type="button"
                  className="btn btn-ghost btn-xs"
                  style={{ padding: 1 }}
                  onClick={(e) => {
                    e.stopPropagation();
                    closeTab(id);
                  }}
                >
                  <X size={11} />
                </button>
              </div>
            );
          })}
          <button type="button" className="btn btn-ghost btn-xs" onClick={() => createRequest()} style={{ marginBottom: 3 }}>
            <Plus size={13} />
          </button>
        </div>

        {!activeReq ? (
          <div className="empty-state">
            <div>选择左侧接口或点击「新建」开始调试</div>
            <button type="button" className="btn btn-primary" onClick={() => createRequest()}>
              <Plus size={13} /> 新建请求
            </button>
          </div>
        ) : (
          <>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, padding: '8px 12px 0', flexWrap: 'wrap', minWidth: 0 }}>
              <input
                className="field-input"
                style={{ width: 220, flex: '1 1 180px', maxWidth: 280, fontWeight: 600 }}
                value={activeReq.name}
                placeholder="接口名称"
                onChange={(e) => updateActive({ name: e.target.value })}
              />
              <FolderSelectInput
                value={activeReq.folder || ''}
                folders={projectFolders}
                onChange={(folder) => updateActive({ folder })}
                onCommit={(folder) => commitActiveFolder(folder)}
                placeholder="选择或输入多级目录（如 01 鉴权/登录）"
                style={{ width: 220, flex: '1 1 170px', maxWidth: 260 }}
              />
              <select
                className="field-select"
                style={{ maxWidth: 230 }}
                value={activeReq.settings.egressServerId ?? ''}
                onChange={(e) =>
                  updateActive({
                    settings: {
                      ...activeReq.settings,
                      egressServerId: e.target.value || null,
                    },
                  })
                }
                title="选择网络出口（可借道已保存的 SSH 服务器/跳板机直达内网）"
              >
                <option value="">网络出口：本机直连</option>
                {servers.map((srv) => (
                  <option key={srv.id} value={srv.id}>
                    SSH 隧道：{srv.name} ({srv.host})
                  </option>
                ))}
              </select>
              <div style={{ flex: 1, minWidth: 8 }} />
              <button
                type="button"
                className="btn btn-xs"
                onClick={handleClearCookies}
                title="清空当前项目调试期间自动保存的 Cookie"
              >
                <Cookie size={12} /> 清空 Cookie
              </button>
              <button
                type="button"
                className="btn btn-xs"
                onClick={() => onAddToFlow(activeReq)}
                title="添加到当前功能编排画布"
              >
                <GitBranch size={12} /> 加入功能画布
              </button>
            </div>

            <div className="url-bar">
              <select
                className="field-select"
                style={{ width: 98, flexShrink: 0, fontWeight: 700, color: methodColor(activeReq.method) }}
                value={activeReq.method}
                onChange={(e) => updateActive({ method: e.target.value })}
              >
                {METHODS.map((m) => (
                  <option key={m} value={m}>
                    {m}
                  </option>
                ))}
              </select>
              <input
                className="field-input"
                style={{ flex: 1, minWidth: 160, fontFamily: 'var(--orbit-font-mono)' }}
                value={activeReq.url}
                placeholder="输入请求 URL，或直接粘贴 cURL 命令（支持 {{inputs.env.baseUrl}} / {{inputs.js.*}}）"
                onPaste={handleUrlPaste}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') sendRequest();
                }}
                onChange={(e) => updateActive({ url: e.target.value })}
              />
              <button
                type="button"
                className="btn"
                disabled={previewLoading}
                onClick={previewCurl}
                title="按当前环境与 JS 脚本预览实际发送的 cURL 命令（不发网络请求）"
              >
                <Terminal size={13} />
                {previewLoading ? '生成中…' : '预览 cURL'}
              </button>
              <button
                type="button"
                className={`btn ${isRunning ? 'btn-danger' : 'btn-primary'}`}
                onClick={sendRequest}
              >
                {isRunning ? <Square size={13} /> : <Send size={13} />}
                {isRunning ? '取消' : '发送'}
              </button>
            </div>

            <div className="split-panes">
              <div className="builder-pane">
                <div className="inner-tabs">
                  {(
                    [
                      ['params', `参数${activeReq.params.length ? ` (${activeReq.params.length})` : ''}`],
                      ['headers', `请求头${activeReq.headers.length ? ` (${activeReq.headers.length})` : ''}`],
                      ['body', '请求体'],
                      ['scripts', '前后置脚本'],
                      ['assert', '断言 & 提取'],
                      ['auth', '授权'],
                      ['settings', '设置'],
                    ] as [BuilderTab, string][]
                  ).map(([id, label]) => (
                    <button
                      key={id}
                      type="button"
                      className={`inner-tab ${builderTab === id ? 'active' : ''}`}
                      onClick={() => setBuilderTab(id)}
                    >
                      {label}
                    </button>
                  ))}
                </div>
                <div className="pane-scroll">
                  {builderTab === 'params' && (
                    <KvEditor
                      items={activeReq.params}
                      keyPlaceholder="参数名"
                      valuePlaceholder="参数值（或点击右侧 ⌄ 选择变量）"
                      variableOptions={apiVariableOptions}
                      onChange={(params) => updateActive({ params })}
                    />
                  )}
                  {builderTab === 'headers' && (
                    <KvEditor
                      items={activeReq.headers}
                      keyPlaceholder="Header 名称"
                      valuePlaceholder="Header 值（或点击右侧 ⌄ 选择变量）"
                      variableOptions={apiVariableOptions}
                      onChange={(headers) => updateActive({ headers })}
                    />
                  )}
                  {builderTab === 'body' && (
                    <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                      {(envTokens.length > 0 || jsTokens.length > 0) && (
                        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
                          {[...envTokens.slice(0, 5), ...jsTokens.slice(0, 6)].map((tok) => (
                            <button
                              key={tok}
                              type="button"
                              className="token-chip"
                              onClick={() => insertToken(tok)}
                            >
                              {tok}
                            </button>
                          ))}
                        </div>
                      )}
                      <div style={{ display: 'flex', gap: 12, flexWrap: 'wrap' }}>
                        {(
                          [
                            ['none', '无'],
                            ['json', 'JSON'],
                            ['raw', '文本 Raw'],
                            ['urlencoded', 'x-www-form-urlencoded'],
                            ['formdata', 'form-data'],
                          ] as const
                        ).map(([mode, label]) => (
                          <label key={mode} style={{ display: 'inline-flex', alignItems: 'center', gap: 5, cursor: 'pointer' }}>
                            <input
                              type="radio"
                              checked={activeReq.bodyMode === mode}
                              onChange={() => updateActive({ bodyMode: mode })}
                            />
                            {label}
                          </label>
                        ))}
                      </div>
                      {(activeReq.bodyMode === 'json' || activeReq.bodyMode === 'raw') && (
                        <textarea
                          className="code-editor"
                          style={{ minHeight: 260 }}
                          value={activeReq.bodyText}
                          placeholder={
                            activeReq.bodyMode === 'json'
                              ? '{\n  "key": "{{env.value}}"\n}'
                              : '请求体文本'
                          }
                          onChange={(e) => updateActive({ bodyText: e.target.value })}
                        />
                      )}
                      {(activeReq.bodyMode === 'urlencoded' || activeReq.bodyMode === 'formdata') && (
                        <KvEditor
                          items={activeReq.bodyForm}
                          keyPlaceholder="字段名"
                          valuePlaceholder={
                            activeReq.bodyMode === 'formdata'
                              ? '字段值，上传文件填 @/本地绝对路径'
                              : '字段值'
                          }
                          variableOptions={apiVariableOptions}
                          onChange={(bodyForm) => updateActive({ bodyForm })}
                        />
                      )}
                    </div>
                  )}
                  {builderTab === 'scripts' && (
                    <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
                      <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                        <div className="section-label" style={{ marginBottom: 0 }}>
                          <span>前置脚本 (Pre-request Hook)</span>
                          <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
                            <button
                              type="button"
                              className="token-chip"
                              onClick={() =>
                                updateActive({
                                  preScript: `${activeReq.preScript || ''}\nhw.request.setHeader("X-Trace", uuid());\n`.trimStart(),
                                })
                              }
                            >
                              + setHeader
                            </button>
                            <button
                              type="button"
                              className="token-chip"
                              onClick={() =>
                                updateActive({
                                  preScript: `${activeReq.preScript || ''}\nhw.env.set("reqTs", String(Date.now()));\n`.trimStart(),
                                })
                              }
                            >
                              + env.set
                            </button>
                          </div>
                        </div>
                        <textarea
                          className="code-editor"
                          style={{ minHeight: 120 }}
                          value={activeReq.preScript ?? ''}
                          placeholder="支持 hw.env / hw.request / pm.environment / pm.request / crypto / uuid"
                          onChange={(e) => updateActive({ preScript: e.target.value })}
                        />
                      </div>
                      <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                        <div className="section-label" style={{ marginBottom: 0 }}>
                          <span>后置脚本 (Post-response Hook)</span>
                          <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
                            <button
                              type="button"
                              className="token-chip"
                              onClick={() =>
                                updateActive({
                                  postScript: `${activeReq.postScript || ''}\nconst body = hw.response.json();\nif (body && body.data) hw.env.set("token", body.data.token || "");\n`.trimStart(),
                                })
                              }
                            >
                              + 提取至 env
                            </button>
                            <button
                              type="button"
                              className="token-chip"
                              onClick={() =>
                                updateActive({
                                  postScript: `${activeReq.postScript || ''}\npm.test("HTTP 200", () => pm.expect(pm.response.code).to.equal(200));\n`.trimStart(),
                                })
                              }
                            >
                              + pm.test
                            </button>
                          </div>
                        </div>
                        <textarea
                          className="code-editor"
                          style={{ minHeight: 140 }}
                          value={activeReq.postScript ?? ''}
                          placeholder="支持 hw.response / hw.extract / hw.assert / pm.response / pm.test / pm.expect"
                          onChange={(e) => updateActive({ postScript: e.target.value })}
                        />
                      </div>
                    </div>
                  )}
                  {builderTab === 'assert' && (
                    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
                      <div>
                        <div className="section-label"><span>断言规则</span></div>
                        <AssertionsEditor
                          rules={activeReq.assertions}
                          onChange={(assertions) => updateActive({ assertions })}
                        />
                      </div>
                      <div>
                        <div className="section-label"><span>变量提取（供画布后续节点引用）</span></div>
                        <ExtractorsEditor
                          extractors={activeReq.extractors}
                          onChange={(extractors) => updateActive({ extractors })}
                        />
                      </div>
                    </div>
                  )}
                  {builderTab === 'auth' && (
                    <div style={{ display: 'flex', flexDirection: 'column', gap: 10, maxWidth: 420 }}>
                      <select
                        className="field-select"
                        value={activeReq.auth.kind}
                        onChange={(e) =>
                          updateActive({
                            auth: { ...activeReq.auth, kind: e.target.value as ApiRequestSpec['auth']['kind'] },
                          })
                        }
                      >
                        <option value="inherit">继承目录 / 项目公共鉴权</option>
                        <option value="none">无认证</option>
                        <option value="bearer">Bearer Token</option>
                        <option value="basic">Basic Auth</option>
                        <option value="apikey">API Key</option>
                      </select>
                      {activeReq.auth.kind === 'bearer' && (
                        <VariableInput
                          mono
                          value={activeReq.auth.token}
                          placeholder="Token 或 {{secret.defaultBearerToken}}"
                          preferKey="token"
                          options={apiVariableOptions}
                          onChange={(token) => updateActive({ auth: { ...activeReq.auth, token } })}
                        />
                      )}
                      {activeReq.auth.kind === 'basic' && (
                        <>
                          <input
                            className="field-input"
                            value={activeReq.auth.username}
                            placeholder="用户名"
                            onChange={(e) => updateActive({ auth: { ...activeReq.auth, username: e.target.value } })}
                          />
                          <input
                            className="field-input"
                            type="password"
                            value={activeReq.auth.password}
                            placeholder="密码"
                            onChange={(e) => updateActive({ auth: { ...activeReq.auth, password: e.target.value } })}
                          />
                        </>
                      )}
                      {activeReq.auth.kind === 'apikey' && (
                        <>
                          <input
                            className="field-input"
                            value={activeReq.auth.apiKeyName}
                            placeholder="Key 名称（如 X-API-Key）"
                            onChange={(e) => updateActive({ auth: { ...activeReq.auth, apiKeyName: e.target.value } })}
                          />
                          <VariableInput
                            mono
                            value={activeReq.auth.apiKeyValue}
                            placeholder="Key 值"
                            preferKey={activeReq.auth.apiKeyName || 'token'}
                            options={apiVariableOptions}
                            onChange={(apiKeyValue) =>
                              updateActive({ auth: { ...activeReq.auth, apiKeyValue } })
                            }
                          />
                          <select
                            className="field-select"
                            value={activeReq.auth.apiKeyIn}
                            onChange={(e) =>
                              updateActive({
                                auth: { ...activeReq.auth, apiKeyIn: e.target.value as 'header' | 'query' },
                              })
                            }
                          >
                            <option value="header">放入 Header</option>
                            <option value="query">放入 Query 参数</option>
                          </select>
                        </>
                      )}
                    </div>
                  )}
                  {builderTab === 'settings' && (
                    <div style={{ display: 'flex', flexDirection: 'column', gap: 10, maxWidth: 360 }}>
                      <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                        <span className="section-label">超时时间 (ms)</span>
                        <input
                          type="number"
                          className="field-input"
                          value={activeReq.settings.timeoutMs}
                          onChange={(e) =>
                            updateActive({
                              settings: {
                                ...activeReq.settings,
                                timeoutMs: Number(e.target.value) || 15000,
                              },
                            })
                          }
                        />
                      </label>
                      <label style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
                        <input
                          type="checkbox"
                          checked={activeReq.settings.followRedirects}
                          onChange={(e) =>
                            updateActive({
                              settings: { ...activeReq.settings, followRedirects: e.target.checked },
                            })
                          }
                        />
                        自动跟随 HTTP 重定向
                      </label>
                      <label style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
                        <input
                          type="checkbox"
                          checked={activeReq.settings.verifyTls}
                          onChange={(e) =>
                            updateActive({
                              settings: { ...activeReq.settings, verifyTls: e.target.checked },
                            })
                          }
                        />
                        校验 TLS 证书（内网自签证书可关闭）
                      </label>
                    </div>
                  )}
                </div>
              </div>

              <div className="response-pane">
                <div className="response-header">
                  <div style={{ display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: 6, minWidth: 0 }}>
                    <span style={{ fontWeight: 600, whiteSpace: 'nowrap' }}>响应</span>
                    {activeRun?.output && (
                      <>
                        <span className="pill" style={{ color: statusColor(activeRun.output.status), fontWeight: 700 }}>
                          {activeRun.output.status}
                        </span>
                        <span className="pill">{activeRun.output.durationMs} ms</span>
                        <span className="pill">{formatBytes(activeRun.output.sizeBytes)}</span>
                        <span className="pill">{activeRun.output.egress}</span>
                      </>
                    )}
                    {isRunning && <span className="pill warning">请求中…</span>}
                  </div>
                  {activeRun?.output && (
                    <button
                      type="button"
                      className="btn btn-ghost btn-xs"
                      onClick={() => {
                        copyText(formattedBody);
                        onToast('已复制响应正文');
                      }}
                    >
                      <Copy size={12} /> 复制
                    </button>
                  )}
                </div>

                {!activeRun && !activePreview ? (
                  <div className="empty-state">
                    <div style={{ fontWeight: 600, color: 'var(--orbit-text)' }}>等待发送请求</div>
                    <div>输入 URL 或粘贴 cURL，按 Enter 发送；或点击「预览 cURL」提前查看渲染结果</div>
                  </div>
                ) : !activeRun && activePreview ? (
                  <div className="pane-scroll">
                    <SentRequestPanel snapshot={activePreview} onToast={onToast} />
                  </div>
                ) : activeRun && (activeRun.status === 'failed' || activeRun.status === 'cancelled') ? (
                  <div className="pane-scroll" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
                    <div style={{ padding: '12px 14px', borderRadius: 8, border: '1px solid color-mix(in srgb, var(--orbit-danger) 40%, transparent)', background: 'color-mix(in srgb, var(--orbit-danger) 10%, transparent)' }}>
                      <div style={{ color: 'var(--orbit-danger)', fontWeight: 600, marginBottom: 4 }}>
                        {activeRun.status === 'cancelled' ? '请求已取消' : '请求失败'}
                      </div>
                      <div style={{ wordBreak: 'break-word', fontSize: 12 }}>{activeRun.error}</div>
                    </div>
                    {activeSentRequest && (
                      <SentRequestPanel snapshot={activeSentRequest} onToast={onToast} />
                    )}
                  </div>
                ) : activeRun?.output ? (
                  <>
                    <div className="inner-tabs">
                      {(
                        [
                          ['body', '正文'],
                          ['headers', `响应头 (${Object.keys(activeRun.output.headers).length})`],
                          [
                            'request',
                            activeSentRequest?.unreplacedVars?.length
                              ? `实际请求 (cURL ⚠ ${activeSentRequest.unreplacedVars.length})`
                              : '实际请求 (cURL)',
                          ],
                          ['assertions', `断言 (${activeRun.output.assertions.length})`],
                          ['extracted', `提取 (${Object.keys(activeRun.output.extracted).length})`],
                          ['logs', `脚本日志 (${(activeRun.output.scriptLogs ?? []).length})`],
                        ] as [RespTab, string][]
                      ).map(([id, label]) => (
                        <button
                          key={id}
                          type="button"
                          className={`inner-tab ${respTab === id ? 'active' : ''}`}
                          onClick={() => setRespTab(id)}
                        >
                          {label}
                        </button>
                      ))}
                    </div>
                    <div className="pane-scroll">
                      {respTab === 'body' && <pre className="code-pre">{formattedBody || '(空响应)'}</pre>}
                      {respTab === 'headers' && (
                        <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                          {Object.entries(activeRun.output.headers).map(([k, v]) => (
                            <div key={k} style={{ display: 'grid', gridTemplateColumns: 'minmax(110px, 160px) minmax(0, 1fr)', gap: 8, padding: '4px 0', borderBottom: '1px solid var(--orbit-border)' }}>
                              <span style={{ fontFamily: 'var(--orbit-font-mono)', color: 'var(--orbit-subtext)' }}>{k}</span>
                              <span style={{ fontFamily: 'var(--orbit-font-mono)', wordBreak: 'break-all' }}>{v}</span>
                            </div>
                          ))}
                        </div>
                      )}
                      {respTab === 'request' && (
                        activeSentRequest ? (
                          <SentRequestPanel snapshot={activeSentRequest} onToast={onToast} />
                        ) : (
                          <div style={{ color: 'var(--orbit-subtext)' }}>暂无实际请求快照</div>
                        )
                      )}
                      {respTab === 'assertions' && (
                        <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                          {activeRun.output.assertions.length === 0 ? (
                            <div style={{ color: 'var(--orbit-subtext)' }}>未配置断言规则</div>
                          ) : (
                            activeRun.output.assertions.map((ar) => (
                              <div key={ar.ruleId} className={`pill ${ar.passed ? 'success' : 'danger'}`} style={{ borderRadius: 7, padding: '6px 9px' }}>
                                {ar.passed ? '✓' : '✗'} {ar.message}
                              </div>
                            ))
                          )}
                        </div>
                      )}
                      {respTab === 'extracted' && (
                        <pre className="code-pre">{JSON.stringify(activeRun.output.extracted, null, 2)}</pre>
                      )}
                      {respTab === 'logs' && (
                        <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                          {(activeRun.output.cookiesSaved?.length ?? 0) > 0 && (
                            <div className="pill accent" style={{ borderRadius: 6 }}>
                              已保存 Cookie: {activeRun.output.cookiesSaved!.join(', ')}
                            </div>
                          )}
                          {(activeRun.output.scriptLogs?.length ?? 0) > 0 ? (
                            <pre className="code-pre">{activeRun.output.scriptLogs!.join('\n')}</pre>
                          ) : (
                            <div style={{ color: 'var(--orbit-subtext)' }}>暂无前置/后置脚本日志输出</div>
                          )}
                        </div>
                      )}
                    </div>
                  </>
                ) : (
                  <div className="empty-state">
                    {activeSentRequest?.unreplacedVars?.length ? (
                      <div style={{ display: 'inline-flex', alignItems: 'center', gap: 5, color: 'var(--orbit-warning)' }}>
                        <AlertTriangle size={14} /> 含未解析变量
                      </div>
                    ) : null}
                    <div>正在执行请求…</div>
                  </div>
                )}
              </div>
            </div>
          </>
        )}
      </div>
      {tabCtxMenu && (
        <ContextMenu
          x={tabCtxMenu.x}
          y={tabCtxMenu.y}
          items={[
            {
              label: '克隆此接口',
              onSelect: () => duplicateRequest(tabCtxMenu.reqId),
            },
            { kind: 'divider' },
            {
              label: '关闭标签页',
              onSelect: () => closeTab(tabCtxMenu.reqId),
            },
            {
              label: '关闭其他标签页',
              disabled: openIds.length <= 1,
              onSelect: () => closeOtherTabs(tabCtxMenu.reqId),
            },
            {
              label: '关闭右侧标签页',
              disabled: openIds.indexOf(tabCtxMenu.reqId) >= openIds.length - 1,
              onSelect: () => closeTabsToRight(tabCtxMenu.reqId),
            },
            {
              label: '关闭全部标签页',
              danger: true,
              onSelect: closeAllTabs,
            },
          ]}
          onClose={() => setTabCtxMenu(null)}
        />
      )}
      {sharedModalFolder !== null && (
        <SharedDefaultsModal
          project={project}
          initialFolder={sharedModalFolder}
          variableOptions={apiVariableOptions}
          onUpdateProject={onUpdateProject}
          onClose={() => setSharedModalFolder(null)}
          onToast={onToast}
        />
      )}
      {importModalOpen && (
        <OpenApiImportModal
          project={project}
          servers={servers}
          onImported={(ws, summary) => {
            onReplaceWorkspace?.(ws);
            onToast(
              `导入成功 (${summary.detectedFormat})：新增 ${summary.added} / 更新 ${summary.updated} / 未变化 ${summary.unchanged}`,
            );
          }}
          onClose={() => setImportModalOpen(false)}
          onToast={onToast}
        />
      )}
    </div>
  );
}
