import { useMemo, useState } from 'react';
import { Code2, Folder, KeyRound, Layers, RefreshCw, X } from 'lucide-react';
import {
  collectProjectFolders,
  normalizeFolderPath,
  type AuthConfig,
  type FolderSharedConfig,
  type KeyValueItem,
  type TestProject,
} from '../types';
import type { VariableOption } from '../variableOptions';
import { KvEditor } from './KvEditor';
import { VariableInput } from './VariableInput';

const ROOT_SCOPE = '__root__';

type DefaultsTab = 'headers' | 'auth' | 'preScript' | 'postScript';

interface Props {
  project: TestProject;
  initialFolder?: string;
  variableOptions: VariableOption[];
  onUpdateProject: (updater: (p: TestProject) => TestProject) => void;
  onClose: () => void;
  onToast: (msg: string) => void;
}

function createDefaultAuth(kind: AuthConfig['kind']): AuthConfig {
  return {
    kind,
    token: '',
    username: '',
    password: '',
    apiKeyName: '',
    apiKeyValue: '',
    apiKeyIn: 'header',
  };
}

function createEmptyFolderConfig(folder: string): FolderSharedConfig {
  return {
    folder,
    headers: [],
    auth: createDefaultAuth('inherit'),
    preScript: '',
    postScript: '',
  };
}

function isFolderConfigEmpty(cfg: FolderSharedConfig): boolean {
  return (
    cfg.headers.length === 0 &&
    cfg.auth.kind === 'inherit' &&
    !cfg.preScript.trim() &&
    !cfg.postScript.trim()
  );
}

const PRE_SNIPPETS = [
  {
    label: 'hw.request.setHeader',
    code: "hw.request.setHeader('X-Trace-Id', String(Date.now()));",
  },
  {
    label: 'hw.env.set',
    code: "hw.env.set('timestamp', String(Date.now()));",
  },
  {
    label: 'pm.test',
    code: "pm.test('前置条件检查', () => {\n  pm.expect(true).to.equal(true);\n});",
  },
];

const POST_SNIPPETS = [
  {
    label: 'hw.request.setHeader',
    code: "hw.request.setHeader('X-Last-Status', String(pm.response.code));",
  },
  {
    label: 'hw.env.set',
    code: "const data = pm.response.json();\nif (data && data.token) {\n  hw.env.set('token', data.token);\n}",
  },
  {
    label: 'pm.test',
    code: "pm.test('HTTP 状态码为 200', () => {\n  pm.response.to.have.status(200);\n});",
  },
];

export function SharedDefaultsModal({
  project,
  initialFolder,
  variableOptions,
  onUpdateProject,
  onClose,
  onToast,
}: Props) {
  const normalizedInitial = normalizeFolderPath(initialFolder);
  const [selectedScope, setSelectedScope] = useState<string>(
    normalizedInitial || ROOT_SCOPE,
  );
  const [activeTab, setActiveTab] = useState<DefaultsTab>('headers');

  const folders = useMemo(() => {
    const list = collectProjectFolders(project);
    if (normalizedInitial && !list.includes(normalizedInitial)) {
      return [...list, normalizedInitial];
    }
    return list;
  }, [project, normalizedInitial]);

  const isRoot = selectedScope === ROOT_SCOPE;

  const findFolderConfig = (
    p: TestProject,
    folder: string,
  ): FolderSharedConfig | undefined =>
    (p.folderConfigs ?? []).find(
      (cfg) => normalizeFolderPath(cfg.folder) === folder,
    );

  const currentHeaders: KeyValueItem[] = isRoot
    ? (project.sharedHeaders ?? [])
    : (findFolderConfig(project, selectedScope)?.headers ?? []);

  const currentAuth: AuthConfig = isRoot
    ? (project.sharedAuth ?? createDefaultAuth('none'))
    : (findFolderConfig(project, selectedScope)?.auth ??
      createDefaultAuth('inherit'));

  const effectiveAuthKind: AuthConfig['kind'] =
    isRoot && currentAuth.kind === 'inherit' ? 'none' : currentAuth.kind;

  const currentPreScript = isRoot
    ? (project.sharedPreScript ?? '')
    : (findFolderConfig(project, selectedScope)?.preScript ?? '');

  const currentPostScript = isRoot
    ? (project.sharedPostScript ?? '')
    : (findFolderConfig(project, selectedScope)?.postScript ?? '');

  const updateFolderConfig = (
    folder: string,
    mutate: (cfg: FolderSharedConfig) => FolderSharedConfig,
  ) => {
    onUpdateProject((p) => {
      const existingList = p.folderConfigs ?? [];
      const index = existingList.findIndex(
        (cfg) => normalizeFolderPath(cfg.folder) === folder,
      );
      const base =
        index >= 0
          ? { ...existingList[index], folder }
          : createEmptyFolderConfig(folder);
      const updated = mutate(base);
      const nextList = [...existingList];
      if (isFolderConfigEmpty(updated)) {
        if (index >= 0) nextList.splice(index, 1);
      } else if (index >= 0) {
        nextList[index] = updated;
      } else {
        nextList.push(updated);
      }
      return { ...p, folderConfigs: nextList };
    });
  };

  const setHeaders = (headers: KeyValueItem[]) => {
    if (isRoot) {
      onUpdateProject((p) => ({ ...p, sharedHeaders: headers }));
      return;
    }
    updateFolderConfig(selectedScope, (cfg) => ({ ...cfg, headers }));
  };

  const setAuth = (auth: AuthConfig) => {
    if (isRoot) {
      onUpdateProject((p) => ({ ...p, sharedAuth: auth }));
      return;
    }
    updateFolderConfig(selectedScope, (cfg) => ({ ...cfg, auth }));
  };

  const setPreScript = (preScript: string) => {
    if (isRoot) {
      onUpdateProject((p) => ({ ...p, sharedPreScript: preScript }));
      return;
    }
    updateFolderConfig(selectedScope, (cfg) => ({ ...cfg, preScript }));
  };

  const setPostScript = (postScript: string) => {
    if (isRoot) {
      onUpdateProject((p) => ({ ...p, sharedPostScript: postScript }));
      return;
    }
    updateFolderConfig(selectedScope, (cfg) => ({ ...cfg, postScript }));
  };

  const appendSnippet = (target: 'pre' | 'post', snippet: string) => {
    if (target === 'pre') {
      const next = currentPreScript.trim()
        ? `${currentPreScript.replace(/\s*$/, '')}\n${snippet}`
        : snippet;
      setPreScript(next);
      return;
    }
    const next = currentPostScript.trim()
      ? `${currentPostScript.replace(/\s*$/, '')}\n${snippet}`
      : snippet;
    setPostScript(next);
  };

  const noneAuthCount = useMemo(
    () => project.requests.filter((req) => req.auth.kind === 'none').length,
    [project.requests],
  );

  const batchSwitchNoneToInherit = () => {
    if (noneAuthCount === 0) {
      onToast('当前没有 auth=none 的接口需要迁移');
      return;
    }
    onUpdateProject((p) => ({
      ...p,
      requests: p.requests.map((req) =>
        req.auth.kind === 'none'
          ? { ...req, auth: { ...req.auth, kind: 'inherit' } }
          : req,
      ),
    }));
    onToast(`已将 ${noneAuthCount} 个 auth=none 的接口改为继承父级`);
  };

  const scopeBadgeCount = (scope: string): number => {
    if (scope === ROOT_SCOPE) {
      let n = 0;
      if ((project.sharedHeaders ?? []).length > 0) n += 1;
      if (project.sharedAuth && project.sharedAuth.kind !== 'none' && project.sharedAuth.kind !== 'inherit') {
        n += 1;
      }
      if ((project.sharedPreScript ?? '').trim()) n += 1;
      if ((project.sharedPostScript ?? '').trim()) n += 1;
      return n;
    }
    const cfg = findFolderConfig(project, scope);
    if (!cfg) return 0;
    let n = 0;
    if (cfg.headers.length > 0) n += 1;
    if (cfg.auth.kind !== 'inherit') n += 1;
    if (cfg.preScript.trim()) n += 1;
    if (cfg.postScript.trim()) n += 1;
    return n;
  };

  const rootBadge = scopeBadgeCount(ROOT_SCOPE);

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(920px, 95vw)', height: 'min(650px, 88vh)', maxHeight: '88vh' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
            <Layers size={15} color="var(--orbit-accent)" />
            <span>公共请求头、授权与前后置脚本</span>
          </div>
          <button type="button" className="btn btn-ghost btn-xs" onClick={onClose}>
            <X size={15} />
          </button>
        </div>

        <div
          className="modal-body"
          style={{ display: 'flex', padding: 0, overflow: 'hidden' }}
        >
          <div
            style={{
              width: 248,
              flexShrink: 0,
              borderRight: '1px solid var(--orbit-border)',
              padding: 12,
              display: 'flex',
              flexDirection: 'column',
              gap: 6,
              overflowY: 'auto',
              background: 'var(--orbit-surface)',
            }}
          >
            <div className="section-label" style={{ marginBottom: 2 }}>
              <span>配置作用域</span>
            </div>

            <div
              className={`list-item ${isRoot ? 'active' : ''}`}
              onClick={() => setSelectedScope(ROOT_SCOPE)}
            >
              <Layers size={13} color="var(--orbit-accent)" style={{ flexShrink: 0 }} />
              <span className="list-item-title">项目级默认配置</span>
              {rootBadge > 0 && <span className="pill accent">{rootBadge}</span>}
            </div>

            <div
              style={{
                borderTop: '1px solid var(--orbit-border)',
                paddingTop: 8,
                display: 'flex',
                flexDirection: 'column',
                gap: 2,
              }}
            >
              <div className="section-label" style={{ marginBottom: 2 }}>
                <span>目录级覆盖</span>
                <span style={{ fontWeight: 400 }}>{folders.length}</span>
              </div>
              {folders.length === 0 ? (
                <div style={{ fontSize: 11.5, color: 'var(--orbit-subtext)', padding: '6px 4px' }}>
                  当前项目暂无目录，创建目录后可在此配置局部覆盖。
                </div>
              ) : (
                folders.map((folder) => {
                  const depth = folder.split('/').length - 1;
                  const label = folder.split('/').pop() || folder;
                  const badge = scopeBadgeCount(folder);
                  return (
                    <div
                      key={folder}
                      className={`list-item ${selectedScope === folder ? 'active' : ''}`}
                      style={{ paddingLeft: 8 + Math.min(depth, 4) * 12 }}
                      title={folder}
                      onClick={() => setSelectedScope(folder)}
                    >
                      <Folder size={13} color="var(--orbit-subtext)" style={{ flexShrink: 0 }} />
                      <span className="list-item-title">{label}</span>
                      {badge > 0 && <span className="pill accent">{badge}</span>}
                    </div>
                  );
                })
              )}
            </div>
          </div>

          <div
            style={{
              flex: 1,
              minWidth: 0,
              display: 'flex',
              flexDirection: 'column',
              overflow: 'hidden',
            }}
          >
            <div
              style={{
                padding: '12px 16px 10px',
                borderBottom: '1px solid var(--orbit-border)',
                display: 'flex',
                flexDirection: 'column',
                gap: 10,
                flexShrink: 0,
              }}
            >
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 8,
                  flexWrap: 'wrap',
                }}
              >
                <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6, minWidth: 0 }}>
                  <span className="pill accent">{isRoot ? '项目级' : '目录级'}</span>
                  <span
                    style={{
                      fontWeight: 600,
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {isRoot ? '项目级默认配置' : selectedScope}
                  </span>
                </div>
                <span style={{ fontSize: 11, color: 'var(--orbit-subtext)' }}>
                  继承顺序：项目级 → 父目录 → 子目录 → 单接口
                </span>
              </div>

              <div className="segmented" style={{ alignSelf: 'flex-start', flexWrap: 'wrap' }}>
                <button
                  type="button"
                  className={`seg-btn ${activeTab === 'headers' ? 'active' : ''}`}
                  onClick={() => setActiveTab('headers')}
                >
                  公共请求头
                  {currentHeaders.length > 0 ? ` (${currentHeaders.length})` : ''}
                </button>
                <button
                  type="button"
                  className={`seg-btn ${activeTab === 'auth' ? 'active' : ''}`}
                  onClick={() => setActiveTab('auth')}
                >
                  <KeyRound size={12} /> 公共授权 (Auth)
                </button>
                <button
                  type="button"
                  className={`seg-btn ${activeTab === 'preScript' ? 'active' : ''}`}
                  onClick={() => setActiveTab('preScript')}
                >
                  <Code2 size={12} /> 公共前置脚本
                </button>
                <button
                  type="button"
                  className={`seg-btn ${activeTab === 'postScript' ? 'active' : ''}`}
                  onClick={() => setActiveTab('postScript')}
                >
                  <Code2 size={12} /> 公共后置脚本
                </button>
              </div>
            </div>

            <div
              style={{
                flex: 1,
                minHeight: 0,
                overflowY: 'auto',
                padding: 16,
                display: 'flex',
                flexDirection: 'column',
                gap: 12,
              }}
            >
              {activeTab === 'headers' && (
                <>
                  <div className="section-label">
                    <span>
                      {isRoot
                        ? '自动附加到项目内所有请求，同名 Header 由子目录或接口自身覆盖'
                        : '自动叠加在项目级与父目录请求头之上，同名 Header 由本目录或下级覆盖'}
                    </span>
                  </div>
                  <KvEditor
                    items={currentHeaders}
                    showDescription
                    keyPlaceholder="Header 名称，如 X-Tenant-Id"
                    valuePlaceholder="Header 值（支持 {{inputs.env.*}}）"
                    addLabel="添加公共请求头"
                    variableOptions={variableOptions}
                    onChange={setHeaders}
                  />
                </>
              )}

              {activeTab === 'auth' && (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 12, maxWidth: 480 }}>
                  <div className="section-label" style={{ marginBottom: 0 }}>
                    <span>
                      {isRoot
                        ? '选择继承父级授权的接口将回退到此项目级默认授权'
                        : '此目录内选择继承父级授权的接口将优先使用此处配置'}
                    </span>
                  </div>

                  <select
                    className="field-select"
                    value={effectiveAuthKind}
                    onChange={(e) =>
                      setAuth({
                        ...currentAuth,
                        kind: e.target.value as AuthConfig['kind'],
                      })
                    }
                  >
                    {!isRoot && <option value="inherit">继承父级（inherit）</option>}
                    <option value="none">无认证（none）</option>
                    <option value="bearer">Bearer Token</option>
                    <option value="basic">Basic Auth</option>
                    <option value="apikey">API Key</option>
                  </select>

                  {effectiveAuthKind === 'inherit' && (
                    <div
                      className="pill"
                      style={{ borderRadius: 6, padding: '8px 10px', justifyContent: 'flex-start' }}
                    >
                      当前目录不覆盖授权配置，继续沿用父目录或项目级默认授权。
                    </div>
                  )}

                  {effectiveAuthKind === 'bearer' && (
                    <VariableInput
                      mono
                      value={currentAuth.token}
                      placeholder="Token 或 {{secret.defaultBearerToken}}"
                      preferKey="token"
                      options={variableOptions}
                      onChange={(token) => setAuth({ ...currentAuth, token })}
                    />
                  )}

                  {effectiveAuthKind === 'basic' && (
                    <>
                      <input
                        className="field-input"
                        value={currentAuth.username}
                        placeholder="用户名"
                        onChange={(e) =>
                          setAuth({ ...currentAuth, username: e.target.value })
                        }
                      />
                      <input
                        className="field-input"
                        type="password"
                        value={currentAuth.password}
                        placeholder="密码"
                        onChange={(e) =>
                          setAuth({ ...currentAuth, password: e.target.value })
                        }
                      />
                    </>
                  )}

                  {effectiveAuthKind === 'apikey' && (
                    <>
                      <input
                        className="field-input"
                        value={currentAuth.apiKeyName}
                        placeholder="Key 名称（如 X-API-Key）"
                        onChange={(e) =>
                          setAuth({ ...currentAuth, apiKeyName: e.target.value })
                        }
                      />
                      <VariableInput
                        mono
                        value={currentAuth.apiKeyValue}
                        placeholder="Key 值"
                        preferKey={currentAuth.apiKeyName || 'token'}
                        options={variableOptions}
                        onChange={(apiKeyValue) =>
                          setAuth({ ...currentAuth, apiKeyValue })
                        }
                      />
                      <select
                        className="field-select"
                        value={currentAuth.apiKeyIn}
                        onChange={(e) =>
                          setAuth({
                            ...currentAuth,
                            apiKeyIn: e.target.value as 'header' | 'query',
                          })
                        }
                      >
                        <option value="header">放入 Header</option>
                        <option value="query">放入 Query 参数</option>
                      </select>
                    </>
                  )}

                  <div
                    style={{
                      marginTop: 8,
                      paddingTop: 12,
                      borderTop: '1px solid var(--orbit-border)',
                      display: 'flex',
                      flexDirection: 'column',
                      gap: 8,
                      alignItems: 'flex-start',
                    }}
                  >
                    <div style={{ fontSize: 11.5, color: 'var(--orbit-subtext)' }}>
                      旧接口默认可能显式设为 none，点击下方按钮可批量改为继承父级授权（当前匹配 {noneAuthCount} 个接口）。
                    </div>
                    <button
                      type="button"
                      className="btn btn-xs"
                      onClick={batchSwitchNoneToInherit}
                    >
                      <RefreshCw size={12} /> 将 auth=none 的接口批量改为继承父级
                    </button>
                  </div>
                </div>
              )}

              {activeTab === 'preScript' && (
                <>
                  <div className="section-label" style={{ marginBottom: 0 }}>
                    <span>发送请求前执行，可用于动态注入签名 Header、时间戳或临时环境变量</span>
                  </div>
                  <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center' }}>
                    <span style={{ fontSize: 11, color: 'var(--orbit-subtext)' }}>快捷插入：</span>
                    {PRE_SNIPPETS.map((s) => (
                      <button
                        key={s.label}
                        type="button"
                        className="btn btn-xs"
                        onClick={() => appendSnippet('pre', s.code)}
                      >
                        + {s.label}
                      </button>
                    ))}
                  </div>
                  <textarea
                    className="code-editor"
                    style={{ flex: 1, minHeight: 260 }}
                    value={currentPreScript}
                    placeholder="hw.request.setHeader('X-Trace-Id', String(Date.now()));"
                    onChange={(e) => setPreScript(e.target.value)}
                  />
                </>
              )}

              {activeTab === 'postScript' && (
                <>
                  <div className="section-label" style={{ marginBottom: 0 }}>
                    <span>收到响应后执行，可用于提取公共 Token、写入环境变量或执行通用断言</span>
                  </div>
                  <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center' }}>
                    <span style={{ fontSize: 11, color: 'var(--orbit-subtext)' }}>快捷插入：</span>
                    {POST_SNIPPETS.map((s) => (
                      <button
                        key={s.label}
                        type="button"
                        className="btn btn-xs"
                        onClick={() => appendSnippet('post', s.code)}
                      >
                        + {s.label}
                      </button>
                    ))}
                  </div>
                  <textarea
                    className="code-editor"
                    style={{ flex: 1, minHeight: 260 }}
                    value={currentPostScript}
                    placeholder="pm.test('HTTP 状态码为 200', () => { pm.response.to.have.status(200); });"
                    onChange={(e) => setPostScript(e.target.value)}
                  />
                </>
              )}
            </div>
          </div>
        </div>

        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            padding: '10px 16px',
            borderTop: '1px solid var(--orbit-border)',
            background: 'var(--orbit-surface)',
            flexShrink: 0,
            gap: 10,
          }}
        >
          <span style={{ fontSize: 11.5, color: 'var(--orbit-subtext)' }}>
            配置改动即时写入当前项目，单接口可在各自面板内覆盖。
          </span>
          <button type="button" className="btn btn-primary btn-xs" onClick={onClose}>
            完成
          </button>
        </div>
      </div>
    </div>
  );
}
