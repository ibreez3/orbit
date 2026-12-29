import { useState } from 'react';
import { Copy, Plus, Trash2, X } from 'lucide-react';
import { copyText, orbitCall } from '../bridge';
import { isValidSecretKey, uid, type TestEnvironment } from '../types';
import { KvEditor } from './KvEditor';

interface Props {
  environments: TestEnvironment[];
  activeEnvironmentId: string | null;
  onChange: (envs: TestEnvironment[], activeId: string | null) => void;
  onClose: () => void;
  onToast: (msg: string) => void;
}

export function EnvSecretsModal({
  environments,
  activeEnvironmentId,
  onChange,
  onClose,
  onToast,
}: Props) {
  const [selectedId, setSelectedId] = useState<string>(
    activeEnvironmentId || environments[0]?.id || '',
  );
  const [secretKey, setSecretKey] = useState('defaultBearerToken');
  const [secretValue, setSecretValue] = useState('');
  const [savingSecret, setSavingSecret] = useState(false);
  const [quickName, setQuickName] = useState('');
  const [quickUrl, setQuickUrl] = useState('');
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  const selected = environments.find((e) => e.id === selectedId) || environments[0];
  const pendingDeleteEnv = confirmDeleteId
    ? environments.find((e) => e.id === confirmDeleteId) || null
    : null;

  const cloneEnv = (source: TestEnvironment | undefined, name: string, baseUrlOverride?: string) => {
    const vars = (source?.variables ?? []).map((item) => ({
      ...item,
      id: uid('kv'),
      value:
        baseUrlOverride !== undefined && item.key === 'baseUrl'
          ? baseUrlOverride
          : item.key === 'token'
            ? ''
            : item.value,
    }));
    if (baseUrlOverride !== undefined && !vars.some((v) => v.key === 'baseUrl')) {
      vars.unshift({
        id: uid('kv'),
        enabled: true,
        key: 'baseUrl',
        value: baseUrlOverride,
        description: '后端服务地址',
      });
    }
    const next: TestEnvironment = { id: uid('env'), name, variables: vars };
    onChange([...environments, next], next.id);
    setSelectedId(next.id);
    return next;
  };

  const addEnv = () => {
    const next: TestEnvironment = { id: uid('env'), name: `环境 ${environments.length + 1}`, variables: [] };
    const updated = [...environments, next];
    onChange(updated, next.id);
    setSelectedId(next.id);
  };

  const duplicateSelected = () => {
    if (!selected) return;
    const next = cloneEnv(selected, `${selected.name} (副本)`);
    onToast(`已复制并启用环境: ${next.name}`);
  };

  const quickAddBackendEnv = () => {
    const rawUrl = quickUrl.trim().replace(/\/+$/, '');
    if (!rawUrl) {
      onToast('请填写后端地址，如 https://api.example.com');
      return;
    }
    const normalizedUrl = /^https?:\/\//i.test(rawUrl) ? rawUrl : `http://${rawUrl}`;
    const envName = quickName.trim() || `环境 (${normalizedUrl.replace(/^https?:\/\//i, '')})`;
    const templateEnv =
      environments.find((e) => e.variables.some((v) => v.key === 'baseUrl')) || selected;
    const next = cloneEnv(templateEnv, envName, normalizedUrl);
    setQuickName('');
    setQuickUrl('');
    onToast(`已新增并切换到环境: ${next.name}`);
  };

  const confirmRemoveEnv = (id: string) => {
    const target = environments.find((e) => e.id === id);
    const updated = environments.filter((e) => e.id !== id);
    const nextActive = activeEnvironmentId === id ? updated[0]?.id ?? null : activeEnvironmentId;
    onChange(updated, nextActive);
    if (selectedId === id) setSelectedId(updated[0]?.id ?? '');
    setConfirmDeleteId(null);
    if (target) onToast(`已删除环境：${target.name}`);
  };

  const saveSecret = async () => {
    const key = secretKey.trim();
    if (!isValidSecretKey(key)) {
      onToast('密钥键名仅支持字母、数字、_、-、.，长度 1-128');
      return;
    }
    setSavingSecret(true);
    try {
      await orbitCall('secrets.set', { key, value: secretValue });
      setSecretValue('');
      onToast(
        secretValue === ''
          ? `已清除密钥 {{secret.${key}}}`
          : `密钥 {{secret.${key}}} 已加密写入 Hostwren Vault`,
      );
    } catch (err) {
      onToast(`保存密钥失败: ${String(err)}`);
    } finally {
      setSavingSecret(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <span>环境变量与 Vault 密钥</span>
          <button type="button" className="btn btn-ghost btn-xs" onClick={onClose}>
            <X size={15} />
          </button>
        </div>
        <div className="modal-body" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
          <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
            {environments.map((env) => (
              <div
                key={env.id}
                className={`env-tab-pill ${env.id === selected?.id ? 'active' : ''}`}
                onClick={() => {
                  setSelectedId(env.id);
                  setConfirmDeleteId(null);
                }}
              >
                <span className="env-tab-pill-name">{env.name}</span>
                <button
                  type="button"
                  className="env-tab-pill-close"
                  title="删除此环境"
                  onClick={(e) => {
                    e.stopPropagation();
                    setConfirmDeleteId(env.id);
                  }}
                >
                  <X size={11} />
                </button>
              </div>
            ))}
            <button type="button" className="btn btn-xs" onClick={duplicateSelected} disabled={!selected}>
              <Copy size={12} /> 复制当前环境
            </button>
            <button type="button" className="btn btn-xs" onClick={addEnv}>
              <Plus size={12} /> 新建空白环境
            </button>
          </div>

          {pendingDeleteEnv && (
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: 10,
                padding: '8px 10px',
                borderRadius: 8,
                background: 'color-mix(in srgb, var(--orbit-danger) 12%, transparent)',
                border: '1px solid color-mix(in srgb, var(--orbit-danger) 38%, transparent)',
                flexWrap: 'wrap',
              }}
            >
              <span style={{ fontSize: 12, color: 'var(--orbit-danger)' }}>
                确定删除环境「{pendingDeleteEnv.name}」（含 {pendingDeleteEnv.variables.length} 项变量）吗？
              </span>
              <div style={{ display: 'flex', gap: 6 }}>
                <button
                  type="button"
                  className="btn btn-danger btn-xs"
                  onClick={() => confirmRemoveEnv(pendingDeleteEnv.id)}
                >
                  确认删除
                </button>
                <button
                  type="button"
                  className="btn btn-xs"
                  onClick={() => setConfirmDeleteId(null)}
                >
                  取消
                </button>
              </div>
            </div>
          )}

          <div
            style={{
              display: 'flex',
              gap: 8,
              alignItems: 'center',
              padding: 8,
              borderRadius: 8,
              background: 'var(--orbit-card)',
              border: '1px solid var(--orbit-border)',
            }}
          >
            <span style={{ fontSize: 11, color: 'var(--orbit-subtext)', whiteSpace: 'nowrap' }}>
              快速新增后端环境
            </span>
            <input
              className="field-input"
              style={{ width: 170 }}
              value={quickName}
              placeholder="环境名称，如 测试环境 / 预发环境"
              onChange={(e) => setQuickName(e.target.value)}
            />
            <input
              className="field-input"
              style={{ flex: 1, fontFamily: 'var(--orbit-font-mono)' }}
              value={quickUrl}
              placeholder="https://api.example.com"
              onKeyDown={(e) => {
                if (e.key === 'Enter') quickAddBackendEnv();
              }}
              onChange={(e) => setQuickUrl(e.target.value)}
            />
            <button type="button" className="btn btn-primary btn-xs" onClick={quickAddBackendEnv}>
              一键创建并启用
            </button>
          </div>

          {environments.length === 0 && (
            <div
              style={{
                padding: 14,
                borderRadius: 8,
                border: '1px dashed var(--orbit-border-strong)',
                color: 'var(--orbit-subtext)',
                fontSize: 12,
                textAlign: 'center',
              }}
            >
              当前项目暂无环境，可点击上方「新建空白环境」或在上方快速新增栏输入后端地址一键创建。
            </div>
          )}

          {selected && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
                <input
                  className="field-input"
                  style={{ flex: 1 }}
                  value={selected.name}
                  onChange={(e) =>
                    onChange(
                      environments.map((env) =>
                        env.id === selected.id ? { ...env, name: e.target.value } : env,
                      ),
                      activeEnvironmentId,
                    )
                  }
                />
                <button
                  type="button"
                  className="btn btn-xs"
                  onClick={() => onChange(environments, selected.id)}
                >
                  {activeEnvironmentId === selected.id ? '当前启用' : '设为当前'}
                </button>
                <button
                  type="button"
                  className="btn btn-danger btn-xs"
                  onClick={() => setConfirmDeleteId(selected.id)}
                >
                  <Trash2 size={12} /> 删除环境
                </button>
              </div>
              <div className="section-label">
                <span>变量列表（通过 &#123;&#123;inputs.env.变量名&#125;&#125; 引用）</span>
              </div>
              <KvEditor
                items={selected.variables}
                showDescription
                keyPlaceholder="baseUrl"
                valuePlaceholder="http://127.0.0.1:8080"
                onChange={(variables) =>
                  onChange(
                    environments.map((env) =>
                      env.id === selected.id ? { ...env, variables } : env,
                    ),
                    activeEnvironmentId,
                  )
                }
              />
            </div>
          )}

          <div
            style={{
              borderTop: '1px solid var(--orbit-border)',
              paddingTop: 12,
              display: 'flex',
              flexDirection: 'column',
              gap: 8,
            }}
          >
            <div className="section-label">
              <span>Hostwren Vault 加密密钥（&#123;&#123;secret.{secretKey.trim() || 'key'}&#125;&#125;）</span>
              <button
                type="button"
                className="btn btn-xs"
                disabled={!isValidSecretKey(secretKey)}
                onClick={() => {
                  const ref = `{{secret.${secretKey.trim()}}}`;
                  void copyText(ref);
                  onToast(`已复制引用 ${ref}`);
                }}
              >
                <Copy size={11} /> 复制引用
              </button>
            </div>
            <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              <input
                className="field-input"
                style={{ width: 200, fontFamily: 'var(--orbit-font-mono)' }}
                value={secretKey}
                placeholder="密钥键名，如 dbPassword"
                onChange={(e) => setSecretKey(e.target.value)}
              />
              <input
                type="password"
                className="field-input"
                style={{ flex: 1, minWidth: 180 }}
                value={secretValue}
                placeholder="输入密钥值（留空并保存可清除该键）"
                onChange={(e) => setSecretValue(e.target.value)}
              />
              <button
                type="button"
                className="btn btn-primary btn-xs"
                disabled={savingSecret}
                onClick={saveSecret}
              >
                {savingSecret ? '保存中…' : '加密保存'}
              </button>
            </div>
            <div style={{ fontSize: 11, color: 'var(--orbit-subtext)' }}>
              支持任意自定义键名；保存后可在接口鉴权、数据库密码或 Webhook 密钥中以 &#123;&#123;secret.&lt;键名&gt;&#125;&#125; 引用。
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
