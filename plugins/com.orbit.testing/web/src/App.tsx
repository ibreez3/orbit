import { useCallback, useEffect, useRef, useState } from 'react';
import { Bell, Clock, Code2, Database, FolderKanban, GitBranch, RefreshCw, Send, Sliders } from 'lucide-react';
import { applyOrbitTheme, orbitCall } from './bridge';
import { ApiWorkbench } from './components/ApiWorkbench';
import { DbConnectionsModal } from './components/DbConnectionsModal';
import { EnvSecretsModal } from './components/EnvSecretsModal';
import { FlowCanvasWorkbench } from './components/FlowCanvasWorkbench';
import { JsLibraryWorkbench } from './components/JsLibraryWorkbench';
import { ProjectModal } from './components/ProjectModal';
import { ScheduleCliModal } from './components/ScheduleCliModal';
import { WebhookChannelsModal } from './components/WebhookChannelsModal';
import {
  buildBuiltinVariableOptions,
  buildEnvVariableOptions,
  buildJsVariableOptions,
} from './variableOptions';
import {
  createBlankFlow,
  flowRunSnapshotSignature,
  getActiveProject,
  mergeScheduleRunStatus,
  uid,
  updateActiveProject,
  type ApiRequestSpec,
  type FlowNode,
  type FlowRunSnapshot,
  type OrbitServer,
  type TestProject,
  type WorkspacePayload,
  type WorkspaceState,
} from './types';

type ModuleTab = 'api' | 'flow' | 'js';

const CHILD_W = 244;
const CHILD_H = 100;
const CHILD_GAP = 12;
const GROUP_PAD_X = 16;
const GROUP_HEADER_H = 74;
const GROUP_PAD_BOTTOM = 16;

function relayoutGroup(nodes: FlowNode[], groupId: string): FlowNode[] {
  const kids = nodes.filter((n) => n.parentId === groupId);
  const cols = kids.length > 10 ? 3 : kids.length > 4 ? 2 : 1;
  const rows = Math.max(1, Math.ceil(kids.length / cols));
  const width = Math.max(276, GROUP_PAD_X * 2 + cols * CHILD_W + (cols - 1) * CHILD_GAP);
  const height =
    kids.length === 0
      ? 188
      : GROUP_HEADER_H + rows * CHILD_H + (rows - 1) * CHILD_GAP + GROUP_PAD_BOTTOM;
  const posById = new Map<string, { x: number; y: number }>();
  kids.forEach((child, idx) => {
    const col = idx % cols;
    const row = Math.floor(idx / cols);
    posById.set(child.id, {
      x: GROUP_PAD_X + col * (CHILD_W + CHILD_GAP),
      y: GROUP_HEADER_H + row * (CHILD_H + CHILD_GAP),
    });
  });
  return nodes.map((n) => {
    if (n.id === groupId) return { ...n, width, height };
    const pos = posById.get(n.id);
    return pos ? { ...n, position: pos, width: CHILD_W, height: CHILD_H } : n;
  });
}

export function App() {
  const [moduleTab, setModuleTab] = useState<ModuleTab>('api');
  const [workspace, setWorkspace] = useState<WorkspaceState | null>(null);
  const [servers, setServers] = useState<OrbitServer[]>([]);
  const [latestRuns, setLatestRuns] = useState<Record<string, FlowRunSnapshot>>({});
  const [envModalOpen, setEnvModalOpen] = useState(false);
  const [projectModalOpen, setProjectModalOpen] = useState(false);
  const [webhookModalOpen, setWebhookModalOpen] = useState(false);
  const [dbModalOpen, setDbModalOpen] = useState(false);
  const [scheduleModalOpen, setScheduleModalOpen] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const [saveState, setSaveState] = useState<'saved' | 'saving' | 'error'>('saved');
  const [sidebarWidth, setSidebarWidth] = useState<number>(() => {
    try {
      const raw = Number(window.localStorage.getItem('hostwren.testing.sidebarWidth'));
      if (Number.isFinite(raw) && raw >= 180) {
        return Math.min(520, Math.max(180, Math.round(raw)));
      }
    } catch {
      void 0;
    }
    return 248;
  });
  const [sidebarCollapsed, setSidebarCollapsed] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem('hostwren.testing.sidebarCollapsed') === '1';
    } catch {
      return false;
    }
  });
  const saveTimerRef = useRef<number | null>(null);
  const toastTimerRef = useRef<number | null>(null);
  const workspaceRef = useRef<WorkspaceState | null>(null);
  const pendingWorkspaceRef = useRef<WorkspaceState | null>(null);
  const saveInFlightRef = useRef<boolean>(false);
  const saveSeqRef = useRef<number>(0);

  useEffect(() => {
    return () => {
      if (saveTimerRef.current !== null) {
        window.clearTimeout(saveTimerRef.current);
        saveTimerRef.current = null;
      }
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
        toastTimerRef.current = null;
      }
    };
  }, []);

  const handleSidebarWidthChange = useCallback((nextWidth: number) => {
    const clamped = Math.min(520, Math.max(180, Math.round(nextWidth)));
    setSidebarWidth(clamped);
    try {
      window.localStorage.setItem('hostwren.testing.sidebarWidth', String(clamped));
    } catch {
      void 0;
    }
  }, []);

  const handleSidebarCollapsedChange = useCallback((nextCollapsed: boolean) => {
    setSidebarCollapsed(nextCollapsed);
    try {
      window.localStorage.setItem('hostwren.testing.sidebarCollapsed', nextCollapsed ? '1' : '0');
    } catch {
      void 0;
    }
  }, []);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimerRef.current !== null) window.clearTimeout(toastTimerRef.current);
    toastTimerRef.current = window.setTimeout(() => setToast(null), 3200);
  }, []);

  useEffect(() => {
    applyOrbitTheme(window.orbit?.getTheme?.());
    const handler = (evt: Event) => {
      const detail = (evt as CustomEvent<Record<string, string>>).detail;
      applyOrbitTheme(detail);
    };
    window.addEventListener('orbit:theme', handler);
    return () => window.removeEventListener('orbit:theme', handler);
  }, []);

  useEffect(() => {
    orbitCall<WorkspacePayload>('workspace.get')
      .then((res) => {
        workspaceRef.current = res.workspace;
        setWorkspace(res.workspace);
        setServers(res.servers || []);
        setLatestRuns(res.latestRuns || {});
      })
      .catch((err) => setLoadError(String(err)));
  }, []);

  const handleMergeLatestRuns = useCallback((incoming: Record<string, FlowRunSnapshot>) => {
    setLatestRuns((prev) => {
      let changed = false;
      const next = { ...prev };
      for (const [fid, snap] of Object.entries(incoming)) {
        const cur = prev[fid];
        if (!cur || flowRunSnapshotSignature(cur) !== flowRunSnapshotSignature(snap)) {
          next[fid] = snap;
          changed = true;
        }
      }
      return changed ? next : prev;
    });
  }, []);

  useEffect(() => {
    const timer = window.setInterval(() => {
      const tickStartSeq = saveSeqRef.current;
      orbitCall<{
        schedulesUpdated?: boolean;
        workspace?: WorkspaceState;
        latestRuns?: Record<string, FlowRunSnapshot>;
      }>('engine.tick', {})
        .then((res) => {
          if (res?.schedulesUpdated) {
            if (res.workspace) {
              const hasPendingSave =
                saveTimerRef.current !== null ||
                saveInFlightRef.current ||
                pendingWorkspaceRef.current !== null ||
                saveSeqRef.current !== tickStartSeq;
              if (hasPendingSave) {
                const cur = workspaceRef.current;
                if (cur) {
                  const merged = mergeScheduleRunStatus(cur, res.workspace);
                  if (merged !== cur) {
                    workspaceRef.current = merged;
                    setWorkspace(merged);
                  }
                }
                if (pendingWorkspaceRef.current) {
                  pendingWorkspaceRef.current = mergeScheduleRunStatus(
                    pendingWorkspaceRef.current,
                    res.workspace,
                  );
                }
              } else {
                workspaceRef.current = res.workspace;
                setWorkspace(res.workspace);
              }
            }
            if (res.latestRuns) {
              handleMergeLatestRuns(res.latestRuns);
            }
          }
        })
        .catch(() => undefined);
    }, 3000);
    return () => window.clearInterval(timer);
  }, [handleMergeLatestRuns]);

  const persistWorkspace = useCallback(
    (wsToSave: WorkspaceState, seq: number) => {
      saveInFlightRef.current = true;
      setSaveState('saving');
      orbitCall('workspace.save', { workspace: wsToSave })
        .then(() => {
          if (saveSeqRef.current === seq) {
            saveInFlightRef.current = false;
            pendingWorkspaceRef.current = null;
            setSaveState('saved');
          }
        })
        .catch((err) => {
          if (saveSeqRef.current === seq) {
            saveInFlightRef.current = false;
            pendingWorkspaceRef.current = wsToSave;
            setSaveState('error');
            showToast(`保存工作区失败: ${String(err)}`);
          }
        });
    },
    [showToast],
  );

  const retrySave = useCallback(() => {
    const pending = pendingWorkspaceRef.current;
    if (!pending) return;
    if (saveTimerRef.current !== null) {
      window.clearTimeout(saveTimerRef.current);
      saveTimerRef.current = null;
    }
    const seq = ++saveSeqRef.current;
    persistWorkspace(pending, seq);
  }, [persistWorkspace]);

  const updateWorkspace = useCallback(
    (updater: (ws: WorkspaceState) => WorkspaceState) => {
      const prev = workspaceRef.current;
      if (!prev) return;
      const next = updater(prev);
      workspaceRef.current = next;
      setWorkspace(next);
      const seq = ++saveSeqRef.current;
      pendingWorkspaceRef.current = next;
      setSaveState('saving');
      if (saveTimerRef.current !== null) window.clearTimeout(saveTimerRef.current);
      saveTimerRef.current = window.setTimeout(() => {
        saveTimerRef.current = null;
        const toSave = pendingWorkspaceRef.current ?? next;
        persistWorkspace(toSave, seq);
      }, 420);
    },
    [persistWorkspace],
  );

  const handleUpdateLatestRun = useCallback((flowId: string, snap: FlowRunSnapshot) => {
    setLatestRuns((prev) => {
      const cur = prev[flowId];
      if (cur && flowRunSnapshotSignature(cur) === flowRunSnapshotSignature(snap)) {
        return prev;
      }
      return { ...prev, [flowId]: snap };
    });
  }, []);

  const handleUpdateActiveProject = useCallback(
    (updater: (p: TestProject) => TestProject) => {
      updateWorkspace((ws) => updateActiveProject(ws, updater));
    },
    [updateWorkspace],
  );

  const handleReplaceWorkspace = useCallback(
    (nextWs: WorkspaceState) => {
      updateWorkspace(() => nextWs);
    },
    [updateWorkspace],
  );

  const handleOpenWebhookModal = useCallback(() => setWebhookModalOpen(true), []);
  const handleOpenDbModal = useCallback(() => setDbModalOpen(true), []);
  const handleOpenScheduleModal = useCallback(() => setScheduleModalOpen(true), []);

  const refreshServers = async () => {
    try {
      const res = await orbitCall<{ servers: OrbitServer[] }>('servers.refresh');
      setServers(res.servers || []);
      showToast(`已刷新 ${res.servers?.length ?? 0} 台 Hostwren SSH 服务器`);
    } catch (err) {
      showToast(`刷新服务器失败: ${String(err)}`);
    }
  };

  const handleAddToFlow = (req: ApiRequestSpec) => {
    updateWorkspace((ws) =>
      updateActiveProject(ws, (proj) => {
        let targetFlow =
          proj.flows.find((f) => f.id === proj.activeFlowId) || proj.flows[0] || null;
        let flows = proj.flows;
        if (!targetFlow) {
          targetFlow = createBlankFlow('新建功能编排');
          flows = [...proj.flows, targetFlow];
        }
        const usedKeys = new Set(targetFlow.nodes.map((n) => n.key));
        let idx = targetFlow.nodes.length + 1;
        while (usedKeys.has(`step_${idx}`)) idx += 1;
        const node: FlowNode = {
          id: uid('node'),
          key: `step_${idx}`,
          parentId: null,
          kind: 'api_step',
          title: req.name || '接口步骤',
          position: {
            x: 120 + (targetFlow.nodes.length % 4) * 280,
            y: 120 + Math.floor(targetFlow.nodes.length / 4) * 160,
          },
          width: 250,
          height: 108,
          refRequestId: req.id,
          request: JSON.parse(JSON.stringify(req)),
          polling: {
            enabled: false,
            intervalMs: 2000,
            maxAttempts: 20,
            maxDurationMs: 120000,
            untilAssertions: [],
            failFastAssertions: [],
          },
        };
        const nextNodes = targetFlow.nodes.concat(node);
        const relayouted = targetFlow.nodes
          .filter((n) => n.kind === 'parallel_group')
          .reduce((acc, g) => relayoutGroup(acc, g.id), nextNodes);
        return {
          ...proj,
          activeFlowId: targetFlow.id,
          flows: flows.map((f) =>
            f.id === targetFlow!.id ? { ...f, nodes: relayouted } : f,
          ),
        };
      }),
    );
    setModuleTab('flow');
    showToast(`已将「${req.name}」加入当前项目功能编排画布`);
  };

  if (loadError) {
    return (
      <div className="empty-state">
        <div style={{ color: 'var(--orbit-danger)', fontWeight: 600 }}>测试引擎启动失败</div>
        <div>{loadError}</div>
      </div>
    );
  }

  if (!workspace) {
    return <div className="empty-state">正在连接 Hostwren 测试引擎…</div>;
  }

  const activeProject = getActiveProject(workspace);
  if (!activeProject) {
    return <div className="empty-state">未找到可用项目</div>;
  }

  const activeEnv =
    activeProject.environments.find((e) => e.id === activeProject.activeEnvironmentId) ||
    activeProject.environments[0];

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="topbar-left">
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 4, flexShrink: 0, minWidth: 0 }}>
            <select
              className="field-select"
              style={{ maxWidth: 168, fontWeight: 600 }}
              value={activeProject.id}
              onChange={(e) =>
                updateWorkspace((ws) => ({
                  ...ws,
                  activeProjectId: e.target.value,
                }))
              }
              title="切换测试项目（接口、环境、编排与项目脚本完全隔离）"
            >
              {workspace.projects.map((p) => (
                <option key={p.id} value={p.id}>
                  项目：{p.name}
                </option>
              ))}
            </select>
            <button
              type="button"
              className="btn btn-xs"
              onClick={() => setProjectModalOpen(true)}
              title="新建 / 管理项目"
            >
              <FolderKanban size={12} />
            </button>
          </div>

          <div className="segmented">
            <button
              type="button"
              className={`seg-btn ${moduleTab === 'api' ? 'active' : ''}`}
              onClick={() => setModuleTab('api')}
            >
              <Send size={13} /> API 请求
            </button>
            <button
              type="button"
              className={`seg-btn ${moduleTab === 'flow' ? 'active' : ''}`}
              onClick={() => setModuleTab('flow')}
            >
              <GitBranch size={13} /> 功能编排
            </button>
            <button
              type="button"
              className={`seg-btn ${moduleTab === 'js' ? 'active' : ''}`}
              onClick={() => setModuleTab('js')}
            >
              <Code2 size={13} /> JS 脚本库
            </button>
          </div>

          {saveState === 'error' ? (
            <button
              type="button"
              className="pill danger"
              style={{ fontSize: 10.5, cursor: 'pointer' }}
              onClick={retrySave}
              title="保存失败，点击重试保存未落盘的修改"
            >
              保存失败 · 点击重试
            </button>
          ) : (
            <span className="pill" style={{ fontSize: 10.5 }}>
              {saveState === 'saving' ? '保存中…' : '已保存'}
            </span>
          )}
        </div>

        <div className="topbar-right">
          <select
            className="field-select"
            style={{ maxWidth: 210, minWidth: 120 }}
            value={activeProject.activeEnvironmentId ?? ''}
            onChange={(e) =>
              updateWorkspace((ws) =>
                updateActiveProject(ws, (proj) => ({
                  ...proj,
                  activeEnvironmentId: e.target.value || null,
                })),
              )
            }
          >
            {activeProject.environments.length === 0 ? (
              <option value="">环境：未配置</option>
            ) : (
              activeProject.environments.map((env) => (
                <option key={env.id} value={env.id}>
                  环境：{env.name} ({env.variables.filter((v) => v.enabled).length})
                </option>
              ))
            )}
          </select>
          <button
            type="button"
            className="btn btn-xs"
            onClick={() => setDbModalOpen(true)}
            title="管理 MySQL / PostgreSQL / SQLite 数据库连接（支持 SSH 隧道）"
          >
            <Database size={12} /> 数据库{(activeProject.dbConnections?.length ?? 0) > 0 ? ` (${activeProject.dbConnections!.length})` : ''}
          </button>
          <button
            type="button"
            className="btn btn-xs"
            onClick={() => setScheduleModalOpen(true)}
            title="配置无人值守定时巡检 (Cron) 与 CLI / CI 无头触发"
          >
            <Clock size={12} /> 定时 & CLI{(activeProject.schedules?.length ?? 0) > 0 ? ` (${activeProject.schedules!.length})` : ''}
          </button>
          <button
            type="button"
            className="btn btn-xs"
            onClick={() => setWebhookModalOpen(true)}
            title="配置钉钉 / 飞书 / 自定义 Webhook 通知渠道"
          >
            <Bell size={12} /> 通知渠道{(workspace.webhookChannels?.length ?? 0) > 0 ? ` (${workspace.webhookChannels!.length})` : ''}
          </button>
          <button
            type="button"
            className="btn btn-xs"
            onClick={() => setEnvModalOpen(true)}
          >
            <Sliders size={12} /> 变量与密钥
          </button>
          <button
            type="button"
            className="btn btn-xs"
            onClick={refreshServers}
            title="刷新 Hostwren SSH 服务器列表"
          >
            <RefreshCw size={12} /> {servers.length} 台主机
          </button>
        </div>
      </header>

      {moduleTab === 'api' && (
        <ApiWorkbench
          project={activeProject}
          globalScripts={workspace.globalScripts}
          servers={servers}
          sidebarWidth={sidebarWidth}
          onSidebarWidthChange={handleSidebarWidthChange}
          sidebarCollapsed={sidebarCollapsed}
          onSidebarCollapsedChange={handleSidebarCollapsedChange}
          onUpdateProject={handleUpdateActiveProject}
          onReplaceWorkspace={handleReplaceWorkspace}
          onAddToFlow={handleAddToFlow}
          onToast={showToast}
        />
      )}

      {moduleTab === 'flow' && (
        <FlowCanvasWorkbench
          workspace={workspace}
          project={activeProject}
          globalScripts={workspace.globalScripts}
          servers={servers}
          sidebarWidth={sidebarWidth}
          onSidebarWidthChange={handleSidebarWidthChange}
          sidebarCollapsed={sidebarCollapsed}
          onSidebarCollapsedChange={handleSidebarCollapsedChange}
          latestRuns={latestRuns}
          onUpdateLatestRun={handleUpdateLatestRun}
          onMergeLatestRuns={handleMergeLatestRuns}
          onUpdateProject={handleUpdateActiveProject}
          onOpenWebhookModal={handleOpenWebhookModal}
          onOpenDbModal={handleOpenDbModal}
          onOpenScheduleModal={handleOpenScheduleModal}
          onToast={showToast}
        />
      )}

      {moduleTab === 'js' && (
        <JsLibraryWorkbench
          project={activeProject}
          globalScripts={workspace.globalScripts}
          sidebarWidth={sidebarWidth}
          onSidebarWidthChange={handleSidebarWidthChange}
          sidebarCollapsed={sidebarCollapsed}
          onSidebarCollapsedChange={handleSidebarCollapsedChange}
          onUpdateProjectScripts={(scripts) =>
            updateWorkspace((ws) => updateActiveProject(ws, (proj) => ({ ...proj, scripts })))
          }
          onUpdateGlobalScripts={(globalScripts) =>
            updateWorkspace((ws) => ({ ...ws, globalScripts }))
          }
          onToast={showToast}
        />
      )}

      {envModalOpen && (
        <EnvSecretsModal
          environments={activeProject.environments}
          activeEnvironmentId={activeEnv?.id ?? null}
          onChange={(environments, activeEnvironmentId) =>
            updateWorkspace((ws) =>
              updateActiveProject(ws, (proj) => ({
                ...proj,
                environments,
                activeEnvironmentId,
              })),
            )
          }
          onClose={() => setEnvModalOpen(false)}
          onToast={showToast}
        />
      )}

      {projectModalOpen && (
        <ProjectModal
          projects={workspace.projects}
          activeProjectId={activeProject.id}
          onChange={(projects, activeProjectId) =>
            updateWorkspace((ws) => ({ ...ws, projects, activeProjectId }))
          }
          onClose={() => setProjectModalOpen(false)}
          onToast={showToast}
        />
      )}

      {webhookModalOpen && (
        <WebhookChannelsModal
          channels={workspace.webhookChannels ?? []}
          servers={servers}
          projectId={activeProject.id}
          variableOptions={[
            ...buildBuiltinVariableOptions(),
            ...buildEnvVariableOptions(activeEnv),
            ...buildJsVariableOptions(activeProject.scripts, workspace.globalScripts),
          ]}
          onChange={(webhookChannels) =>
            updateWorkspace((ws) => ({ ...ws, webhookChannels }))
          }
          onClose={() => setWebhookModalOpen(false)}
          onToast={showToast}
        />
      )}

      {dbModalOpen && (
        <DbConnectionsModal
          project={activeProject}
          servers={servers}
          onUpdateProject={(updater) =>
            updateWorkspace((ws) => updateActiveProject(ws, updater))
          }
          onClose={() => setDbModalOpen(false)}
          onToast={showToast}
        />
      )}

      {scheduleModalOpen && (
        <ScheduleCliModal
          project={activeProject}
          activeFlow={
            activeProject.flows.find((f) => f.id === activeProject.activeFlowId) ||
            activeProject.flows[0] ||
            null
          }
          onUpdateProject={(updater) =>
            updateWorkspace((ws) => updateActiveProject(ws, updater))
          }
          onRunFlowNow={async (flowId, envId) => {
            try {
              await orbitCall('workspace.save', { workspace });
              const res = await orbitCall<{ runId: string; snapshot: FlowRunSnapshot }>('flow.start', {
                projectId: activeProject.id,
                flowId,
                environmentId: envId ?? null,
                mode: 'full',
              });
              setLatestRuns((prev) => ({ ...prev, [flowId]: res.snapshot }));
              updateWorkspace((ws) =>
                updateActiveProject(ws, (proj) => ({ ...proj, activeFlowId: flowId })),
              );
              setModuleTab('flow');
              setScheduleModalOpen(false);
              showToast('已立即启动定时编排');
            } catch (err) {
              showToast(`启动编排失败: ${String(err)}`);
            }
          }}
          onClose={() => setScheduleModalOpen(false)}
          onToast={showToast}
        />
      )}

      {toast && <div className="toast-bar">{toast}</div>}
    </div>
  );
}
