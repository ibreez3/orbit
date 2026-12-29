import type { Node, NodeChange } from '@xyflow/react';
import type {
  ApiRequestSpec,
  FlowNode,
  FlowRunSnapshot,
  FunctionalFlow,
  NodeRunState,
  WebhookChannel,
} from './types';

export const CHILD_W = 244;
export const CHILD_H = 100;
export const CHILD_GAP = 12;
export const GROUP_PAD_X = 16;
export const GROUP_HEADER_H = 74;
export const GROUP_PAD_BOTTOM = 16;

export interface RfNodeCallbacks {
  onOpenImport: (groupId: string) => void;
  onAddChild: (groupId: string) => void;
  onRunSingle: (nodeId: string) => void;
  onResumeFrom: (nodeId: string) => void;
}

export interface GroupNodeData extends Record<string, unknown> {
  flowNode: FlowNode;
  runState?: NodeRunState;
  childCount: number;
  passedCount: number;
  isDropTarget: boolean;
  onOpenImport: (groupId: string) => void;
  onAddChild: (groupId: string) => void;
  onRunSingle: (nodeId: string) => void;
}

export interface ApiNodeData extends Record<string, unknown> {
  flowNode: FlowNode;
  spec?: ApiRequestSpec | null;
  runState?: NodeRunState;
  hasParent: boolean;
  onRunSingle: (nodeId: string) => void;
  onResumeFrom: (nodeId: string) => void;
}

export interface NotifyNodeData extends Record<string, unknown> {
  flowNode: FlowNode;
  channel?: WebhookChannel | null;
  runState?: NodeRunState;
  onRunSingle: (nodeId: string) => void;
  onResumeFrom: (nodeId: string) => void;
}

export interface AuxNodeData extends Record<string, unknown> {
  flowNode: FlowNode;
  subtitle: string;
  badge: string;
  runState?: NodeRunState;
  onRunSingle: (nodeId: string) => void;
  onResumeFrom: (nodeId: string) => void;
}

export interface ReconcileRfNodesParams {
  flow: FunctionalFlow | null;
  projectFlows: FunctionalFlow[];
  projectRequests: ApiRequestSpec[];
  webhookChannels: WebhookChannel[];
  runSnap?: FlowRunSnapshot;
  selectedNodeId: string | null;
  dropTargetGroupId: string | null;
  callbacks: RfNodeCallbacks;
}

function shallowEqualRecord(
  a: Record<string, unknown> | undefined,
  b: Record<string, unknown>,
): boolean {
  if (!a) return false;
  const aKeys = Object.keys(a);
  const bKeys = Object.keys(b);
  if (aKeys.length !== bKeys.length) return false;
  for (const key of bKeys) {
    if (!Object.prototype.hasOwnProperty.call(a, key)) return false;
    if (!Object.is(a[key], b[key])) return false;
  }
  return true;
}

export function layoutParallelGroups(nodes: FlowNode[]): FlowNode[] {
  const groups = nodes.filter((n) => n.kind === 'parallel_group');
  if (groups.length === 0) return nodes;
  const groupDims = new Map<string, { width: number; height: number }>();
  const childPatches = new Map<string, { x: number; y: number; width: number; height: number }>();

  for (const g of groups) {
    const kids = nodes.filter((n) => n.parentId === g.id);
    const cols = kids.length > 10 ? 3 : kids.length > 4 ? 2 : 1;
    const rows = Math.max(1, Math.ceil(kids.length / cols));
    const width = Math.max(276, GROUP_PAD_X * 2 + cols * CHILD_W + (cols - 1) * CHILD_GAP);
    const height =
      kids.length === 0
        ? 188
        : GROUP_HEADER_H + rows * CHILD_H + (rows - 1) * CHILD_GAP + GROUP_PAD_BOTTOM;
    groupDims.set(g.id, { width, height });
    kids.forEach((child, idx) => {
      const col = idx % cols;
      const row = Math.floor(idx / cols);
      childPatches.set(child.id, {
        x: GROUP_PAD_X + col * (CHILD_W + CHILD_GAP),
        y: GROUP_HEADER_H + row * (CHILD_H + CHILD_GAP),
        width: CHILD_W,
        height: CHILD_H,
      });
    });
  }

  let changed = false;
  const next = nodes.map((n) => {
    const gd = groupDims.get(n.id);
    if (gd) {
      if (n.width === gd.width && n.height === gd.height) return n;
      changed = true;
      return { ...n, width: gd.width, height: gd.height };
    }
    const cp = childPatches.get(n.id);
    if (cp) {
      if (
        n.position.x === cp.x &&
        n.position.y === cp.y &&
        n.width === cp.width &&
        n.height === cp.height
      ) {
        return n;
      }
      changed = true;
      return { ...n, position: { x: cp.x, y: cp.y }, width: cp.width, height: cp.height };
    }
    return n;
  });

  return changed ? next : nodes;
}

export function reconcileRfNodes(
  prevNodes: Node[],
  params: ReconcileRfNodesParams,
): Node[] {
  const {
    flow,
    projectFlows,
    projectRequests,
    webhookChannels,
    runSnap,
    selectedNodeId,
    dropTargetGroupId,
    callbacks,
  } = params;

  if (!flow) return prevNodes.length === 0 ? prevNodes : [];

  const prevById = new Map<string, Node>();
  for (const pn of prevNodes) {
    prevById.set(pn.id, pn);
  }

  const normalized = layoutParallelGroups(flow.nodes);
  const groups = normalized.filter((n) => n.kind === 'parallel_group');
  const children = normalized.filter((n) => n.kind !== 'parallel_group');
  const ordered = [...groups, ...children];

  let anyChanged = ordered.length !== prevNodes.length;

  const nextNodes = ordered.map((n, index) => {
    const existing = prevById.get(n.id);
    const keepDraggingPos = Boolean(existing?.dragging && existing.position);
    const position = keepDraggingPos ? existing!.position : n.position;
    const selected = selectedNodeId === n.id;

    let type: string;
    let parentId: string | undefined;
    let extent: 'parent' | undefined;
    let draggable: boolean | undefined;
    let width: number;
    let height: number;
    let data: Record<string, unknown>;

    if (n.kind === 'parallel_group') {
      const kids = normalized.filter((c) => c.parentId === n.id);
      const passed = kids.filter((c) => runSnap?.nodeStates[c.id]?.status === 'passed').length;
      type = 'parallel_group';
      width = n.width ?? 276;
      height = n.height ?? 188;
      data = {
        flowNode: n,
        runState: runSnap?.nodeStates[n.id],
        childCount: kids.length,
        passedCount: passed,
        isDropTarget: dropTargetGroupId === n.id,
        onOpenImport: callbacks.onOpenImport,
        onAddChild: callbacks.onAddChild,
        onRunSingle: callbacks.onRunSingle,
      } satisfies GroupNodeData;
    } else if (n.kind === 'webhook_notify') {
      const ch = n.notify?.channelId
        ? webhookChannels.find((c) => c.id === n.notify?.channelId) || null
        : null;
      type = 'webhook_notify';
      width = n.width ?? 250;
      height = n.height ?? 108;
      data = {
        flowNode: n,
        channel: ch,
        runState: runSnap?.nodeStates[n.id],
        onRunSingle: callbacks.onRunSingle,
        onResumeFrom: callbacks.onResumeFrom,
      } satisfies NotifyNodeData;
    } else if (
      n.kind === 'delay' ||
      n.kind === 'sub_flow' ||
      n.kind === 'ssh_exec' ||
      n.kind === 'db_query'
    ) {
      const badge =
        n.kind === 'delay'
          ? 'DELAY'
          : n.kind === 'sub_flow'
            ? 'SUBFLOW'
            : n.kind === 'ssh_exec'
              ? 'SSH'
              : n.db?.readOnly === false
                ? 'SQL RW'
                : 'SQL RO';
      const subtitle =
        n.kind === 'delay'
          ? `等待 ${n.delay?.delayMs || '1000'} ms`
          : n.kind === 'sub_flow'
            ? projectFlows.find((f) => f.id === n.subFlow?.flowId)?.name || '未选择子流程'
            : n.kind === 'ssh_exec'
              ? n.ssh?.command || '未填写命令'
              : n.db?.sql || '未填写 SQL';
      type = n.kind;
      width = n.width ?? 250;
      height = n.height ?? 106;
      data = {
        flowNode: n,
        badge,
        subtitle,
        runState: runSnap?.nodeStates[n.id],
        onRunSingle: callbacks.onRunSingle,
        onResumeFrom: callbacks.onResumeFrom,
      } satisfies AuxNodeData;
    } else {
      const spec =
        n.request || projectRequests.find((r) => r.id === n.refRequestId) || null;
      type = 'api_step';
      parentId = n.parentId || undefined;
      extent = n.parentId ? 'parent' : undefined;
      draggable = !n.parentId;
      width = n.width ?? (n.parentId ? CHILD_W : 250);
      height = n.height ?? (n.parentId ? CHILD_H : 108);
      data = {
        flowNode: n,
        spec,
        runState: runSnap?.nodeStates[n.id],
        hasParent: Boolean(n.parentId),
        onRunSingle: callbacks.onRunSingle,
        onResumeFrom: callbacks.onResumeFrom,
      } satisfies ApiNodeData;
    }

    const canReuse =
      existing !== undefined &&
      existing.type === type &&
      existing.position.x === position.x &&
      existing.position.y === position.y &&
      existing.parentId === parentId &&
      existing.extent === extent &&
      existing.draggable === draggable &&
      existing.style?.width === width &&
      existing.style?.height === height &&
      Boolean(existing.selected) === selected &&
      shallowEqualRecord(existing.data as Record<string, unknown> | undefined, data);

    if (canReuse) {
      if (prevNodes[index] !== existing) anyChanged = true;
      return existing;
    }

    anyChanged = true;
    const nextNode: Node = {
      id: n.id,
      type,
      position,
      style: { width, height },
      selected,
      data,
      ...(parentId !== undefined ? { parentId } : {}),
      ...(extent !== undefined ? { extent } : {}),
      ...(draggable !== undefined ? { draggable } : {}),
      ...(existing?.measured ? { measured: existing.measured } : {}),
      ...(existing?.dragging !== undefined ? { dragging: existing.dragging } : {}),
    };
    return nextNode;
  });

  return anyChanged ? nextNodes : prevNodes;
}

export function extractCommittedNodeChanges(
  changes: NodeChange[],
  latestNodes: Node[],
): { positions: Map<string, { x: number; y: number }>; removals: string[] } {
  const positions = new Map<string, { x: number; y: number }>();
  const removals: string[] = [];
  let nodeById: Map<string, Node> | null = null;

  for (const c of changes) {
    if (c.type === 'position' && c.dragging !== true) {
      if (c.position) {
        positions.set(c.id, c.position);
      } else {
        if (!nodeById) {
          nodeById = new Map(latestNodes.map((n) => [n.id, n]));
        }
        const hit = nodeById.get(c.id);
        if (hit) positions.set(c.id, hit.position);
      }
    } else if (c.type === 'remove') {
      removals.push(c.id);
    }
  }

  return { positions, removals };
}
