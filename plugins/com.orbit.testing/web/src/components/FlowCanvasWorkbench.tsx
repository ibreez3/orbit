import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import {
  Background,
  BackgroundVariant,
  Controls,
  Handle,
  MiniMap,
  Position,
  ReactFlow,
  ReactFlowProvider,
  applyNodeChanges,
  useReactFlow,
  type Connection,
  type Edge,
  type Node,
  type NodeChange,
  type NodeProps,
} from '@xyflow/react';
import '@xyflow/react/dist/style.css';
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  Bell,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronsDownUp,
  ChevronsUpDown,
  Clock,
  Copy,
  Database,
  Download,
  ExternalLink,
  FolderInput,
  FolderOutput,
  FolderPlus,
  History,
  Layers,
  Maximize2,
  Play,
  Plus,
  RefreshCw,
  RotateCw,
  Sliders,
  SkipForward,
  Square,
  Terminal,
  Trash2,
  Workflow,
  X,
} from 'lucide-react';
import { copyText, orbitCall } from '../bridge';
import {
  buildApiFolderTree,
  buildFlowFolderTree,
  collectProjectFlowFolders,
  createBlankFlow,
  createBlankRequest,
  emptyFlowNotifyPolicy,
  emptyForEach,
  emptyNotifyConfig,
  emptyPolling,
  expandFolderPrefixes,
  methodColor,
  normalizeFolderPath,
  parentFolderPath,
  uid,
  type ApiFolderNode,
  type ApiRequestSpec,
  type DbNodeConfig,
  type DelayNodeConfig,
  type FlowEdge,
  type FlowFolderNode,
  type FlowNode,
  type FlowRunSnapshot,
  type ForEachPolicy,
  type FunctionalFlow,
  type JsScriptSpec,
  type NodeRunState,
  type NotifyNodeConfig,
  type OrbitServer,
  type SentRequestSnapshot,
  type SshNodeConfig,
  type SubFlowNodeConfig,
  type TestProject,
  type WebhookChannel,
  type WebhookProvider,
  type WorkspaceState,
} from '../types';
import {
  buildBuiltinVariableOptions,
  buildEnvVariableOptions,
  buildForEachItemVariableOptions,
  buildJsVariableOptions,
  buildNotifyRuntimeVariableOptions,
  buildUpstreamNodeVariableOptions,
  extractAutoFieldsFromBody,
} from '../variableOptions';
import { ApiDirectoryTree } from './ApiDirectoryTree';
import { AssertionsEditor, ExtractorsEditor } from './AssertionsEditor';
import { ContextMenu, type ContextMenuEntry } from './ContextMenu';
import { FlowDirectoryTree } from './FlowDirectoryTree';
import { InspectorSection } from './InspectorSection';
import { KvEditor } from './KvEditor';
import { ResizableSidebar } from './ResizableSidebar';
import { RunHistoryReportModal } from './RunHistoryReportModal';
import { SentRequestPanel } from './SentRequestPanel';
import {
  CHILD_H,
  CHILD_W,
  GROUP_HEADER_H,
  GROUP_PAD_X,
  extractCommittedNodeChanges,
  layoutParallelGroups,
  reconcileRfNodes,
  type ApiNodeData,
  type AuxNodeData,
  type GroupNodeData,
  type NotifyNodeData,
  type RfNodeCallbacks,
} from '../flowCanvasNodes';
import { VariableInput } from './VariableInput';
import { FlowNotifyPolicyModal, webhookProviderLabel } from './WebhookChannelsModal';

type FlowSidebarPaneKey = 'flows' | 'nodes' | 'apis';

const FLOW_SIDEBAR_PANES_STORAGE_KEY = 'hostwren.testing.flowSidebarPanes';
const DEFAULT_FLOW_SIDEBAR_PANES: Record<FlowSidebarPaneKey, boolean> = {
  flows: true,
  nodes: false,
  apis: true,
};
const INSPECTOR_SECTIONS_STORAGE_KEY = 'hostwren.testing.inspectorSections.v1';
const DEFAULT_INSPECTOR_SECTIONS: Record<string, boolean> = {
  'api.basic': true,
  'api.vars': false,
  'api.params': true,
  'api.assert': true,
  'api.advanced': false,
  'api.result': true,
  'notify.channel': true,
  'notify.template': true,
  'notify.result': true,
  'ssh.basic': true,
  'ssh.assert': false,
  'ssh.result': true,
  'db.basic': true,
  'db.assert': true,
  'db.result': true,
  'subflow.basic': true,
  'subflow.result': true,
  'group.basic': true,
  'delay.basic': true,
  'delay.result': true,
  'ctx.notifications': true,
  'ctx.env': true,
  'ctx.nodes': true,
  'ctx.js': false,
};
const FIT_VIEW_OPTIONS = { padding: 0.2 };
const MINIMAP_STYLE = {
  background: 'var(--orbit-surface)',
  border: '1px solid var(--orbit-border)',
};
const EMPTY_WEBHOOK_CHANNELS: WebhookChannel[] = [];

interface Props {
  workspace: WorkspaceState;
  project: TestProject;
  globalScripts: JsScriptSpec[];
  servers: OrbitServer[];
  sidebarWidth: number;
  onSidebarWidthChange: (width: number) => void;
  sidebarCollapsed: boolean;
  onSidebarCollapsedChange: (collapsed: boolean) => void;
  latestRuns: Record<string, FlowRunSnapshot>;
  onUpdateLatestRun: (flowId: string, snap: FlowRunSnapshot) => void;
  onMergeLatestRuns: (incoming: Record<string, FlowRunSnapshot>) => void;
  onUpdateProject: (updater: (p: TestProject) => TestProject) => void;
  onOpenWebhookModal: () => void;
  onOpenDbModal: () => void;
  onOpenScheduleModal: () => void;
  onToast: (msg: string) => void;
}

const DRAG_MIME = 'application/x-hostwren-req';
const DRAG_TEXT_PREFIX = 'hostwren-req:';

function uniqueNodeKey(nodes: FlowNode[], prefix = 'step'): string {
  const used = new Set(nodes.map((n) => n.key));
  let idx = nodes.length + 1;
  while (used.has(`${prefix}_${idx}`)) idx += 1;
  return `${prefix}_${idx}`;
}

function computeUpstreamNodes(flow: FunctionalFlow, nodeId: string): FlowNode[] {
  const target = flow.nodes.find((n) => n.id === nodeId);
  if (!target) return [];
  const startTopId = target.parentId || target.id;
  const visited = new Set<string>();
  const queue: string[] = [];
  for (const e of flow.edges) {
    if (e.target === startTopId) queue.push(e.source);
  }
  const result: FlowNode[] = [];
  while (queue.length > 0) {
    const curId = queue.shift()!;
    if (visited.has(curId)) continue;
    visited.add(curId);
    const cur = flow.nodes.find((n) => n.id === curId);
    if (cur) {
      if (cur.kind === 'parallel_group') {
        result.push(...flow.nodes.filter((c) => c.parentId === cur.id));
      } else {
        result.push(cur);
      }
    }
    for (const e of flow.edges) {
      if (e.target === curId) queue.push(e.source);
    }
  }
  return result;
}

function statusBadge(runState?: NodeRunState) {
  if (!runState || runState.status === 'pending') {
    return <span className="pill" style={{ flexShrink: 0 }}>待运行</span>;
  }
  if (runState.status === 'running') {
    return (
      <span className="pill accent" style={{ flexShrink: 0 }}>
        {runState.maxAttempts > 1 ? `运行中 ${runState.attempt}/${runState.maxAttempts}` : '运行中'}
      </span>
    );
  }
  if (runState.status === 'polling') {
    return (
      <span className="pill warning" style={{ flexShrink: 0 }}>
        轮询 #{runState.attempt}/{runState.maxAttempts}
      </span>
    );
  }
  if (runState.status === 'passed') {
    return (
      <span className="pill success" style={{ flexShrink: 0 }}>
        {runState.httpStatus ? `${runState.httpStatus} · ` : ''}
        {runState.durationMs}ms
      </span>
    );
  }
  if (runState.status === 'failed') {
    return (
      <span className="pill danger" style={{ flexShrink: 0 }}>
        失败{runState.httpStatus ? ` (${runState.httpStatus})` : ''}
      </span>
    );
  }
  return <span className="pill" style={{ flexShrink: 0 }}>已跳过</span>;
}

function ParallelGroupNodeView({ data, selected }: NodeProps<Node<GroupNodeData>>) {
  const status = data.runState?.status || 'pending';
  return (
    <div
      className={`rf-group-node status-${status} ${selected ? 'selected' : ''} ${data.isDropTarget ? 'drop-target' : ''}`}
    >
      <div className="rf-group-header">
        <div style={{ display: 'flex', alignItems: 'center', gap: 6, minWidth: 0 }}>
          <Layers size={13} color="var(--orbit-accent)" />
          <span style={{ fontWeight: 600, fontSize: 12, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
            {data.flowNode.title}
          </span>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 3, flexShrink: 0 }}>
          <span className="pill" style={{ fontSize: 10 }}>
            {data.passedCount}/{data.childCount}
          </span>
          <button
            type="button"
            className="btn btn-ghost btn-xs nodrag"
            title="从项目 API 库批量导入接口到此并行组"
            onClick={(e) => {
              e.stopPropagation();
              data.onOpenImport(data.flowNode.id);
            }}
          >
            <Download size={11} />
          </button>
          <button
            type="button"
            className="btn btn-ghost btn-xs nodrag"
            title="添加空白接口步骤"
            onClick={(e) => {
              e.stopPropagation();
              data.onAddChild(data.flowNode.id);
            }}
          >
            <Plus size={12} />
          </button>
          <button
            type="button"
            className="btn btn-ghost btn-xs nodrag"
            title="单跑此并行组"
            onClick={(e) => {
              e.stopPropagation();
              data.onRunSingle(data.flowNode.id);
            }}
          >
            <Play size={11} />
          </button>
        </div>
      </div>
      <div style={{ padding: '4px 11px', fontSize: 10.5, color: 'var(--orbit-subtext)', display: 'flex', gap: 8, lineHeight: '16px' }}>
        <span>并发 {data.flowNode.maxConcurrency ?? 5}</span>
        <span>{data.flowNode.failurePolicy === 'wait_all' ? '全部等待' : '失败快停'}</span>
        <span>[{data.flowNode.key}]</span>
      </div>
      {data.childCount === 0 && (
        <div className="rf-group-empty-hint">
          拖拽左侧 API 到此容器
          <br />
          或点击右上角「导入」批量加入
        </div>
      )}
      <Handle type="target" position={Position.Left} className="rf-handle rf-handle-in" />
      <Handle type="source" id="pass" position={Position.Right} style={{ top: '42%' }} className="rf-handle rf-handle-pass" />
      <Handle type="source" id="fail" position={Position.Right} style={{ top: '64%' }} className="rf-handle rf-handle-fail" />
    </div>
  );
}

function ApiStepNodeView({ data, selected }: NodeProps<Node<ApiNodeData>>) {
  const status = data.runState?.status || 'pending';
  const method = data.spec?.method || 'GET';
  return (
    <div className={`rf-api-node status-${status} ${selected ? 'selected' : ''}`}>
      {!data.hasParent && (
        <Handle type="target" position={Position.Left} className="rf-handle rf-handle-in" />
      )}
      <div className="rf-api-node-row" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 5, minWidth: 0 }}>
          <span className="token-chip" style={{ padding: '0 5px', fontSize: 10, maxWidth: 84, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
            {data.flowNode.key}
          </span>
          <span className="method-badge" style={{ color: methodColor(method), minWidth: 28, fontSize: 9.5 }}>
            {method}
          </span>
        </div>
        {statusBadge(data.runState)}
      </div>

      <div className="rf-api-node-title" title={data.flowNode.title}>
        {data.flowNode.title}
      </div>

      <div className="rf-api-node-url" title={data.spec?.url || '未配置 URL'}>
        {data.spec?.url || '未配置 URL'}
      </div>

      <div className="rf-api-node-row" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 4 }}>
        <div style={{ display: 'flex', gap: 4, alignItems: 'center', minWidth: 0 }}>
          {data.flowNode.forEach?.enabled && (
            <span className="pill accent" style={{ fontSize: 9.5, padding: '0 5px' }}>
              <Layers size={9} />{' '}
              {data.runState?.status === 'passed' && data.runState.attempts.length > 0
                ? `For-Each · ${data.runState.attempts.length}项`
                : `For-Each ×${data.flowNode.forEach.maxConcurrency || 4}`}
            </span>
          )}
          {data.flowNode.polling.enabled && (
            <span className="pill warning" style={{ fontSize: 9.5, padding: '0 5px' }}>
              <RotateCw size={9} /> {Math.round(data.flowNode.polling.intervalMs / 100) / 10}s/{data.flowNode.polling.maxAttempts}次
            </span>
          )}
          {(data.spec?.assertions.filter((a) => a.enabled).length ?? 0) > 0 && (
            <span className="pill" style={{ fontSize: 9.5, padding: '0 5px' }}>
              门禁 {data.spec?.assertions.filter((a) => a.enabled).length}
            </span>
          )}
        </div>
        <div style={{ display: 'flex', gap: 2, flexShrink: 0 }}>
          <button
            type="button"
            className="btn btn-ghost btn-xs nodrag"
            style={{ padding: '1px 4px' }}
            title="单跑此节点"
            onClick={(e) => {
              e.stopPropagation();
              data.onRunSingle(data.flowNode.id);
            }}
          >
            <Play size={10} />
          </button>
          {!data.hasParent && (
            <button
              type="button"
              className="btn btn-ghost btn-xs nodrag"
              style={{ padding: '1px 4px' }}
              title="从此节点续跑下游"
              onClick={(e) => {
                e.stopPropagation();
                data.onResumeFrom(data.flowNode.id);
              }}
            >
              <SkipForward size={10} />
            </button>
          )}
        </div>
      </div>

      {!data.hasParent && (
        <>
          <Handle type="source" id="pass" position={Position.Right} style={{ top: '38%' }} className="rf-handle rf-handle-pass" />
          <Handle type="source" id="fail" position={Position.Right} style={{ top: '68%' }} className="rf-handle rf-handle-fail" />
        </>
      )}
    </div>
  );
}

function WebhookNotifyNodeView({ data, selected }: NodeProps<Node<NotifyNodeData>>) {
  const status = data.runState?.status || 'pending';
  const cfg = data.flowNode.notify ?? emptyNotifyConfig();
  const provider: WebhookProvider = data.channel?.provider ?? cfg.inlineProvider;
  const targetLabel = data.channel
    ? data.channel.name
    : cfg.inlineUrl.trim() || '未配置 Webhook 地址';
  return (
    <div className={`rf-notify-node status-${status} ${selected ? 'selected' : ''}`}>
      <Handle type="target" position={Position.Left} className="rf-handle rf-handle-in" />
      <div className="rf-api-node-row" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 5, minWidth: 0 }}>
          <Bell size={12} color="#f59e0b" />
          <span className="token-chip" style={{ padding: '0 5px', fontSize: 10, maxWidth: 80, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
            {data.flowNode.key}
          </span>
          <span className={`wh-provider-tag ${provider}`}>
            {provider === 'dingtalk' ? '钉钉' : provider === 'feishu' ? '飞书' : '自定'}
          </span>
        </div>
        {statusBadge(data.runState)}
      </div>
      <div className="rf-api-node-title" title={data.flowNode.title}>
        {data.flowNode.title}
      </div>
      <div className="rf-api-node-url" title={targetLabel}>
        {webhookProviderLabel(provider)} · {targetLabel}
      </div>
      <div className="rf-api-node-row" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 4 }}>
        <span className="pill" style={{ fontSize: 9.5, padding: '0 5px' }}>
          {cfg.messageFormat === 'text' ? '纯文本' : 'Markdown'}
        </span>
        <div style={{ display: 'flex', gap: 2, flexShrink: 0 }}>
          <button
            type="button"
            className="btn btn-ghost btn-xs nodrag"
            style={{ padding: '1px 4px' }}
            title="单跑此通知节点（发测试消息）"
            onClick={(e) => {
              e.stopPropagation();
              data.onRunSingle(data.flowNode.id);
            }}
          >
            <Play size={10} />
          </button>
          <button
            type="button"
            className="btn btn-ghost btn-xs nodrag"
            style={{ padding: '1px 4px' }}
            title="从此节点续跑下游"
            onClick={(e) => {
              e.stopPropagation();
              data.onResumeFrom(data.flowNode.id);
            }}
          >
            <SkipForward size={10} />
          </button>
        </div>
      </div>
      <Handle type="source" id="pass" position={Position.Right} style={{ top: '38%' }} className="rf-handle rf-handle-pass" />
      <Handle type="source" id="fail" position={Position.Right} style={{ top: '68%' }} className="rf-handle rf-handle-fail" />
    </div>
  );
}

function AuxFlowNodeView({ data, selected }: NodeProps<Node<AuxNodeData>>) {
  const status = data.runState?.status || 'pending';
  const kind = data.flowNode.kind;
  const Icon =
    kind === 'delay'
      ? Clock
      : kind === 'sub_flow'
        ? Workflow
        : kind === 'ssh_exec'
          ? Terminal
          : Database;
  const accent =
    kind === 'delay'
      ? '#94a3b8'
      : kind === 'sub_flow'
        ? '#a855f7'
        : kind === 'ssh_exec'
          ? '#06b6d4'
          : '#10b981';
  return (
    <div className={`rf-aux-node kind-${kind} status-${status} ${selected ? 'selected' : ''}`}>
      <Handle type="target" position={Position.Left} className="rf-handle rf-handle-in" />
      <div className="rf-api-node-row" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 5, minWidth: 0 }}>
          <Icon size={12} color={accent} />
          <span className="token-chip" style={{ padding: '0 5px', fontSize: 10, maxWidth: 80, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
            {data.flowNode.key}
          </span>
          <span className="pill" style={{ fontSize: 9.5, padding: '0 5px', color: accent }}>
            {data.badge}
          </span>
        </div>
        {statusBadge(data.runState)}
      </div>
      <div className="rf-api-node-title" title={data.flowNode.title}>
        {data.flowNode.title}
      </div>
      <div className="rf-api-node-url" title={data.subtitle}>
        {data.subtitle}
      </div>
      <div className="rf-api-node-row" style={{ display: 'flex', alignItems: 'center', justifyContent: 'flex-end', gap: 2 }}>
        <button
          type="button"
          className="btn btn-ghost btn-xs nodrag"
          style={{ padding: '1px 4px' }}
          title="单跑此节点"
          onClick={(e) => {
            e.stopPropagation();
            data.onRunSingle(data.flowNode.id);
          }}
        >
          <Play size={10} />
        </button>
        <button
          type="button"
          className="btn btn-ghost btn-xs nodrag"
          style={{ padding: '1px 4px' }}
          title="从此节点续跑下游"
          onClick={(e) => {
            e.stopPropagation();
            data.onResumeFrom(data.flowNode.id);
          }}
        >
          <SkipForward size={10} />
        </button>
      </div>
      <Handle type="source" id="pass" position={Position.Right} style={{ top: '38%' }} className="rf-handle rf-handle-pass" />
      <Handle type="source" id="fail" position={Position.Right} style={{ top: '68%' }} className="rf-handle rf-handle-fail" />
    </div>
  );
}

const NODE_TYPES = {
  parallel_group: ParallelGroupNodeView,
  api_step: ApiStepNodeView,
  webhook_notify: WebhookNotifyNodeView,
  delay: AuxFlowNodeView,
  sub_flow: AuxFlowNodeView,
  ssh_exec: AuxFlowNodeView,
  db_query: AuxFlowNodeView,
};

function findGroupAtPoint(nodes: FlowNode[], pt: { x: number; y: number }): FlowNode | null {
  for (let i = nodes.length - 1; i >= 0; i -= 1) {
    const n = nodes[i];
    if (n.kind !== 'parallel_group') continue;
    const w = n.width ?? 276;
    const h = n.height ?? 188;
    if (pt.x >= n.position.x && pt.x <= n.position.x + w && pt.y >= n.position.y && pt.y <= n.position.y + h) {
      return n;
    }
  }
  return null;
}

function extractDraggedReqId(dt: DataTransfer): string | null {
  const custom = dt.getData(DRAG_MIME);
  if (custom) return custom;
  const plain = dt.getData('text/plain');
  if (plain && plain.startsWith(DRAG_TEXT_PREFIX)) {
    return plain.slice(DRAG_TEXT_PREFIX.length);
  }
  return null;
}

function flattenFolderOptions(
  nodes: ApiFolderNode[],
  rootRequests: ApiRequestSpec[],
): { label: string; requests: ApiRequestSpec[] }[] {
  const groups: { label: string; requests: ApiRequestSpec[] }[] = [];
  const walk = (node: ApiFolderNode) => {
    if (node.requests.length > 0) {
      groups.push({ label: node.path, requests: node.requests });
    }
    for (const child of node.children) walk(child);
  };
  for (const node of nodes) walk(node);
  if (rootRequests.length > 0) {
    groups.push({ label: '根目录（未分类）', requests: rootRequests });
  }
  return groups;
}

function flattenFlowFolderOptions(
  nodes: FlowFolderNode[],
  rootFlows: FunctionalFlow[],
): { label: string; flows: FunctionalFlow[] }[] {
  const groups: { label: string; flows: FunctionalFlow[] }[] = [];
  const walk = (node: FlowFolderNode) => {
    if (node.flows.length > 0) {
      groups.push({ label: node.path, flows: node.flows });
    }
    for (const child of node.children) walk(child);
  };
  for (const node of nodes) walk(node);
  if (rootFlows.length > 0) {
    groups.push({ label: '根目录（未分类）', flows: rootFlows });
  }
  return groups;
}

function canonicalizeJson(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(canonicalizeJson);
  if (value && typeof value === 'object') {
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value as Record<string, unknown>).sort(([a], [b]) => a.localeCompare(b))) {
      out[k] = canonicalizeJson(v);
    }
    return out;
  }
  return value;
}

function FlowCanvasInner({
  workspace,
  project,
  globalScripts,
  servers,
  sidebarWidth,
  onSidebarWidthChange,
  sidebarCollapsed,
  onSidebarCollapsedChange,
  latestRuns,
  onUpdateLatestRun,
  onMergeLatestRuns,
  onUpdateProject,
  onOpenWebhookModal,
  onOpenDbModal,
  onOpenScheduleModal,
  onToast,
}: Props) {
  const { screenToFlowPosition, fitView } = useReactFlow();
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  const [inspectorTab, setInspectorTab] = useState<'node' | 'context'>('node');
  const [inspectorCollapsed, setInspectorCollapsed] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem('hostwren.testing.inspectorCollapsed') === '1';
    } catch {
      return false;
    }
  });
  const [inspectorWidth, setInspectorWidth] = useState<number>(() => {
    try {
      const raw = Number(window.localStorage.getItem('hostwren.testing.inspectorWidth'));
      if (Number.isFinite(raw) && raw >= 280) {
        return Math.min(560, Math.max(280, Math.round(raw)));
      }
    } catch {
      void 0;
    }
    return 364;
  });
  const [inspectorDragging, setInspectorDragging] = useState(false);
  const [viewportWidth, setViewportWidth] = useState<number>(() => window.innerWidth);
  const [showCustomExtractors, setShowCustomExtractors] = useState(false);
  const [showStepHooks, setShowStepHooks] = useState(false);
  const [notifyPolicyModalOpen, setNotifyPolicyModalOpen] = useState(false);
  const [historyModalOpen, setHistoryModalOpen] = useState(false);
  const [curlPreviewSnap, setCurlPreviewSnap] = useState<SentRequestSnapshot | null>(null);
  const [curlPreviewOpen, setCurlPreviewOpen] = useState(false);
  const [curlPreviewLoading, setCurlPreviewLoading] = useState(false);
  const [expandedAttemptPanels, setExpandedAttemptPanels] = useState<Record<string, 'none' | 'req' | 'resp'>>({});
  const [expandedRespHeaders, setExpandedRespHeaders] = useState<Record<string, boolean>>({});
  const [cancellingRunId, setCancellingRunId] = useState<string | null>(null);
  const [flowSearch, setFlowSearch] = useState('');
  const [createFlowFolderSignal, setCreateFlowFolderSignal] = useState(0);
  const [apiSearch, setApiSearch] = useState('');
  const [inspectorSections, setInspectorSections] = useState<Record<string, boolean>>(() => {
    try {
      const raw = window.localStorage.getItem(INSPECTOR_SECTIONS_STORAGE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as Record<string, unknown>;
        const next: Record<string, boolean> = { ...DEFAULT_INSPECTOR_SECTIONS };
        for (const [k, v] of Object.entries(parsed)) {
          if (typeof v === 'boolean') next[k] = v;
        }
        return next;
      }
    } catch {
      void 0;
    }
    return DEFAULT_INSPECTOR_SECTIONS;
  });
  const isSectionOpen = useCallback(
    (key: string) => inspectorSections[key] ?? DEFAULT_INSPECTOR_SECTIONS[key] ?? true,
    [inspectorSections],
  );
  const toggleInspectorSection = useCallback((key: string) => {
    setInspectorSections((prev) => {
      const cur = prev[key] ?? DEFAULT_INSPECTOR_SECTIONS[key] ?? true;
      const next = { ...prev, [key]: !cur };
      try {
        window.localStorage.setItem(INSPECTOR_SECTIONS_STORAGE_KEY, JSON.stringify(next));
      } catch {
        void 0;
      }
      return next;
    });
  }, []);
  const setInspectorSectionsOpen = useCallback((keys: string[], open: boolean) => {
    setInspectorSections((prev) => {
      const next = { ...prev };
      for (const k of keys) next[k] = open;
      try {
        window.localStorage.setItem(INSPECTOR_SECTIONS_STORAGE_KEY, JSON.stringify(next));
      } catch {
        void 0;
      }
      return next;
    });
  }, []);
  const [sidebarPanes, setSidebarPanes] = useState<Record<FlowSidebarPaneKey, boolean>>(() => {
    try {
      const raw = window.localStorage.getItem(FLOW_SIDEBAR_PANES_STORAGE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as Partial<Record<FlowSidebarPaneKey, unknown>>;
        return {
          flows: typeof parsed.flows === 'boolean' ? parsed.flows : DEFAULT_FLOW_SIDEBAR_PANES.flows,
          nodes: typeof parsed.nodes === 'boolean' ? parsed.nodes : DEFAULT_FLOW_SIDEBAR_PANES.nodes,
          apis: typeof parsed.apis === 'boolean' ? parsed.apis : DEFAULT_FLOW_SIDEBAR_PANES.apis,
        };
      }
    } catch {
      void 0;
    }
    return DEFAULT_FLOW_SIDEBAR_PANES;
  });
  const toggleSidebarPane = useCallback((key: FlowSidebarPaneKey) => {
    setSidebarPanes((prev) => {
      const next = { ...prev, [key]: !prev[key] };
      try {
        window.localStorage.setItem(FLOW_SIDEBAR_PANES_STORAGE_KEY, JSON.stringify(next));
      } catch {
        void 0;
      }
      return next;
    });
  }, []);
  const expandSidebarPane = useCallback((key: FlowSidebarPaneKey) => {
    setSidebarPanes((prev) => {
      if (prev[key]) return prev;
      const next = { ...prev, [key]: true };
      try {
        window.localStorage.setItem(FLOW_SIDEBAR_PANES_STORAGE_KEY, JSON.stringify(next));
      } catch {
        void 0;
      }
      return next;
    });
  }, []);
  const [dropTargetGroupId, setDropTargetGroupId] = useState<string | null>(null);
  const [importGroupId, setImportGroupId] = useState<string | null>(null);
  const [importSearch, setImportSearch] = useState('');
  const [importChecked, setImportChecked] = useState<string[]>([]);
  const [canvasCtxMenu, setCanvasCtxMenu] = useState<
    | { kind: 'node'; nodeId: string; x: number; y: number }
    | { kind: 'pane'; flowPos: { x: number; y: number }; x: number; y: number }
    | { kind: 'edge'; edgeId: string; x: number; y: number }
    | null
  >(null);
  const [confirmDeleteFlow, setConfirmDeleteFlow] = useState<FunctionalFlow | null>(null);
  const draggingReqIdRef = useRef<string | null>(null);
  const inspectorDragRef = useRef<{ x: number; width: number } | null>(null);

  const updateInspectorCollapsed = useCallback((next: boolean) => {
    setInspectorCollapsed(next);
    try {
      window.localStorage.setItem('hostwren.testing.inspectorCollapsed', next ? '1' : '0');
    } catch {
      void 0;
    }
  }, []);

  const updateInspectorWidth = useCallback((next: number) => {
    const clamped = Math.min(560, Math.max(280, Math.round(next)));
    setInspectorWidth(clamped);
    try {
      window.localStorage.setItem('hostwren.testing.inspectorWidth', String(clamped));
    } catch {
      void 0;
    }
  }, []);

  useEffect(() => {
    const onResize = () => setViewportWidth(window.innerWidth);
    window.addEventListener('resize', onResize);
    return () => {
      window.removeEventListener('resize', onResize);
      document.body.style.cursor = '';
      document.body.style.userSelect = '';
    };
  }, []);

  const leftOccupied = sidebarCollapsed ? 0 : sidebarWidth;
  const effectiveInspectorWidth = Math.round(
    Math.min(
      inspectorWidth,
      Math.min(560, Math.max(280, viewportWidth - leftOccupied - 340)),
    ),
  );

  const clampInspectorWidth = (next: number) => {
    const viewportCap = Math.min(560, Math.max(280, window.innerWidth - leftOccupied - 340));
    return Math.round(Math.min(viewportCap, Math.max(280, next)));
  };

  const handleInspectorResizeDown = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    inspectorDragRef.current = { x: e.clientX, width: inspectorWidth };
    setInspectorDragging(true);
    document.body.style.cursor = 'col-resize';
    document.body.style.userSelect = 'none';
    e.currentTarget.setPointerCapture(e.pointerId);
  };

  const handleInspectorResizeMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!inspectorDragRef.current) return;
    const delta = inspectorDragRef.current.x - e.clientX;
    updateInspectorWidth(clampInspectorWidth(inspectorDragRef.current.width + delta));
  };

  const finishInspectorResize = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!inspectorDragRef.current) return;
    inspectorDragRef.current = null;
    setInspectorDragging(false);
    document.body.style.cursor = '';
    document.body.style.userSelect = '';
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
  };

  const flow =
    project.flows.find((f) => f.id === project.activeFlowId) ||
    project.flows[0] ||
    null;
  const flowId = flow?.id ?? null;
  const flowHasSubFlows = useMemo(
    () => Boolean(flow?.nodes.some((n) => n.kind === 'sub_flow')),
    [flow?.nodes],
  );
  const runSnap = flow ? latestRuns[flow.id] : undefined;
  const isRunning = runSnap?.status === 'running';
  const runningRunId = isRunning && runSnap?.runId ? runSnap.runId : null;
  const onUpdateLatestRunRef = useRef(onUpdateLatestRun);
  onUpdateLatestRunRef.current = onUpdateLatestRun;
  const onMergeLatestRunsRef = useRef(onMergeLatestRuns);
  onMergeLatestRunsRef.current = onMergeLatestRuns;
  const onToastRef = useRef(onToast);
  onToastRef.current = onToast;

  const refreshAllLatestRuns = useCallback(async () => {
    try {
      const res = await orbitCall<{ latestRuns?: Record<string, FlowRunSnapshot> }>('flow.latestRuns');
      if (res?.latestRuns) {
        onMergeLatestRunsRef.current(res.latestRuns);
      }
    } catch {
      void 0;
    }
  }, []);

  useEffect(() => {
    if (!flowId) return;
    let disposed = false;
    orbitCall<FlowRunSnapshot | null>('flow.getRun', { flowId })
      .then((snap) => {
        if (!disposed && snap) {
          onUpdateLatestRunRef.current(snap.flowId || flowId, snap);
        }
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
    };
  }, [flowId]);

  useEffect(() => {
    if (!runningRunId || cancellingRunId !== runningRunId) {
      setCancellingRunId(null);
    }
  }, [runningRunId, cancellingRunId]);

  useEffect(() => {
    if (!runningRunId || !flowId) return;
    let disposed = false;
    let timer: number | null = null;
    let consecutiveErrors = 0;
    let pollCount = 0;

    const scheduleNext = () => {
      if (disposed) return;
      timer = window.setTimeout(() => {
        void pollOnce();
      }, 350);
    };

    const pollOnce = async () => {
      if (disposed) return;
      pollCount += 1;
      let keepPolling = true;
      try {
        const snap = await orbitCall<FlowRunSnapshot>('flow.getRun', {
          runId: runningRunId,
          flowId,
        });
        consecutiveErrors = 0;
        if (!disposed && snap) {
          onUpdateLatestRunRef.current(snap.flowId || flowId, snap);
          if (snap.status !== 'running') {
            keepPolling = false;
            setCancellingRunId(null);
            if (flowHasSubFlows) {
              void refreshAllLatestRuns();
            }
            if (snap.status === 'passed') {
              onToastRef.current('功能编排执行完成：全部通过');
            } else if (snap.status === 'failed') {
              onToastRef.current('功能编排执行结束：存在失败节点');
            } else if (snap.status === 'cancelled') {
              onToastRef.current('功能编排已停止');
            }
          } else if (flowHasSubFlows && pollCount % 4 === 0) {
            void refreshAllLatestRuns();
          }
        }
      } catch {
        consecutiveErrors += 1;
        if (consecutiveErrors >= 5) {
          consecutiveErrors = 0;
          try {
            const wsRes = await orbitCall<{ latestRuns?: Record<string, FlowRunSnapshot> }>(
              'workspace.get',
            );
            const fallback = wsRes?.latestRuns?.[flowId];
            if (!disposed && fallback) {
              onUpdateLatestRunRef.current(fallback.flowId || flowId, fallback);
              if (fallback.status !== 'running') {
                keepPolling = false;
                setCancellingRunId(null);
                if (flowHasSubFlows && wsRes?.latestRuns) {
                  onMergeLatestRunsRef.current(wsRes.latestRuns);
                }
              }
            }
          } catch {
            void 0;
          }
        }
      } finally {
        if (keepPolling && !disposed) {
          scheduleNext();
        }
      }
    };

    scheduleNext();
    return () => {
      disposed = true;
      if (timer !== null) {
        window.clearTimeout(timer);
      }
    };
  }, [runningRunId, flowId, flowHasSubFlows, refreshAllLatestRuns]);

  const updateFlow = useCallback(
    (updater: (f: FunctionalFlow) => FunctionalFlow) => {
      if (!flow) return;
      onUpdateProject((proj) => ({
        ...proj,
        flows: proj.flows.map((item) => {
          if (item.id !== flow.id) return item;
          const next = updater(item);
          return { ...next, nodes: layoutParallelGroups(next.nodes) };
        }),
      }));
    },
    [flow, onUpdateProject],
  );

  const startFlowTarget = useCallback(
    async (
      targetFlow: FunctionalFlow,
      mode: 'full' | 'single' | 'resume',
      startNodeId?: string,
    ) => {
      try {
        await orbitCall('workspace.save', { workspace });
        const res = await orbitCall<{ runId: string; snapshot: FlowRunSnapshot }>('flow.start', {
          projectId: project.id,
          flowId: targetFlow.id,
          mode,
          startNodeId,
          flowOverride: targetFlow,
        });
        setCancellingRunId(null);
        onUpdateLatestRun(targetFlow.id, res.snapshot);
      } catch (err) {
        onToast(`启动编排失败: ${String(err)}`);
      }
    },
    [onToast, onUpdateLatestRun, project.id, workspace],
  );

  const startFlow = useCallback(
    async (mode: 'full' | 'single' | 'resume', startNodeId?: string) => {
      if (!flow) return;
      await startFlowTarget(flow, mode, startNodeId);
    },
    [flow, startFlowTarget],
  );

  const cancelFlow = async () => {
    if (!runningRunId || !flow) return;
    const targetRunId = runningRunId;
    setCancellingRunId(targetRunId);
    try {
      const res = await orbitCall<{ ok?: boolean; snapshot?: FlowRunSnapshot | null }>(
        'flow.cancel',
        { runId: targetRunId, flowId: flow.id },
      );
      if (res?.snapshot) {
        onUpdateLatestRun(res.snapshot.flowId || flow.id, res.snapshot);
        if (res.snapshot.status !== 'running') {
          setCancellingRunId(null);
          if (flowHasSubFlows) {
            void refreshAllLatestRuns();
          }
          if (res.snapshot.status === 'cancelled') {
            onToast('功能编排已停止');
          }
        }
      }
    } catch (err) {
      setCancellingRunId(null);
      onToast(`停止编排失败: ${String(err)}`);
    }
  };

  const addParallelGroup = (atPosition?: { x: number; y: number }) => {
    if (!flow) return;
    const id = uid('grp');
    const node: FlowNode = {
      id,
      key: uniqueNodeKey(flow.nodes, 'group'),
      parentId: null,
      kind: 'parallel_group',
      title: '并行准备组',
      position: atPosition ?? { x: 80 + flow.nodes.length * 24, y: 80 },
      width: 276,
      height: 188,
      maxConcurrency: 5,
      failurePolicy: 'fail_fast',
      polling: emptyPolling(),
    };
    updateFlow((f) => ({ ...f, nodes: [...f.nodes, node] }));
    setSelectedNodeId(id);
    setInspectorTab('node');
  };

  const addNotifyNode = (atPosition?: { x: number; y: number }) => {
    if (!flow) return;
    const id = uid('ntf');
    const firstChannel = workspace.webhookChannels?.[0] ?? null;
    const node: FlowNode = {
      id,
      key: uniqueNodeKey(flow.nodes, 'notify'),
      parentId: null,
      kind: 'webhook_notify',
      title: firstChannel ? `通知：${firstChannel.name}` : 'Webhook 通知',
      position: atPosition ?? { x: 420 + (flow.nodes.length % 3) * 40, y: 240 + (flow.nodes.length % 3) * 30 },
      width: 250,
      height: 108,
      notify: {
        ...emptyNotifyConfig(),
        channelId: firstChannel?.id ?? null,
        inlineProvider: firstChannel?.provider ?? 'dingtalk',
      },
      polling: emptyPolling(),
    };
    updateFlow((f) => ({ ...f, nodes: [...f.nodes, node] }));
    setSelectedNodeId(id);
    setInspectorTab('node');
    updateInspectorCollapsed(false);
  };

  const addDelayNode = (atPosition?: { x: number; y: number }) => {
    if (!flow) return;
    const id = uid('dly');
    const node: FlowNode = {
      id,
      key: uniqueNodeKey(flow.nodes, 'wait'),
      parentId: null,
      kind: 'delay',
      title: '延时等待',
      position: atPosition ?? { x: 380 + (flow.nodes.length % 3) * 36, y: 200 + (flow.nodes.length % 3) * 28 },
      width: 240,
      height: 100,
      delay: { delayMs: '3000' },
      polling: emptyPolling(),
    };
    updateFlow((f) => ({ ...f, nodes: [...f.nodes, node] }));
    setSelectedNodeId(id);
    setInspectorTab('node');
    updateInspectorCollapsed(false);
  };

  const addSubFlowNode = (atPosition?: { x: number; y: number }) => {
    if (!flow) return;
    const id = uid('sub');
    const other = project.flows.find((f) => f.id !== flow.id);
    const node: FlowNode = {
      id,
      key: uniqueNodeKey(flow.nodes, 'subflow'),
      parentId: null,
      kind: 'sub_flow',
      title: other ? `子流程：${other.name}` : '公共子流程',
      position: atPosition ?? { x: 380 + (flow.nodes.length % 3) * 36, y: 220 + (flow.nodes.length % 3) * 28 },
      width: 246,
      height: 104,
      subFlow: { flowId: other?.id ?? '' },
      polling: emptyPolling(),
    };
    updateFlow((f) => ({ ...f, nodes: [...f.nodes, node] }));
    setSelectedNodeId(id);
    setInspectorTab('node');
    updateInspectorCollapsed(false);
  };

  const addSshNode = (atPosition?: { x: number; y: number }) => {
    if (!flow) return;
    const id = uid('ssh');
    const firstSrv = servers[0]?.id ?? null;
    const node: FlowNode = {
      id,
      key: uniqueNodeKey(flow.nodes, 'ssh'),
      parentId: null,
      kind: 'ssh_exec',
      title: 'SSH 远程命令',
      position: atPosition ?? { x: 400 + (flow.nodes.length % 3) * 36, y: 260 + (flow.nodes.length % 3) * 28 },
      width: 250,
      height: 108,
      ssh: { serverId: firstSrv, command: 'uname -a', timeoutMs: 15000, assertions: [] },
      polling: emptyPolling(),
    };
    updateFlow((f) => ({ ...f, nodes: [...f.nodes, node] }));
    setSelectedNodeId(id);
    setInspectorTab('node');
    updateInspectorCollapsed(false);
  };

  const addDbNode = (atPosition?: { x: number; y: number }) => {
    if (!flow) return;
    const id = uid('dbq');
    const firstConn = project.dbConnections?.[0]?.id ?? null;
    const node: FlowNode = {
      id,
      key: uniqueNodeKey(flow.nodes, 'sql'),
      parentId: null,
      kind: 'db_query',
      title: '数据库查询 / 断言',
      position: atPosition ?? { x: 420 + (flow.nodes.length % 3) * 36, y: 280 + (flow.nodes.length % 3) * 28 },
      width: 250,
      height: 108,
      db: {
        connectionId: firstConn,
        sql: 'SELECT 1 AS ok',
        readOnly: true,
        timeoutMs: 15000,
        maxRows: 100,
        assertions: [],
      },
      polling: emptyPolling(),
    };
    updateFlow((f) => ({ ...f, nodes: [...f.nodes, node] }));
    setSelectedNodeId(id);
    setInspectorTab('node');
    updateInspectorCollapsed(false);
  };

  const addApiNode = useCallback(
    (
      parentId: string | null = null,
      fromReq?: ApiRequestSpec,
      atPosition?: { x: number; y: number },
    ) => {
      if (!flow) return;
      const id = uid('node');
      const spec = fromReq ? JSON.parse(JSON.stringify(fromReq)) : createBlankRequest('新接口步骤');
      const key = uniqueNodeKey(flow.nodes, 'step');
      const siblingCount = flow.nodes.filter((n) => (n.parentId || null) === parentId).length;
      const node: FlowNode = {
        id,
        key,
        parentId,
        kind: 'api_step',
        title: spec.name || key,
        position: parentId
          ? { x: GROUP_PAD_X, y: GROUP_HEADER_H }
          : atPosition ?? { x: 360 + siblingCount * 30, y: 140 + siblingCount * 40 },
        width: parentId ? CHILD_W : 250,
        height: parentId ? CHILD_H : 108,
        refRequestId: fromReq?.id ?? null,
        request: spec,
        polling: emptyPolling(),
      };
      updateFlow((f) => ({ ...f, nodes: [...f.nodes, node] }));
      setSelectedNodeId(id);
      setInspectorTab('node');
    },
    [flow, updateFlow],
  );

  const importMultipleToGroup = (groupId: string, reqIds: string[]) => {
    if (!flow || reqIds.length === 0) return;
    const reqs = reqIds
      .map((id) => project.requests.find((r) => r.id === id))
      .filter((r): r is ApiRequestSpec => Boolean(r));
    if (reqs.length === 0) return;
    updateFlow((f) => {
      const nextNodes = [...f.nodes];
      for (const req of reqs) {
        const key = uniqueNodeKey(nextNodes, 'step');
        nextNodes.push({
          id: uid('node'),
          key,
          parentId: groupId,
          kind: 'api_step',
          title: req.name || key,
          position: { x: GROUP_PAD_X, y: GROUP_HEADER_H },
          width: CHILD_W,
          height: CHILD_H,
          refRequestId: req.id,
          request: JSON.parse(JSON.stringify(req)),
          polling: emptyPolling(),
        });
      }
      return { ...f, nodes: nextNodes };
    });
    setImportGroupId(null);
    setImportChecked([]);
    setImportSearch('');
    onToast(`已导入 ${reqs.length} 个接口到并行准备组`);
  };

  const createFlowInFolder = (folderPath = '') => {
    const norm = normalizeFolderPath(folderPath);
    const next = createBlankFlow(`功能编排 ${project.flows.length + 1}`, norm);
    onUpdateProject((proj) => ({
      ...proj,
      flowFolders: norm
        ? Array.from(new Set([...collectProjectFlowFolders(proj), ...expandFolderPrefixes(norm)]))
        : proj.flowFolders ?? [],
      flows: [...proj.flows, next],
      activeFlowId: next.id,
    }));
    setSelectedNodeId(null);
  };

  const createFlow = () => createFlowInFolder('');

  const createFlowFolder = (folderPath: string) => {
    const norm = normalizeFolderPath(folderPath);
    if (!norm) return;
    onUpdateProject((proj) => ({
      ...proj,
      flowFolders: Array.from(
        new Set([...collectProjectFlowFolders(proj), ...expandFolderPrefixes(norm)]),
      ),
    }));
    onToast(`已创建编排目录：${norm}`);
  };

  const renameFlowFolder = (oldPath: string, newPath: string) => {
    const src = normalizeFolderPath(oldPath);
    const dst = normalizeFolderPath(newPath);
    if (!src || !dst || src === dst || dst.startsWith(`${src}/`)) return;
    const remap = (raw?: string) => {
      const norm = normalizeFolderPath(raw);
      if (norm === src) return dst;
      if (norm.startsWith(`${src}/`)) return `${dst}${norm.slice(src.length)}`;
      return norm;
    };
    onUpdateProject((proj) => {
      const nextFlows = proj.flows.map((f) => ({ ...f, folder: remap(f.folder) }));
      const nextFolders = Array.from(
        new Set(
          [...collectProjectFlowFolders(proj).map(remap), ...expandFolderPrefixes(dst)].flatMap(
            (item) => expandFolderPrefixes(item),
          ),
        ),
      );
      return { ...proj, flowFolders: nextFolders, flows: nextFlows };
    });
    onToast(`已重命名目录：${dst}`);
  };

  const deleteFlowFolder = (folderPath: string, deleteFlows: boolean) => {
    const src = normalizeFolderPath(folderPath);
    if (!src) return;
    const fallbackParent = parentFolderPath(src);
    const inSubtree = (raw?: string) => {
      const norm = normalizeFolderPath(raw);
      return norm === src || norm.startsWith(`${src}/`);
    };
    onUpdateProject((proj) => {
      const removedIds = new Set(
        deleteFlows ? proj.flows.filter((f) => inSubtree(f.folder)).map((f) => f.id) : [],
      );
      const nextFlows = deleteFlows
        ? proj.flows.filter((f) => !removedIds.has(f.id))
        : proj.flows.map((f) => (inSubtree(f.folder) ? { ...f, folder: fallbackParent } : f));
      const nextActive =
        deleteFlows && proj.activeFlowId && removedIds.has(proj.activeFlowId)
          ? nextFlows[0]?.id ?? null
          : proj.activeFlowId;
      const nextFolders = collectProjectFlowFolders(proj).filter((p) => !inSubtree(p));
      return {
        ...proj,
        flowFolders: nextFolders,
        flows: nextFlows,
        activeFlowId: nextActive,
      };
    });
    if (deleteFlows && flow && inSubtree(flow.folder)) {
      setSelectedNodeId(null);
    }
    onToast(deleteFlows ? `已删除目录及其编排：${src}` : `已删除目录：${src}`);
  };

  const moveFlowToFolder = (targetFlowId: string, targetFolder: string) => {
    const norm = normalizeFolderPath(targetFolder);
    onUpdateProject((proj) => ({
      ...proj,
      flowFolders: norm
        ? Array.from(new Set([...collectProjectFlowFolders(proj), ...expandFolderPrefixes(norm)]))
        : proj.flowFolders ?? [],
      flows: proj.flows.map((f) => (f.id === targetFlowId ? { ...f, folder: norm } : f)),
    }));
    onToast(`已移动编排至：${norm || '根目录（未分类）'}`);
  };

  const moveFlowFolder = (sourcePath: string, targetParentPath: string) => {
    const src = normalizeFolderPath(sourcePath);
    const parent = normalizeFolderPath(targetParentPath);
    if (!src) return;
    if (parent === src || parent.startsWith(`${src}/`)) return;
    const baseName = src.split('/').pop() || src;
    const nextPath = normalizeFolderPath(parent ? `${parent}/${baseName}` : baseName);
    if (nextPath === src) return;
    renameFlowFolder(src, nextPath);
  };

  const deleteFlow = (id: string) => {
    onUpdateProject((proj) => {
      const next = proj.flows.filter((f) => f.id !== id);
      return {
        ...proj,
        flows: next,
        activeFlowId: proj.activeFlowId === id ? next[0]?.id ?? null : proj.activeFlowId,
      };
    });
    if (flow?.id === id) setSelectedNodeId(null);
  };

  const duplicateFlow = (id: string) => {
    const src = project.flows.find((f) => f.id === id);
    if (!src) return;
    const idMap = new Map<string, string>();
    for (const n of src.nodes) {
      idMap.set(n.id, uid(n.kind === 'parallel_group' ? 'grp' : 'node'));
    }
    const clonedNodes: FlowNode[] = src.nodes.map((n) => {
      const copy: FlowNode = JSON.parse(JSON.stringify(n));
      copy.id = idMap.get(n.id) ?? uid('node');
      copy.parentId = n.parentId ? idMap.get(n.parentId) ?? null : null;
      return copy;
    });
    const clonedEdges: FlowEdge[] = src.edges.map((e) => ({
      ...e,
      id: uid('edge'),
      source: idMap.get(e.source) ?? e.source,
      target: idMap.get(e.target) ?? e.target,
    }));
    const cloned: FunctionalFlow = {
      ...JSON.parse(JSON.stringify(src)),
      id: uid('flow'),
      name: `${src.name} (副本)`,
      nodes: clonedNodes,
      edges: clonedEdges,
    };
    onUpdateProject((proj) => {
      const idx = proj.flows.findIndex((f) => f.id === id);
      const nextFlows = [...proj.flows];
      if (idx >= 0) nextFlows.splice(idx + 1, 0, cloned);
      else nextFlows.push(cloned);
      return {
        ...proj,
        flows: nextFlows,
        activeFlowId: cloned.id,
      };
    });
    setSelectedNodeId(null);
    onToast(`已克隆编排：${cloned.name}`);
  };

  const renameFlowById = (id: string, nextName: string) => {
    const trimmed = nextName.trim();
    if (!trimmed) return;
    onUpdateProject((proj) => ({
      ...proj,
      flows: proj.flows.map((f) => (f.id === id ? { ...f, name: trimmed } : f)),
    }));
    onToast(`已重命名编排：${trimmed}`);
  };

  const moveFlowOrder = (id: string, direction: -1 | 1) => {
    onUpdateProject((proj) => {
      const target = proj.flows.find((f) => f.id === id);
      if (!target) return proj;
      const folder = normalizeFolderPath(target.folder);
      const siblingIndices: number[] = [];
      proj.flows.forEach((f, idx) => {
        if (normalizeFolderPath(f.folder) === folder) siblingIndices.push(idx);
      });
      const posInSiblings = siblingIndices.findIndex((i) => proj.flows[i].id === id);
      const swapPos = posInSiblings + direction;
      if (posInSiblings < 0 || swapPos < 0 || swapPos >= siblingIndices.length) return proj;
      const nextFlows = [...proj.flows];
      const a = siblingIndices[posInSiblings];
      const b = siblingIndices[swapPos];
      [nextFlows[a], nextFlows[b]] = [nextFlows[b], nextFlows[a]];
      return { ...proj, flows: nextFlows };
    });
  };

  const duplicateCanvasNode = (nodeId: string) => {
    if (!flow) return;
    const src = flow.nodes.find((n) => n.id === nodeId);
    if (!src || src.kind === 'parallel_group') return;
    const newId = uid('node');
    const copy: FlowNode = JSON.parse(JSON.stringify(src));
    copy.id = newId;
    const prefix = src.key.replace(/_\d+$/, '') || 'step';
    copy.key = uniqueNodeKey(flow.nodes, prefix);
    copy.title = `${src.title} (副本)`;
    if (!src.parentId) {
      copy.position = { x: src.position.x + 36, y: src.position.y + 36 };
    }
    updateFlow((f) => ({ ...f, nodes: [...f.nodes, copy] }));
    setSelectedNodeId(newId);
    onToast(`已克隆节点：${copy.title}`);
  };

  const moveNodeToGroup = (nodeId: string, targetGroupId: string | null) => {
    if (!flow) return;
    const targetNode = flow.nodes.find((n) => n.id === nodeId);
    if (!targetNode || targetNode.kind !== 'api_step') return;
    updateFlow((f) => {
      const oldParent = targetNode.parentId ? f.nodes.find((n) => n.id === targetNode.parentId) : null;
      return {
        ...f,
        nodes: f.nodes.map((n) => {
          if (n.id !== nodeId) return n;
          if (targetGroupId) {
            return {
              ...n,
              parentId: targetGroupId,
              width: CHILD_W,
              height: CHILD_H,
              position: { x: GROUP_PAD_X, y: GROUP_HEADER_H },
            };
          }
          return {
            ...n,
            parentId: null,
            width: 250,
            height: 108,
            position: oldParent
              ? { x: oldParent.position.x + (oldParent.width ?? 276) + 40, y: oldParent.position.y + 20 }
              : n.position,
          };
        }),
      };
    });
    if (targetGroupId) {
      const grp = flow.nodes.find((n) => n.id === targetGroupId);
      onToast(`已移入并行组：${grp?.title || targetGroupId}`);
    } else {
      onToast('已移出并行准备组');
    }
  };

  const deleteCanvasNode = (nodeId: string) => {
    updateFlow((f) => ({
      ...f,
      nodes: f.nodes.filter((n) => n.id !== nodeId && n.parentId !== nodeId),
      edges: f.edges.filter((e) => e.source !== nodeId && e.target !== nodeId),
    }));
    if (selectedNodeId === nodeId) setSelectedNodeId(null);
  };

  const previewCurlForNode = async (nodeId: string) => {
    if (!flow) return;
    const targetNode = flow.nodes.find((n) => n.id === nodeId);
    if (!targetNode || targetNode.kind !== 'api_step') return;
    const spec =
      targetNode.request ||
      project.requests.find((r) => r.id === targetNode.refRequestId) ||
      createBlankRequest(targetNode.title);
    setSelectedNodeId(nodeId);
    setInspectorTab('node');
    updateInspectorCollapsed(false);
    setCurlPreviewLoading(true);
    try {
      const snap = await orbitCall<SentRequestSnapshot>('api.previewCurl', {
        projectId: project.id,
        flowId: flow.id,
        nodeId,
        request: spec,
      });
      setCurlPreviewSnap(snap);
      setCurlPreviewOpen(true);
    } catch (err) {
      onToast(`预览 cURL 失败: ${String(err)}`);
    } finally {
      setCurlPreviewLoading(false);
    }
  };

  const moveChildOrder = (nodeId: string, direction: -1 | 1) => {
    if (!flow) return;
    const node = flow.nodes.find((n) => n.id === nodeId);
    if (!node || !node.parentId) return;
    updateFlow((f) => {
      const indices: number[] = [];
      f.nodes.forEach((n, i) => {
        if (n.parentId === node.parentId) indices.push(i);
      });
      const posInKids = indices.findIndex((i) => f.nodes[i].id === nodeId);
      const swapPos = posInKids + direction;
      if (posInKids < 0 || swapPos < 0 || swapPos >= indices.length) return f;
      const nextNodes = [...f.nodes];
      const a = indices[posInKids];
      const b = indices[swapPos];
      [nextNodes[a], nextNodes[b]] = [nextNodes[b], nextNodes[a]];
      return { ...f, nodes: nextNodes };
    });
  };

  const webhookChannels = workspace.webhookChannels ?? EMPTY_WEBHOOK_CHANNELS;
  const nodeActionsRef = useRef({
    addApiNode,
    startFlow,
  });
  nodeActionsRef.current = { addApiNode, startFlow };

  const nodeCallbacks = useMemo<RfNodeCallbacks>(
    () => ({
      onOpenImport: (gid: string) => {
        setImportGroupId(gid);
        setImportChecked([]);
        setImportSearch('');
      },
      onAddChild: (gid: string) => nodeActionsRef.current.addApiNode(gid),
      onRunSingle: (nid: string) => {
        void nodeActionsRef.current.startFlow('single', nid);
      },
      onResumeFrom: (nid: string) => {
        void nodeActionsRef.current.startFlow('resume', nid);
      },
    }),
    [],
  );

  const [rfNodes, setRfNodes] = useState<Node[]>(() =>
    reconcileRfNodes([], {
      flow,
      projectFlows: project.flows,
      projectRequests: project.requests,
      webhookChannels,
      runSnap,
      selectedNodeId,
      dropTargetGroupId,
      callbacks: nodeCallbacks,
    }),
  );
  const rfNodesRef = useRef<Node[]>(rfNodes);

  useLayoutEffect(() => {
    setRfNodes((prev) => {
      const next = reconcileRfNodes(prev, {
        flow,
        projectFlows: project.flows,
        projectRequests: project.requests,
        webhookChannels,
        runSnap,
        selectedNodeId,
        dropTargetGroupId,
        callbacks: nodeCallbacks,
      });
      rfNodesRef.current = next;
      return next;
    });
  }, [
    dropTargetGroupId,
    flow,
    nodeCallbacks,
    project.flows,
    project.requests,
    runSnap,
    selectedNodeId,
    webhookChannels,
  ]);

  const rfEdges = useMemo<Edge[]>(() => {
    if (!flow) return [];
    return flow.edges.map((e) => {
      const st = runSnap?.edgeStates[e.id] || 'pending';
      const isFail = e.sourceHandle === 'fail';
      const stroke =
        st === 'activated'
          ? isFail
            ? 'var(--orbit-danger)'
            : 'var(--orbit-success)'
          : st === 'skipped'
            ? 'rgba(148,163,184,0.35)'
            : isFail
              ? 'rgba(243,139,168,0.55)'
              : 'var(--orbit-accent)';
      return {
        id: e.id,
        source: e.source,
        sourceHandle: e.sourceHandle,
        target: e.target,
        animated: st === 'activated' || (isRunning && st === 'pending'),
        label: isFail ? '失败分支' : undefined,
        style: { stroke, strokeWidth: st === 'activated' ? 2.5 : 1.75 },
      };
    });
  }, [flow, isRunning, runSnap]);

  const handleNodesChange = useCallback(
    (changes: NodeChange[]) => {
      if (changes.length === 0) return;
      const nextNodes = applyNodeChanges(changes, rfNodesRef.current);
      rfNodesRef.current = nextNodes;
      setRfNodes(nextNodes);

      const { positions, removals } = extractCommittedNodeChanges(changes, nextNodes);
      if (positions.size === 0 && removals.length === 0) return;

      updateFlow((f) => ({
        ...f,
        nodes: f.nodes
          .filter((n) => !removals.includes(n.id) && !removals.includes(n.parentId || ''))
          .map((n) => {
            if (n.parentId) return n;
            const pos = positions.get(n.id);
            return pos ? { ...n, position: pos } : n;
          }),
        edges:
          removals.length > 0
            ? f.edges.filter((e) => !removals.includes(e.source) && !removals.includes(e.target))
            : f.edges,
      }));
      if (removals.length > 0) {
        setSelectedNodeId((cur) => (cur && removals.includes(cur) ? null : cur));
      }
    },
    [updateFlow],
  );

  const handleConnect = useCallback(
    (conn: Connection) => {
      if (!conn.source || !conn.target || conn.source === conn.target) return;
      const edge: FlowEdge = {
        id: uid('edge'),
        source: conn.source,
        sourceHandle: conn.sourceHandle === 'fail' ? 'fail' : 'pass',
        target: conn.target,
      };
      updateFlow((f) => ({ ...f, edges: [...f.edges, edge] }));
    },
    [updateFlow],
  );

  const handleCanvasDragOver = useCallback(
    (evt: React.DragEvent<HTMLDivElement>) => {
      evt.preventDefault();
      evt.dataTransfer.dropEffect = 'copy';
      if (!flow) return;
      const pt = screenToFlowPosition({ x: evt.clientX, y: evt.clientY });
      const normalized = layoutParallelGroups(flow.nodes);
      const hitGroup = findGroupAtPoint(normalized, pt);
      setDropTargetGroupId(hitGroup?.id ?? null);
    },
    [flow, screenToFlowPosition],
  );

  const handleCanvasDrop = useCallback(
    (evt: React.DragEvent<HTMLDivElement>) => {
      evt.preventDefault();
      setDropTargetGroupId(null);
      if (!flow) return;
      const reqId = extractDraggedReqId(evt.dataTransfer) || draggingReqIdRef.current;
      draggingReqIdRef.current = null;
      if (!reqId) return;
      const req = project.requests.find((r) => r.id === reqId);
      if (!req) {
        onToast('无法跨项目拖入接口');
        return;
      }
      const pt = screenToFlowPosition({ x: evt.clientX, y: evt.clientY });
      const normalized = layoutParallelGroups(flow.nodes);
      const hitGroup = findGroupAtPoint(normalized, pt);
      if (hitGroup) {
        addApiNode(hitGroup.id, req);
        onToast(`已拖入并行组「${hitGroup.title}」: ${req.name}`);
      } else {
        addApiNode(null, req, { x: pt.x - 120, y: pt.y - 44 });
        onToast(`已添加到画布: ${req.name}`);
      }
    },
    [addApiNode, flow, onToast, project.requests, screenToFlowPosition],
  );

  const selectedNode = flow?.nodes.find((n) => n.id === selectedNodeId) || null;
  const selectedRunState = selectedNode ? runSnap?.nodeStates[selectedNode.id] : undefined;
  const selectedSpec = selectedNode
    ? selectedNode.request || project.requests.find((r) => r.id === selectedNode.refRequestId) || createBlankRequest(selectedNode.title)
    : null;

  useEffect(() => {
    setCurlPreviewOpen(false);
    setCurlPreviewSnap(null);
  }, [selectedNodeId]);

  const handlePreviewNodeCurl = async () => {
    if (!flow || !selectedNode || !selectedSpec || selectedNode.kind !== 'api_step') return;
    if (curlPreviewOpen && curlPreviewSnap) {
      setCurlPreviewOpen(false);
      return;
    }
    setCurlPreviewLoading(true);
    try {
      const snap = await orbitCall<SentRequestSnapshot>('api.previewCurl', {
        projectId: project.id,
        flowId: flow.id,
        nodeId: selectedNode.id,
        request: selectedSpec,
      });
      setCurlPreviewSnap(snap);
      setCurlPreviewOpen(true);
    } catch (err) {
      onToast(`预览 cURL 失败: ${String(err)}`);
    } finally {
      setCurlPreviewLoading(false);
    }
  };

  const toggleAttemptPanel = (key: string, panel: 'req' | 'resp') => {
    setExpandedAttemptPanels((prev) => ({
      ...prev,
      [key]: prev[key] === panel ? 'none' : panel,
    }));
  };

  const formatMaybeJson = (raw: string): string => {
    if (!raw) return '(空响应)';
    try {
      return JSON.stringify(JSON.parse(raw), null, 2);
    } catch {
      return raw;
    }
  };

  const updateSelectedNode = (patch: Partial<FlowNode>) => {
    if (!selectedNode) return;
    updateFlow((f) => ({
      ...f,
      nodes: f.nodes.map((n) => (n.id === selectedNode.id ? { ...n, ...patch } : n)),
    }));
  };

  const updateSelectedSpec = (patch: Partial<ApiRequestSpec>) => {
    if (!selectedNode || !selectedSpec) return;
    updateSelectedNode({ request: { ...selectedSpec, ...patch } });
  };

  const applyApiToSelectedNode = (req: ApiRequestSpec) => {
    if (!selectedNode) return;
    updateSelectedNode({
      title: req.name || selectedNode.title,
      refRequestId: req.id,
      request: JSON.parse(JSON.stringify(req)),
    });
    onToast(`已导入接口配置：${req.name}`);
  };

  const activeEnv =
    project.environments.find((e) => e.id === project.activeEnvironmentId) ||
    project.environments[0];

  const envOptions = useMemo(() => buildEnvVariableOptions(activeEnv), [activeEnv]);

  const upstreamOptions = useMemo(() => {
    if (!flow || !selectedNode || selectedNode.kind === 'parallel_group') return [];
    const upstream = computeUpstreamNodes(flow, selectedNode.id);
    return buildUpstreamNodeVariableOptions(upstream, project.requests, runSnap);
  }, [flow, project.requests, runSnap, selectedNode]);

  const jsOptions = useMemo(
    () => buildJsVariableOptions(project.scripts, globalScripts, runSnap?.context.js),
    [globalScripts, project.scripts, runSnap?.context.js],
  );

  const notifyRuntimeOptions = useMemo(() => buildNotifyRuntimeVariableOptions(), []);

  const forEachItemOptions = useMemo(() => {
    if (!flow || !selectedNode || selectedNode.kind !== 'api_step' || !selectedNode.forEach?.enabled) {
      return [];
    }
    const upstream = computeUpstreamNodes(flow, selectedNode.id);
    return buildForEachItemVariableOptions(
      selectedNode,
      upstream,
      project.scripts,
      globalScripts,
      runSnap,
    );
  }, [flow, globalScripts, project.scripts, runSnap, selectedNode]);

  const allVariableOptions = useMemo(
    () => [
      ...forEachItemOptions,
      ...upstreamOptions,
      ...buildBuiltinVariableOptions(),
      ...envOptions,
      ...jsOptions,
    ],
    [envOptions, forEachItemOptions, jsOptions, upstreamOptions],
  );

  const notifyVariableOptions = useMemo(
    () => [...notifyRuntimeOptions, ...allVariableOptions],
    [allVariableOptions, notifyRuntimeOptions],
  );

  const envTokens = useMemo(
    () => envOptions.map((o) => o.expression),
    [envOptions],
  );

  const upstreamNodeTokens = useMemo(() => {
    const business = upstreamOptions.filter((o) => !o.isEnvelope);
    const ordered = business.length > 0 ? business : upstreamOptions;
    return ordered.slice(0, 16).map((o) => o.expression);
  }, [upstreamOptions]);

  const jsTokens = useMemo(
    () => jsOptions.map((o) => o.expression),
    [jsOptions],
  );

  const selectedStepOutput = selectedNode
    ? runSnap?.context.nodes?.[selectedNode.key] || runSnap?.context.steps?.[selectedNode.key]
    : undefined;

  const autoExtractedFields = useMemo(() => {
    if (!selectedNode || !selectedStepOutput) return [];
    return extractAutoFieldsFromBody(selectedNode.key, selectedStepOutput.body);
  }, [selectedNode, selectedStepOutput]);

  const insertToken = (token: string) => {
    if (!selectedNode || !selectedSpec || selectedNode.kind !== 'api_step') return;
    if (selectedSpec.bodyMode === 'json' || selectedSpec.bodyMode === 'raw') {
      updateSelectedSpec({ bodyText: `${selectedSpec.bodyText}${token}` });
    } else {
      updateSelectedSpec({ url: `${selectedSpec.url}${token}` });
    }
    onToast(`已插入 ${token}`);
  };

  const importGroup = flow?.nodes.find((n) => n.id === importGroupId) || null;
  const inspectorApiGroups = useMemo(() => {
    const built = buildApiFolderTree(project.requests, project.apiFolders, '');
    return flattenFolderOptions(built.folders, built.rootRequests);
  }, [project.apiFolders, project.requests]);

  const inspectorFlowGroups = useMemo(() => {
    const candidates = project.flows.filter((f) => f.id !== flow?.id);
    const built = buildFlowFolderTree(candidates, project.flowFolders, '');
    return flattenFlowFolderOptions(built.folders, built.rootFlows);
  }, [flow?.id, project.flowFolders, project.flows]);

  const visibleInspectorSectionKeys = useMemo(() => {
    if (inspectorTab === 'context') {
      const keys = ['ctx.env', 'ctx.nodes', 'ctx.js'];
      if ((runSnap?.notifications?.length ?? 0) > 0) keys.unshift('ctx.notifications');
      return keys;
    }
    if (!selectedNode) return [];
    switch (selectedNode.kind) {
      case 'parallel_group':
        return ['group.basic'];
      case 'webhook_notify':
        return selectedRunState
          ? ['notify.channel', 'notify.template', 'notify.result']
          : ['notify.channel', 'notify.template'];
      case 'delay':
        return selectedRunState ? ['delay.basic', 'delay.result'] : ['delay.basic'];
      case 'sub_flow':
        return selectedRunState ? ['subflow.basic', 'subflow.result'] : ['subflow.basic'];
      case 'ssh_exec':
        return selectedRunState
          ? ['ssh.basic', 'ssh.assert', 'ssh.result']
          : ['ssh.basic', 'ssh.assert'];
      case 'db_query':
        return selectedRunState
          ? ['db.basic', 'db.assert', 'db.result']
          : ['db.basic', 'db.assert'];
      case 'api_step':
        return selectedRunState
          ? ['api.basic', 'api.vars', 'api.params', 'api.assert', 'api.advanced', 'api.result']
          : ['api.basic', 'api.vars', 'api.params', 'api.assert', 'api.advanced'];
    }
  }, [inspectorTab, runSnap?.notifications?.length, selectedNode, selectedRunState]);

  const allInspectorSectionsOpen =
    visibleInspectorSectionKeys.length > 0 &&
    visibleInspectorSectionKeys.every((k) => isSectionOpen(k));

  const linkedSourceReq =
    selectedNode?.refRequestId
      ? project.requests.find((r) => r.id === selectedNode.refRequestId) || null
      : null;

  return (
    <div className="canvas-layout">
      <ResizableSidebar
        width={sidebarWidth}
        onWidthChange={onSidebarWidthChange}
        collapsed={sidebarCollapsed}
        onCollapsedChange={onSidebarCollapsedChange}
        collapseLabel="展开编排与 API 面板"
        reservedWidth={(inspectorCollapsed ? 0 : inspectorWidth) + 340}
      >
        <div className="sidebar-accordion">
          <section
            className={`sidebar-pane ${sidebarPanes.flows ? 'open sidebar-pane-grow' : 'collapsed'}`}
          >
            <div className="sidebar-pane-header">
              <button
                type="button"
                className="sidebar-pane-toggle"
                aria-expanded={sidebarPanes.flows}
                onClick={() => toggleSidebarPane('flows')}
              >
                <span className="sidebar-pane-chevron">
                  {sidebarPanes.flows ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                </span>
                <span className="sidebar-pane-title">功能编排</span>
                <span className="sidebar-pane-count">{project.flows.length}</span>
              </button>
              <div className="sidebar-pane-actions">
                <button
                  type="button"
                  className="sidebar-pane-action-btn"
                  title="新建编排目录"
                  onClick={(e) => {
                    e.stopPropagation();
                    expandSidebarPane('flows');
                    setCreateFlowFolderSignal((n) => n + 1);
                  }}
                >
                  <FolderPlus size={12} /> 目录
                </button>
                <button
                  type="button"
                  className="sidebar-pane-action-btn"
                  title="新建功能编排"
                  onClick={(e) => {
                    e.stopPropagation();
                    expandSidebarPane('flows');
                    createFlow();
                  }}
                >
                  <Plus size={12} /> 新建
                </button>
              </div>
            </div>
            {sidebarPanes.flows && (
              <div className="sidebar-pane-body">
                {(project.flows.length > 0 || (project.flowFolders?.length ?? 0) > 0) && (
                  <div className="sidebar-pane-toolbar">
                    <input
                      className="field-input"
                      style={{ fontSize: 11, padding: '4px 6px', width: '100%' }}
                      value={flowSearch}
                      placeholder="搜索编排 / 目录…"
                      onChange={(e) => setFlowSearch(e.target.value)}
                    />
                  </div>
                )}
                <div className="sidebar-pane-scroll">
                  <FlowDirectoryTree
                    projectName={project.name}
                    flows={project.flows}
                    flowFolders={project.flowFolders}
                    activeFlowId={flow?.id ?? null}
                    latestRuns={latestRuns}
                    searchQuery={flowSearch}
                    isRunningAny={isRunning}
                    createFolderSignal={createFlowFolderSignal}
                    defaultCreateParent={normalizeFolderPath(flow?.folder)}
                    onSelectFlow={(fid) => {
                      onUpdateProject((proj) => ({ ...proj, activeFlowId: fid }));
                      setSelectedNodeId(null);
                    }}
                    onRunFlow={(target) => {
                      onUpdateProject((proj) => ({ ...proj, activeFlowId: target.id }));
                      void startFlowTarget(target, 'full');
                    }}
                    onCreateFlowInFolder={createFlowInFolder}
                    onRenameFlow={renameFlowById}
                    onDuplicateFlow={duplicateFlow}
                    onDeleteFlow={(target) => setConfirmDeleteFlow(target)}
                    onMoveFlowOrder={moveFlowOrder}
                    onOpenNotifyPolicy={(fid) => {
                      onUpdateProject((proj) => ({ ...proj, activeFlowId: fid }));
                      setNotifyPolicyModalOpen(true);
                    }}
                    onOpenSchedule={(fid) => {
                      onUpdateProject((proj) => ({ ...proj, activeFlowId: fid }));
                      onOpenScheduleModal();
                    }}
                    onOpenHistory={(fid) => {
                      onUpdateProject((proj) => ({ ...proj, activeFlowId: fid }));
                      setHistoryModalOpen(true);
                    }}
                    onCreateFolder={createFlowFolder}
                    onRenameFolder={renameFlowFolder}
                    onDeleteFolder={deleteFlowFolder}
                    onMoveFlowToFolder={moveFlowToFolder}
                    onMoveFolder={moveFlowFolder}
                    onToast={onToast}
                  />
                </div>
              </div>
            )}
          </section>

          {flow && (
            <>
              <section
                className={`sidebar-pane ${sidebarPanes.nodes ? 'open sidebar-pane-auto' : 'collapsed'}`}
              >
                <div className="sidebar-pane-header">
                  <button
                    type="button"
                    className="sidebar-pane-toggle"
                    aria-expanded={sidebarPanes.nodes}
                    onClick={() => toggleSidebarPane('nodes')}
                  >
                    <span className="sidebar-pane-chevron">
                      {sidebarPanes.nodes ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                    </span>
                    <span className="sidebar-pane-title">添加画布节点</span>
                    <span className="sidebar-pane-count">7</span>
                  </button>
                </div>
                {sidebarPanes.nodes && (
                  <div className="sidebar-pane-body sidebar-pane-nodes-body">
                    <button type="button" className="btn btn-xs sidebar-node-btn" onClick={() => addParallelGroup()}>
                      <Layers size={12} /> 并行准备组容器
                    </button>
                    <button type="button" className="btn btn-xs sidebar-node-btn" onClick={() => addApiNode(null)}>
                      <Plus size={12} /> 空白接口步骤
                    </button>
                    <button type="button" className="btn btn-xs sidebar-node-btn" onClick={() => addNotifyNode()}>
                      <Bell size={12} color="#f59e0b" /> Webhook 通知节点
                    </button>
                    <button type="button" className="btn btn-xs sidebar-node-btn" onClick={() => addDelayNode()}>
                      <Clock size={12} color="#94a3b8" /> 延时等待节点
                    </button>
                    <button type="button" className="btn btn-xs sidebar-node-btn" onClick={() => addSubFlowNode()}>
                      <Workflow size={12} color="#a855f7" /> 公共子流程节点
                    </button>
                    <button type="button" className="btn btn-xs sidebar-node-btn" onClick={() => addSshNode()}>
                      <Terminal size={12} color="#06b6d4" /> SSH 远程命令节点
                    </button>
                    <button type="button" className="btn btn-xs sidebar-node-btn" onClick={() => addDbNode()}>
                      <Database size={12} color="#10b981" /> 数据库断言 / 清理节点
                    </button>
                  </div>
                )}
              </section>

              <section
                className={`sidebar-pane ${sidebarPanes.apis ? 'open sidebar-pane-grow-lg' : 'collapsed'}`}
              >
                <div className="sidebar-pane-header">
                  <button
                    type="button"
                    className="sidebar-pane-toggle"
                    aria-expanded={sidebarPanes.apis}
                    onClick={() => toggleSidebarPane('apis')}
                  >
                    <span className="sidebar-pane-chevron">
                      {sidebarPanes.apis ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                    </span>
                    <span className="sidebar-pane-title">项目 API 拖入/点击</span>
                    <span className="sidebar-pane-count">{project.requests.length}</span>
                  </button>
                </div>
                {sidebarPanes.apis && (
                  <div className="sidebar-pane-body">
                    <div className="sidebar-pane-toolbar">
                      <input
                        className="field-input"
                        style={{ fontSize: 11, padding: '4px 6px', width: '100%' }}
                        value={apiSearch}
                        placeholder="搜索并拖入画布或并行组…"
                        onChange={(e) => setApiSearch(e.target.value)}
                      />
                    </div>
                    <div className="sidebar-pane-scroll">
                      <ApiDirectoryTree
                        mode="canvas"
                        requests={project.requests}
                        apiFolders={project.apiFolders}
                        searchQuery={apiSearch}
                        canvasGroups={flow.nodes
                          .filter((n) => n.kind === 'parallel_group')
                          .map((n) => ({ id: n.id, title: n.title, key: n.key }))}
                        onAddRequestToCanvas={(req, groupId) => {
                          addApiNode(groupId, req);
                          onToast(
                            groupId
                              ? `已加入并行组：${req.name}`
                              : `已添加到画布顶层：${req.name}`,
                          );
                        }}
                        onDragStartRequest={(reqId) => {
                          draggingReqIdRef.current = reqId;
                        }}
                        onDragEndRequest={() => {
                          draggingReqIdRef.current = null;
                          setDropTargetGroupId(null);
                        }}
                        onClickRequest={(req) =>
                          addApiNode(
                            selectedNode?.kind === 'parallel_group' ? selectedNode.id : null,
                            req,
                          )
                        }
                      />
                    </div>
                  </div>
                )}
              </section>
            </>
          )}
        </div>
      </ResizableSidebar>

      <div className="canvas-stage">
        {!flow ? (
          <div className="empty-state">
            <div style={{ fontSize: 15, fontWeight: 600, color: 'var(--orbit-text)' }}>
              无限画布功能编排工作台
            </div>
            <div style={{ maxWidth: 420 }}>
              当前项目：{project.name} · 支持拖拽 API 入画布与并行容器、自动网格防遮挡排版、三域变量引用 (env / nodes / js) 与 JS 沙箱脚本
            </div>
            <div style={{ display: 'flex', gap: 8, marginTop: 8, flexWrap: 'wrap', justifyContent: 'center' }}>
              <button type="button" className="btn btn-primary" onClick={createFlow}>
                <Plus size={13} /> 新建空白编排
              </button>
            </div>
          </div>
        ) : (
          <>
            <div className="canvas-toolbar">
              <div className="canvas-toolbar-group canvas-toolbar-main">
                <input
                  className="field-input"
                  style={{ flex: '1 1 180px', minWidth: 130, maxWidth: 260, fontWeight: 600 }}
                  value={flow.name}
                  onChange={(e) => updateFlow((f) => ({ ...f, name: e.target.value }))}
                />
                <select
                  className="field-select"
                  style={{ flex: '0 1 180px', minWidth: 120, maxWidth: 210 }}
                  value={flow.defaultEgressServerId ?? ''}
                  onChange={(e) =>
                    updateFlow((f) => ({
                      ...f,
                      defaultEgressServerId: e.target.value || null,
                    }))
                  }
                >
                  <option value="">默认出口：本机直连</option>
                  {servers.map((s) => (
                    <option key={s.id} value={s.id}>
                      SSH 隧道：{s.name}
                    </option>
                  ))}
                </select>
              </div>
              <div className="canvas-toolbar-group canvas-toolbar-actions">
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4, fontSize: 11, color: 'var(--orbit-subtext)', cursor: 'pointer', flexShrink: 0, whiteSpace: 'nowrap' }} title="同一轮编排运行期间自动保存并携带 Set-Cookie">
                  <input
                    type="checkbox"
                    checked={flow.cookieJarEnabled ?? true}
                    onChange={(e) => updateFlow((f) => ({ ...f, cookieJarEnabled: e.target.checked }))}
                  />
                  Cookie 维持
                </label>
                <button
                  type="button"
                  className="btn btn-xs"
                  onClick={() => setHistoryModalOpen(true)}
                  title="查看历史运行记录并导出 HTML / Markdown 测试报告"
                >
                  <History size={12} /> 历史 & 报告
                </button>
                <button
                  type="button"
                  className="btn btn-xs"
                  onClick={onOpenScheduleModal}
                  title="配置 Cron 定时巡检或生成 CI/CLI 命令"
                >
                  <Clock size={12} /> 定时 & CLI
                </button>
                {(() => {
                  const policy = flow.notifyPolicy;
                  const activeCount = policy?.channelIds?.length ?? 0;
                  const enabled = Boolean((policy?.onFailure || policy?.onSuccess) && activeCount > 0);
                  return (
                    <button
                      type="button"
                      className={`btn btn-xs ${enabled ? 'btn-primary' : ''}`}
                      onClick={() => setNotifyPolicyModalOpen(true)}
                      title="配置编排级无人值守失败告警与成功汇总通知"
                    >
                      <Bell size={12} /> 无人值守通知{enabled ? ` (${activeCount})` : ''}
                    </button>
                  );
                })()}
                {runSnap && (
                  <span
                    className={`pill ${
                      runSnap.status === 'passed'
                        ? 'success'
                        : runSnap.status === 'failed'
                          ? 'danger'
                          : runSnap.status === 'running'
                            ? 'warning'
                            : ''
                    }`}
                  >
                    {runSnap.status === 'running'
                      ? '执行中…'
                      : runSnap.status === 'passed'
                        ? '全部通过'
                        : runSnap.status === 'failed'
                          ? '执行失败'
                          : '已取消'}
                  </span>
                )}
                {isRunning ? (
                  <button
                    type="button"
                    className="btn btn-danger"
                    onClick={cancelFlow}
                    disabled={!runningRunId || cancellingRunId === runningRunId}
                  >
                    <Square size={13} /> {cancellingRunId === runningRunId ? '停止中…' : '停止'}
                  </button>
                ) : (
                  <button type="button" className="btn btn-primary" onClick={() => startFlow('full')}>
                    <Play size={13} /> 运行全链路
                  </button>
                )}
              </div>
            </div>

            <div
              className="canvas-wrap"
              onDragOver={handleCanvasDragOver}
              onDragLeave={(e) => {
                if (!e.currentTarget.contains(e.relatedTarget as globalThis.Node | null)) {
                  setDropTargetGroupId(null);
                }
              }}
              onDrop={handleCanvasDrop}
            >
              <ReactFlow
                nodes={rfNodes}
                edges={rfEdges}
                nodeTypes={NODE_TYPES}
                onNodesChange={handleNodesChange}
                onConnect={handleConnect}
                onNodeClick={(_, node) => {
                  setSelectedNodeId(node.id);
                  setInspectorTab('node');
                }}
                onNodeDragStart={(_, node) => {
                  setSelectedNodeId(node.id);
                  setInspectorTab('node');
                }}
                onNodeDoubleClick={(_, node) => {
                  setSelectedNodeId(node.id);
                  setInspectorTab('node');
                  updateInspectorCollapsed(false);
                }}
                onNodeContextMenu={(evt, node) => {
                  evt.preventDefault();
                  evt.stopPropagation();
                  setSelectedNodeId(node.id);
                  setCanvasCtxMenu({ kind: 'node', nodeId: node.id, x: evt.clientX, y: evt.clientY });
                }}
                onPaneContextMenu={(evt) => {
                  evt.preventDefault();
                  const flowPos = screenToFlowPosition({ x: evt.clientX, y: evt.clientY });
                  setCanvasCtxMenu({ kind: 'pane', flowPos, x: evt.clientX, y: evt.clientY });
                }}
                onEdgeContextMenu={(evt, edge) => {
                  evt.preventDefault();
                  evt.stopPropagation();
                  setCanvasCtxMenu({ kind: 'edge', edgeId: edge.id, x: evt.clientX, y: evt.clientY });
                }}
                fitView
                fitViewOptions={FIT_VIEW_OPTIONS}
                minZoom={0.2}
                maxZoom={2}
              >
                <Background variant={BackgroundVariant.Dots} gap={18} size={1} color="var(--orbit-border-strong)" />
                <Controls />
                <MiniMap
                  style={MINIMAP_STYLE}
                  maskColor="rgba(0,0,0,0.35)"
                />
              </ReactFlow>
            </div>
          </>
        )}
      </div>

      {flow && inspectorCollapsed && (
        <div className="edge-rail edge-rail-right">
          <button
            type="button"
            className="edge-arrow-btn edge-arrow-right-open"
            title="展开右侧节点配置"
            onClick={() => updateInspectorCollapsed(false)}
          >
            <ChevronLeft size={13} />
          </button>
        </div>
      )}

      {flow && !inspectorCollapsed && (
        <>
          <div
            className={`pane-resizer ${inspectorDragging ? 'dragging' : ''}`}
            title="拖拽调整右侧配置栏宽度，双击重置"
            onPointerDown={handleInspectorResizeDown}
            onPointerMove={handleInspectorResizeMove}
            onPointerUp={finishInspectorResize}
            onPointerCancel={finishInspectorResize}
            onDoubleClick={() => updateInspectorWidth(clampInspectorWidth(364))}
          >
            <button
              type="button"
              className="edge-arrow-btn edge-arrow-on-resizer"
              title="隐藏右侧配置栏"
              onPointerDown={(e) => e.stopPropagation()}
              onClick={(e) => {
                e.stopPropagation();
                updateInspectorCollapsed(true);
              }}
            >
              <ChevronRight size={12} />
            </button>
          </div>
          <aside className="inspector" style={{ width: effectiveInspectorWidth }}>
            <div className="inner-tabs">
              <button
                type="button"
                className={`inner-tab ${inspectorTab === 'node' ? 'active' : ''}`}
                onClick={() => setInspectorTab('node')}
              >
                节点配置
              </button>
              <button
                type="button"
                className={`inner-tab ${inspectorTab === 'context' ? 'active' : ''}`}
                onClick={() => setInspectorTab('context')}
              >
                全局上下文
              </button>
              {visibleInspectorSectionKeys.length > 0 && (
                <button
                  type="button"
                  className="btn btn-ghost btn-xs"
                  style={{ marginLeft: 'auto' }}
                  title={allInspectorSectionsOpen ? '折叠全部分类' : '展开全部分类'}
                  onClick={() =>
                    setInspectorSectionsOpen(visibleInspectorSectionKeys, !allInspectorSectionsOpen)
                  }
                >
                  {allInspectorSectionsOpen ? <ChevronsDownUp size={13} /> : <ChevronsUpDown size={13} />}
                </button>
              )}
              <button
                type="button"
                className="btn btn-ghost btn-xs"
                style={{ marginLeft: visibleInspectorSectionKeys.length > 0 ? 0 : 'auto' }}
                title="隐藏右侧配置栏"
                onClick={() => updateInspectorCollapsed(true)}
              >
                <ChevronRight size={14} />
              </button>
            </div>

          <div className="pane-scroll" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            {inspectorTab === 'context' && (() => {
              const envCtx = runSnap?.context.env ?? {};
              const nodesCtx = runSnap?.context.nodes ?? runSnap?.context.steps ?? {};
              const jsCtx = runSnap?.context.js ?? {};
              const envCount = Object.keys(envCtx).length;
              const nodeCount = Object.keys(nodesCtx).length;
              const jsCount = Object.keys(jsCtx).length;
              const notifList = runSnap?.notifications ?? [];
              const copyCtxJson = (label: string, payload: unknown) => {
                void copyText(JSON.stringify(canonicalizeJson(payload), null, 2));
                onToast(`已复制 ${label} JSON`);
              };
              return (
                <div className="inspector-sections">
                  {notifList.length > 0 && (
                    <InspectorSection
                      title="无人值守通知投递记录"
                      badge={`${notifList.length} 条`}
                      open={isSectionOpen('ctx.notifications')}
                      onToggle={() => toggleInspectorSection('ctx.notifications')}
                    >
                      {notifList.map((n, idx) => (
                        <div
                          key={`${n.channelId}-${idx}`}
                          style={{
                            padding: '6px 8px',
                            borderRadius: 6,
                            border: '1px solid var(--orbit-border)',
                            background: 'var(--orbit-surface)',
                            fontSize: 11,
                            display: 'flex',
                            flexDirection: 'column',
                            gap: 2,
                          }}
                        >
                          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
                            <span style={{ fontWeight: 600 }}>
                              {webhookProviderLabel(n.provider as WebhookProvider)} · {n.channelName}
                            </span>
                            <span className={`pill ${n.ok ? 'success' : 'danger'}`} style={{ fontSize: 10 }}>
                              {n.ok ? `已送达${n.httpStatus ? ` (${n.httpStatus})` : ''}` : '失败'}
                            </span>
                          </div>
                          <div style={{ color: 'var(--orbit-subtext)', fontSize: 10 }}>
                            事件：{n.event} · {n.durationMs} ms
                          </div>
                          {n.error && (
                            <div style={{ color: 'var(--orbit-danger)', fontSize: 10.5, wordBreak: 'break-word' }}>
                              {n.error}
                            </div>
                          )}
                        </div>
                      ))}
                    </InspectorSection>
                  )}

                  {!runSnap ? (
                    <div style={{ color: 'var(--orbit-subtext)', fontSize: 12, padding: '8px 4px' }}>
                      运行一次编排后，可在此分类查看并复制 env、nodes 与 js 全部输出。
                    </div>
                  ) : (
                    <>
                      <InspectorSection
                        title="环境变量 (inputs.env)"
                        badge={`${envCount} 项`}
                        open={isSectionOpen('ctx.env')}
                        onToggle={() => toggleInspectorSection('ctx.env')}
                        actions={
                          <button
                            type="button"
                            className="btn btn-ghost btn-xs"
                            style={{ padding: '2px 5px' }}
                            title="复制 env JSON"
                            onClick={() => copyCtxJson('inputs.env', envCtx)}
                          >
                            <Copy size={11} />
                          </button>
                        }
                      >
                        <pre className="code-pre" style={{ maxHeight: 240, fontSize: 10.5 }}>
                          {JSON.stringify(canonicalizeJson(envCtx), null, 2)}
                        </pre>
                      </InspectorSection>

                      <InspectorSection
                        title="节点输出 (inputs.nodes)"
                        badge={`${nodeCount} 个节点`}
                        open={isSectionOpen('ctx.nodes')}
                        onToggle={() => toggleInspectorSection('ctx.nodes')}
                        actions={
                          <button
                            type="button"
                            className="btn btn-ghost btn-xs"
                            style={{ padding: '2px 5px' }}
                            title="复制 nodes JSON"
                            onClick={() => copyCtxJson('inputs.nodes', nodesCtx)}
                          >
                            <Copy size={11} />
                          </button>
                        }
                      >
                        <pre className="code-pre" style={{ maxHeight: 360, fontSize: 10.5 }}>
                          {JSON.stringify(canonicalizeJson(nodesCtx), null, 2)}
                        </pre>
                      </InspectorSection>

                      <InspectorSection
                        title="JS 脚本缓存 (inputs.js)"
                        badge={`${jsCount} 个脚本`}
                        open={isSectionOpen('ctx.js')}
                        onToggle={() => toggleInspectorSection('ctx.js')}
                        actions={
                          <button
                            type="button"
                            className="btn btn-ghost btn-xs"
                            style={{ padding: '2px 5px' }}
                            title="复制 js JSON"
                            onClick={() => copyCtxJson('inputs.js', jsCtx)}
                          >
                            <Copy size={11} />
                          </button>
                        }
                      >
                        <pre className="code-pre" style={{ maxHeight: 280, fontSize: 10.5 }}>
                          {JSON.stringify(canonicalizeJson(jsCtx), null, 2)}
                        </pre>
                      </InspectorSection>
                    </>
                  )}
                </div>
              );
            })()}

            {inspectorTab === 'node' && !selectedNode && (
              <div style={{ color: 'var(--orbit-subtext)', paddingTop: 12 }}>
                点击画布中的并行组或接口节点，在此配置参数、从项目 API 库导入配置、拾取上游 `inputs.*` 变量、门禁断言及定时轮询策略。
              </div>
            )}

            {inspectorTab === 'node' && selectedNode && (
              <>
                <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
                  <button
                    type="button"
                    className="btn btn-xs btn-primary"
                    onClick={() => startFlow('single', selectedNode.id)}
                  >
                    <Play size={11} /> 单跑此节点
                  </button>
                  {!selectedNode.parentId && (
                    <button
                      type="button"
                      className="btn btn-xs"
                      onClick={() => startFlow('resume', selectedNode.id)}
                    >
                      <SkipForward size={11} /> 从此续跑
                    </button>
                  )}
                  <div style={{ flex: 1 }} />
                  <button
                    type="button"
                    className="btn btn-ghost btn-xs"
                    onClick={() => {
                      updateFlow((f) => ({
                        ...f,
                        nodes: f.nodes.filter((n) => n.id !== selectedNode.id && n.parentId !== selectedNode.id),
                        edges: f.edges.filter((e) => e.source !== selectedNode.id && e.target !== selectedNode.id),
                      }));
                      setSelectedNodeId(null);
                    }}
                  >
                    <Trash2 size={13} />
                  </button>
                </div>

                <div style={{ display: 'grid', gridTemplateColumns: '96px minmax(0, 1fr)', gap: 6 }}>
                  <input
                    className="field-input"
                    value={selectedNode.key}
                    placeholder="key"
                    onChange={(e) => updateSelectedNode({ key: e.target.value })}
                  />
                  <input
                    className="field-input"
                    value={selectedNode.title}
                    placeholder="节点名称"
                    onChange={(e) => updateSelectedNode({ title: e.target.value })}
                  />
                </div>

                <div className="inspector-sections">
                {selectedNode.kind === 'parallel_group' && (
                  <InspectorSection
                    title="并行组策略与导入"
                    badge={`并发 ${selectedNode.maxConcurrency ?? 5}`}
                    open={isSectionOpen('group.basic')}
                    onToggle={() => toggleInspectorSection('group.basic')}
                  >
                    <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                      <span>最大并发数</span>
                      <input
                        type="number"
                        className="field-input"
                        style={{ width: 90 }}
                        min={1}
                        max={32}
                        value={selectedNode.maxConcurrency ?? 5}
                        onChange={(e) =>
                          updateSelectedNode({ maxConcurrency: Math.max(1, Number(e.target.value) || 5) })
                        }
                      />
                    </label>
                    <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                      <span>失败策略</span>
                      <select
                        className="field-select"
                        value={selectedNode.failurePolicy ?? 'fail_fast'}
                        onChange={(e) =>
                          updateSelectedNode({ failurePolicy: e.target.value as 'fail_fast' | 'wait_all' })
                        }
                      >
                        <option value="fail_fast">任一失败立即中止</option>
                        <option value="wait_all">等待全部完成后汇总</option>
                      </select>
                    </label>
                    <button
                      type="button"
                      className="btn btn-primary btn-xs"
                      onClick={() => {
                        setImportGroupId(selectedNode.id);
                        setImportChecked([]);
                        setImportSearch('');
                      }}
                    >
                      <Download size={12} /> 从项目 API 库批量导入
                    </button>
                    <button
                      type="button"
                      className="btn btn-xs"
                      onClick={() => addApiNode(selectedNode.id)}
                    >
                      <Plus size={12} /> 添加空白接口步骤
                    </button>
                  </InspectorSection>
                )}

                {selectedNode.kind === 'webhook_notify' && (() => {
                  const cfg: NotifyNodeConfig = selectedNode.notify ?? emptyNotifyConfig();
                  const updateNotify = (patch: Partial<NotifyNodeConfig>) => {
                    updateSelectedNode({ notify: { ...cfg, ...patch } });
                  };
                  const channels = workspace.webhookChannels ?? [];
                  const chName = cfg.channelId
                    ? channels.find((c) => c.id === cfg.channelId)?.name || '已绑定渠道'
                    : webhookProviderLabel(cfg.inlineProvider);
                  return (
                    <>
                      <InspectorSection
                        title="通知渠道与格式"
                        badge={chName}
                        open={isSectionOpen('notify.channel')}
                        onToggle={() => toggleInspectorSection('notify.channel')}
                        actions={
                          <button type="button" className="btn btn-xs" onClick={onOpenWebhookModal}>
                            管理渠道
                          </button>
                        }
                      >
                        <select
                          className="field-select"
                          value={cfg.channelId ?? ''}
                          onChange={(e) => updateNotify({ channelId: e.target.value || null })}
                        >
                          <option value="">临时直连 Webhook（不绑定渠道）</option>
                          {channels.map((ch) => (
                            <option key={ch.id} value={ch.id}>
                              [{webhookProviderLabel(ch.provider)}] {ch.name}
                            </option>
                          ))}
                        </select>

                        {!cfg.channelId && (
                          <div style={{ display: 'flex', flexDirection: 'column', gap: 6, padding: 8, borderRadius: 7, background: 'var(--orbit-surface)', border: '1px solid var(--orbit-border)' }}>
                            <select
                              className="field-select"
                              value={cfg.inlineProvider}
                              onChange={(e) =>
                                updateNotify({ inlineProvider: e.target.value as WebhookProvider })
                              }
                            >
                              <option value="dingtalk">钉钉机器人 (DingTalk)</option>
                              <option value="feishu">飞书机器人 (Feishu v2)</option>
                              <option value="custom">自定义 Webhook (v1 规范)</option>
                            </select>
                            <VariableInput
                              mono
                              value={cfg.inlineUrl}
                              options={allVariableOptions}
                              placeholder="Webhook URL（支持 {{inputs.env.*}}）"
                              onChange={(inlineUrl) => updateNotify({ inlineUrl })}
                            />
                            <VariableInput
                              mono
                              value={cfg.inlineSecret}
                              options={allVariableOptions}
                              placeholder="加签 Secret（可选）"
                              onChange={(inlineSecret) => updateNotify({ inlineSecret })}
                            />
                          </div>
                        )}

                        <div style={{ display: 'grid', gridTemplateColumns: 'minmax(0, 1fr) minmax(0, 1fr)', gap: 6 }}>
                          <label style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
                            <span style={{ fontSize: 10.5, color: 'var(--orbit-subtext)' }}>消息格式</span>
                            <select
                              className="field-select"
                              value={cfg.messageFormat}
                              onChange={(e) =>
                                updateNotify({ messageFormat: e.target.value as 'markdown' | 'text' })
                              }
                            >
                              <option value="markdown">Markdown 卡片</option>
                              <option value="text">纯文本</option>
                            </select>
                          </label>
                          <label style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
                            <span style={{ fontSize: 10.5, color: 'var(--orbit-subtext)' }}>状态色调</span>
                            <select
                              className="field-select"
                              value={cfg.level}
                              onChange={(e) =>
                                updateNotify({ level: e.target.value as NotifyNodeConfig['level'] })
                              }
                            >
                              <option value="auto">自动判定（fail 分支为红）</option>
                              <option value="error">告警红</option>
                              <option value="success">成功绿</option>
                              <option value="info">普通蓝</option>
                            </select>
                          </label>
                        </div>
                      </InspectorSection>

                      <InspectorSection
                        title="消息模板与 @提醒"
                        badge={cfg.atAll ? '@所有人' : cfg.titleTemplate ? '自定义' : '默认'}
                        open={isSectionOpen('notify.template')}
                        onToggle={() => toggleInspectorSection('notify.template')}
                      >
                        <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
                          <button
                            type="button"
                            className="btn btn-xs"
                            onClick={() =>
                              updateNotify({
                                level: 'error',
                                titleTemplate: '【告警】{{inputs.run.flowName}} · {{inputs.failure.nodeKey}} 失败',
                                bodyTemplate:
                                  '### ❌ 节点执行失败告警\n\n- **项目**：{{inputs.run.projectName}}\n- **环境**：{{inputs.run.envName}}\n- **编排**：{{inputs.run.flowName}}\n\n{{inputs.failure.summary}}',
                              })
                            }
                          >
                            填入失败告警模板
                          </button>
                          <button
                            type="button"
                            className="btn btn-xs"
                            onClick={() =>
                              updateNotify({
                                level: 'success',
                                titleTemplate: '【通过】{{inputs.run.flowName}} 阶段验收完成',
                                bodyTemplate:
                                  '### ✅ 阶段验收通过\n\n- **项目**：{{inputs.run.projectName}}\n- **环境**：{{inputs.run.envName}}\n- **编排**：{{inputs.run.flowName}}\n- **耗时**：{{inputs.run.durationMs}} ms',
                              })
                            }
                          >
                            填入验收通过模板
                          </button>
                          <button
                            type="button"
                            className="btn btn-xs"
                            onClick={() => updateNotify({ titleTemplate: '', bodyTemplate: '' })}
                          >
                            清空用默认汇总
                          </button>
                        </div>

                        <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                          <span className="section-label" style={{ marginBottom: 0 }}>通知标题（留空自动生成）</span>
                          <VariableInput
                            value={cfg.titleTemplate}
                            options={notifyVariableOptions}
                            placeholder="如：【告警】{{inputs.run.flowName}} 执行异常"
                            onChange={(titleTemplate) => updateNotify({ titleTemplate })}
                          />
                        </label>

                        <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                          <span className="section-label" style={{ marginBottom: 0 }}>通知正文 Markdown（留空自动汇总失败明细）</span>
                          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 3 }}>
                            {[
                              '{{inputs.failure.summary}}',
                              '{{inputs.failure.error}}',
                              '{{inputs.failure.nodeKey}}',
                              '{{inputs.run.flowName}}',
                              '{{inputs.run.envName}}',
                            ].map((tok) => (
                              <button
                                key={tok}
                                type="button"
                                className="token-chip"
                                onClick={() => updateNotify({ bodyTemplate: `${cfg.bodyTemplate}${tok}` })}
                              >
                                {tok}
                              </button>
                            ))}
                          </div>
                          <textarea
                            className="code-editor"
                            style={{ minHeight: 120 }}
                            value={cfg.bodyTemplate}
                            placeholder="支持 {{inputs.failure.*}}、{{inputs.run.*}}、{{inputs.nodes.*}}、{{inputs.env.*}}"
                            onChange={(e) => updateNotify({ bodyTemplate: e.target.value })}
                          />
                        </div>

                        <div style={{ display: 'grid', gridTemplateColumns: 'auto 1fr', gap: 8, alignItems: 'center' }}>
                          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5, cursor: 'pointer' }}>
                            <input
                              type="checkbox"
                              checked={cfg.atAll}
                              onChange={(e) => updateNotify({ atAll: e.target.checked })}
                            />
                            <span>@所有人</span>
                          </label>
                          <input
                            className="field-input"
                            value={(cfg.atMobiles || []).join(', ')}
                            placeholder="@手机号（逗号分隔）"
                            onChange={(e) =>
                              updateNotify({
                                atMobiles: e.target.value
                                  .split(',')
                                  .map((s) => s.trim())
                                  .filter(Boolean),
                              })
                            }
                          />
                        </div>
                      </InspectorSection>

                      {selectedRunState && (
                        <InspectorSection
                          title="通知投递结果"
                          badge={statusBadge(selectedRunState)}
                          open={isSectionOpen('notify.result')}
                          onToggle={() => toggleInspectorSection('notify.result')}
                        >
                          {selectedRunState.error && (
                            <div className="pill danger" style={{ borderRadius: 6, padding: '5px 8px' }}>
                              {selectedRunState.error}
                            </div>
                          )}
                          {selectedRunState.attempts.map((att) => {
                            const attKey = `${selectedNode.id}-${att.attempt}`;
                            const panel = expandedAttemptPanels[attKey] ?? 'none';
                            const sent = att.sentRequest || selectedStepOutput?.sentRequest || null;
                            const fullResp = att.responseBody || (att.attempt === selectedRunState.attempt ? selectedStepOutput?.bodyText : '') || att.bodyPreview;
                            return (
                              <div key={att.attempt} className="attempt-card">
                                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                                  <span>HTTP {att.status ?? '-'}</span>
                                  <span>{att.durationMs} ms · {att.passed ? '已送达' : '失败'}</span>
                                </div>
                                {sent?.unreplacedVars?.length ? (
                                  <div className="pill warning" style={{ borderRadius: 5, fontSize: 10 }}>
                                    <AlertTriangle size={11} /> 含 {sent.unreplacedVars.length} 个未解析变量
                                  </div>
                                ) : null}
                                <div className="attempt-actions">
                                  {sent && (
                                    <>
                                      <button
                                        type="button"
                                        className={`btn btn-xs ${panel === 'req' ? 'btn-primary' : ''}`}
                                        onClick={() => toggleAttemptPanel(attKey, 'req')}
                                      >
                                        <Terminal size={10} /> 实际请求 / cURL
                                      </button>
                                      <button
                                        type="button"
                                        className="btn btn-xs"
                                        onClick={() => {
                                          copyText(sent.curlRedacted || sent.curl);
                                          onToast('已复制脱敏 cURL 命令');
                                        }}
                                      >
                                        <Copy size={10} /> 复制 cURL
                                      </button>
                                    </>
                                  )}
                                  {fullResp && (
                                    <button
                                      type="button"
                                      className={`btn btn-xs ${panel === 'resp' ? 'btn-primary' : ''}`}
                                      onClick={() => toggleAttemptPanel(attKey, 'resp')}
                                    >
                                      完整响应
                                    </button>
                                  )}
                                </div>
                                {panel === 'req' && sent && (
                                  <SentRequestPanel compact snapshot={sent} onToast={onToast} />
                                )}
                                {panel === 'resp' && fullResp && (
                                  <pre className="code-pre" style={{ padding: 6, fontSize: 10, maxHeight: 260 }}>
                                    {formatMaybeJson(fullResp)}
                                  </pre>
                                )}
                                {panel === 'none' && att.bodyPreview && (
                                  <pre className="code-pre" style={{ padding: 6, fontSize: 10, maxHeight: 90 }}>
                                    {att.bodyPreview}
                                  </pre>
                                )}
                              </div>
                            );
                          })}
                        </InspectorSection>
                      )}
                    </>
                  );
                })()}

                {selectedNode.kind === 'delay' && (() => {
                  const cfg: DelayNodeConfig = selectedNode.delay ?? { delayMs: '1000' };
                  return (
                    <>
                      <InspectorSection
                        title="延时等待配置"
                        badge={`${cfg.delayMs} ms`}
                        open={isSectionOpen('delay.basic')}
                        onToggle={() => toggleInspectorSection('delay.basic')}
                      >
                        <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                          <span className="section-label" style={{ marginBottom: 0 }}>
                            延时等待时长 (ms，支持变量表达式)
                          </span>
                          <VariableInput
                            mono
                            value={cfg.delayMs}
                            options={allVariableOptions}
                            placeholder="如：3000 或 {{inputs.env.waitMs}}"
                            onChange={(delayMs) => updateSelectedNode({ delay: { delayMs } })}
                          />
                        </label>
                        <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
                          {['500', '1000', '3000', '5000', '15000', '60000'].map((ms) => (
                            <button
                              key={ms}
                              type="button"
                              className="token-chip"
                              onClick={() => updateSelectedNode({ delay: { delayMs: ms } })}
                            >
                              {Number(ms) >= 1000 ? `${Number(ms) / 1000}s` : `${ms}ms`}
                            </button>
                          ))}
                        </div>
                      </InspectorSection>
                      {selectedRunState && (
                        <InspectorSection
                          title="执行状态"
                          badge={statusBadge(selectedRunState)}
                          open={isSectionOpen('delay.result')}
                          onToggle={() => toggleInspectorSection('delay.result')}
                        >
                          {selectedRunState.error && (
                            <div className="pill danger" style={{ borderRadius: 6 }}>{selectedRunState.error}</div>
                          )}
                        </InspectorSection>
                      )}
                    </>
                  );
                })()}

                {selectedNode.kind === 'sub_flow' && (() => {
                  const cfg: SubFlowNodeConfig = selectedNode.subFlow ?? { flowId: '' };
                  const targetFlow = project.flows.find((f) => f.id === cfg.flowId && f.id !== flow.id) || null;
                  const targetSnap = targetFlow ? latestRuns[targetFlow.id] : undefined;
                  return (
                    <>
                      <InspectorSection
                        title="目标子流程配置"
                        badge={targetFlow ? `${targetFlow.nodes.length} 节点` : '未选择'}
                        open={isSectionOpen('subflow.basic')}
                        onToggle={() => toggleInspectorSection('subflow.basic')}
                        actions={
                          targetFlow ? (
                            <button
                              type="button"
                              className="btn btn-xs"
                              title="切换到此子流程画布"
                              onClick={() => {
                                onUpdateProject((proj) => ({ ...proj, activeFlowId: targetFlow.id }));
                                setSelectedNodeId(null);
                              }}
                            >
                              <ExternalLink size={11} /> 打开
                            </button>
                          ) : undefined
                        }
                      >
                        <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                          <span className="section-label" style={{ marginBottom: 0 }}>
                            目标公共子流程（自动继承 env / secrets 并防止环路）
                          </span>
                          <select
                            className="field-select"
                            value={cfg.flowId}
                            onChange={(e) => {
                              const hit = project.flows.find((f) => f.id === e.target.value && f.id !== flow.id);
                              updateSelectedNode({
                                subFlow: { flowId: e.target.value },
                                title: hit ? `子流程：${hit.name}` : selectedNode.title,
                              });
                            }}
                          >
                            <option value="">请选择子流程…</option>
                            {inspectorFlowGroups.map((group) => (
                              <optgroup key={group.label} label={group.label}>
                                {group.flows.map((f) => (
                                  <option key={f.id} value={f.id}>
                                    {f.name} ({f.nodes.length} 节点)
                                  </option>
                                ))}
                              </optgroup>
                            ))}
                          </select>
                        </label>
                        {targetFlow && (
                          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6, fontSize: 11, color: 'var(--orbit-subtext)' }}>
                            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                              {targetSnap && <span className={`flow-status-dot ${targetSnap.status}`} />}
                              目录：{normalizeFolderPath(targetFlow.folder) || '根目录'}
                            </span>
                            <button
                              type="button"
                              className="btn btn-xs"
                              onClick={() => {
                                onUpdateProject((proj) => ({ ...proj, activeFlowId: targetFlow.id }));
                                setSelectedNodeId(null);
                              }}
                            >
                              <ExternalLink size={11} /> 打开此子流程
                            </button>
                          </div>
                        )}
                        <div style={{ fontSize: 11, color: 'var(--orbit-subtext)' }}>
                          下游可通过 <code>{`{{inputs.nodes.${selectedNode.key}.<子节点key>.<字段>}}`}</code> 引用子流程输出，或直接引用不冲突的子节点 key。
                        </div>
                      </InspectorSection>
                      {selectedRunState && (
                        <InspectorSection
                          title="执行状态与汇总输出"
                          badge={statusBadge(selectedRunState)}
                          open={isSectionOpen('subflow.result')}
                          onToggle={() => toggleInspectorSection('subflow.result')}
                        >
                          {selectedRunState.error && (
                            <div className="pill danger" style={{ borderRadius: 6 }}>{selectedRunState.error}</div>
                          )}
                          {selectedRunState.attempts[0]?.bodyPreview && (
                            <pre className="code-pre" style={{ maxHeight: 180, fontSize: 10 }}>
                              {selectedRunState.attempts[0].responseBody || selectedRunState.attempts[0].bodyPreview}
                            </pre>
                          )}
                        </InspectorSection>
                      )}
                    </>
                  );
                })()}

                {selectedNode.kind === 'ssh_exec' && (() => {
                  const cfg: SshNodeConfig = selectedNode.ssh ?? {
                    serverId: null,
                    command: '',
                    timeoutMs: 15000,
                    assertions: [],
                  };
                  const updateSsh = (patch: Partial<SshNodeConfig>) => {
                    updateSelectedNode({ ssh: { ...cfg, ...patch } });
                  };
                  const assertBadge = `断言 ${cfg.assertions.filter((a) => a.enabled).length}${selectedNode.polling.enabled ? ' · 轮询' : ''}`;
                  return (
                    <>
                      <InspectorSection
                        title="目标主机与命令"
                        badge={`${cfg.timeoutMs} ms`}
                        open={isSectionOpen('ssh.basic')}
                        onToggle={() => toggleInspectorSection('ssh.basic')}
                      >
                        <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                          <span className="section-label" style={{ marginBottom: 0 }}>目标 SSH 主机</span>
                          <select
                            className="field-select"
                            value={cfg.serverId ?? ''}
                            onChange={(e) => updateSsh({ serverId: e.target.value || null })}
                          >
                            <option value="">使用编排默认出口主机</option>
                            {servers.map((srv) => (
                              <option key={srv.id} value={srv.id}>
                                {srv.name} ({srv.host})
                              </option>
                            ))}
                          </select>
                        </label>
                        <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                          <span className="section-label" style={{ marginBottom: 0 }}>远端命令（支持上游变量）</span>
                          <textarea
                            className="code-editor"
                            style={{ minHeight: 110 }}
                            value={cfg.command}
                            placeholder="如：kubectl get pods -n {{inputs.env.k8sNamespace}}"
                            onChange={(e) => updateSsh({ command: e.target.value })}
                          />
                        </label>
                        <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                          <span style={{ fontSize: 11, color: 'var(--orbit-subtext)' }}>超时时间 (ms)</span>
                          <input
                            type="number"
                            className="field-input"
                            style={{ width: 110 }}
                            value={cfg.timeoutMs}
                            onChange={(e) => updateSsh({ timeoutMs: Math.max(1000, Number(e.target.value) || 15000) })}
                          />
                        </label>
                      </InspectorSection>

                      <InspectorSection
                        title="断言与定时轮询"
                        badge={assertBadge}
                        open={isSectionOpen('ssh.assert')}
                        onToggle={() => toggleInspectorSection('ssh.assert')}
                      >
                        <div>
                          <div className="section-label"><span>命令输出断言（留空默认 exitCode == 0）</span></div>
                          <AssertionsEditor
                            rules={cfg.assertions}
                            onChange={(assertions) => updateSsh({ assertions })}
                          />
                        </div>
                        <div style={{ borderTop: '1px solid var(--orbit-border)', paddingTop: 8, display: 'flex', flexDirection: 'column', gap: 8 }}>
                          <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', fontWeight: 600 }}>
                            <span>原生定时轮询探测</span>
                            <input
                              type="checkbox"
                              checked={selectedNode.polling.enabled}
                              onChange={(e) =>
                                updateSelectedNode({ polling: { ...selectedNode.polling, enabled: e.target.checked } })
                              }
                            />
                          </label>
                          {selectedNode.polling.enabled && (
                            <>
                              <div style={{ display: 'grid', gridTemplateColumns: 'minmax(0, 1fr) minmax(0, 1fr)', gap: 6 }}>
                                <input
                                  type="number"
                                  className="field-input"
                                  value={selectedNode.polling.intervalMs}
                                  onChange={(e) =>
                                    updateSelectedNode({ polling: { ...selectedNode.polling, intervalMs: Math.max(100, Number(e.target.value) || 1500) } })
                                  }
                                />
                                <input
                                  type="number"
                                  className="field-input"
                                  value={selectedNode.polling.maxAttempts}
                                  onChange={(e) =>
                                    updateSelectedNode({ polling: { ...selectedNode.polling, maxAttempts: Math.max(1, Number(e.target.value) || 10) } })
                                  }
                                />
                              </div>
                              <AssertionsEditor
                                addLabel="添加就绪条件"
                                rules={selectedNode.polling.untilAssertions}
                                onChange={(untilAssertions) =>
                                  updateSelectedNode({ polling: { ...selectedNode.polling, untilAssertions } })
                                }
                              />
                              <AssertionsEditor
                                addLabel="添加立停条件"
                                rules={selectedNode.polling.failFastAssertions}
                                onChange={(failFastAssertions) =>
                                  updateSelectedNode({ polling: { ...selectedNode.polling, failFastAssertions } })
                                }
                              />
                            </>
                          )}
                        </div>
                      </InspectorSection>

                      {selectedRunState && (
                        <InspectorSection
                          title="执行结果与轮询轨迹"
                          badge={statusBadge(selectedRunState)}
                          open={isSectionOpen('ssh.result')}
                          onToggle={() => toggleInspectorSection('ssh.result')}
                        >
                          {selectedRunState.error && (
                            <div className="pill danger" style={{ borderRadius: 6 }}>{selectedRunState.error}</div>
                          )}
                          {selectedRunState.attempts.map((att) => {
                            const attKey = `${selectedNode.id}-${att.attempt}`;
                            const panel = expandedAttemptPanels[attKey] ?? 'none';
                            return (
                              <div key={att.attempt} className="attempt-card">
                                <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                                  <span>#{att.attempt} · 状态 {att.status ?? '-'}</span>
                                  <span>{att.durationMs} ms · {att.passed ? '通过' : '失败'}</span>
                                </div>
                                <div className="attempt-actions">
                                  {att.sentRequest && (
                                    <button
                                      type="button"
                                      className={`btn btn-xs ${panel === 'req' ? 'btn-primary' : ''}`}
                                      onClick={() => toggleAttemptPanel(attKey, 'req')}
                                    >
                                      <Terminal size={10} /> 实际命令
                                    </button>
                                  )}
                                  {att.responseBody && (
                                    <button
                                      type="button"
                                      className={`btn btn-xs ${panel === 'resp' ? 'btn-primary' : ''}`}
                                      onClick={() => toggleAttemptPanel(attKey, 'resp')}
                                    >
                                      完整输出
                                    </button>
                                  )}
                                </div>
                                {panel === 'req' && att.sentRequest && (
                                  <SentRequestPanel compact snapshot={att.sentRequest} onToast={onToast} />
                                )}
                                {panel === 'resp' && att.responseBody && (
                                  <pre className="code-pre" style={{ padding: 6, fontSize: 10, maxHeight: 280 }}>
                                    {formatMaybeJson(att.responseBody)}
                                  </pre>
                                )}
                              </div>
                            );
                          })}
                        </InspectorSection>
                      )}
                    </>
                  );
                })()}

                {selectedNode.kind === 'db_query' && (() => {
                  const cfg: DbNodeConfig = selectedNode.db ?? {
                    connectionId: null,
                    sql: '',
                    readOnly: true,
                    timeoutMs: 15000,
                    maxRows: 100,
                    assertions: [],
                  };
                  const updateDb = (patch: Partial<DbNodeConfig>) => {
                    updateSelectedNode({ db: { ...cfg, ...patch } });
                  };
                  return (
                    <>
                      <InspectorSection
                        title="数据库连接与 SQL"
                        badge={cfg.readOnly ? '只读' : '读写'}
                        open={isSectionOpen('db.basic')}
                        onToggle={() => toggleInspectorSection('db.basic')}
                        actions={
                          <button type="button" className="btn btn-xs" onClick={onOpenDbModal}>
                            管理数据库
                          </button>
                        }
                      >
                        <select
                          className="field-select"
                          value={cfg.connectionId ?? ''}
                          onChange={(e) => updateDb({ connectionId: e.target.value || null })}
                        >
                          <option value="">请选择数据库连接…</option>
                          {(project.dbConnections ?? []).map((c) => (
                            <option key={c.id} value={c.id}>
                              [{c.engine}] {c.name}
                            </option>
                          ))}
                        </select>
                        <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                          <span style={{ fontSize: 11, fontWeight: 600 }}>安全模式</span>
                          <select
                            className="field-select"
                            value={cfg.readOnly ? 'ro' : 'rw'}
                            onChange={(e) => updateDb({ readOnly: e.target.value === 'ro' })}
                          >
                            <option value="ro">只读查询（推荐，仅允许 SELECT/SHOW）</option>
                            <option value="rw">读写 / 数据清理模式</option>
                          </select>
                        </label>
                        <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                          <span className="section-label" style={{ marginBottom: 0 }}>SQL 语句（支持上游与 env 变量）</span>
                          <textarea
                            className="code-editor"
                            style={{ minHeight: 115 }}
                            value={cfg.sql}
                            placeholder="如：SELECT status FROM chains WHERE id = '{{inputs.nodes.deploy.chainId}}'"
                            onChange={(e) => updateDb({ sql: e.target.value })}
                          />
                        </label>
                      </InspectorSection>

                      <InspectorSection
                        title="结果断言与自动提取"
                        badge={`断言 ${cfg.assertions.filter((a) => a.enabled).length} · 提取 ${autoExtractedFields.length}`}
                        open={isSectionOpen('db.assert')}
                        onToggle={() => toggleInspectorSection('db.assert')}
                      >
                        <div>
                          <div className="section-label"><span>结果断言（例如 firstRow.status == RUNNING）</span></div>
                          <AssertionsEditor
                            rules={cfg.assertions}
                            onChange={(assertions) => updateDb({ assertions })}
                          />
                        </div>
                        {autoExtractedFields.length > 0 && (
                          <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                            <div className="section-label" style={{ marginBottom: 0 }}>
                              <span>响应变量（自动提取 · {autoExtractedFields.length} 项）</span>
                            </div>
                            <div className="auto-extract-list">
                              {autoExtractedFields.map((field) => (
                                <button
                                  key={field.path}
                                  type="button"
                                  className="auto-extract-row"
                                  onClick={() => {
                                    copyText(field.expression);
                                    onToast(`已复制 ${field.expression}`);
                                  }}
                                >
                                  <div className="auto-extract-row-top">
                                    <span className="auto-extract-name">{field.fieldName}</span>
                                    <span className="auto-extract-value">{field.previewValue}</span>
                                  </div>
                                  <div className="auto-extract-path">{field.path}</div>
                                </button>
                              ))}
                            </div>
                          </div>
                        )}
                      </InspectorSection>

                      {selectedRunState && (
                        <InspectorSection
                          title="执行结果与轮询轨迹"
                          badge={statusBadge(selectedRunState)}
                          open={isSectionOpen('db.result')}
                          onToggle={() => toggleInspectorSection('db.result')}
                        >
                          {selectedRunState.error && (
                            <div className="pill danger" style={{ borderRadius: 6 }}>{selectedRunState.error}</div>
                          )}
                          {selectedRunState.attempts.map((att) => {
                            const attKey = `${selectedNode.id}-${att.attempt}`;
                            const panel = expandedAttemptPanels[attKey] ?? 'none';
                            return (
                              <div key={att.attempt} className="attempt-card">
                                <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                                  <span>#{att.attempt} · SQL</span>
                                  <span>{att.durationMs} ms · {att.passed ? '通过' : '失败'}</span>
                                </div>
                                <div className="attempt-actions">
                                  {att.sentRequest && (
                                    <button
                                      type="button"
                                      className={`btn btn-xs ${panel === 'req' ? 'btn-primary' : ''}`}
                                      onClick={() => toggleAttemptPanel(attKey, 'req')}
                                    >
                                      <Terminal size={10} /> 实际 SQL
                                    </button>
                                  )}
                                  {att.responseBody && (
                                    <button
                                      type="button"
                                      className={`btn btn-xs ${panel === 'resp' ? 'btn-primary' : ''}`}
                                      onClick={() => toggleAttemptPanel(attKey, 'resp')}
                                    >
                                      完整结果
                                    </button>
                                  )}
                                </div>
                                {panel === 'req' && att.sentRequest && (
                                  <SentRequestPanel compact snapshot={att.sentRequest} onToast={onToast} />
                                )}
                                {panel === 'resp' && att.responseBody && (
                                  <pre className="code-pre" style={{ padding: 6, fontSize: 10, maxHeight: 280 }}>
                                    {formatMaybeJson(att.responseBody)}
                                  </pre>
                                )}
                              </div>
                            );
                          })}
                        </InspectorSection>
                      )}
                    </>
                  );
                })()}

                {selectedNode.kind === 'api_step' && selectedSpec && (() => {
                  const enabledParamsCount = selectedSpec.params.filter((p) => p.enabled && p.key.trim()).length;
                  const enabledHeadersCount = selectedSpec.headers.filter((h) => h.enabled && h.key.trim()).length;
                  const paramParts: string[] = [];
                  if (enabledParamsCount > 0) paramParts.push(`Query ${enabledParamsCount}`);
                  if (enabledHeadersCount > 0) paramParts.push(`Header ${enabledHeadersCount}`);
                  if (selectedSpec.auth.kind !== 'none') paramParts.push(`Auth`);
                  if (selectedSpec.bodyMode !== 'none') paramParts.push(selectedSpec.bodyMode.toUpperCase());
                  const paramsBadge = paramParts.length > 0 ? paramParts.join(' · ') : '空';
                  const enabledAssertionsCount = selectedSpec.assertions.filter((a) => a.enabled).length;
                  const totalVarsCount =
                    forEachItemOptions.length + envTokens.length + upstreamNodeTokens.length + jsTokens.length;
                  const advParts: string[] = [];
                  if (selectedNode.forEach?.enabled) advParts.push('For-Each');
                  if (selectedNode.polling.enabled) advParts.push('轮询');
                  if (selectedSpec.preScript || selectedSpec.postScript) advParts.push('Hook');
                  const advBadge = advParts.length > 0 ? advParts.join(' · ') : '未启用';
                  return (
                    <>
                      <InspectorSection
                        title="基础与请求地址"
                        badge={selectedSpec.method}
                        open={isSectionOpen('api.basic')}
                        onToggle={() => toggleInspectorSection('api.basic')}
                      >
                        <div style={{ display: 'flex', flexDirection: 'column', gap: 5, padding: 7, borderRadius: 6, background: 'var(--orbit-surface)', border: '1px solid var(--orbit-border)' }}>
                          <div className="section-label" style={{ marginBottom: 0 }}>
                            <span>从当前项目 API 库导入 / 覆盖</span>
                            {linkedSourceReq && (
                              <button
                                type="button"
                                className="btn btn-xs"
                                onClick={() => applyApiToSelectedNode(linkedSourceReq)}
                                title="用 API 库中最新定义同步覆盖此节点"
                              >
                                <RefreshCw size={10} /> 同步源接口
                              </button>
                            )}
                          </div>
                          <select
                            className="field-select"
                            value={selectedNode.refRequestId ?? ''}
                            onChange={(e) => {
                              const hit = project.requests.find((r) => r.id === e.target.value);
                              if (hit) applyApiToSelectedNode(hit);
                            }}
                          >
                            <option value="">选择项目接口一键导入…</option>
                            {inspectorApiGroups.map((group) => (
                              <optgroup key={group.label} label={group.label}>
                                {group.requests.map((r) => (
                                  <option key={r.id} value={r.id}>
                                    [{r.method}] {r.name}
                                  </option>
                                ))}
                              </optgroup>
                            ))}
                          </select>
                        </div>

                        <div style={{ display: 'flex', gap: 6, alignItems: 'flex-end' }}>
                          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, flex: 1 }}>
                            <span className="section-label" style={{ marginBottom: 0 }}>所属并行组</span>
                            <select
                              className="field-select"
                              value={selectedNode.parentId ?? ''}
                              onChange={(e) => {
                                const nextParent = e.target.value || null;
                                updateSelectedNode({
                                  parentId: nextParent,
                                  position: nextParent ? { x: GROUP_PAD_X, y: GROUP_HEADER_H } : { x: 380, y: 200 },
                                });
                              }}
                            >
                              <option value="">独立顶层节点</option>
                              {flow.nodes
                                .filter((n) => n.kind === 'parallel_group')
                                .map((g) => (
                                  <option key={g.id} value={g.id}>
                                    {g.title} [{g.key}]
                                  </option>
                                ))}
                            </select>
                          </label>
                          {selectedNode.parentId && (
                            <div style={{ display: 'flex', gap: 3 }}>
                              <button
                                type="button"
                                className="btn btn-xs"
                                title="组内上移"
                                onClick={() => moveChildOrder(selectedNode.id, -1)}
                              >
                                <ArrowUp size={12} />
                              </button>
                              <button
                                type="button"
                                className="btn btn-xs"
                                title="组内下移"
                                onClick={() => moveChildOrder(selectedNode.id, 1)}
                              >
                                <ArrowDown size={12} />
                              </button>
                            </div>
                          )}
                        </div>

                        <div style={{ display: 'grid', gridTemplateColumns: '84px minmax(0, 1fr) auto', gap: 6 }}>
                          <select
                            className="field-select"
                            style={{ fontWeight: 700, color: methodColor(selectedSpec.method) }}
                            value={selectedSpec.method}
                            onChange={(e) => updateSelectedSpec({ method: e.target.value })}
                          >
                            {['GET', 'POST', 'PUT', 'PATCH', 'DELETE'].map((m) => (
                              <option key={m} value={m}>
                                {m}
                              </option>
                            ))}
                          </select>
                          <input
                            className="field-input"
                            style={{ fontFamily: 'var(--orbit-font-mono)' }}
                            value={selectedSpec.url}
                            placeholder="{{inputs.env.baseUrl}}/..."
                            onChange={(e) => updateSelectedSpec({ url: e.target.value })}
                          />
                          <button
                            type="button"
                            className={`btn btn-xs ${curlPreviewOpen ? 'btn-primary' : ''}`}
                            disabled={curlPreviewLoading}
                            onClick={handlePreviewNodeCurl}
                            title="按当前环境与最近上游输出预览实际 cURL（不发网络请求）"
                          >
                            <Terminal size={11} /> {curlPreviewLoading ? '…' : '预览 cURL'}
                          </button>
                        </div>
                        {curlPreviewOpen && curlPreviewSnap && (
                          <div className="preview-inline-box">
                            <div className="section-label" style={{ marginBottom: 0 }}>
                              <span>运行前 cURL 预览（基于当前环境与最近上游上下文）</span>
                              <button
                                type="button"
                                className="btn btn-ghost btn-xs"
                                onClick={() => setCurlPreviewOpen(false)}
                              >
                                <X size={11} />
                              </button>
                            </div>
                            <SentRequestPanel compact snapshot={curlPreviewSnap} onToast={onToast} />
                          </div>
                        )}
                      </InspectorSection>

                      <InspectorSection
                        title="变量拾取"
                        badge={`${totalVarsCount} 项`}
                        open={isSectionOpen('api.vars')}
                        onToggle={() => toggleInspectorSection('api.vars')}
                      >
                        <div style={{ fontSize: 10.5, color: 'var(--orbit-subtext)' }}>
                          点击芯片插入当前请求 Body（JSON/Raw）或 URL：
                        </div>
                        {forEachItemOptions.length > 0 && (
                          <>
                            <span style={{ fontSize: 10, color: 'var(--orbit-subtext)' }}>For-Each 当前遍历项</span>
                            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4, maxHeight: 68, overflowY: 'auto' }}>
                              {forEachItemOptions.slice(0, 14).map((opt) => (
                                <button key={opt.expression} type="button" className="token-chip" onClick={() => insertToken(opt.expression)}>
                                  {opt.expression}
                                </button>
                              ))}
                            </div>
                          </>
                        )}
                        {envTokens.length > 0 && (
                          <>
                            <span style={{ fontSize: 10, color: 'var(--orbit-subtext)' }}>环境变量 (env)</span>
                            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4, maxHeight: 64, overflowY: 'auto' }}>
                              {envTokens.slice(0, 12).map((tok) => (
                                <button key={tok} type="button" className="token-chip" onClick={() => insertToken(tok)}>
                                  {tok}
                                </button>
                              ))}
                            </div>
                          </>
                        )}
                        {upstreamNodeTokens.length > 0 && (
                          <>
                            <span style={{ fontSize: 10, color: 'var(--orbit-subtext)' }}>上游父/祖先节点</span>
                            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4, maxHeight: 74, overflowY: 'auto' }}>
                              {upstreamNodeTokens.slice(0, 14).map((tok) => (
                                <button key={tok} type="button" className="token-chip" onClick={() => insertToken(tok)}>
                                  {tok}
                                </button>
                              ))}
                            </div>
                          </>
                        )}
                        {jsTokens.length > 0 && (
                          <>
                            <span style={{ fontSize: 10, color: 'var(--orbit-subtext)' }}>JS 脚本库（项目 + 全局）</span>
                            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4, maxHeight: 74, overflowY: 'auto' }}>
                              {jsTokens.slice(0, 14).map((tok) => (
                                <button key={tok} type="button" className="token-chip" onClick={() => insertToken(tok)}>
                                  {tok}
                                </button>
                              ))}
                            </div>
                          </>
                        )}
                        {totalVarsCount === 0 && (
                          <div style={{ fontSize: 11, color: 'var(--orbit-subtext)' }}>
                            当前暂无可插入的环境变量、上游节点或脚本变量。
                          </div>
                        )}
                      </InspectorSection>

                      <InspectorSection
                        title="请求参数与鉴权"
                        badge={paramsBadge}
                        open={isSectionOpen('api.params')}
                        onToggle={() => toggleInspectorSection('api.params')}
                      >
                        <div>
                          <div className="section-label"><span>Query 参数</span></div>
                          <KvEditor
                            items={selectedSpec.params}
                            valuePlaceholder="固定值，或点右侧 ⌄ 选择变量"
                            variableOptions={allVariableOptions}
                            onChange={(params) => updateSelectedSpec({ params })}
                          />
                        </div>

                        <div>
                          <div className="section-label"><span>请求头</span></div>
                          <KvEditor
                            items={selectedSpec.headers}
                            keyPlaceholder="Header 名称"
                            valuePlaceholder="Header 值（或点右侧 ⌄ 选择变量）"
                            variableOptions={allVariableOptions}
                            onChange={(headers) => updateSelectedSpec({ headers })}
                          />
                        </div>

                        <div>
                          <div className="section-label"><span>授权 (Auth)</span></div>
                          <select
                            className="field-select"
                            style={{ width: '100%', marginBottom: 6 }}
                            value={selectedSpec.auth.kind}
                            onChange={(e) =>
                              updateSelectedSpec({
                                auth: { ...selectedSpec.auth, kind: e.target.value as ApiRequestSpec['auth']['kind'] },
                              })
                            }
                          >
                            <option value="inherit">继承目录 / 项目公共鉴权</option>
                            <option value="none">无认证</option>
                            <option value="bearer">Bearer Token</option>
                            <option value="basic">Basic Auth</option>
                            <option value="apikey">API Key</option>
                          </select>
                          {selectedSpec.auth.kind === 'bearer' && (
                            <VariableInput
                              mono
                              value={selectedSpec.auth.token}
                              placeholder="{{inputs.nodes.login.data.token}}"
                              preferKey="token"
                              options={allVariableOptions}
                              onChange={(token) =>
                                updateSelectedSpec({ auth: { ...selectedSpec.auth, token } })
                              }
                            />
                          )}
                          {selectedSpec.auth.kind === 'apikey' && (
                            <div style={{ display: 'grid', gridTemplateColumns: '110px minmax(0, 1fr)', gap: 6 }}>
                              <input
                                className="field-input"
                                style={{ fontFamily: 'var(--orbit-font-mono)' }}
                                value={selectedSpec.auth.apiKeyName}
                                placeholder="Authorization"
                                onChange={(e) =>
                                  updateSelectedSpec({
                                    auth: { ...selectedSpec.auth, apiKeyName: e.target.value },
                                  })
                                }
                              />
                              <VariableInput
                                mono
                                value={selectedSpec.auth.apiKeyValue}
                                placeholder="{{inputs.nodes.login.data.token}}"
                                preferKey={selectedSpec.auth.apiKeyName || 'token'}
                                options={allVariableOptions}
                                onChange={(apiKeyValue) =>
                                  updateSelectedSpec({
                                    auth: { ...selectedSpec.auth, apiKeyValue },
                                  })
                                }
                              />
                            </div>
                          )}
                        </div>

                        <div>
                          <div className="section-label"><span>请求体模式</span></div>
                          <select
                            className="field-select"
                            style={{ width: '100%', marginBottom: 6 }}
                            value={selectedSpec.bodyMode}
                            onChange={(e) =>
                              updateSelectedSpec({ bodyMode: e.target.value as ApiRequestSpec['bodyMode'] })
                            }
                          >
                            <option value="none">无 Body</option>
                            <option value="json">JSON</option>
                            <option value="raw">Raw 文本</option>
                            <option value="urlencoded">x-www-form-urlencoded</option>
                            <option value="formdata">form-data (@文件路径)</option>
                          </select>
                          {(selectedSpec.bodyMode === 'json' || selectedSpec.bodyMode === 'raw') && (
                            <textarea
                              className="code-editor"
                              style={{ minHeight: 110 }}
                              value={selectedSpec.bodyText}
                              onChange={(e) => updateSelectedSpec({ bodyText: e.target.value })}
                            />
                          )}
                          {(selectedSpec.bodyMode === 'urlencoded' || selectedSpec.bodyMode === 'formdata') && (
                            <KvEditor
                              items={selectedSpec.bodyForm}
                              keyPlaceholder="字段名"
                              valuePlaceholder={
                                selectedSpec.bodyMode === 'formdata'
                                  ? '字段值，上传文件填 @/本地绝对路径'
                                  : '字段值'
                              }
                              variableOptions={allVariableOptions}
                              onChange={(bodyForm) => updateSelectedSpec({ bodyForm })}
                            />
                          )}
                        </div>
                      </InspectorSection>

                      <InspectorSection
                        title="门禁断言与响应提取"
                        badge={`门禁 ${enabledAssertionsCount} · 提取 ${autoExtractedFields.length}`}
                        open={isSectionOpen('api.assert')}
                        onToggle={() => toggleInspectorSection('api.assert')}
                      >
                        <div>
                          <div className="section-label"><span>条件门禁断言（通过才放行 pass 分支）</span></div>
                          <AssertionsEditor
                            rules={selectedSpec.assertions}
                            onChange={(assertions) => updateSelectedSpec({ assertions })}
                          />
                        </div>

                        <div style={{ borderTop: '1px solid var(--orbit-border)', paddingTop: 8, display: 'flex', flexDirection: 'column', gap: 6 }}>
                          <div className="section-label" style={{ marginBottom: 0 }}>
                            <span>响应变量（自动提取）</span>
                            <span className={`pill ${autoExtractedFields.length > 0 ? 'success' : ''}`} style={{ fontSize: 10 }}>
                              {autoExtractedFields.length > 0
                                ? `已提取 ${autoExtractedFields.length} 项`
                                : '运行后自动提取'}
                            </span>
                          </div>
                          {autoExtractedFields.length > 0 ? (
                            <div className="auto-extract-list">
                              {autoExtractedFields.map((field) => (
                                <button
                                  key={field.path}
                                  type="button"
                                  className="auto-extract-row"
                                  title={`点击复制 ${field.expression}`}
                                  onClick={() => {
                                    copyText(field.expression);
                                    onToast(`已复制 ${field.expression}`);
                                  }}
                                >
                                  <div className="auto-extract-row-top">
                                    <span className="auto-extract-name">{field.fieldName}</span>
                                    <span className="auto-extract-value">{field.previewValue}</span>
                                    <Copy size={11} className="auto-extract-copy" />
                                  </div>
                                  <div className="auto-extract-path">{field.path}</div>
                                </button>
                              ))}
                            </div>
                          ) : (
                            <div style={{ fontSize: 11, color: 'var(--orbit-subtext)' }}>
                              节点运行后自动提取全部 JSON 字段供下游下拉选择，无需手动配置
                            </div>
                          )}
                          <button
                            type="button"
                            className="btn btn-ghost btn-xs"
                            style={{ alignSelf: 'flex-start', paddingLeft: 2 }}
                            onClick={() => setShowCustomExtractors((v) => !v)}
                          >
                            {showCustomExtractors ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
                            自定义提取别名（可选{selectedSpec.extractors.length > 0 ? ` · ${selectedSpec.extractors.length}` : ''}）
                          </button>
                          {showCustomExtractors && (
                            <ExtractorsEditor
                              extractors={selectedSpec.extractors}
                              onChange={(extractors) => updateSelectedSpec({ extractors })}
                            />
                          )}
                        </div>
                      </InspectorSection>

                      <InspectorSection
                        title="高级控制"
                        badge={advBadge}
                        open={isSectionOpen('api.advanced')}
                        onToggle={() => toggleInspectorSection('api.advanced')}
                      >
                        <div style={{ display: 'flex', flexDirection: 'column', gap: 6, padding: 7, borderRadius: 6, background: 'var(--orbit-surface)', border: '1px solid var(--orbit-border)' }}>
                          <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', fontWeight: 600 }}>
                            <span>For-Each 动态列表遍历</span>
                            <input
                              type="checkbox"
                              checked={Boolean(selectedNode.forEach?.enabled)}
                              onChange={(e) => {
                                const cur: ForEachPolicy = selectedNode.forEach ?? emptyForEach();
                                updateSelectedNode({
                                  forEach: { ...cur, enabled: e.target.checked },
                                });
                              }}
                            />
                          </label>
                          {selectedNode.forEach?.enabled && (() => {
                            const fe: ForEachPolicy = selectedNode.forEach;
                            const updateFe = (patch: Partial<ForEachPolicy>) =>
                              updateSelectedNode({ forEach: { ...fe, ...patch } });
                            return (
                              <>
                                <label style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
                                  <span style={{ fontSize: 10.5, color: 'var(--orbit-subtext)' }}>
                                    源数组表达式（支持 JS 脚本或上游节点数组）
                                  </span>
                                  <VariableInput
                                    mono
                                    value={fe.itemsExpr}
                                    options={[...upstreamOptions, ...jsOptions, ...envOptions]}
                                    placeholder="如：{{json:inputs.nodes.step_1.data.items}}"
                                    onChange={(itemsExpr) => updateFe({ itemsExpr })}
                                  />
                                </label>
                                <div style={{ display: 'grid', gridTemplateColumns: 'minmax(0, 1fr) 78px minmax(0, 1fr)', gap: 6 }}>
                                  <label style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
                                    <span style={{ fontSize: 10.5, color: 'var(--orbit-subtext)' }}>元素变量名</span>
                                    <input
                                      className="field-input"
                                      style={{ fontFamily: 'var(--orbit-font-mono)' }}
                                      value={fe.itemVar}
                                      placeholder="item"
                                      onChange={(e) => updateFe({ itemVar: e.target.value })}
                                    />
                                  </label>
                                  <label style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
                                    <span style={{ fontSize: 10.5, color: 'var(--orbit-subtext)' }}>最大并发</span>
                                    <input
                                      type="number"
                                      className="field-input"
                                      min={1}
                                      max={32}
                                      value={fe.maxConcurrency}
                                      onChange={(e) =>
                                        updateFe({
                                          maxConcurrency: Math.min(32, Math.max(1, Number(e.target.value) || 4)),
                                        })
                                      }
                                    />
                                  </label>
                                  <label style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
                                    <span style={{ fontSize: 10.5, color: 'var(--orbit-subtext)' }}>失败策略</span>
                                    <select
                                      className="field-select"
                                      value={fe.failurePolicy}
                                      onChange={(e) =>
                                        updateFe({ failurePolicy: e.target.value as 'fail_fast' | 'wait_all' })
                                      }
                                    >
                                      <option value="fail_fast">失败快停</option>
                                      <option value="wait_all">全部完成</option>
                                    </select>
                                  </label>
                                </div>
                              </>
                            );
                          })()}
                        </div>

                        <div style={{ display: 'flex', flexDirection: 'column', gap: 8, padding: 7, borderRadius: 6, background: 'var(--orbit-surface)', border: '1px solid var(--orbit-border)' }}>
                          <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', fontWeight: 600 }}>
                            <span>原生定时轮询探测</span>
                            <input
                              type="checkbox"
                              checked={selectedNode.polling.enabled}
                              onChange={(e) =>
                                updateSelectedNode({
                                  polling: { ...selectedNode.polling, enabled: e.target.checked },
                                })
                              }
                            />
                          </label>
                          {selectedNode.polling.enabled && (
                            <>
                              <div style={{ display: 'grid', gridTemplateColumns: 'minmax(0, 1fr) minmax(0, 1fr)', gap: 6 }}>
                                <label style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
                                  <span style={{ fontSize: 10.5, color: 'var(--orbit-subtext)' }}>间隔 (ms)</span>
                                  <input
                                    type="number"
                                    className="field-input"
                                    value={selectedNode.polling.intervalMs}
                                    onChange={(e) =>
                                      updateSelectedNode({
                                        polling: {
                                          ...selectedNode.polling,
                                          intervalMs: Math.max(100, Number(e.target.value) || 1500),
                                        },
                                      })
                                    }
                                  />
                                </label>
                                <label style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
                                  <span style={{ fontSize: 10.5, color: 'var(--orbit-subtext)' }}>最大次数</span>
                                  <input
                                    type="number"
                                    className="field-input"
                                    value={selectedNode.polling.maxAttempts}
                                    onChange={(e) =>
                                      updateSelectedNode({
                                        polling: {
                                          ...selectedNode.polling,
                                          maxAttempts: Math.max(1, Number(e.target.value) || 10),
                                        },
                                      })
                                    }
                                  />
                                </label>
                              </div>
                              <div>
                                <div className="section-label"><span>就绪放行条件 (Until)</span></div>
                                <AssertionsEditor
                                  addLabel="添加就绪条件"
                                  rules={selectedNode.polling.untilAssertions}
                                  onChange={(untilAssertions) =>
                                    updateSelectedNode({
                                      polling: { ...selectedNode.polling, untilAssertions },
                                    })
                                  }
                                />
                              </div>
                              <div>
                                <div className="section-label"><span>失败立停条件 (Fail-Fast)</span></div>
                                <AssertionsEditor
                                  addLabel="添加立停条件"
                                  rules={selectedNode.polling.failFastAssertions}
                                  onChange={(failFastAssertions) =>
                                    updateSelectedNode({
                                      polling: { ...selectedNode.polling, failFastAssertions },
                                    })
                                  }
                                />
                              </div>
                            </>
                          )}
                        </div>

                        <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                          <button
                            type="button"
                            className="btn btn-ghost btn-xs"
                            style={{ alignSelf: 'flex-start', paddingLeft: 2 }}
                            onClick={() => setShowStepHooks((v) => !v)}
                          >
                            {showStepHooks ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
                            前后置脚本 Hook（可选{(selectedSpec.preScript || selectedSpec.postScript) ? ' · 已配置' : ''}）
                          </button>
                          {showStepHooks && (
                            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                              <textarea
                                className="code-editor"
                                style={{ minHeight: 80 }}
                                value={selectedSpec.preScript ?? ''}
                                placeholder="前置脚本 (hw.request.setHeader / hw.env.set / pm.*)"
                                onChange={(e) => updateSelectedSpec({ preScript: e.target.value })}
                              />
                              <textarea
                                className="code-editor"
                                style={{ minHeight: 90 }}
                                value={selectedSpec.postScript ?? ''}
                                placeholder="后置脚本 (hw.extract / hw.env.set / pm.test)"
                                onChange={(e) => updateSelectedSpec({ postScript: e.target.value })}
                              />
                            </div>
                          )}
                        </div>
                      </InspectorSection>

                      {selectedRunState && (
                        <InspectorSection
                          title={selectedNode.forEach?.enabled ? 'For-Each 遍历轨迹' : '执行结果与轮询轨迹'}
                          badge={statusBadge(selectedRunState)}
                          open={isSectionOpen('api.result')}
                          onToggle={() => toggleInspectorSection('api.result')}
                        >
                          {selectedRunState.error && (
                            <div className="pill danger" style={{ borderRadius: 6, padding: '5px 8px' }}>
                              {selectedRunState.error}
                            </div>
                          )}
                          {selectedRunState.attempts.map((att) => {
                            const attKey = `${selectedNode.id}-${att.attempt}`;
                            const panel = expandedAttemptPanels[attKey] ?? 'none';
                            const sent = att.sentRequest || (att.attempt === selectedRunState.attempt ? selectedStepOutput?.sentRequest : null) || null;
                            const fullResp = att.responseBody || (att.attempt === selectedRunState.attempt ? selectedStepOutput?.bodyText : '') || att.bodyPreview;
                            const respHdrs =
                              att.responseHeaders && Object.keys(att.responseHeaders).length > 0
                                ? att.responseHeaders
                                : att.attempt === selectedRunState.attempt
                                  ? selectedStepOutput?.headers ?? {}
                                  : {};
                            const hdrOpen = Boolean(expandedRespHeaders[attKey]);
                            return (
                              <div key={att.attempt} className="attempt-card">
                                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                                  <span>
                                    {selectedNode.forEach?.enabled
                                      ? `#${att.attempt} (项 ${att.attempt - 1}) · HTTP ${att.status ?? '-'}`
                                      : `#${att.attempt} · HTTP ${att.status ?? '-'}`}
                                  </span>
                                  <span>
                                    {att.durationMs} ms ·{' '}
                                    {att.failFastHit
                                      ? '立停'
                                      : att.passed
                                        ? '通过'
                                        : selectedNode.polling.enabled
                                          ? '未就绪'
                                          : '断言未通过'}
                                  </span>
                                </div>
                                {sent?.unreplacedVars?.length ? (
                                  <div className="pill warning" style={{ borderRadius: 5, fontSize: 10 }}>
                                    <AlertTriangle size={11} /> 含 {sent.unreplacedVars.length} 个未解析变量: {sent.unreplacedVars.slice(0, 2).join(', ')}
                                  </div>
                                ) : null}
                                {att.assertions.filter((a) => !a.passed).map((a) => (
                                  <div
                                    key={a.ruleId}
                                    style={{ color: 'var(--orbit-danger)', fontSize: 10.5, wordBreak: 'break-word' }}
                                  >
                                    {a.message}
                                  </div>
                                ))}
                                <div className="attempt-actions">
                                  {sent && (
                                    <>
                                      <button
                                        type="button"
                                        className={`btn btn-xs ${panel === 'req' ? 'btn-primary' : ''}`}
                                        onClick={() => toggleAttemptPanel(attKey, 'req')}
                                      >
                                        <Terminal size={10} /> 实际请求 / cURL
                                      </button>
                                      <button
                                        type="button"
                                        className="btn btn-xs"
                                        onClick={() => {
                                          copyText(sent.curlRedacted || sent.curl);
                                          onToast('已复制脱敏 cURL 命令');
                                        }}
                                      >
                                        <Copy size={10} /> 复制 cURL
                                      </button>
                                    </>
                                  )}
                                  {fullResp && (
                                    <button
                                      type="button"
                                      className={`btn btn-xs ${panel === 'resp' ? 'btn-primary' : ''}`}
                                      onClick={() => toggleAttemptPanel(attKey, 'resp')}
                                    >
                                      完整响应
                                    </button>
                                  )}
                                </div>
                                {panel === 'req' && sent && (
                                  <SentRequestPanel compact snapshot={sent} onToast={onToast} />
                                )}
                                {panel === 'resp' && (
                                  <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
                                    {Object.keys(respHdrs).length > 0 && (
                                      <div>
                                        <button
                                          type="button"
                                          className="btn btn-ghost btn-xs"
                                          style={{ paddingLeft: 0 }}
                                          onClick={() =>
                                            setExpandedRespHeaders((prev) => ({ ...prev, [attKey]: !prev[attKey] }))
                                          }
                                        >
                                          {hdrOpen ? <ChevronDown size={11} /> : <ChevronRight size={11} />}
                                          响应头 ({Object.keys(respHdrs).length})
                                        </button>
                                        {hdrOpen && (
                                          <div className="sent-req-kv-list" style={{ marginTop: 4 }}>
                                            {Object.entries(respHdrs)
                                              .sort(([a], [b]) => a.localeCompare(b))
                                              .map(([k, v]) => (
                                              <div key={k} className="sent-req-kv-row">
                                                <span className="sent-req-k">{k}</span>
                                                <span className="sent-req-v">{v}</span>
                                              </div>
                                            ))}
                                          </div>
                                        )}
                                      </div>
                                    )}
                                    <pre className="code-pre" style={{ padding: 6, fontSize: 10, maxHeight: 320 }}>
                                      {formatMaybeJson(fullResp)}
                                    </pre>
                                  </div>
                                )}
                                {panel === 'none' && att.bodyPreview && (
                                  <pre className="code-pre" style={{ padding: 6, fontSize: 10, maxHeight: 90 }}>
                                    {att.bodyPreview}
                                  </pre>
                                )}
                              </div>
                            );
                          })}
                        </InspectorSection>
                      )}
                    </>
                  );
                })()}
                </div>
              </>
            )}
          </div>
        </aside>
        </>
      )}

      {notifyPolicyModalOpen && flow && (
        <FlowNotifyPolicyModal
          flowName={flow.name}
          policy={flow.notifyPolicy}
          channels={workspace.webhookChannels ?? []}
          variableOptions={[...buildBuiltinVariableOptions(), ...envOptions, ...jsOptions]}
          onChange={(notifyPolicy) => updateFlow((f) => ({ ...f, notifyPolicy }))}
          onOpenChannelManager={() => {
            setNotifyPolicyModalOpen(false);
            onOpenWebhookModal();
          }}
          onClose={() => setNotifyPolicyModalOpen(false)}
        />
      )}

      {historyModalOpen && flow && (
        <RunHistoryReportModal
          project={project}
          flow={flow}
          currentRun={runSnap}
          onLoadRun={(snap) => onUpdateLatestRun(flow.id, snap)}
          onClose={() => setHistoryModalOpen(false)}
          onToast={onToast}
        />
      )}

      {importGroup && (
        <div className="modal-backdrop" onClick={() => setImportGroupId(null)}>
          <div className="modal-card" style={{ width: 'min(520px, 92vw)' }} onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <span>向并行组「{importGroup.title}」导入项目 API</span>
              <button type="button" className="btn btn-ghost btn-xs" onClick={() => setImportGroupId(null)}>
                <X size={15} />
              </button>
            </div>
            <div className="modal-body" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <input
                className="field-input"
                value={importSearch}
                placeholder="搜索接口名称 / URL / 方法…"
                onChange={(e) => setImportSearch(e.target.value)}
              />
              <div style={{ display: 'flex', flexDirection: 'column', gap: 2, maxHeight: 340, overflowY: 'auto' }}>
                <ApiDirectoryTree
                  mode="select"
                  requests={project.requests}
                  apiFolders={project.apiFolders}
                  searchQuery={importSearch}
                  checkedIds={importChecked}
                  onChangeCheckedIds={setImportChecked}
                />
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn btn-xs" onClick={() => setImportGroupId(null)}>
                  取消
                </button>
                <button
                  type="button"
                  className="btn btn-primary btn-xs"
                  disabled={importChecked.length === 0}
                  onClick={() => importMultipleToGroup(importGroup.id, importChecked)}
                >
                  <Download size={12} /> 导入所选 ({importChecked.length})
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

      {canvasCtxMenu && flow && (() => {
        let items: ContextMenuEntry[] = [];
        if (canvasCtxMenu.kind === 'node') {
          const targetNode = flow.nodes.find((n) => n.id === canvasCtxMenu.nodeId);
          if (!targetNode) return null;
          const srcReq = targetNode.refRequestId
            ? project.requests.find((r) => r.id === targetNode.refRequestId) || null
            : null;
          const groups = flow.nodes.filter((n) => n.kind === 'parallel_group');
          items = [
            {
              label: '打开右侧节点配置',
              icon: <Sliders size={12} />,
              onSelect: () => {
                setSelectedNodeId(targetNode.id);
                setInspectorTab('node');
                updateInspectorCollapsed(false);
              },
            },
            {
              label: '单跑此节点',
              icon: <Play size={12} />,
              onSelect: () => void startFlow('single', targetNode.id),
            },
          ];
          if (!targetNode.parentId) {
            items.push({
              label: '从此节点续跑',
              icon: <SkipForward size={12} />,
              onSelect: () => void startFlow('resume', targetNode.id),
            });
          }
          if (targetNode.kind === 'api_step') {
            items.push({
              label: '预览实际 cURL',
              icon: <Terminal size={12} />,
              onSelect: () => void previewCurlForNode(targetNode.id),
            });
          }
          items.push({ kind: 'divider' });
          if (targetNode.kind !== 'parallel_group') {
            items.push({
              label: '克隆此节点',
              icon: <Copy size={12} />,
              onSelect: () => duplicateCanvasNode(targetNode.id),
            });
          }
          if (srcReq) {
            items.push({
              label: '同步源 API 接口配置',
              icon: <RefreshCw size={12} />,
              onSelect: () => {
                updateFlow((f) => ({
                  ...f,
                  nodes: f.nodes.map((n) =>
                    n.id === targetNode.id
                      ? { ...n, title: srcReq.name || n.title, request: JSON.parse(JSON.stringify(srcReq)) }
                      : n,
                  ),
                }));
                onToast(`已同步源接口：${srcReq.name}`);
              },
            });
          }
          if (targetNode.kind === 'api_step' && groups.length > 0) {
            items.push({
              label: '移入并行准备组',
              icon: <FolderInput size={12} />,
              children: groups.map((g) => ({
                label: `${g.title} [${g.key}]`,
                checked: targetNode.parentId === g.id,
                onSelect: () => {
                  if (targetNode.parentId !== g.id) moveNodeToGroup(targetNode.id, g.id);
                },
              })),
            });
            if (targetNode.parentId) {
              items.push({
                label: '移出并行准备组',
                icon: <FolderOutput size={12} />,
                onSelect: () => moveNodeToGroup(targetNode.id, null),
              });
            }
          }
          items.push(
            { kind: 'divider' },
            {
              label: '删除节点',
              icon: <Trash2 size={12} />,
              danger: true,
              onSelect: () => deleteCanvasNode(targetNode.id),
            },
          );
        } else if (canvasCtxMenu.kind === 'pane') {
          const pt = canvasCtxMenu.flowPos;
          items = [
            {
              label: '在此新建空白接口步骤',
              icon: <Plus size={12} />,
              onSelect: () => addApiNode(null, undefined, pt),
            },
            {
              label: '在此新建并行准备组',
              icon: <Layers size={12} />,
              onSelect: () => addParallelGroup(pt),
            },
            {
              label: '在此添加扩展节点',
              icon: <Workflow size={12} />,
              children: [
                {
                  label: 'Webhook 通知节点',
                  icon: <Bell size={12} />,
                  onSelect: () => addNotifyNode(pt),
                },
                {
                  label: '延时等待节点',
                  icon: <Clock size={12} />,
                  onSelect: () => addDelayNode(pt),
                },
                {
                  label: '公共子流程节点',
                  icon: <Workflow size={12} />,
                  onSelect: () => addSubFlowNode(pt),
                },
                {
                  label: 'SSH 远程命令节点',
                  icon: <Terminal size={12} />,
                  onSelect: () => addSshNode(pt),
                },
                {
                  label: '数据库断言 / 清理节点',
                  icon: <Database size={12} />,
                  onSelect: () => addDbNode(pt),
                },
              ],
            },
            { kind: 'divider' },
            {
              label: '画布自适应居中',
              icon: <Maximize2 size={12} />,
              onSelect: () => fitView({ padding: 0.2, duration: 180 }),
            },
          ];
        } else {
          const edge = flow.edges.find((e) => e.id === canvasCtxMenu.edgeId);
          if (!edge) return null;
          items = [
            {
              label: '设为成功分支 (pass)',
              checked: edge.sourceHandle !== 'fail',
              onSelect: () =>
                updateFlow((f) => ({
                  ...f,
                  edges: f.edges.map((e) => (e.id === edge.id ? { ...e, sourceHandle: 'pass' } : e)),
                })),
            },
            {
              label: '设为失败分支 (fail)',
              checked: edge.sourceHandle === 'fail',
              onSelect: () =>
                updateFlow((f) => ({
                  ...f,
                  edges: f.edges.map((e) => (e.id === edge.id ? { ...e, sourceHandle: 'fail' } : e)),
                })),
            },
            { kind: 'divider' },
            {
              label: '删除连线',
              icon: <Trash2 size={12} />,
              danger: true,
              onSelect: () =>
                updateFlow((f) => ({
                  ...f,
                  edges: f.edges.filter((e) => e.id !== edge.id),
                })),
            },
          ];
        }
        return (
          <ContextMenu
            x={canvasCtxMenu.x}
            y={canvasCtxMenu.y}
            items={items}
            onClose={() => setCanvasCtxMenu(null)}
          />
        );
      })()}

      {confirmDeleteFlow && (
        <div className="modal-backdrop" onClick={() => setConfirmDeleteFlow(null)}>
          <div className="modal-card" style={{ width: 'min(420px, 90vw)' }} onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <span>确认删除编排</span>
              <button type="button" className="btn btn-ghost btn-xs" onClick={() => setConfirmDeleteFlow(null)}>
                <X size={15} />
              </button>
            </div>
            <div className="modal-body" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ fontSize: 12, color: 'var(--orbit-subtext)' }}>
                确定删除编排「{confirmDeleteFlow.name}」（共 {confirmDeleteFlow.nodes.length} 个节点）吗？此操作不可撤销。
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn btn-xs" onClick={() => setConfirmDeleteFlow(null)}>
                  取消
                </button>
                <button
                  type="button"
                  className="btn btn-danger btn-xs"
                  onClick={() => {
                    deleteFlow(confirmDeleteFlow.id);
                    onToast(`已删除编排：${confirmDeleteFlow.name}`);
                    setConfirmDeleteFlow(null);
                  }}
                >
                  确认删除
                </button>
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

export function FlowCanvasWorkbench(props: Props) {
  return (
    <ReactFlowProvider>
      <FlowCanvasInner {...props} />
    </ReactFlowProvider>
  );
}
