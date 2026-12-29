import { useState } from 'react';
import {
  CheckCircle2,
  Database,
  Eye,
  EyeOff,
  PlugZap,
  Plus,
  Trash2,
  X,
  XCircle,
} from 'lucide-react';
import { orbitCall } from '../bridge';
import {
  isMaskedSecretValue,
  sanitizeSecretInput,
  uid,
  type DbConnectionSpec,
  type OrbitServer,
  type TestProject,
} from '../types';

function engineLabel(engine: DbConnectionSpec['engine']): string {
  if (engine === 'postgres') return 'PG';
  if (engine === 'sqlite') return 'SQLite';
  return 'MySQL';
}

function createBlankDbConnection(): DbConnectionSpec {
  return {
    id: uid('db'),
    name: '新数据库连接',
    engine: 'mysql',
    host: '127.0.0.1',
    port: 3306,
    database: '',
    username: '',
    password: '',
    sqlitePath: '',
    egressServerId: null,
  };
}

export function DbConnectionsModal(props: {
  project: TestProject;
  servers: OrbitServer[];
  onUpdateProject: (updater: (p: TestProject) => TestProject) => void;
  onClose: () => void;
  onToast: (msg: string) => void;
}) {
  const { project, servers, onUpdateProject, onClose, onToast } = props;
  const connections = project.dbConnections ?? [];
  const [selectedId, setSelectedId] = useState<string | null>(
    connections[0]?.id ?? null,
  );
  const [showPassword, setShowPassword] = useState<boolean>(false);
  const [testing, setTesting] = useState<boolean>(false);
  const [testResult, setTestResult] = useState<{
    ok: boolean;
    durationMs?: number;
    message: string;
  } | null>(null);

  const selected =
    connections.find((item) => item.id === selectedId) || connections[0] || null;
  const isPasswordMasked = selected ? isMaskedSecretValue(selected.password) : false;

  const setConnections = (next: DbConnectionSpec[]) => {
    onUpdateProject((p) => ({ ...p, dbConnections: next }));
  };

  const handleAdd = () => {
    const nextConn = createBlankDbConnection();
    setConnections([...connections, nextConn]);
    setSelectedId(nextConn.id);
    setTestResult(null);
  };

  const handleDelete = (id: string) => {
    const target = connections.find((item) => item.id === id);
    const next = connections.filter((item) => item.id !== id);
    setConnections(next);
    if (selected?.id === id) {
      setSelectedId(next[0]?.id ?? null);
      setTestResult(null);
    }
    if (target) {
      onToast(`已删除数据库连接：${target.name}`);
    }
  };

  const updateSelected = (patch: Partial<DbConnectionSpec>) => {
    if (!selected) return;
    setConnections(
      connections.map((item) =>
        item.id === selected.id ? { ...item, ...patch } : item,
      ),
    );
  };

  const handleEngineChange = (engine: DbConnectionSpec['engine']) => {
    if (!selected) return;
    let nextPort = selected.port;
    if (engine === 'mysql' && (!nextPort || nextPort === 5432)) {
      nextPort = 3306;
    } else if (engine === 'postgres' && (!nextPort || nextPort === 3306)) {
      nextPort = 5432;
    }
    updateSelected({ engine, port: nextPort });
    setTestResult(null);
  };

  const handleTest = async () => {
    if (!selected) return;
    setTesting(true);
    setTestResult(null);
    try {
      const res = await orbitCall<{
        ok: boolean;
        durationMs: number;
        message: string;
      }>('db.testConnection', {
        projectId: project.id,
        connection: selected,
      });
      setTestResult({
        ok: Boolean(res.ok),
        durationMs: res.durationMs,
        message: res.message || (res.ok ? '连接成功' : '连接失败'),
      });
    } catch (err) {
      setTestResult({ ok: false, message: String(err) });
    } finally {
      setTesting(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(820px, 95vw)', height: 'min(600px, 86vh)', maxHeight: '86vh' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
            <Database size={15} color="var(--orbit-accent)" />
            <span>数据库连接管理 · {project.name}</span>
          </div>
          <button type="button" className="btn btn-ghost btn-xs" onClick={onClose}>
            <X size={15} />
          </button>
        </div>

        <div className="modal-body" style={{ display: 'flex', padding: 0, overflow: 'hidden' }}>
          <div
            style={{
              width: 236,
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
            <button type="button" className="btn btn-primary btn-xs" onClick={handleAdd}>
              <Plus size={12} /> 新建
            </button>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
              {connections.length === 0 ? (
                <div style={{ fontSize: 11.5, color: 'var(--orbit-subtext)', padding: '8px 4px' }}>
                  暂无数据库连接，点击上方按钮新建
                </div>
              ) : (
                connections.map((conn) => (
                  <div
                    key={conn.id}
                    className={`list-item ${selected?.id === conn.id ? 'active' : ''}`}
                    onClick={() => {
                      setSelectedId(conn.id);
                      setTestResult(null);
                    }}
                  >
                    <span className="pill accent" style={{ fontSize: 9.5, padding: '1px 5px' }}>
                      {engineLabel(conn.engine)}
                    </span>
                    <span className="list-item-title">{conn.name || '未命名连接'}</span>
                    <button
                      type="button"
                      className="btn btn-ghost btn-xs tree-row-action"
                      onClick={(e) => {
                        e.stopPropagation();
                        handleDelete(conn.id);
                      }}
                    >
                      <Trash2 size={11} />
                    </button>
                  </div>
                ))
              )}
            </div>
          </div>

          <div
            style={{
              flex: 1,
              minWidth: 0,
              padding: 16,
              overflowY: 'auto',
              display: 'flex',
              flexDirection: 'column',
              gap: 12,
            }}
          >
            {!selected ? (
              <div className="empty-state">
                <Database size={28} color="var(--orbit-subtext)" />
                <div>在左侧新建 MySQL、PostgreSQL 或 SQLite 连接</div>
                <div style={{ fontSize: 11.5 }}>
                  密码支持引用 {'{{secret.*}}'} 与 {'{{inputs.env.*}}'} 变量
                </div>
              </div>
            ) : (
              <>
                <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                  <button
                    type="button"
                    className="btn btn-primary btn-xs"
                    disabled={testing}
                    onClick={() => void handleTest()}
                  >
                    <PlugZap size={12} /> {testing ? '测试中…' : '测试连接'}
                  </button>
                  <button
                    type="button"
                    className="btn btn-danger btn-xs"
                    onClick={() => handleDelete(selected.id)}
                  >
                    <Trash2 size={12} /> 删除连接
                  </button>
                </div>

                {testResult && (
                  <div
                    className={`pill ${testResult.ok ? 'success' : 'danger'}`}
                    style={{ borderRadius: 6, padding: '7px 10px', justifyContent: 'flex-start' }}
                  >
                    {testResult.ok ? <CheckCircle2 size={13} /> : <XCircle size={13} />}
                    <span style={{ wordBreak: 'break-word' }}>
                      {testResult.message}
                      {typeof testResult.durationMs === 'number'
                        ? ` (${testResult.durationMs} ms)`
                        : ''}
                    </span>
                  </div>
                )}

                <div style={{ display: 'grid', gridTemplateColumns: '1fr 160px', gap: 10 }}>
                  <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                    <span className="section-label" style={{ marginBottom: 0 }}>名称</span>
                    <input
                      className="field-input"
                      value={selected.name}
                      placeholder="例如：测试环境 MySQL"
                      onChange={(e) => updateSelected({ name: e.target.value })}
                    />
                  </label>
                  <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                    <span className="section-label" style={{ marginBottom: 0 }}>引擎</span>
                    <select
                      className="field-select"
                      value={selected.engine}
                      onChange={(e) =>
                        handleEngineChange(e.target.value as DbConnectionSpec['engine'])
                      }
                    >
                      <option value="mysql">mysql</option>
                      <option value="postgres">postgres</option>
                      <option value="sqlite">sqlite</option>
                    </select>
                  </label>
                </div>

                {selected.engine === 'sqlite' ? (
                  <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                    <span className="section-label" style={{ marginBottom: 0 }}>
                      本地 SQLite 文件路径
                    </span>
                    <input
                      className="field-input"
                      style={{ fontFamily: 'var(--orbit-font-mono)' }}
                      value={selected.sqlitePath}
                      placeholder="/path/to/database.sqlite"
                      onChange={(e) => updateSelected({ sqlitePath: e.target.value })}
                    />
                  </label>
                ) : (
                  <>
                    <div style={{ display: 'grid', gridTemplateColumns: '1fr 120px', gap: 10 }}>
                      <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                        <span className="section-label" style={{ marginBottom: 0 }}>主机</span>
                        <input
                          className="field-input"
                          style={{ fontFamily: 'var(--orbit-font-mono)' }}
                          value={selected.host}
                          placeholder="127.0.0.1"
                          onChange={(e) => updateSelected({ host: e.target.value })}
                        />
                      </label>
                      <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                        <span className="section-label" style={{ marginBottom: 0 }}>端口</span>
                        <input
                          type="number"
                          className="field-input"
                          style={{ fontFamily: 'var(--orbit-font-mono)' }}
                          value={selected.port}
                          onChange={(e) =>
                            updateSelected({
                              port: Number(e.target.value) || 0,
                            })
                          }
                        />
                      </label>
                    </div>

                    <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                      <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                        <span className="section-label" style={{ marginBottom: 0 }}>数据库</span>
                        <input
                          className="field-input"
                          style={{ fontFamily: 'var(--orbit-font-mono)' }}
                          value={selected.database}
                          placeholder="app_db"
                          onChange={(e) => updateSelected({ database: e.target.value })}
                        />
                      </label>
                      <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                        <span className="section-label" style={{ marginBottom: 0 }}>用户名</span>
                        <input
                          className="field-input"
                          style={{ fontFamily: 'var(--orbit-font-mono)' }}
                          value={selected.username}
                          placeholder="root"
                          onChange={(e) => updateSelected({ username: e.target.value })}
                        />
                      </label>
                    </div>

                    <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                      <span className="section-label" style={{ marginBottom: 0 }}>
                        密码（推荐填 {'{{secret.dbPassword}}'} 引用）
                      </span>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                        <input
                          type={
                            showPassword || (!isPasswordMasked && selected.password.trim().startsWith('{{'))
                              ? 'text'
                              : 'password'
                          }
                          className="field-input"
                          style={{ flex: 1, fontFamily: 'var(--orbit-font-mono)' }}
                          value={isPasswordMasked ? '' : selected.password}
                          placeholder={
                            isPasswordMasked
                              ? '已保存（已脱敏，留空保持不变；输入新值或 {{secret.dbPassword}} 覆盖）'
                              : '推荐填 {{secret.dbPassword}}（在「变量与密钥」中加密保存）'
                          }
                          onChange={(e) => {
                            const next = sanitizeSecretInput(e.target.value);
                            if (next !== null) updateSelected({ password: next });
                          }}
                        />
                        <button
                          type="button"
                          className="btn btn-xs"
                          onClick={() => setShowPassword((v) => !v)}
                        >
                          {showPassword ? <EyeOff size={12} /> : <Eye size={12} />}
                        </button>
                        {isPasswordMasked && (
                          <button
                            type="button"
                            className="btn btn-xs"
                            onClick={() => updateSelected({ password: '' })}
                          >
                            清除
                          </button>
                        )}
                      </div>
                      <span style={{ fontSize: 11, color: 'var(--orbit-subtext)' }}>
                        建议在顶部「变量与密钥」中创建自定义 Secret（如 dbPassword），此处填 {'{{secret.dbPassword}}'}；已保存的明文密码仅以脱敏状态保留且不回写。
                      </span>
                    </label>

                    <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                      <span className="section-label" style={{ marginBottom: 0 }}>
                        SSH 隧道出口 (egressServerId)
                      </span>
                      <select
                        className="field-select"
                        value={selected.egressServerId ?? ''}
                        onChange={(e) =>
                          updateSelected({ egressServerId: e.target.value || null })
                        }
                      >
                        <option value="">本机直连</option>
                        {servers.map((srv) => (
                          <option key={srv.id} value={srv.id}>
                            SSH 隧道：{srv.name} ({srv.host})
                          </option>
                        ))}
                      </select>
                    </label>
                  </>
                )}
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
