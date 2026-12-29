import assert from 'node:assert/strict';
import test from 'node:test';
import {
  WORKSPACE_SECRET_MASK,
  isMaskedSecretValue,
  isValidSecretKey,
  mergeScheduleRunStatus,
  sanitizeSecretInput,
} from '../src/types.ts';

function makeWorkspace({
  requestName = '原始接口',
  scheduleName = '每小时巡检',
  cronExpr = '0 * * * *',
  enabled = true,
  lastRunAt = null,
  lastStatus = null,
  lastRunId = null,
  lastError = null,
} = {}) {
  return {
    activeProjectId: 'p1',
    globalScripts: [],
    projects: [
      {
        id: 'p1',
        name: '项目 1',
        description: '',
        environments: [],
        activeEnvironmentId: null,
        requests: [{ id: 'r1', name: requestName }],
        openRequestIds: ['r1'],
        activeRequestId: 'r1',
        scripts: [],
        flows: [{ id: 'f1', name: '主流程', description: '', inputs: [], nodes: [], edges: [] }],
        activeFlowId: 'f1',
        schedules: [
          {
            id: 's1',
            name: scheduleName,
            enabled,
            flowId: 'f1',
            environmentId: null,
            cronExpr,
            lastRunAt,
            lastStatus,
            lastRunId,
            lastError,
          },
        ],
      },
    ],
  };
}

test('mergeScheduleRunStatus updates only schedule last* fields and preserves pending edits', () => {
  const local = makeWorkspace({
    requestName: '本地未保存修改',
    scheduleName: '本地修改名称',
    cronExpr: '*/5 * * * *',
    enabled: false,
    lastRunAt: '2026-12-28T09:00:00Z',
    lastStatus: 'passed',
    lastRunId: 'run-1',
    lastError: null,
  });
  const incoming = makeWorkspace({
    requestName: '引擎旧接口',
    scheduleName: '引擎旧名称',
    cronExpr: '0 * * * *',
    enabled: true,
    lastRunAt: '2026-12-28T10:00:00Z',
    lastStatus: 'failed',
    lastRunId: 'run-2',
    lastError: 'timeout',
  });

  const merged = mergeScheduleRunStatus(local, incoming);
  assert.notEqual(merged, local);
  assert.equal(merged.projects[0].requests[0].name, '本地未保存修改');
  assert.deepEqual(merged.projects[0].schedules[0], {
    id: 's1',
    name: '本地修改名称',
    enabled: false,
    flowId: 'f1',
    environmentId: null,
    cronExpr: '*/5 * * * *',
    lastRunAt: '2026-12-28T10:00:00Z',
    lastStatus: 'failed',
    lastRunId: 'run-2',
    lastError: 'timeout',
  });
});

test('mergeScheduleRunStatus returns the exact reference when schedule run status is unchanged', () => {
  const local = makeWorkspace({
    lastRunAt: '2026-12-28T10:00:00Z',
    lastStatus: 'passed',
    lastRunId: 'run-2',
    lastError: null,
  });
  const incoming = makeWorkspace({
    requestName: '其他差异',
    lastRunAt: '2026-12-28T10:00:00Z',
    lastStatus: 'passed',
    lastRunId: 'run-2',
    lastError: null,
  });

  assert.equal(mergeScheduleRunStatus(local, incoming), local);
});

test('secret key validation and mask sentinel sanitization work as expected', () => {
  assert.equal(isValidSecretKey('defaultBearerToken'), true);
  assert.equal(isValidSecretKey(' db.password-1_v2 '), true);
  assert.equal(isValidSecretKey(''), false);
  assert.equal(isValidSecretKey('bad key'), false);
  assert.equal(isValidSecretKey('a'.repeat(129)), false);

  assert.equal(isMaskedSecretValue(WORKSPACE_SECRET_MASK), true);
  assert.equal(isMaskedSecretValue('{{secret.dbPassword}}'), false);
  assert.equal(isMaskedSecretValue(''), false);

  assert.equal(sanitizeSecretInput('***'), null);
  assert.equal(sanitizeSecretInput(' *** '), null);
  assert.equal(sanitizeSecretInput('{{secret.dbPassword}}'), '{{secret.dbPassword}}');
  assert.equal(sanitizeSecretInput(''), '');
});
