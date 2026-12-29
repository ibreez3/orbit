import { useState } from 'react';
import { Bell, CheckCircle2, Copy, Plus, Send, Trash2, X, XCircle } from 'lucide-react';
import { copyText, orbitCall } from '../bridge';
import {
  createBlankWebhookChannel,
  emptyFlowNotifyPolicy,
  isMaskedSecretValue,
  sanitizeSecretInput,
  type FlowNotifyPolicy,
  type OrbitServer,
  type WebhookChannel,
  type WebhookProvider,
} from '../types';
import { buildNotifyRuntimeVariableOptions, type VariableOption } from '../variableOptions';
import { KvEditor } from './KvEditor';
import { VariableInput } from './VariableInput';

const CUSTOM_WEBHOOK_SPEC_SAMPLE = JSON.stringify(
  {
    specVersion: 'hostwren.webhook/v1',
    event: 'flow.failed',
    level: 'error',
    timestamp: '2026-12-25T10:00:00+08:00',
    timestampMs: 1798164000000,
    title: '【测试告警】订单服务 · 核心回归 执行失败',
    content: '### ❌ 订单服务 · 功能测试告警\n\n- **失败节点**：[step_4] 查询订单详情',
    mentions: {
      atAll: false,
      mobiles: ['13800001111'],
    },
    project: {
      id: 'proj-demo',
      name: '核心业务 API',
      environment: 'Staging 环境',
    },
    flow: {
      id: 'flow-order-e2e',
      name: '订单服务核心回归链路',
      runId: 'frun-xxxxxxxx',
      mode: 'full',
      status: 'failed',
      startedAt: '2026-12-25T09:59:50+08:00',
      finishedAt: '2026-12-25T10:00:00+08:00',
      durationMs: 10240,
      passedCount: 8,
      failedCount: 1,
    },
    failures: [
      {
        nodeId: 'node-31gmoofo',
        nodeKey: 'step_4',
        nodeTitle: '查询订单详情',
        httpStatus: 200,
        durationMs: 21,
        error: '断言失败: json.code eq 0，实际为 500',
      },
    ],
  },
  null,
  2,
);

export function webhookProviderLabel(provider: WebhookProvider): string {
  if (provider === 'dingtalk') return '钉钉';
  if (provider === 'feishu') return '飞书';
  return '自定义 Webhook';
}

interface ChannelsModalProps {
  channels: WebhookChannel[];
  servers: OrbitServer[];
  projectId: string;
  variableOptions: VariableOption[];
  onChange: (channels: WebhookChannel[]) => void;
  onClose: () => void;
  onToast: (msg: string) => void;
}

export function WebhookChannelsModal({
  channels,
  servers,
  projectId,
  variableOptions,
  onChange,
  onClose,
  onToast,
}: ChannelsModalProps) {
  const [selectedId, setSelectedId] = useState<string | null>(channels[0]?.id ?? null);
  const [showSpec, setShowSpec] = useState(false);
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<{ ok: boolean; text: string } | null>(null);

  const selected = channels.find((c) => c.id === selectedId) || channels[0] || null;
  const isSecretMasked = selected ? isMaskedSecretValue(selected.secret) : false;

  const addChannel = (provider: WebhookProvider) => {
    const next = createBlankWebhookChannel(provider);
    onChange([...channels, next]);
    setSelectedId(next.id);
    setTestResult(null);
    if (provider === 'custom') setShowSpec(true);
  };

  const updateSelected = (patch: Partial<WebhookChannel>) => {
    if (!selected) return;
    onChange(channels.map((c) => (c.id === selected.id ? { ...c, ...patch } : c)));
  };

  const deleteSelected = () => {
    if (!selected) return;
    const next = channels.filter((c) => c.id !== selected.id);
    onChange(next);
    setSelectedId(next[0]?.id ?? null);
    setTestResult(null);
    onToast(`已删除通知渠道：${selected.name}`);
  };

  const sendTest = async () => {
    if (!selected) return;
    setTesting(true);
    setTestResult(null);
    try {
      const res = await orbitCall<{ ok: boolean; status: number; durationMs: number }>('webhook.test', {
        channel: selected,
        projectId,
      });
      setTestResult({
        ok: true,
        text: `测试通知发送成功（HTTP ${res.status} · ${res.durationMs} ms）`,
      });
    } catch (err) {
      setTestResult({ ok: false, text: String(err) });
    } finally {
      setTesting(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(860px, 95vw)', height: 'min(640px, 88vh)', maxHeight: '88vh' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
            <Bell size={15} color="var(--orbit-accent)" />
            <span>Webhook 通知渠道管理（钉钉 / 飞书 / 自定义规范）</span>
          </div>
          <button type="button" className="btn btn-ghost btn-xs" onClick={onClose}>
            <X size={15} />
          </button>
        </div>

        <div className="modal-body" style={{ display: 'flex', gap: 14, padding: 0, overflow: 'hidden' }}>
          <div
            style={{
              width: 248,
              flexShrink: 0,
              borderRight: '1px solid var(--orbit-border)',
              padding: 12,
              display: 'flex',
              flexDirection: 'column',
              gap: 8,
              overflowY: 'auto',
              background: 'var(--orbit-surface)',
            }}
          >
            <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
              <button type="button" className="btn btn-xs" onClick={() => addChannel('dingtalk')}>
                <Plus size={12} /> 钉钉机器人
              </button>
              <button type="button" className="btn btn-xs" onClick={() => addChannel('feishu')}>
                <Plus size={12} /> 飞书机器人
              </button>
              <button type="button" className="btn btn-xs" onClick={() => addChannel('custom')}>
                <Plus size={12} /> 自定义 Webhook
              </button>
            </div>

            <div style={{ borderTop: '1px solid var(--orbit-border)', paddingTop: 8, display: 'flex', flexDirection: 'column', gap: 3 }}>
              {channels.length === 0 ? (
                <div style={{ fontSize: 11.5, color: 'var(--orbit-subtext)', padding: '8px 4px' }}>
                  暂无通知渠道，点击上方按钮添加机器人
                </div>
              ) : (
                channels.map((ch) => (
                  <div
                    key={ch.id}
                    className={`list-item ${selected?.id === ch.id ? 'active' : ''}`}
                    onClick={() => {
                      setSelectedId(ch.id);
                      setTestResult(null);
                    }}
                  >
                    <span className={`wh-provider-tag ${ch.provider}`}>
                      {ch.provider === 'dingtalk' ? '钉钉' : ch.provider === 'feishu' ? '飞书' : '自定'}
                    </span>
                    <span className="list-item-title">{ch.name || '未命名渠道'}</span>
                  </div>
                ))
              )}
            </div>
          </div>

          <div style={{ flex: 1, minWidth: 0, padding: 16, overflowY: 'auto', display: 'flex', flexDirection: 'column', gap: 12 }}>
            {!selected ? (
              <div className="empty-state">
                <Bell size={28} color="var(--orbit-subtext)" />
                <div>在左侧添加钉钉、飞书或自定义 Webhook 通知渠道</div>
                <div style={{ fontSize: 11.5 }}>
                  支持加签安全校验、SSH 隧道出口转发、画布节点及全局无人值守失败兜底告警
                </div>
              </div>
            ) : (
              <>
                <div style={{ display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
                  <input
                    className="field-input"
                    style={{ flex: 1, minWidth: 140, fontWeight: 600 }}
                    value={selected.name}
                    placeholder="渠道名称，如：研发告警钉钉群"
                    onChange={(e) => updateSelected({ name: e.target.value })}
                  />
                  <select
                    className="field-select"
                    value={selected.provider}
                    onChange={(e) =>
                      updateSelected({ provider: e.target.value as WebhookProvider })
                    }
                  >
                    <option value="dingtalk">钉钉机器人 (DingTalk)</option>
                    <option value="feishu">飞书机器人 (Feishu v2)</option>
                    <option value="custom">自定义 Webhook (v1 规范)</option>
                  </select>
                  <button
                    type="button"
                    className="btn btn-primary btn-xs"
                    disabled={testing}
                    onClick={sendTest}
                  >
                    <Send size={12} /> {testing ? '发送中…' : '发送测试通知'}
                  </button>
                  <button
                    type="button"
                    className="btn btn-danger btn-xs"
                    title="删除此渠道"
                    onClick={deleteSelected}
                  >
                    <Trash2 size={12} />
                  </button>
                </div>

                {testResult && (
                  <div
                    className={`pill ${testResult.ok ? 'success' : 'danger'}`}
                    style={{ borderRadius: 6, padding: '6px 10px', justifyContent: 'flex-start' }}
                  >
                    {testResult.ok ? <CheckCircle2 size={13} /> : <XCircle size={13} />}
                    <span style={{ wordBreak: 'break-word' }}>{testResult.text}</span>
                  </div>
                )}

                <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <span className="section-label" style={{ marginBottom: 0 }}>Webhook 地址（敏感 Token 建议填 {'{{secret.x}}'} 或环境变量引用）</span>
                  <VariableInput
                    mono
                    value={selected.url}
                    options={variableOptions}
                    placeholder={
                      selected.provider === 'dingtalk'
                        ? 'https://oapi.dingtalk.com/robot/send?access_token={{secret.dingtalkToken}}'
                        : selected.provider === 'feishu'
                          ? 'https://open.feishu.cn/open-apis/bot/v2/hook/{{secret.feishuHookId}}'
                          : 'https://your-gateway.example.com/hooks/hostwren'
                    }
                    onChange={(url) => updateSelected({ url })}
                  />
                </label>

                <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <span className="section-label" style={{ marginBottom: 0 }}>
                    {selected.provider === 'custom'
                      ? 'HMAC-SHA256 签名密钥（可选，推荐填 {{secret.webhookSecret}}，携带 X-Hostwren-Signature）'
                      : '机器人加签 Secret（可选，推荐填 {{secret.webhookSecret}}）'}
                  </span>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                    <VariableInput
                      mono
                      style={{ flex: 1 }}
                      value={isSecretMasked ? '' : selected.secret}
                      options={variableOptions}
                      placeholder={
                        isSecretMasked
                          ? '已保存（已脱敏，留空保持不变；输入新值或 {{secret.webhookSecret}} 覆盖）'
                          : '推荐填 {{secret.webhookSecret}}（留空则不加签）'
                      }
                      onChange={(secret) => {
                        const next = sanitizeSecretInput(secret);
                        if (next !== null) updateSelected({ secret: next });
                      }}
                    />
                    {isSecretMasked && (
                      <button
                        type="button"
                        className="btn btn-xs"
                        onClick={() => updateSelected({ secret: '' })}
                      >
                        清除
                      </button>
                    )}
                  </div>
                  <span style={{ fontSize: 11, color: 'var(--orbit-subtext)' }}>
                    建议在顶部「变量与密钥」中保存密钥（如 webhookSecret），此处填写 {'{{secret.webhookSecret}}'} 引用；已保存的明文密钥以脱敏状态保留且不回写。
                  </span>
                </label>

                <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <span className="section-label" style={{ marginBottom: 0 }}>网络出口（可选借道 SSH 服务器发送）</span>
                  <select
                    className="field-select"
                    value={selected.egressServerId ?? ''}
                    onChange={(e) =>
                      updateSelected({ egressServerId: e.target.value || null })
                    }
                  >
                    <option value="">本机直连</option>
                    {servers.map((s) => (
                      <option key={s.id} value={s.id}>
                        SSH 隧道：{s.name} ({s.host})
                      </option>
                    ))}
                  </select>
                </label>

                <div style={{ display: 'grid', gridTemplateColumns: 'auto 1fr', gap: 12, alignItems: 'center' }}>
                  <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6, cursor: 'pointer' }}>
                    <input
                      type="checkbox"
                      checked={selected.defaultAtAll}
                      onChange={(e) => updateSelected({ defaultAtAll: e.target.checked })}
                    />
                    <span>默认 @所有人</span>
                  </label>
                  <input
                    className="field-input"
                    value={(selected.defaultAtMobiles || []).join(', ')}
                    placeholder="默认 @手机号（逗号分隔，钉钉有效）"
                    onChange={(e) =>
                      updateSelected({
                        defaultAtMobiles: e.target.value
                          .split(',')
                          .map((s) => s.trim())
                          .filter(Boolean),
                      })
                    }
                  />
                </div>

                {selected.provider === 'custom' && (
                  <div>
                    <div className="section-label"><span>自定义请求头（可选）</span></div>
                    <KvEditor
                      items={selected.customHeaders || []}
                      keyPlaceholder="Header 名称"
                      valuePlaceholder="Header 值"
                      variableOptions={variableOptions}
                      onChange={(customHeaders) => updateSelected({ customHeaders })}
                    />
                  </div>
                )}

                <div style={{ borderTop: '1px solid var(--orbit-border)', paddingTop: 10, display: 'flex', flexDirection: 'column', gap: 8 }}>
                  <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                    <span className="section-label" style={{ marginBottom: 0 }}>
                      自定义 Webhook 接入规范（hostwren.webhook/v1）
                    </span>
                    <button
                      type="button"
                      className="btn btn-xs"
                      onClick={() => setShowSpec((v) => !v)}
                    >
                      {showSpec ? '收起规范' : '查看接入规范'}
                    </button>
                  </div>
                  {(showSpec || selected.provider === 'custom') && (
                    <div className="webhook-spec-box">
                      <div style={{ fontSize: 11.5, display: 'flex', flexDirection: 'column', gap: 4 }}>
                        <div><strong>请求方式</strong>：<code>POST</code> · <code>Content-Type: application/json; charset=utf-8</code></div>
                        <div><strong>事件值</strong>：<code>flow.failed</code> / <code>flow.passed</code> / <code>node.notify</code> / <code>channel.test</code></div>
                        <div>
                          <strong>标准请求头</strong>：<code>X-Hostwren-Event</code>、<code>X-Hostwren-Timestamp</code>（毫秒时间戳）、
                          <code>X-Hostwren-Delivery</code>（唯一投递 ID）、<code>X-Hostwren-Signature</code>
                        </div>
                        <div>
                          <strong>验签公式</strong>：<code>sha256=hex(HMAC_SHA256(secret, &quot;$&#123;X-Hostwren-Timestamp&#125;.$&#123;rawBody&#125;&quot;))</code>
                        </div>
                        <div><strong>成功判定</strong>：服务端返回 HTTP <code>2xx</code> 即视为投递成功（建议 5 秒内响应）。</div>
                      </div>
                      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginTop: 6 }}>
                        <span style={{ fontSize: 11, fontWeight: 600, color: 'var(--orbit-subtext)' }}>标准 JSON Payload 示例</span>
                        <button
                          type="button"
                          className="btn btn-xs"
                          onClick={() => {
                            copyText(CUSTOM_WEBHOOK_SPEC_SAMPLE);
                            onToast('已复制自定义 Webhook JSON 示例');
                          }}
                        >
                          <Copy size={11} /> 复制示例
                        </button>
                      </div>
                      <pre className="code-pre" style={{ maxHeight: 200, fontSize: 10.5 }}>
                        {CUSTOM_WEBHOOK_SPEC_SAMPLE}
                      </pre>
                    </div>
                  )}
                </div>
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

interface PolicyModalProps {
  flowName: string;
  policy?: FlowNotifyPolicy;
  channels: WebhookChannel[];
  variableOptions: VariableOption[];
  onChange: (next: FlowNotifyPolicy) => void;
  onOpenChannelManager: () => void;
  onClose: () => void;
}

export function FlowNotifyPolicyModal({
  flowName,
  policy,
  channels,
  variableOptions,
  onChange,
  onOpenChannelManager,
  onClose,
}: PolicyModalProps) {
  const current = policy ?? emptyFlowNotifyPolicy();
  const runtimeOptions = buildNotifyRuntimeVariableOptions();
  const mergedOptions = [...runtimeOptions, ...variableOptions];

  const update = (patch: Partial<FlowNotifyPolicy>) => {
    onChange({ ...current, ...patch });
  };

  const toggleChannel = (id: string) => {
    const exists = current.channelIds.includes(id);
    update({
      channelIds: exists
        ? current.channelIds.filter((x) => x !== id)
        : [...current.channelIds, id],
    });
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(580px, 94vw)' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
            <Bell size={15} color="var(--orbit-accent)" />
            <span>无人值守通知策略 · {flowName}</span>
          </div>
          <button type="button" className="btn btn-ghost btn-xs" onClick={onClose}>
            <X size={15} />
          </button>
        </div>

        <div className="modal-body" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            <label style={{ display: 'flex', alignItems: 'center', gap: 8, cursor: 'pointer' }}>
              <input
                type="checkbox"
                checked={current.onFailure}
                onChange={(e) => update({ onFailure: e.target.checked })}
              />
              <span><strong>编排失败时自动推送告警</strong>（零连线兜底，覆盖并行组内子节点失败）</span>
            </label>
            <label style={{ display: 'flex', alignItems: 'center', gap: 8, cursor: 'pointer' }}>
              <input
                type="checkbox"
                checked={current.onSuccess}
                onChange={(e) => update({ onSuccess: e.target.checked })}
              />
              <span>编排全部通过时推送汇总通知</span>
            </label>
            <label style={{ display: 'flex', alignItems: 'center', gap: 8, cursor: 'pointer' }}>
              <input
                type="checkbox"
                checked={current.skipIfNodeNotified}
                onChange={(e) => update({ skipIfNodeNotified: e.target.checked })}
              />
              <span>若失败节点已触发画布通知节点，则跳过全局重复告警</span>
            </label>
          </div>

          <div style={{ borderTop: '1px solid var(--orbit-border)', paddingTop: 10 }}>
            <div className="section-label">
              <span>接收渠道（可多选，支持同时发钉钉 + 飞书 + 自定 Webhook）</span>
              <button type="button" className="btn btn-xs" onClick={onOpenChannelManager}>
                管理 / 新建渠道
              </button>
            </div>
            {channels.length === 0 ? (
              <div style={{ fontSize: 11.5, color: 'var(--orbit-subtext)' }}>
                尚未配置通知渠道，请先点击右上角「管理 / 新建渠道」添加机器人。
              </div>
            ) : (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
                {channels.map((ch) => (
                  <label
                    key={ch.id}
                    className="folder-row"
                    style={{ border: '1px solid var(--orbit-border)', padding: '6px 8px' }}
                  >
                    <input
                      type="checkbox"
                      checked={current.channelIds.includes(ch.id)}
                      onChange={() => toggleChannel(ch.id)}
                    />
                    <span className={`wh-provider-tag ${ch.provider}`}>
                      {ch.provider === 'dingtalk' ? '钉钉' : ch.provider === 'feishu' ? '飞书' : '自定'}
                    </span>
                    <span style={{ fontWeight: 500, flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      {ch.name}
                    </span>
                  </label>
                ))}
              </div>
            )}
          </div>

          <div style={{ display: 'grid', gridTemplateColumns: 'auto 1fr', gap: 10, alignItems: 'center' }}>
            <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6, cursor: 'pointer' }}>
              <input
                type="checkbox"
                checked={current.atAllOnFailure}
                onChange={(e) => update({ atAllOnFailure: e.target.checked })}
              />
              <span>失败时 @所有人</span>
            </label>
            <input
              className="field-input"
              value={(current.atMobiles || []).join(', ')}
              placeholder="附加 @手机号（逗号分隔，钉钉有效）"
              onChange={(e) =>
                update({
                  atMobiles: e.target.value
                    .split(',')
                    .map((s) => s.trim())
                    .filter(Boolean),
                })
              }
            />
          </div>

          <div style={{ borderTop: '1px solid var(--orbit-border)', paddingTop: 10, display: 'flex', flexDirection: 'column', gap: 8 }}>
            <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
              <span className="section-label" style={{ marginBottom: 0 }}>自定义标题模板（留空使用内置告警标题）</span>
              <VariableInput
                value={current.titleTemplate}
                options={mergedOptions}
                placeholder="如：告警：{{inputs.run.flowName}} 执行失败"
                onChange={(titleTemplate) => update({ titleTemplate })}
              />
            </label>
            <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
              <span className="section-label" style={{ marginBottom: 0 }}>自定义 Markdown 正文（留空自动汇总项目/环境/失败节点断言明细）</span>
              <textarea
                className="code-editor"
                style={{ minHeight: 88 }}
                value={current.bodyTemplate}
                placeholder="{{inputs.failure.summary}}"
                onChange={(e) => update({ bodyTemplate: e.target.value })}
              />
            </label>
          </div>

          <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
            <button type="button" className="btn btn-primary btn-xs" onClick={onClose}>
              完成
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
