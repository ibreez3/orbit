import {
  extractJsReturnFields,
  type ApiRequestSpec,
  type FlowNode,
  type FlowRunSnapshot,
  type JsScriptSpec,
  type TestEnvironment,
} from './types';

export interface VariableOption {
  expression: string;
  group: 'node' | 'env' | 'js';
  groupLabel: string;
  fieldName: string;
  displayPath: string;
  previewValue?: string;
  isEnvelope?: boolean;
}

export interface AutoExtractedField {
  fieldName: string;
  path: string;
  expression: string;
  previewValue: string;
  isEnvelope: boolean;
}

const TOP_ENVELOPE_KEYS = new Set([
  'success',
  'errorCode',
  'errorMessage',
  'code',
  'msg',
  'message',
  'traceId',
]);

const PAGINATION_KEYS = new Set([
  'current',
  'pageIndex',
  'pageSize',
  'total',
]);

function formatPreview(value: unknown): string {
  if (value === null || value === undefined) return '';
  const text = typeof value === 'string' ? value : JSON.stringify(value);
  return text.length > 42 ? `${text.slice(0, 42)}…` : text;
}

function sortedEntries(obj: Record<string, unknown>): [string, unknown][] {
  return Object.entries(obj).sort(([a], [b]) => a.localeCompare(b));
}

function isScalar(value: unknown): value is string | number | boolean {
  const t = typeof value;
  return t === 'string' || t === 'number' || t === 'boolean';
}

function isEnvelopePath(path: string, key: string, depth: number): boolean {
  if (depth === 0 && TOP_ENVELOPE_KEYS.has(key)) return true;
  if (path === `data.${key}` && PAGINATION_KEYS.has(key)) return true;
  return false;
}

function leafNameFromPath(path: string): string {
  const seg = path.split('.').pop() || path;
  return seg.replace(/\[\d+\]/g, '') || path;
}

export function extractAutoFieldsFromBody(
  nodeKey: string,
  body: unknown,
): AutoExtractedField[] {
  const out: AutoExtractedField[] = [];
  const walk = (value: unknown, prefix: string, depth: number) => {
    if (depth > 6 || out.length >= 80 || value === null || value === undefined) return;
    if (Array.isArray(value)) {
      if (value.length === 0) return;
      const first = value[0];
      const nextPath = `${prefix}[0]`;
      if (isScalar(first)) {
        out.push({
          fieldName: leafNameFromPath(prefix),
          path: nextPath,
          expression: `{{inputs.nodes.${nodeKey}.${nextPath}}}`,
          previewValue: formatPreview(first),
          isEnvelope: false,
        });
      } else if (typeof first === 'object' && first !== null) {
        walk(first, nextPath, depth + 1);
      }
      return;
    }
    if (typeof value === 'object') {
      for (const [k, v] of sortedEntries(value as Record<string, unknown>)) {
        if (out.length >= 80) break;
        const nextPath = prefix ? `${prefix}.${k}` : k;
        if (isScalar(v)) {
          out.push({
            fieldName: k,
            path: nextPath,
            expression: `{{inputs.nodes.${nodeKey}.${nextPath}}}`,
            previewValue: formatPreview(v),
            isEnvelope: isEnvelopePath(nextPath, k, depth),
          });
        } else if (typeof v === 'object' && v !== null) {
          walk(v, nextPath, depth + 1);
        }
      }
    }
  };
  walk(body, '', 0);
  const business = out.filter((f) => !f.isEnvelope);
  const envelope = out.filter((f) => f.isEnvelope);
  return [...business, ...envelope];
}

export function buildBuiltinVariableOptions(): VariableOption[] {
  const groupLabel = '内置动态变量（每次请求实时生成）';
  return [
    { expression: '{{$timestamp}}', group: 'env', groupLabel, fieldName: 'timestamp', displayPath: '$timestamp', previewValue: 'Unix 秒级时间戳' },
    { expression: '{{$timestampMs}}', group: 'env', groupLabel, fieldName: 'timestampMs', displayPath: '$timestampMs', previewValue: 'Unix 毫秒时间戳' },
    { expression: '{{$isoTimestamp}}', group: 'env', groupLabel, fieldName: 'isoTimestamp', displayPath: '$isoTimestamp', previewValue: 'ISO8601 UTC 时间' },
    { expression: '{{$date}}', group: 'env', groupLabel, fieldName: 'date', displayPath: '$date', previewValue: '当前日期 YYYY-MM-DD' },
    { expression: '{{$uuid}}', group: 'env', groupLabel, fieldName: 'uuid', displayPath: '$uuid', previewValue: '随机 UUID v4' },
    { expression: '{{$shortId}}', group: 'env', groupLabel, fieldName: 'shortId', displayPath: '$shortId', previewValue: '8 位随机十六进制' },
    { expression: '{{$randomInt:1,1000}}', group: 'env', groupLabel, fieldName: 'randomInt', displayPath: '$randomInt:1,1000', previewValue: '范围随机整数' },
    { expression: '{{$randomString:8}}', group: 'env', groupLabel, fieldName: 'randomString', displayPath: '$randomString:8', previewValue: '8 位随机字母数字' },
    { expression: '{{$randomIp}}', group: 'env', groupLabel, fieldName: 'randomIp', displayPath: '$randomIp', previewValue: '随机内网 IP (10.x.y.z)' },
    { expression: '{{$randomEmail}}', group: 'env', groupLabel, fieldName: 'randomEmail', displayPath: '$randomEmail', previewValue: '随机测试邮箱' },
  ];
}

export function buildEnvVariableOptions(env?: TestEnvironment): VariableOption[] {
  if (!env) return [];
  const groupLabel = `环境变量 (${env.name})`;
  const out: VariableOption[] = [];
  for (const kv of env.variables) {
    const key = kv.key.trim();
    if (!kv.enabled || !key) continue;
    out.push({
      expression: `{{inputs.env.${key}}}`,
      group: 'env',
      groupLabel,
      fieldName: key,
      displayPath: `env.${key}`,
      previewValue: formatPreview(kv.value),
    });
  }
  return out;
}

export function buildJsVariableOptions(
  projectScripts: JsScriptSpec[],
  globalScripts: JsScriptSpec[],
  jsCache?: Record<string, unknown>,
): VariableOption[] {
  const out: VariableOption[] = [];
  const seen = new Set<string>();
  const groupLabel = 'JS 脚本库（项目 + 全局）';
  for (const s of [...projectScripts, ...globalScripts]) {
    if (seen.has(s.key)) continue;
    seen.add(s.key);
    const cached = jsCache?.[s.key];
    if (cached && typeof cached === 'object' && !Array.isArray(cached)) {
      for (const [k, v] of sortedEntries(cached as Record<string, unknown>)) {
        out.push({
          expression: `{{inputs.js.${s.key}.${k}}}`,
          group: 'js',
          groupLabel,
          fieldName: k,
          displayPath: `js.${s.key}.${k}`,
          previewValue: formatPreview(v),
        });
      }
    } else if (isScalar(cached)) {
      out.push({
        expression: `{{inputs.js.${s.key}}}`,
        group: 'js',
        groupLabel,
        fieldName: s.key,
        displayPath: `js.${s.key}`,
        previewValue: formatPreview(cached),
      });
    } else {
      const fields = extractJsReturnFields(s.code);
      if (fields.length > 0) {
        for (const f of fields) {
          out.push({
            expression: `{{inputs.js.${s.key}.${f}}}`,
            group: 'js',
            groupLabel,
            fieldName: f,
            displayPath: `js.${s.key}.${f}`,
          });
        }
      } else {
        out.push({
          expression: `{{inputs.js.${s.key}}}`,
          group: 'js',
          groupLabel,
          fieldName: s.key,
          displayPath: `js.${s.key}`,
        });
      }
    }
  }
  return out;
}

export function buildUpstreamNodeVariableOptions(
  upstreamNodes: FlowNode[],
  projectRequests: ApiRequestSpec[],
  runSnap?: FlowRunSnapshot,
): VariableOption[] {
  const out: VariableOption[] = [];
  for (const u of upstreamNodes) {
    const groupLabel = `上游 · ${u.key} (${u.title})`;
    const stepOut = runSnap?.context.nodes?.[u.key] || runSnap?.context.steps?.[u.key];
    const spec = u.request || projectRequests.find((r) => r.id === u.refRequestId);
    const seenExpr = new Set<string>();
    const startLen = out.length;

    const pushOpt = (opt: VariableOption) => {
      if (seenExpr.has(opt.expression)) return;
      seenExpr.add(opt.expression);
      out.push(opt);
    };

    if (stepOut && stepOut.body !== null && stepOut.body !== undefined) {
      for (const f of extractAutoFieldsFromBody(u.key, stepOut.body)) {
        pushOpt({
          expression: f.expression,
          group: 'node',
          groupLabel,
          fieldName: f.fieldName,
          displayPath: `${u.key}.${f.path}`,
          previewValue: f.previewValue,
          isEnvelope: f.isEnvelope,
        });
      }
    }

    if (stepOut?.extracted) {
      for (const [varName, val] of sortedEntries(stepOut.extracted)) {
        const clean = varName.trim();
        if (!clean) continue;
        pushOpt({
          expression: `{{inputs.nodes.${u.key}.${clean}}}`,
          group: 'node',
          groupLabel,
          fieldName: clean,
          displayPath: `${u.key}.${clean}`,
          previewValue: formatPreview(val),
          isEnvelope: false,
        });
      }
    }

    if (!stepOut) {
      const candidatePaths = new Set<string>();
      for (const ext of spec?.extractors ?? []) {
        if (ext.source === 'json' && ext.path.trim()) candidatePaths.add(ext.path.trim());
      }
      for (const rule of spec?.assertions ?? []) {
        if (rule.source === 'json' && rule.path.trim()) candidatePaths.add(rule.path.trim());
      }
      for (const p of Array.from(candidatePaths).sort((a, b) => a.localeCompare(b))) {
        const fieldName = leafNameFromPath(p);
        pushOpt({
          expression: `{{inputs.nodes.${u.key}.${p}}}`,
          group: 'node',
          groupLabel,
          fieldName,
          displayPath: `${u.key}.${p}`,
          isEnvelope: TOP_ENVELOPE_KEYS.has(p),
        });
      }
      if (out.length === startLen) {
        if (u.forEach?.enabled) {
          pushOpt({
            expression: `{{inputs.nodes.${u.key}.items}}`,
            group: 'node',
            groupLabel,
            fieldName: 'items',
            displayPath: `${u.key}.items`,
            previewValue: 'For-Each 聚合结果数组',
            isEnvelope: false,
          });
          pushOpt({
            expression: `{{inputs.nodes.${u.key}.count}}`,
            group: 'node',
            groupLabel,
            fieldName: 'count',
            displayPath: `${u.key}.count`,
            previewValue: 'For-Each 总项数',
            isEnvelope: false,
          });
          pushOpt({
            expression: `{{inputs.nodes.${u.key}.items[0].data}}`,
            group: 'node',
            groupLabel,
            fieldName: 'data',
            displayPath: `${u.key}.items[0].data`,
            previewValue: '第 1 项响应 data',
            isEnvelope: false,
          });
        } else {
          pushOpt({
            expression: `{{inputs.nodes.${u.key}.data}}`,
            group: 'node',
            groupLabel,
            fieldName: 'data',
            displayPath: `${u.key}.data`,
            previewValue: '运行后展开全部字段',
            isEnvelope: false,
          });
        }
      }
    }

    pushOpt({
      expression: `{{inputs.nodes.${u.key}.$status}}`,
      group: 'node',
      groupLabel,
      fieldName: 'status',
      displayPath: `${u.key}.$status`,
      previewValue: stepOut ? String(stepOut.status) : undefined,
      isEnvelope: true,
    });
  }
  return out;
}

export function buildForEachItemVariableOptions(
  node: FlowNode | null,
  _upstreamNodes: FlowNode[],
  _projectScripts: JsScriptSpec[],
  _globalScripts: JsScriptSpec[],
  runSnap?: FlowRunSnapshot,
): VariableOption[] {
  if (!node || node.kind !== 'api_step' || !node.forEach?.enabled) return [];
  const itemVar = (node.forEach.itemVar || 'item').trim() || 'item';
  const groupLabel = `For-Each 当前遍历项 (${itemVar})`;
  const out: VariableOption[] = [];
  const seen = new Set<string>();
  const push = (fieldName: string, path: string, previewValue?: string) => {
    const expression = `{{inputs.${path}}}`;
    if (seen.has(expression)) return;
    seen.add(expression);
    out.push({
      expression,
      group: 'node',
      groupLabel,
      fieldName,
      displayPath: path,
      previewValue,
    });
  };
  push(itemVar, itemVar, '当前遍历项完整值');
  push('itemIndex', 'itemIndex', '当前索引 (0 起)');
  if (itemVar !== 'item') {
    push(`${itemVar}Index`, `${itemVar}Index`, '当前索引 (0 起)');
  }

  let sample: unknown = null;
  const rawExpr = (node.forEach.itemsExpr || '').trim();
  const normalized = rawExpr.replace(/^\{\{\s*(?:json:)?/, '').replace(/\}\}$/, '').trim();
  const jsMatch = normalized.match(/^inputs\.js\.([A-Za-z0-9_-]+)(?:\.(.+))?$/);
  if (jsMatch && runSnap?.context.js) {
    const root = runSnap.context.js[jsMatch[1]];
    const arr = jsMatch[2]
      ? jsMatch[2].split('.').reduce<unknown>((acc, seg) => (acc && typeof acc === 'object' ? (acc as Record<string, unknown>)[seg] : undefined), root)
      : root;
    if (Array.isArray(arr) && arr.length > 0) sample = arr[0];
  }
  const nodeMatch = normalized.match(/^inputs\.nodes\.([A-Za-z0-9_-]+)\.(.+)$/);
  if (!sample && nodeMatch && runSnap) {
    const stepOut = runSnap.context.nodes?.[nodeMatch[1]] || runSnap.context.steps?.[nodeMatch[1]];
    if (stepOut?.body && typeof stepOut.body === 'object') {
      const arr = nodeMatch[2].split('.').reduce<unknown>((acc, seg) => (acc && typeof acc === 'object' ? (acc as Record<string, unknown>)[seg] : undefined), stepOut.body);
      if (Array.isArray(arr) && arr.length > 0) sample = arr[0];
    }
  }
  if (!sample && runSnap) {
    const selfOut = runSnap.context.nodes?.[node.key] || runSnap.context.steps?.[node.key];
    const selfItems = (selfOut?.body as Record<string, unknown> | undefined)?.items;
    if (Array.isArray(selfItems) && selfItems.length > 0) {
      sample = (selfItems[0] as Record<string, unknown>)?.item;
    }
  }

  if (sample && typeof sample === 'object' && !Array.isArray(sample)) {
    for (const [k, v] of sortedEntries(sample as Record<string, unknown>)) {
      push(k, `${itemVar}.${k}`, formatPreview(v));
    }
  } else if (rawExpr.includes('baas_random_k8s_hosts')) {
    for (const [k, desc] of [
      ['hostId', '派生物理节点 hostId (用于查 License)'],
      ['nodename', 'K8s 物理节点名'],
      ['nodeUid', 'K8s 物理节点 UID'],
      ['role', '节点角色 VP / NVP'],
      ['nodeId', '节点标识 node-v1xxxx'],
      ['nickname', '节点展示名 node1'],
      ['index', '序号'],
    ]) {
      push(k, `${itemVar}.${k}`, desc);
    }
  }
  return out;
}

export function buildNotifyRuntimeVariableOptions(): VariableOption[] {
  const failureGroup = '失败现场上下文 (inputs.failure.*)';
  const runGroup = '编排运行元数据 (inputs.run.*)';
  return [
    {
      expression: '{{inputs.failure.nodeKey}}',
      group: 'node',
      groupLabel: failureGroup,
      fieldName: 'nodeKey',
      displayPath: 'failure.nodeKey',
      previewValue: '首个失败节点 key',
    },
    {
      expression: '{{inputs.failure.nodeTitle}}',
      group: 'node',
      groupLabel: failureGroup,
      fieldName: 'nodeTitle',
      displayPath: 'failure.nodeTitle',
      previewValue: '首个失败节点名称',
    },
    {
      expression: '{{inputs.failure.error}}',
      group: 'node',
      groupLabel: failureGroup,
      fieldName: 'error',
      displayPath: 'failure.error',
      previewValue: '失败原因/断言详情',
    },
    {
      expression: '{{inputs.failure.httpStatus}}',
      group: 'node',
      groupLabel: failureGroup,
      fieldName: 'httpStatus',
      displayPath: 'failure.httpStatus',
      previewValue: 'HTTP 状态码',
    },
    {
      expression: '{{inputs.failure.summary}}',
      group: 'node',
      groupLabel: failureGroup,
      fieldName: 'summary',
      displayPath: 'failure.summary',
      previewValue: '全部失败节点 Markdown 汇总',
    },
    {
      expression: '{{inputs.run.projectName}}',
      group: 'env',
      groupLabel: runGroup,
      fieldName: 'projectName',
      displayPath: 'run.projectName',
      previewValue: '当前项目名称',
    },
    {
      expression: '{{inputs.run.envName}}',
      group: 'env',
      groupLabel: runGroup,
      fieldName: 'envName',
      displayPath: 'run.envName',
      previewValue: '当前环境名称',
    },
    {
      expression: '{{inputs.run.flowName}}',
      group: 'env',
      groupLabel: runGroup,
      fieldName: 'flowName',
      displayPath: 'run.flowName',
      previewValue: '功能编排名称',
    },
    {
      expression: '{{inputs.run.status}}',
      group: 'env',
      groupLabel: runGroup,
      fieldName: 'status',
      displayPath: 'run.status',
      previewValue: '运行状态',
    },
    {
      expression: '{{inputs.run.durationMs}}',
      group: 'env',
      groupLabel: runGroup,
      fieldName: 'durationMs',
      displayPath: 'run.durationMs',
      previewValue: '总耗时 (ms)',
    },
    {
      expression: '{{inputs.run.passedCount}}',
      group: 'env',
      groupLabel: runGroup,
      fieldName: 'passedCount',
      displayPath: 'run.passedCount',
      previewValue: '通过节点数',
    },
    {
      expression: '{{inputs.run.failedCount}}',
      group: 'env',
      groupLabel: runGroup,
      fieldName: 'failedCount',
      displayPath: 'run.failedCount',
      previewValue: '失败节点数',
    },
  ];
}
