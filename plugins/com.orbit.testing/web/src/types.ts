export interface OrbitServer {
  id: string;
  name: string;
  host: string;
  port: number;
  username: string;
  groupName?: string;
}

export interface KeyValueItem {
  id: string;
  enabled: boolean;
  key: string;
  value: string;
  description: string;
}

export interface TestEnvironment {
  id: string;
  name: string;
  variables: KeyValueItem[];
}

export type AuthKind = 'inherit' | 'none' | 'bearer' | 'basic' | 'apikey';

export interface AuthConfig {
  kind: AuthKind;
  token: string;
  username: string;
  password: string;
  apiKeyName: string;
  apiKeyValue: string;
  apiKeyIn: 'header' | 'query';
}

export interface RequestSettings {
  timeoutMs: number;
  followRedirects: boolean;
  verifyTls: boolean;
  egressServerId?: string | null;
}

export interface AssertionRule {
  id: string;
  enabled: boolean;
  source: 'status' | 'json' | 'body' | 'header' | 'duration_ms';
  path: string;
  operator: 'eq' | 'ne' | 'contains' | 'not_contains' | 'gt' | 'lt' | 'exists' | 'not_empty';
  expected: string;
}

export interface ResponseExtractor {
  id: string;
  varName: string;
  source: 'json' | 'header' | 'status' | 'body';
  path: string;
}

export type BodyMode = 'none' | 'json' | 'raw' | 'urlencoded' | 'formdata';

export interface FolderSharedConfig {
  folder: string;
  headers: KeyValueItem[];
  auth: AuthConfig;
  preScript: string;
  postScript: string;
}

export interface OpenApiSyncSource {
  url: string;
  egressServerId?: string | null;
  mergeMode: 'incremental' | 'append';
  lastSyncedAt?: string | null;
}

export interface ImportSummary {
  detectedFormat: string;
  title: string;
  baseUrl: string;
  added: number;
  updated: number;
  unchanged: number;
  totalParsed: number;
  foldersAdded: number;
}

export interface DbConnectionSpec {
  id: string;
  name: string;
  engine: 'mysql' | 'postgres' | 'sqlite';
  host: string;
  port: number;
  database: string;
  username: string;
  password: string;
  sqlitePath: string;
  egressServerId?: string | null;
}

export interface FlowScheduleSpec {
  id: string;
  name: string;
  enabled: boolean;
  flowId: string;
  environmentId?: string | null;
  cronExpr: string;
  lastRunAt?: string | null;
  lastStatus?: string | null;
  lastRunId?: string | null;
  lastError?: string | null;
}

export interface DelayNodeConfig {
  delayMs: string;
}

export interface SubFlowNodeConfig {
  flowId: string;
}

export interface SshNodeConfig {
  serverId?: string | null;
  command: string;
  timeoutMs: number;
  assertions: AssertionRule[];
}

export interface DbNodeConfig {
  connectionId?: string | null;
  sql: string;
  readOnly: boolean;
  timeoutMs: number;
  maxRows: number;
  assertions: AssertionRule[];
}

export interface DatasetIterationResult {
  index: number;
  row: Record<string, string>;
  status: string;
  durationMs: number;
  passedCount: number;
  failedCount: number;
  error?: string | null;
}

export interface FlowRunHistoryMeta {
  runId: string;
  flowId: string;
  flowName: string;
  trigger: string;
  mode: string;
  envName: string;
  status: string;
  startedAt: string;
  finishedAt?: string | null;
  durationMs: number;
  passedCount: number;
  failedCount: number;
  iterationCount: number;
}

export interface ApiRequestSpec {
  id: string;
  name: string;
  folder: string;
  method: string;
  url: string;
  params: KeyValueItem[];
  headers: KeyValueItem[];
  bodyMode: BodyMode;
  bodyText: string;
  bodyForm: KeyValueItem[];
  auth: AuthConfig;
  assertions: AssertionRule[];
  extractors: ResponseExtractor[];
  preScript?: string;
  postScript?: string;
  sourceKey?: string | null;
  settings: RequestSettings;
}

export interface PollingPolicy {
  enabled: boolean;
  intervalMs: number;
  maxAttempts: number;
  maxDurationMs: number;
  untilAssertions: AssertionRule[];
  failFastAssertions: AssertionRule[];
}

export interface ForEachPolicy {
  enabled: boolean;
  itemsExpr: string;
  itemVar: string;
  maxConcurrency: number;
  failurePolicy: 'fail_fast' | 'wait_all';
}

export type WebhookProvider = 'dingtalk' | 'feishu' | 'custom';

export interface WebhookChannel {
  id: string;
  name: string;
  provider: WebhookProvider;
  url: string;
  secret: string;
  customHeaders: KeyValueItem[];
  egressServerId?: string | null;
  defaultAtAll: boolean;
  defaultAtMobiles: string[];
}

export interface NotifyNodeConfig {
  channelId?: string | null;
  inlineProvider: WebhookProvider;
  inlineUrl: string;
  inlineSecret: string;
  messageFormat: 'markdown' | 'text';
  level: 'auto' | 'error' | 'success' | 'info';
  titleTemplate: string;
  bodyTemplate: string;
  atAll: boolean;
  atMobiles: string[];
}

export interface FlowNotifyPolicy {
  onFailure: boolean;
  onSuccess: boolean;
  skipIfNodeNotified: boolean;
  channelIds: string[];
  titleTemplate: string;
  bodyTemplate: string;
  atAllOnFailure: boolean;
  atMobiles: string[];
}

export interface NotificationDeliveryResult {
  channelId: string;
  channelName: string;
  provider: string;
  event: string;
  ok: boolean;
  httpStatus?: number | null;
  durationMs: number;
  error?: string | null;
  timestamp: string;
}

export interface FlowNode {
  id: string;
  key: string;
  parentId?: string | null;
  kind: 'parallel_group' | 'api_step' | 'webhook_notify' | 'delay' | 'sub_flow' | 'ssh_exec' | 'db_query';
  title: string;
  position: { x: number; y: number };
  width?: number;
  height?: number;
  maxConcurrency?: number;
  failurePolicy?: 'fail_fast' | 'wait_all';
  refRequestId?: string | null;
  request?: ApiRequestSpec | null;
  notify?: NotifyNodeConfig | null;
  delay?: DelayNodeConfig | null;
  subFlow?: SubFlowNodeConfig | null;
  ssh?: SshNodeConfig | null;
  db?: DbNodeConfig | null;
  polling: PollingPolicy;
  forEach?: ForEachPolicy;
}

export interface FlowEdge {
  id: string;
  source: string;
  sourceHandle: 'pass' | 'fail';
  target: string;
}

export interface FunctionalFlow {
  id: string;
  name: string;
  folder?: string;
  description: string;
  defaultEgressServerId?: string | null;
  inputs: KeyValueItem[];
  nodes: FlowNode[];
  edges: FlowEdge[];
  notifyPolicy?: FlowNotifyPolicy;
  cookieJarEnabled?: boolean;
  datasetFormat?: 'csv' | 'json';
  datasetText?: string;
}

export interface JsScriptSpec {
  id: string;
  key: string;
  name: string;
  category: string;
  description: string;
  cachePolicy: 'per_run' | 'per_request';
  code: string;
}

export interface TestProject {
  id: string;
  name: string;
  description: string;
  environments: TestEnvironment[];
  activeEnvironmentId: string | null;
  requests: ApiRequestSpec[];
  openRequestIds: string[];
  activeRequestId: string | null;
  apiFolders?: string[];
  flowFolders?: string[];
  sharedHeaders?: KeyValueItem[];
  sharedAuth?: AuthConfig;
  sharedPreScript?: string;
  sharedPostScript?: string;
  folderConfigs?: FolderSharedConfig[];
  openapiSource?: OpenApiSyncSource | null;
  dbConnections?: DbConnectionSpec[];
  schedules?: FlowScheduleSpec[];
  baasSeeded?: boolean;
  baasFoldersMigrated?: boolean;
  scripts: JsScriptSpec[];
  flows: FunctionalFlow[];
  activeFlowId: string | null;
}

export interface ApiFolderNode {
  name: string;
  path: string;
  depth: number;
  children: ApiFolderNode[];
  requests: ApiRequestSpec[];
  allRequestIds: string[];
}

export interface FlowFolderNode {
  name: string;
  path: string;
  depth: number;
  children: FlowFolderNode[];
  flows: FunctionalFlow[];
  allFlowIds: string[];
}

export function normalizeFolderPath(raw?: string | null): string {
  if (!raw) return '';
  return raw
    .split('/')
    .map((seg) => seg.trim())
    .filter(Boolean)
    .join('/');
}

export function expandFolderPrefixes(path: string): string[] {
  const norm = normalizeFolderPath(path);
  if (!norm) return [];
  const parts = norm.split('/');
  const out: string[] = [];
  for (let i = 0; i < parts.length; i += 1) {
    out.push(parts.slice(0, i + 1).join('/'));
  }
  return out;
}

export function parentFolderPath(path: string): string {
  const norm = normalizeFolderPath(path);
  const idx = norm.lastIndexOf('/');
  return idx >= 0 ? norm.slice(0, idx) : '';
}

export function collectProjectFolders(project: TestProject): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  const push = (raw?: string | null) => {
    for (const prefix of expandFolderPrefixes(raw || '')) {
      if (!seen.has(prefix)) {
        seen.add(prefix);
        out.push(prefix);
      }
    }
  };
  for (const f of project.apiFolders ?? []) push(f);
  for (const r of project.requests) push(r.folder);
  return out;
}

export function collectProjectFlowFolders(project: TestProject): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  const push = (raw?: string | null) => {
    for (const prefix of expandFolderPrefixes(raw || '')) {
      if (!seen.has(prefix)) {
        seen.add(prefix);
        out.push(prefix);
      }
    }
  };
  for (const f of project.flowFolders ?? []) push(f);
  for (const flow of project.flows) push(flow.folder);
  return out;
}

export function buildFlowFolderTree(
  flows: FunctionalFlow[],
  explicitFolders: string[] | undefined,
  searchQuery = '',
): { folders: FlowFolderNode[]; rootFlows: FunctionalFlow[]; totalMatched: number } {
  const q = searchQuery.trim().toLowerCase();
  const nodeMap = new Map<string, FlowFolderNode>();
  const roots: FlowFolderNode[] = [];
  const rootFlows: FunctionalFlow[] = [];

  const ensureNode = (rawPath: string): FlowFolderNode | null => {
    const norm = normalizeFolderPath(rawPath);
    if (!norm) return null;
    const existing = nodeMap.get(norm);
    if (existing) return existing;
    const parts = norm.split('/');
    let parent: FlowFolderNode | null = null;
    for (let i = 0; i < parts.length; i += 1) {
      const p = parts.slice(0, i + 1).join('/');
      let cur = nodeMap.get(p);
      if (!cur) {
        cur = {
          name: parts[i],
          path: p,
          depth: i,
          children: [],
          flows: [],
          allFlowIds: [],
        };
        nodeMap.set(p, cur);
        if (parent) {
          parent.children.push(cur);
        } else {
          roots.push(cur);
        }
      }
      parent = cur;
    }
    return parent;
  };

  if (!q) {
    for (const f of explicitFolders ?? []) {
      ensureNode(f);
    }
  }

  let totalMatched = 0;
  for (const flow of flows) {
    const folder = normalizeFolderPath(flow.folder);
    if (q) {
      const matched =
        flow.name.toLowerCase().includes(q) ||
        (flow.description || '').toLowerCase().includes(q) ||
        folder.toLowerCase().includes(q);
      if (!matched) continue;
    }
    totalMatched += 1;
    if (!folder) {
      rootFlows.push(flow);
    } else {
      const node = ensureNode(folder);
      if (node) node.flows.push(flow);
    }
  }

  if (q) {
    for (const raw of explicitFolders ?? []) {
      const norm = normalizeFolderPath(raw);
      if (norm && norm.toLowerCase().includes(q)) {
        ensureNode(norm);
      }
    }
  }

  const sortAndCollect = (node: FlowFolderNode): string[] => {
    node.children.sort((a, b) => a.name.localeCompare(b.name, 'zh-CN', { numeric: true }));
    const ids = node.flows.map((f) => f.id);
    for (const child of node.children) {
      ids.push(...sortAndCollect(child));
    }
    node.allFlowIds = ids;
    return ids;
  };

  roots.sort((a, b) => a.name.localeCompare(b.name, 'zh-CN', { numeric: true }));
  for (const root of roots) sortAndCollect(root);

  return { folders: roots, rootFlows, totalMatched };
}

export function buildApiFolderTree(
  requests: ApiRequestSpec[],
  explicitFolders: string[] | undefined,
  searchQuery = '',
): { folders: ApiFolderNode[]; rootRequests: ApiRequestSpec[]; totalMatched: number } {
  const q = searchQuery.trim().toLowerCase();
  const nodeMap = new Map<string, ApiFolderNode>();
  const roots: ApiFolderNode[] = [];
  const rootRequests: ApiRequestSpec[] = [];

  const ensureNode = (rawPath: string): ApiFolderNode | null => {
    const norm = normalizeFolderPath(rawPath);
    if (!norm) return null;
    const existing = nodeMap.get(norm);
    if (existing) return existing;
    const parts = norm.split('/');
    let parent: ApiFolderNode | null = null;
    for (let i = 0; i < parts.length; i += 1) {
      const p = parts.slice(0, i + 1).join('/');
      let cur = nodeMap.get(p);
      if (!cur) {
        cur = {
          name: parts[i],
          path: p,
          depth: i,
          children: [],
          requests: [],
          allRequestIds: [],
        };
        nodeMap.set(p, cur);
        if (parent) {
          parent.children.push(cur);
        } else {
          roots.push(cur);
        }
      }
      parent = cur;
    }
    return parent;
  };

  if (!q) {
    for (const f of explicitFolders ?? []) {
      ensureNode(f);
    }
  }

  let totalMatched = 0;
  for (const req of requests) {
    const folder = normalizeFolderPath(req.folder);
    if (q) {
      const matched =
        req.name.toLowerCase().includes(q) ||
        req.url.toLowerCase().includes(q) ||
        req.method.toLowerCase().includes(q) ||
        folder.toLowerCase().includes(q);
      if (!matched) continue;
    }
    totalMatched += 1;
    if (!folder) {
      rootRequests.push(req);
    } else {
      const node = ensureNode(folder);
      if (node) node.requests.push(req);
    }
  }

  if (q) {
    for (const raw of explicitFolders ?? []) {
      const norm = normalizeFolderPath(raw);
      if (norm && norm.toLowerCase().includes(q)) {
        ensureNode(norm);
      }
    }
  }

  const sortAndCollect = (node: ApiFolderNode): string[] => {
    node.children.sort((a, b) => a.name.localeCompare(b.name, 'zh-CN', { numeric: true }));
    const ids = node.requests.map((r) => r.id);
    for (const child of node.children) {
      ids.push(...sortAndCollect(child));
    }
    node.allRequestIds = ids;
    return ids;
  };

  roots.sort((a, b) => a.name.localeCompare(b.name, 'zh-CN', { numeric: true }));
  for (const root of roots) sortAndCollect(root);

  return { folders: roots, rootRequests, totalMatched };
}

export interface WorkspaceState {
  projects: TestProject[];
  activeProjectId: string | null;
  globalScripts: JsScriptSpec[];
  webhookChannels?: WebhookChannel[];
}

export interface AssertionResult {
  ruleId: string;
  passed: boolean;
  source: string;
  path: string;
  operator: string;
  expected: string;
  actual: string;
  message: string;
}

export interface SentRequestSnapshot {
  method: string;
  url: string;
  headers: [string, string][];
  bodyMode: string;
  bodyText: string;
  egress: string;
  curl: string;
  curlRedacted: string;
  unreplacedVars: string[];
}

export interface StepOutput {
  status: number;
  durationMs: number;
  sizeBytes: number;
  egress: string;
  headers: Record<string, string>;
  body: unknown;
  bodyText: string;
  bodyIsBase64: boolean;
  extracted: Record<string, unknown>;
  assertions: AssertionResult[];
  sentRequest?: SentRequestSnapshot | null;
  scriptLogs?: string[];
  envUpdates?: Record<string, string | null>;
  cookiesSaved?: string[];
}

export interface FlowContext {
  env: Record<string, string>;
  inputs: Record<string, unknown>;
  secrets: Record<string, string>;
  nodes: Record<string, StepOutput>;
  js: Record<string, unknown>;
  steps: Record<string, StepOutput>;
}

export interface AttemptSnapshot {
  attempt: number;
  timestamp: string;
  status?: number | null;
  durationMs: number;
  passed: boolean;
  failFastHit: boolean;
  error?: string | null;
  bodyPreview: string;
  assertions: AssertionResult[];
  sentRequest?: SentRequestSnapshot | null;
  responseHeaders?: Record<string, string>;
  responseBody?: string;
}

export type NodeRunStatus = 'pending' | 'running' | 'polling' | 'passed' | 'failed' | 'skipped';

export interface NodeRunState {
  status: NodeRunStatus;
  attempt: number;
  maxAttempts: number;
  durationMs: number;
  httpStatus?: number | null;
  error?: string | null;
  attempts: AttemptSnapshot[];
}

export interface FlowRunSnapshot {
  runId: string;
  flowId: string;
  mode: 'full' | 'single' | 'resume' | 'dataset';
  status: 'running' | 'passed' | 'failed' | 'cancelled';
  startedAt: string;
  finishedAt?: string | null;
  error?: string | null;
  context: FlowContext;
  nodeStates: Record<string, NodeRunState>;
  edgeStates: Record<string, 'pending' | 'activated' | 'skipped'>;
  notifications?: NotificationDeliveryResult[];
  trigger?: string;
  envName?: string;
  iterations?: DatasetIterationResult[];
}

export interface ApiRunSnapshot {
  runId: string;
  status: 'running' | 'completed' | 'failed' | 'cancelled';
  startedAt: string;
  finishedAt?: string | null;
  error?: string | null;
  output?: StepOutput | null;
  sentRequest?: SentRequestSnapshot | null;
}

export interface WorkspacePayload {
  workspace: WorkspaceState;
  servers: OrbitServer[];
  latestRuns: Record<string, FlowRunSnapshot>;
}

export function uid(prefix: string): string {
  return `${prefix}-${Math.random().toString(36).slice(2, 10)}`;
}

export function emptyKv(): KeyValueItem {
  return { id: uid('kv'), enabled: true, key: '', value: '', description: '' };
}

export function emptyPolling(): PollingPolicy {
  return {
    enabled: false,
    intervalMs: 2000,
    maxAttempts: 20,
    maxDurationMs: 120000,
    untilAssertions: [],
    failFastAssertions: [],
  };
}

export function emptyForEach(): ForEachPolicy {
  return {
    enabled: false,
    itemsExpr: '',
    itemVar: 'item',
    maxConcurrency: 4,
    failurePolicy: 'fail_fast',
  };
}

export function createBlankRequest(name = '未命名请求', folder = ''): ApiRequestSpec {
  return {
    id: uid('req'),
    name,
    folder: normalizeFolderPath(folder),
    method: 'GET',
    url: '',
    params: [],
    headers: [],
    bodyMode: 'none',
    bodyText: '',
    bodyForm: [],
    auth: {
      kind: 'none',
      token: '',
      username: '',
      password: '',
      apiKeyName: '',
      apiKeyValue: '',
      apiKeyIn: 'header',
    },
    assertions: [],
    extractors: [],
    settings: {
      timeoutMs: 15000,
      followRedirects: true,
      verifyTls: true,
      egressServerId: null,
    },
  };
}

export function createBlankWebhookChannel(provider: WebhookProvider = 'dingtalk'): WebhookChannel {
  const name =
    provider === 'feishu'
      ? '飞书告警群'
      : provider === 'custom'
        ? '自定义 Webhook'
        : '钉钉告警群';
  return {
    id: uid('whc'),
    name,
    provider,
    url: '',
    secret: '',
    customHeaders: [],
    egressServerId: null,
    defaultAtAll: false,
    defaultAtMobiles: [],
  };
}

export function emptyNotifyConfig(): NotifyNodeConfig {
  return {
    channelId: null,
    inlineProvider: 'dingtalk',
    inlineUrl: '',
    inlineSecret: '',
    messageFormat: 'markdown',
    level: 'auto',
    titleTemplate: '',
    bodyTemplate: '',
    atAll: false,
    atMobiles: [],
  };
}

export function emptyFlowNotifyPolicy(): FlowNotifyPolicy {
  return {
    onFailure: false,
    onSuccess: false,
    skipIfNodeNotified: true,
    channelIds: [],
    titleTemplate: '',
    bodyTemplate: '',
    atAllOnFailure: false,
    atMobiles: [],
  };
}

export function createBlankFlow(name = '未命名功能编排', folder = ''): FunctionalFlow {
  return {
    id: uid('flow'),
    name,
    folder: normalizeFolderPath(folder),
    description: '',
    defaultEgressServerId: null,
    inputs: [],
    nodes: [],
    edges: [],
    notifyPolicy: emptyFlowNotifyPolicy(),
  };
}

export function createBlankProject(name = '新项目', baseUrl = ''): TestProject {
  const envId = uid('env');
  const reqId = uid('req');
  const req = createBlankRequest('未命名请求');
  req.id = reqId;
  req.url = baseUrl ? '{{inputs.env.baseUrl}}/' : '';
  const variables: KeyValueItem[] = baseUrl
    ? [
        {
          id: uid('kv'),
          enabled: true,
          key: 'baseUrl',
          value: baseUrl,
          description: '后端服务地址',
        },
      ]
    : [];
  return {
    id: uid('proj'),
    name,
    description: '',
    environments: [{ id: envId, name: '默认环境', variables }],
    activeEnvironmentId: envId,
    requests: [req],
    openRequestIds: [reqId],
    activeRequestId: reqId,
    apiFolders: [],
    flowFolders: [],
    scripts: [],
    flows: [],
    activeFlowId: null,
  };
}

export function createBlankScript(
  key = 'gen_vars',
  name = '新 JS 脚本',
  category = '通用工具',
): JsScriptSpec {
  return {
    id: uid('js'),
    key,
    name,
    category,
    description: '',
    cachePolicy: 'per_run',
    code: `const tag = uuid().replace(/-/g, '').slice(0, 6);\nreturn {\n  tag,\n  timestamp: Date.now(),\n};`,
  };
}

export function getActiveProject(ws: WorkspaceState): TestProject | null {
  return (
    ws.projects.find((p) => p.id === ws.activeProjectId) ||
    ws.projects[0] ||
    null
  );
}

export const WORKSPACE_SECRET_MASK = '***';

const SECRET_KEY_RE = /^[A-Za-z0-9_.-]{1,128}$/;

export function isValidSecretKey(key: string): boolean {
  return SECRET_KEY_RE.test(key.trim());
}

export function isMaskedSecretValue(value?: string | null): boolean {
  return value === WORKSPACE_SECRET_MASK;
}

/** Returns null when input equals the mask sentinel and must not be written back. */
export function sanitizeSecretInput(nextValue: string): string | null {
  return nextValue.trim() === WORKSPACE_SECRET_MASK ? null : nextValue;
}

export function mergeScheduleRunStatus(
  current: WorkspaceState,
  incoming: WorkspaceState,
): WorkspaceState {
  const incomingProjects = new Map(incoming.projects.map((p) => [p.id, p]));
  let workspaceChanged = false;

  const nextProjects = current.projects.map((proj) => {
    const incProj = incomingProjects.get(proj.id);
    const curSchedules = proj.schedules;
    if (!incProj || !curSchedules?.length || !incProj.schedules?.length) {
      return proj;
    }
    const incSchedules = new Map(incProj.schedules.map((s) => [s.id, s]));
    let projChanged = false;
    const nextSchedules = curSchedules.map((sched) => {
      const incSched = incSchedules.get(sched.id);
      if (!incSched) return sched;
      if (
        sched.lastRunAt === incSched.lastRunAt &&
        sched.lastStatus === incSched.lastStatus &&
        sched.lastRunId === incSched.lastRunId &&
        sched.lastError === incSched.lastError
      ) {
        return sched;
      }
      projChanged = true;
      return {
        ...sched,
        lastRunAt: incSched.lastRunAt,
        lastStatus: incSched.lastStatus,
        lastRunId: incSched.lastRunId,
        lastError: incSched.lastError,
      };
    });
    if (!projChanged) return proj;
    workspaceChanged = true;
    return { ...proj, schedules: nextSchedules };
  });

  return workspaceChanged ? { ...current, projects: nextProjects } : current;
}

export function updateActiveProject(
  ws: WorkspaceState,
  updater: (p: TestProject) => TestProject,
): WorkspaceState {
  const current = getActiveProject(ws);
  if (!current) return ws;
  return {
    ...ws,
    activeProjectId: current.id,
    projects: ws.projects.map((p) => (p.id === current.id ? updater(p) : p)),
  };
}

export function extractJsReturnFields(code: string): string[] {
  const match = code.match(/return\s*\{([\s\S]*?)\}/);
  if (!match) return [];
  const body = match[1];
  const fields: string[] = [];
  for (const part of body.split(',')) {
    const cleaned = part.trim();
    if (!cleaned) continue;
    const keyMatch = cleaned.match(/^([a-zA-Z_$][\w$]*)\s*(?::|$)/);
    if (keyMatch && !fields.includes(keyMatch[1])) {
      fields.push(keyMatch[1]);
    }
  }
  return fields;
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function methodColor(method: string): string {
  switch (method.toUpperCase()) {
    case 'GET':
      return '#10b981';
    case 'POST':
      return '#3b82f6';
    case 'PUT':
      return '#f59e0b';
    case 'PATCH':
      return '#8b5cf6';
    case 'DELETE':
      return '#ef4444';
    default:
      return '#64748b';
  }
}

export function statusColor(status?: number | null): string {
  if (!status) return 'var(--orbit-subtext)';
  if (status >= 200 && status < 300) return 'var(--orbit-success)';
  if (status >= 300 && status < 400) return 'var(--orbit-warning)';
  return 'var(--orbit-danger)';
}

function sortKeys(obj?: Record<string, unknown> | null): string[] {
  if (!obj) return [];
  return Object.keys(obj).sort((a, b) => a.localeCompare(b));
}

export function flowRunSnapshotSignature(snap: FlowRunSnapshot): string {
  const parts: string[] = [
    snap.runId,
    snap.flowId,
    snap.mode,
    snap.status,
    snap.startedAt,
    snap.finishedAt ?? '',
    snap.error ?? '',
    String(snap.notifications?.length ?? 0),
    String(snap.iterations?.length ?? 0),
  ];

  const nodeStateKeys = sortKeys(snap.nodeStates as unknown as Record<string, unknown>);
  parts.push(`ns:${nodeStateKeys.length}`);
  for (const id of nodeStateKeys) {
    const st = snap.nodeStates[id];
    const attempts = st?.attempts ?? [];
    const last = attempts.length > 0 ? attempts[attempts.length - 1] : undefined;
    parts.push(
      `${id}|${st?.status ?? ''}|${st?.attempt ?? 0}|${st?.maxAttempts ?? 0}|${st?.durationMs ?? 0}|${st?.httpStatus ?? ''}|${st?.error ?? ''}|${attempts.length}|${last ? `${last.attempt}:${last.timestamp}:${last.status ?? ''}:${last.passed ? 1 : 0}:${last.failFastHit ? 1 : 0}:${last.error ?? ''}` : ''}`,
    );
  }

  const edgeStateKeys = sortKeys(snap.edgeStates as unknown as Record<string, unknown>);
  parts.push(`es:${edgeStateKeys.length}`);
  for (const id of edgeStateKeys) {
    parts.push(`${id}=${snap.edgeStates[id]}`);
  }

  const ctxNodes = snap.context?.nodes ?? snap.context?.steps;
  const ctxNodeKeys = sortKeys(ctxNodes as unknown as Record<string, unknown>);
  parts.push(`cn:${ctxNodeKeys.length}`);
  for (const k of ctxNodeKeys) {
    const out = ctxNodes?.[k];
    const extKeys = sortKeys(out?.extracted as Record<string, unknown> | undefined).join(',');
    parts.push(
      `${k}|${out?.status ?? ''}|${out?.durationMs ?? ''}|${out?.sizeBytes ?? ''}|${out?.bodyText?.length ?? 0}|${extKeys}`,
    );
  }

  const ctxJs = snap.context?.js;
  const jsKeys = sortKeys(ctxJs);
  parts.push(`js:${jsKeys.length}`);
  for (const k of jsKeys) {
    const v = ctxJs?.[k];
    if (v && typeof v === 'object' && !Array.isArray(v)) {
      parts.push(`${k}={${sortKeys(v as Record<string, unknown>).join(',')}}`);
    } else if (Array.isArray(v)) {
      parts.push(`${k}=arr:${v.length}`);
    } else {
      const s = v === null || v === undefined ? String(v) : String(v).slice(0, 64);
      parts.push(`${k}=${typeof v}:${s}`);
    }
  }

  const ctxEnv = snap.context?.env;
  const envKeys = sortKeys(ctxEnv);
  parts.push(`env:${envKeys.length}`);
  for (const k of envKeys) {
    parts.push(`${k}=${ctxEnv?.[k] ?? ''}`);
  }

  return parts.join('\n');
}
