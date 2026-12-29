import { useEffect, useState } from 'react';
import {
  Clock,
  Copy,
  Play,
  Plus,
  Terminal,
  Trash2,
  X,
} from 'lucide-react';
import { copyText, orbitCall } from '../bridge';
import {
  uid,
  type FlowScheduleSpec,
  type FunctionalFlow,
  type TestProject,
} from '../types';

const CRON_PRESETS = ['*/15 * * * *', '0 * * * *', '0 2 * * *', '0 9 * * 1-5'];
const ENGINE_BIN =
  '"$HOME/Library/Application Support/orbit/plugins/com.orbit.testing/bin/orbit-testing-engine"';

function SchedulePreview(props: { cronExpr: string }) {
  const { cronExpr } = props;
  const [nextRuns, setNextRuns] = useState<string[]>([]);
  const [errorText, setErrorText] = useState<string>('');
  const [loading, setLoading] = useState<boolean>(false);

  useEffect(() => {
    const trimmed = cronExpr.trim();
    if (!trimmed) {
      setNextRuns([]);
      setErrorText('');
      return;
    }
    let cancelled = false;
    const timer = window.setTimeout(() => {
      setLoading(true);
      setErrorText('');
      void orbitCall<{ nextRuns: string[] }>('schedule.preview', {
        cronExpr: trimmed,
      })
        .then((res) => {
          if (cancelled) return;
          setNextRuns(Array.isArray(res.nextRuns) ? res.nextRuns.slice(0, 3) : []);
        })
        .catch((err) => {
          if (cancelled) return;
          setNextRuns([]);
          setErrorText(String(err));
        })
        .finally(() => {
          if (!cancelled) setLoading(false);
        });
    }, 250);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [cronExpr]);

  if (loading) {
    return (
      <span style={{ fontSize: 11, color: 'var(--orbit-subtext)' }}>
        正在计算下次触发时间…
      </span>
    );
  }
  if (errorText) {
    return (
      <span className="pill danger" style={{ alignSelf: 'flex-start' }}>
        {errorText}
      </span>
    );
  }
  if (nextRuns.length === 0) {
    return null;
  }
  return (
    <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
      <span style={{ fontSize: 11, color: 'var(--orbit-subtext)' }}>未来 3 次触发：</span>
      {nextRuns.map((time, idx) => (
        <span
          key={`${time}-${idx}`}
          className="pill"
          style={{ fontFamily: 'var(--orbit-font-mono)', fontSize: 10.5 }}
        >
          {time}
        </span>
      ))}
    </div>
  );
}

export function ScheduleCliModal(props: {
  project: TestProject;
  activeFlow?: FunctionalFlow | null;
  onUpdateProject: (updater: (p: TestProject) => TestProject) => void;
  onRunFlowNow: (flowId: string, envId?: string | null) => void;
  onClose: () => void;
  onToast: (msg: string) => void;
}) {
  const { project, activeFlow, onUpdateProject, onRunFlowNow, onClose, onToast } = props;
  const [tab, setTab] = useState<'cron' | 'cli'>('cron');
  const [cliFlowId, setCliFlowId] = useState<string>(
    activeFlow?.id || project.flows[0]?.id || '',
  );
  const [cliEnvId, setCliEnvId] = useState<string>(
    project.activeEnvironmentId || project.environments[0]?.id || '',
  );

  const schedules = project.schedules ?? [];

  const setSchedules = (next: FlowScheduleSpec[]) => {
    onUpdateProject((p) => ({ ...p, schedules: next }));
  };

  const addSchedule = () => {
    const next: FlowScheduleSpec = {
      id: uid('sched'),
      name: '定时巡检任务',
      enabled: true,
      flowId: activeFlow?.id || project.flows[0]?.id || '',
      environmentId: project.activeEnvironmentId || project.environments[0]?.id || null,
      cronExpr: '0 * * * *',
      lastRunAt: null,
      lastStatus: null,
      lastRunId: null,
      lastError: null,
    };
    setSchedules([...schedules, next]);
  };

  const updateSchedule = (id: string, patch: Partial<FlowScheduleSpec>) => {
    setSchedules(
      schedules.map((item) => (item.id === id ? { ...item, ...patch } : item)),
    );
  };

  const deleteSchedule = (id: string) => {
    const target = schedules.find((item) => item.id === id);
    setSchedules(schedules.filter((item) => item.id !== id));
    if (target) {
      onToast(`已删除巡检任务：${target.name}`);
    }
  };

  const targetFlowId = cliFlowId || '<flowId>';
  const targetEnvId = cliEnvId || '<envId>';

  const runCmd = `${ENGINE_BIN} run --project "${project.id}" --flow "${targetFlowId}" --env "${targetEnvId}" --report-html ./report.html --junit ./junit.xml`;
  const listCmd = `${ENGINE_BIN} list`;

  const githubActionsYaml = [
    'name: Orbit Flow Check',
    'on:',
    '  schedule:',
    "    - cron: '0 * * * *'",
    '  workflow_dispatch:',
    'jobs:',
    '  test:',
    '    runs-on: macos-latest',
    '    steps:',
    '      - uses: actions/checkout@v4',
    '      - name: Run Orbit testing flow',
    '        run: |',
    `          ${runCmd}`,
    '      - name: Upload test reports',
    '        if: always()',
    '        uses: actions/upload-artifact@v4',
    '        with:',
    '          name: orbit-test-reports',
    '          path: |',
    '            ./report.html',
    '            ./junit.xml',
  ].join('\n');

  const gitlabCiYaml = [
    'orbit_flow_check:',
    '  tags:',
    '    - macos',
    '  script:',
    `    - '${runCmd}'`,
    '  artifacts:',
    '    when: always',
    '    paths:',
    '      - report.html',
    '    reports:',
    '      junit: junit.xml',
  ].join('\n');

  const copyBlock = async (label: string, content: string) => {
    await copyText(content);
    onToast(`已复制${label}`);
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(860px, 95vw)', height: 'min(660px, 88vh)', maxHeight: '88vh' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
            <Clock size={15} color="var(--orbit-accent)" />
            <span>定时巡检与 CLI 无头执行 · {project.name}</span>
          </div>
          <button type="button" className="btn btn-ghost btn-xs" onClick={onClose}>
            <X size={15} />
          </button>
        </div>

        <div
          className="modal-body"
          style={{ display: 'flex', flexDirection: 'column', gap: 14 }}
        >
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10, flexWrap: 'wrap' }}>
            <div className="segmented">
              <button
                type="button"
                className={`seg-btn ${tab === 'cron' ? 'active' : ''}`}
                onClick={() => setTab('cron')}
              >
                <Clock size={12} /> 定时巡检 (Cron)
              </button>
              <button
                type="button"
                className={`seg-btn ${tab === 'cli' ? 'active' : ''}`}
                onClick={() => setTab('cli')}
              >
                <Terminal size={12} /> CLI 无头执行 &amp; CI
              </button>
            </div>
            {tab === 'cron' && (
              <button type="button" className="btn btn-primary btn-xs" onClick={addSchedule}>
                <Plus size={12} /> 新建巡检任务
              </button>
            )}
          </div>

          {tab === 'cron' ? (
            schedules.length === 0 ? (
              <div className="empty-state">
                <Clock size={28} color="var(--orbit-subtext)" />
                <div>暂无定时巡检任务</div>
                <div style={{ fontSize: 11.5 }}>
                  点击右上角「新建巡检任务」配置 Cron 自动回归执行
                </div>
              </div>
            ) : (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                {schedules.map((sched) => (
                  <div
                    key={sched.id}
                    style={{
                      padding: 12,
                      borderRadius: 8,
                      border: '1px solid var(--orbit-border)',
                      background: 'var(--orbit-card)',
                      display: 'flex',
                      flexDirection: 'column',
                      gap: 10,
                    }}
                  >
                    <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                      <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5, cursor: 'pointer' }}>
                        <input
                          type="checkbox"
                          checked={sched.enabled}
                          onChange={(e) =>
                            updateSchedule(sched.id, { enabled: e.target.checked })
                          }
                        />
                        <span style={{ fontSize: 11.5 }}>启用</span>
                      </label>
                      <input
                        className="field-input"
                        style={{ flex: 1, minWidth: 160, fontWeight: 600 }}
                        value={sched.name}
                        placeholder="任务名称"
                        onChange={(e) =>
                          updateSchedule(sched.id, { name: e.target.value })
                        }
                      />
                      <button
                        type="button"
                        className="btn btn-xs"
                        disabled={!sched.flowId}
                        onClick={() =>
                          onRunFlowNow(sched.flowId, sched.environmentId ?? null)
                        }
                      >
                        <Play size={11} /> 立即执行一次
                      </button>
                      <button
                        type="button"
                        className="btn btn-danger btn-xs"
                        onClick={() => deleteSchedule(sched.id)}
                      >
                        <Trash2 size={11} /> 删除
                      </button>
                    </div>

                    <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr', gap: 8 }}>
                      <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                        <span className="section-label" style={{ marginBottom: 0 }}>目标编排</span>
                        <select
                          className="field-select"
                          value={sched.flowId}
                          onChange={(e) =>
                            updateSchedule(sched.id, { flowId: e.target.value })
                          }
                        >
                          <option value="">请选择编排</option>
                          {project.flows.map((f) => (
                            <option key={f.id} value={f.id}>
                              {f.name}
                            </option>
                          ))}
                        </select>
                      </label>
                      <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                        <span className="section-label" style={{ marginBottom: 0 }}>执行环境</span>
                        <select
                          className="field-select"
                          value={sched.environmentId ?? ''}
                          onChange={(e) =>
                            updateSchedule(sched.id, {
                              environmentId: e.target.value || null,
                            })
                          }
                        >
                          <option value="">默认环境</option>
                          {project.environments.map((env) => (
                            <option key={env.id} value={env.id}>
                              {env.name}
                            </option>
                          ))}
                        </select>
                      </label>
                      <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                        <span className="section-label" style={{ marginBottom: 0 }}>Cron 表达式</span>
                        <input
                          className="field-input"
                          style={{ fontFamily: 'var(--orbit-font-mono)' }}
                          value={sched.cronExpr}
                          placeholder="0 * * * *"
                          onChange={(e) =>
                            updateSchedule(sched.id, { cronExpr: e.target.value })
                          }
                        />
                      </label>
                    </div>

                    <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                      <span style={{ fontSize: 11, color: 'var(--orbit-subtext)' }}>快捷预设：</span>
                      {CRON_PRESETS.map((preset) => (
                        <button
                          key={preset}
                          type="button"
                          className="token-chip"
                          onClick={() => updateSchedule(sched.id, { cronExpr: preset })}
                        >
                          {preset}
                        </button>
                      ))}
                    </div>

                    <SchedulePreview cronExpr={sched.cronExpr} />

                    {(sched.lastRunAt || sched.lastStatus || sched.lastError) && (
                      <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                        {sched.lastStatus && (
                          <span
                            className={`pill ${
                              sched.lastStatus === 'passed'
                                ? 'success'
                                : sched.lastStatus === 'failed'
                                  ? 'danger'
                                  : 'warning'
                            }`}
                          >
                            上次状态：{sched.lastStatus}
                          </span>
                        )}
                        {sched.lastRunAt && (
                          <span className="pill" style={{ fontFamily: 'var(--orbit-font-mono)' }}>
                            上次执行：{sched.lastRunAt}
                          </span>
                        )}
                        {sched.lastError && (
                          <span className="pill danger" style={{ wordBreak: 'break-word' }}>
                            {sched.lastError}
                          </span>
                        )}
                      </div>
                    )}
                  </div>
                ))}
              </div>
            )
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <span className="section-label" style={{ marginBottom: 0 }}>目标编排</span>
                  <select
                    className="field-select"
                    value={cliFlowId}
                    onChange={(e) => setCliFlowId(e.target.value)}
                  >
                    <option value="">&lt;flowId&gt;</option>
                    {project.flows.map((f) => (
                      <option key={f.id} value={f.id}>
                        {f.name} ({f.id})
                      </option>
                    ))}
                  </select>
                </label>
                <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <span className="section-label" style={{ marginBottom: 0 }}>执行环境</span>
                  <select
                    className="field-select"
                    value={cliEnvId}
                    onChange={(e) => setCliEnvId(e.target.value)}
                  >
                    <option value="">&lt;envId&gt;</option>
                    {project.environments.map((env) => (
                      <option key={env.id} value={env.id}>
                        {env.name} ({env.id})
                      </option>
                    ))}
                  </select>
                </label>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                <div className="section-label" style={{ marginBottom: 0 }}>
                  <span>macOS 本地执行</span>
                  <button
                    type="button"
                    className="btn btn-xs"
                    onClick={() => void copyBlock('本地执行命令', runCmd)}
                  >
                    <Copy size={11} /> 复制命令
                  </button>
                </div>
                <pre className="code-pre">{runCmd}</pre>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                <div className="section-label" style={{ marginBottom: 0 }}>
                  <span>列出全部项目与编排</span>
                  <button
                    type="button"
                    className="btn btn-xs"
                    onClick={() => void copyBlock('列表查询命令', listCmd)}
                  >
                    <Copy size={11} /> 复制命令
                  </button>
                </div>
                <pre className="code-pre">{listCmd}</pre>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                <div className="section-label" style={{ marginBottom: 0 }}>
                  <span>GitHub Actions 示例 YAML</span>
                  <button
                    type="button"
                    className="btn btn-xs"
                    onClick={() => void copyBlock('GitHub Actions YAML', githubActionsYaml)}
                  >
                    <Copy size={11} /> 复制 YAML
                  </button>
                </div>
                <pre className="code-pre">{githubActionsYaml}</pre>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                <div className="section-label" style={{ marginBottom: 0 }}>
                  <span>GitLab CI 示例 YAML</span>
                  <button
                    type="button"
                    className="btn btn-xs"
                    onClick={() => void copyBlock('GitLab CI YAML', gitlabCiYaml)}
                  >
                    <Copy size={11} /> 复制 YAML
                  </button>
                </div>
                <pre className="code-pre">{gitlabCiYaml}</pre>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
