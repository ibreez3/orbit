import React, { useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { Credential, message, Organization, request, Server } from './api';
import { Icon } from './WorkspaceChrome';
import { ModalScrim } from './ModalScrim';

function PasswordInput({
  id,
  name,
  required,
  placeholder,
  defaultValue,
  value,
  onChange,
  autoComplete = 'new-password',
}: {
  id?: string;
  name?: string;
  required?: boolean;
  placeholder?: string;
  defaultValue?: string;
  value?: string;
  onChange?: (val: string) => void;
  autoComplete?: string;
}) {
  const [visible, setVisible] = useState(false);
  return (
    <div className="password-field">
      <input
        id={id}
        name={name}
        type={visible ? 'text' : 'password'}
        autoComplete={autoComplete}
        required={required}
        placeholder={placeholder}
        defaultValue={value === undefined ? defaultValue : undefined}
        value={value}
        onChange={onChange ? e => onChange(e.target.value) : undefined}
      />
      <button
        type="button"
        className="eye-btn"
        aria-label={visible ? '隐藏密码' : '显示密码'}
        title={visible ? '隐藏密码' : '显示密码'}
        onClick={() => setVisible(v => !v)}
      >
        <Icon name={visible ? 'eyeOff' : 'eye'} />
      </button>
    </div>
  );
}

export function ServerDialog({ servers, server, credential, credentialsOnly = false, temporary, initial, close, created }: {
  servers: Server[];
  initial?: Partial<Server>;
  server?: Server;
  credential?: Credential;
  credentialsOnly?: boolean;
  temporary?: (input: Record<string, unknown>) => void;
  close: () => void;
  created: () => void;
}) {
  const existing = credentialsOnly ? credential : server;
  const [error, setError] = useState('');
  const [testBanner, setTestBanner] = useState<{ ok: boolean; text: string } | null>(null);
  const [testing, setTesting] = useState(false);
  const [busy, setBusy] = useState(false);
  const [auth, setAuth] = useState(existing?.auth_type || 'password');
  const [source, setSource] = useState(existing?.key_source || 'content');
  const [keyPath, setKeyPath] = useState(existing?.key_file_path || '');
  const [group, setGroup] = useState(server?.credential_group_id || '');
  const [folderId, setFolderId] = useState(server?.folder_id || '');
  const [proxyType, setProxyType] = useState(server?.proxy_type || '');
  const [groups, setGroups] = useState<Credential[]>([]);
  const [org, setOrg] = useState<Organization>({ folders: [], tags: [], tag_links: [] });
  const [selectedTagIds, setSelectedTagIds] = useState<string[]>([]);
  const [newTagName, setNewTagName] = useState('');
  const [aiExposed, setAiExposed] = useState(false);
  const [aiBusy, setAiBusy] = useState(false);
  const tagsInitialized = useRef(false);

  useEffect(() => {
    if (credentialsOnly) return;
    void request<Credential[]>('credentials.list').then(value => setGroups(value || [])).catch(error => setError(message(error)));
    void request<Organization>('organization.list').then(value => {
      if (!value) return;
      setOrg(value);
      if (server && !tagsInitialized.current) {
        tagsInitialized.current = true;
        setSelectedTagIds(value.tag_links.filter(link => link.server_id === server.id).map(link => link.tag_id));
      }
    }).catch(() => {});
    if (server && !temporary) {
      void invoke<{ exposed: string[] }>('gateway_snapshot').then(snap => {
        if (snap?.exposed) setAiExposed(snap.exposed.includes(server.id));
      }).catch(() => {});
    }
  }, [credentialsOnly, server, temporary]);

  async function toggleAiExposure(next: boolean) {
    if (!server) return;
    setAiBusy(true);
    setError('');
    try {
      await invoke('gateway_expose', { id: server.id, enabled: next });
      setAiExposed(next);
    } catch (err) {
      setError(message(err));
    } finally {
      setAiBusy(false);
    }
  }

  async function createTag() {
    const trimmed = newTagName.trim();
    if (!trimmed) return;
    setError('');
    try {
      const tag = await request<{ id: string; name: string }>('tag.create', { name: trimmed });
      const nextOrg = await request<Organization>('organization.list');
      if (nextOrg) setOrg(nextOrg);
      if (tag?.id) setSelectedTagIds(prev => (prev.includes(tag.id) ? prev : [...prev, tag.id]));
      setNewTagName('');
      window.dispatchEvent(new Event('orbit-assets-changed'));
    } catch (err) {
      setError(message(err));
    }
  }

  function buildInput(form: HTMLFormElement) {
    const data = new FormData(form);
    const value = (key: string) => String(data.get(key) || '').trim();
    const secret = (key: string) => String(data.get(key) || '') || (existing ? null : '');
    return {
      name: value('name'),
      username: value('username'),
      auth_type: auth,
      password: group ? '' : auth === 'password' ? secret('password') : '',
      private_key: group ? '' : auth === 'key' && source === 'content' ? secret('private_key') : '',
      key_source: source,
      key_file_path: source === 'file' ? keyPath : '',
      key_passphrase: group ? '' : auth === 'key' ? secret('key_passphrase') : '',
      ...(credentialsOnly ? {} : {
        host: value('host'),
        port: Number(value('port')),
        credential_group_id: group,
        folder_id: folderId || null,
        jump_server_id: value('jump_server_id'),
        group_name: value('group_name'),
        proxy_type: proxyType,
        proxy_host: proxyType ? value('proxy_host') : '',
        proxy_port: proxyType ? Number(value('proxy_port') || (proxyType === 'http' ? 8080 : 1080)) : 0,
        proxy_username: proxyType ? value('proxy_username') : '',
        proxy_password: proxyType ? secret('proxy_password') : '',
      }),
    };
  }

  async function submit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setBusy(true);
    setError('');
    setTestBanner(null);
    const input = buildInput(event.currentTarget);
    try {
      if (temporary) {
        temporary(input);
        close();
        return;
      }
      if (credentialsOnly) await request('credentials.save', { id: credential?.id, input });
      else if (server) {
        await request('server.update', { id: server.id, input });
        await request('server.tags', { id: server.id, tag_ids: selectedTagIds });
      } else {
        const createdId = await invoke<string>('add_server', { input });
        if (selectedTagIds.length > 0 && createdId) {
          await request('server.tags', { id: createdId, tag_ids: selectedTagIds });
        }
      }
      created();
      close();
    } catch (error) {
      setError(message(error));
    } finally {
      setBusy(false);
    }
  }

  async function handleTest(event: React.MouseEvent<HTMLButtonElement>) {
    const form = event.currentTarget.form;
    if (!form) return;
    setTesting(true);
    setError('');
    setTestBanner(null);
    try {
      const input = buildInput(form);
      await request('server.test_input', { id: server?.id, input });
      setTestBanner({ ok: true, text: '连接成功' });
    } catch (err) {
      setTestBanner({ ok: false, text: `连接失败：${message(err)}` });
    } finally {
      setTesting(false);
    }
  }

  const title = `${existing ? '编辑' : '添加'}${credentialsOnly ? '凭据组' : ' SSH 服务器'}`;
  const subtitle = credentialsOnly ? '配置可复用的 SSH 认证凭据' : (existing ? '修改连接与认证信息' : '填写 SSH 连接与认证信息');

  return (
    <ModalScrim dismissible={!busy} onClose={close}>
      <form className="dialog server-dialog" role="dialog" aria-modal="true" aria-labelledby="server-title" onSubmit={submit}>
        <div className="dialog-heading">
          <div>
            <h2 id="server-title">{title}</h2>
            <small>{subtitle}</small>
          </div>
          <button type="button" className="dialog-close" aria-label="关闭" disabled={busy} onClick={close}>×</button>
        </div>

        <div className="server-form-content">
          <div className="form-section">
            <h3>基本信息</h3>
            <div className="form-row">
              <div className="field-label"><label htmlFor="srv-name">名称</label><span className="req" aria-hidden="true">*</span></div>
              <input id="srv-name" name="name" required autoFocus placeholder="My Server" defaultValue={existing?.name || initial?.name} />
              {!credentialsOnly && (
                <>
                  <label htmlFor="srv-folder" className="compact">目录</label>
                  <select id="srv-folder" className="folder-select" value={folderId} onChange={e => setFolderId(e.target.value)}>
                    <option value="">未分类</option>
                    {org.folders.map(f => <option key={f.id} value={f.id}>{f.name}</option>)}
                  </select>
                </>
              )}
            </div>
            {!credentialsOnly && (
              <>
                <div className="form-row">
                  <label htmlFor="srv-group-name">分组名称</label>
                  <input id="srv-group-name" name="group_name" placeholder="可选备注分组" defaultValue={server?.group_name} />
                </div>
                <div className="form-row align-top">
                  <span className="row-label">标签</span>
                  <div className="tag-editor">
                    <div className="tag-chip-list">
                      {org.tags.length === 0 ? <small className="muted">暂无标签</small> : [...org.tags].sort((a, b) => a.name.localeCompare(b.name)).map(tag => {
                        const active = selectedTagIds.includes(tag.id);
                        return (
                          <button
                            type="button"
                            key={tag.id}
                            className="tag-chip"
                            aria-pressed={active}
                            onClick={() => setSelectedTagIds(prev => active ? prev.filter(id => id !== tag.id) : [...prev, tag.id])}
                          >
                            {active ? '✓ ' : ''}{tag.name}
                          </button>
                        );
                      })}
                    </div>
                    <div className="tag-inline-create">
                      <input
                        aria-label="新建标签"
                        placeholder="新建标签（如：测试主机）"
                        value={newTagName}
                        onChange={e => setNewTagName(e.target.value)}
                        onKeyDown={e => { if (e.key === 'Enter') { e.preventDefault(); void createTag(); } }}
                      />
                      <button type="button" disabled={!newTagName.trim()} onClick={() => void createTag()}>添加</button>
                    </div>
                  </div>
                </div>
                {server && !temporary && (
                  <div className="form-row">
                    <label htmlFor="srv-ai-exposure">AI 访问</label>
                    <label className="check" style={{ flex: 1 }}>
                      <input id="srv-ai-exposure" type="checkbox" disabled={aiBusy} checked={aiExposed} onChange={e => void toggleAiExposure(e.target.checked)} />
                      允许 AI Agent 使用此服务器
                    </label>
                  </div>
                )}
              </>
            )}
          </div>

          {!credentialsOnly && (
            <div className="form-section">
              <h3>连接</h3>
              <div className="form-row">
                <div className="field-label"><label htmlFor="srv-host">主机地址</label><span className="req" aria-hidden="true">*</span></div>
                <input id="srv-host" name="host" required placeholder="192.168.1.1" defaultValue={server?.host || initial?.host} />
                <label htmlFor="srv-port" className="compact">端口</label>
                <input id="srv-port" className="port-input" name="port" type="number" min="1" max="65535" defaultValue={server?.port || initial?.port || 22} required />
              </div>
              <div className="form-row">
                <label htmlFor="srv-jump">跳板机</label>
                <select id="srv-jump" name="jump_server_id" defaultValue={server?.jump_server_id || ''}>
                  <option value="">直接连接</option>
                  {servers.filter(item => item.id !== server?.id).map(item => <option key={item.id} value={item.id}>{item.name} ({item.host}:{item.port})</option>)}
                </select>
                <label htmlFor="srv-proxy-type" className="compact">网络代理</label>
                <select id="srv-proxy-type" aria-label="代理类型" value={proxyType} onChange={event => setProxyType(event.target.value)}>
                  <option value="">不使用代理</option>
                  <option value="socks5">SOCKS5 代理</option>
                  <option value="http">HTTP CONNECT 代理</option>
                </select>
              </div>
              {proxyType && (
                <>
                  <div className="form-row">
                    <div className="field-label"><label htmlFor="srv-proxy-host">代理主机</label><span className="req" aria-hidden="true">*</span></div>
                    <input id="srv-proxy-host" name="proxy_host" required defaultValue={server?.proxy_host || ''} placeholder="127.0.0.1" />
                    <label htmlFor="srv-proxy-port" className="compact">代理端口</label>
                    <input id="srv-proxy-port" className="port-input" name="proxy_port" type="number" min="1" max="65535" defaultValue={server?.proxy_port || (proxyType === 'http' ? 8080 : 1080)} required />
                  </div>
                  <div className="form-row">
                    <label htmlFor="srv-proxy-user">代理用户名</label>
                    <input id="srv-proxy-user" name="proxy_username" autoComplete="off" defaultValue={server?.proxy_username || ''} placeholder="可选" />
                    <label htmlFor="srv-proxy-pass" className="compact">代理密码</label>
                    <PasswordInput id="srv-proxy-pass" name="proxy_password" placeholder={existing ? '留空保留原代理密码' : '可选'} />
                  </div>
                </>
              )}
            </div>
          )}

          <div className="form-section">
            <h3>认证</h3>
            {!credentialsOnly && (
              <div className="form-row">
                <label htmlFor="srv-cred">凭据组</label>
                <select id="srv-cred" value={group} onChange={event => { setGroup(event.target.value); const selected = groups.find(g => g.id === event.target.value); if (selected) setAuth(selected.auth_type); }}>
                  <option value="">单独配置</option>
                  {groups.map(g => <option key={g.id} value={g.id}>{g.name} ({g.username})</option>)}
                </select>
              </div>
            )}

            <div className="form-row">
              <div className="field-label"><label htmlFor="srv-user">用户名</label>{!group && <span className="req" aria-hidden="true">*</span>}</div>
              <input id="srv-user" name="username" required={!group} autoComplete="off" placeholder="root" defaultValue={existing?.username || initial?.username} />
            </div>

            {!group && (
              <>
                <div className="form-row">
                  <span className="row-label">认证方式</span>
                  <div className="segmented" role="group" aria-label="认证方式">
                    <button type="button" aria-pressed={auth === 'password'} onClick={() => setAuth('password')}>密码认证</button>
                    <button type="button" aria-pressed={auth === 'key'} onClick={() => setAuth('key')}>密钥认证</button>
                  </div>
                </div>

                {auth === 'password' ? (
                  <div className="form-row">
                    <label htmlFor="srv-pass">密码</label>
                    <PasswordInput id="srv-pass" name="password" required={!existing} placeholder={existing ? '留空保留原密码' : '输入 SSH 登录密码'} />
                  </div>
                ) : (
                  <>
                    <div className="form-row">
                      <span className="row-label">密钥来源</span>
                      <div className="segmented" role="group" aria-label="密钥来源">
                        <button type="button" aria-pressed={source === 'content'} onClick={() => setSource('content')}>粘贴内容</button>
                        <button type="button" aria-pressed={source === 'file'} onClick={() => setSource('file')}>本地文件</button>
                      </div>
                    </div>
                    {source === 'content' ? (
                      <div className="form-row align-top">
                        <label htmlFor="srv-privkey">私钥</label>
                        <textarea id="srv-privkey" name="private_key" rows={4} required={!existing} spellCheck={false} placeholder={existing ? '留空保留原私钥' : '-----BEGIN OPENSSH PRIVATE KEY-----'} />
                      </div>
                    ) : (
                      <div className="form-row">
                        <label htmlFor="srv-keypath">密钥文件</label>
                        <input id="srv-keypath" required value={keyPath} placeholder="~/.ssh/id_ed25519" onChange={event => setKeyPath(event.target.value)} />
                        <button type="button" onClick={() => void open({ multiple: false }).then(path => { if (typeof path === 'string') setKeyPath(path); }).catch(error => setError(message(error)))}>选择…</button>
                      </div>
                    )}
                    <div className="form-row">
                      <label htmlFor="srv-keypass">私钥口令</label>
                      <PasswordInput id="srv-keypass" name="key_passphrase" placeholder={existing ? '留空保留原口令' : '可选'} />
                    </div>
                  </>
                )}
              </>
            )}
          </div>

          {testBanner && <p className={testBanner.ok ? 'success-banner' : 'error'} role="status">{testBanner.text}</p>}
          {error && <p className="error" role="alert">{error}</p>}
        </div>

        <div className="dialog-actions">
          {!credentialsOnly && (
            <button type="button" className="test-conn-btn" disabled={busy || testing} onClick={event => void handleTest(event)}>
              {testing ? '测试中…' : '测试连接'}
            </button>
          )}
          {!credentialsOnly && server && !temporary && (
            <button
              type="button"
              className="danger-btn"
              disabled={busy || testing}
              onClick={async () => {
                if (!window.confirm(`删除服务器“${server.name}”？`)) return;
                setBusy(true);
                setError('');
                try {
                  await invoke('delete_server', { id: server.id });
                  created();
                  close();
                } catch (err) {
                  setError(message(err));
                } finally {
                  setBusy(false);
                }
              }}
            >
              删除
            </button>
          )}
          <span className="spacer" />
          <button type="button" disabled={busy} onClick={close}>取消</button>
          <button className="primary" disabled={busy}>{busy ? '正在保存…' : temporary ? '临时连接' : credentialsOnly ? '保存凭据组' : '保存服务器'}</button>
        </div>
      </form>
    </ModalScrim>
  );
}

export type ImportSourceKind = 'xshell' | 'ssh_config';

type ImportCandidate = {
  candidateKey: string;
  alias: string;
  host: string;
  port: number;
  username: string;
  authType: string;
  keyFilePath?: string;
  proxyJumpDisplay?: string;
  relativeFolder?: string;
  status: 'new' | 'conflict_existing' | 'unsupported';
  existingServerName?: string;
  defaultSelected: boolean;
  warnings: string[];
};

type ImportPreview = {
  sourcePath: string;
  candidates: ImportCandidate[];
  warnings: string[];
};

export function ImportDialog({ initialSource = 'xshell', close, imported }: {
  initialSource?: ImportSourceKind;
  close: () => void;
  imported: () => void;
}) {
  const [sourceKind, setSourceKind] = useState<ImportSourceKind>(initialSource);
  const [customPath, setCustomPath] = useState<string | undefined>(undefined);
  const [preview, setPreview] = useState<ImportPreview | null>(null);
  const [selected, setSelected] = useState<Record<string, boolean>>({});
  const [conflicts, setConflicts] = useState<Record<string, 'skip' | 'import_as_copy' | 'update_non_secret_fields'>>({});
  const [folderChoice, setFolderChoice] = useState<string>('__new__');
  const [newFolderName, setNewFolderName] = useState<string>(initialSource === 'xshell' ? 'Xshell 导入' : 'SSH Config 导入');
  const [preserveFolders, setPreserveFolders] = useState<boolean>(true);
  const [importTags, setImportTags] = useState<string[]>([initialSource === 'xshell' ? 'xshell' : 'ssh-config']);
  const [customTagInput, setCustomTagInput] = useState('');
  const [filter, setFilter] = useState('');
  const [folders, setFolders] = useState<Organization['folders']>([]);
  const [existingTags, setExistingTags] = useState<Organization['tags']>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [resultMsg, setResultMsg] = useState('');

  useEffect(() => {
    void request<Organization>('organization.list').then(org => {
      if (org?.folders) setFolders(org.folders);
      if (org?.tags) setExistingTags(org.tags);
    }).catch(() => {});
  }, []);

  function addImportTag(raw: string) {
    const parts = raw.split(/[,，]/).map(item => item.trim()).filter(Boolean);
    if (!parts.length) return;
    setImportTags(prev => {
      const next = [...prev];
      const seen = new Set(prev.map(item => item.toLowerCase()));
      for (const part of parts) {
        const norm = part.toLowerCase();
        if (!seen.has(norm)) {
          seen.add(norm);
          next.push(part);
        }
      }
      return next;
    });
    setCustomTagInput('');
  }

  async function scan(kind: ImportSourceKind, path?: string, keepResultMsg = false) {
    setBusy(true);
    setError('');
    if (!keepResultMsg) setResultMsg('');
    try {
      const action = kind === 'xshell' ? 'xshell.preview' : 'ssh_config.preview';
      const res = await request<ImportPreview>(action, path ? { path } : {});
      setPreview(res);
      const sel: Record<string, boolean> = {};
      const act: Record<string, 'skip' | 'import_as_copy' | 'update_non_secret_fields'> = {};
      for (const c of res.candidates) {
        sel[c.candidateKey] = c.defaultSelected;
        act[c.candidateKey] = 'skip';
      }
      setSelected(sel);
      setConflicts(act);
    } catch (err) {
      setPreview(null);
      setSelected({});
      setError(message(err));
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    void scan(initialSource);
  }, []);

  function switchSource(nextKind: ImportSourceKind) {
    if (nextKind === sourceKind) return;
    const prevDefault = sourceKind === 'xshell' ? 'xshell' : 'ssh-config';
    const nextDefault = nextKind === 'xshell' ? 'xshell' : 'ssh-config';
    setSourceKind(nextKind);
    setCustomPath(undefined);
    setNewFolderName(nextKind === 'xshell' ? 'Xshell 导入' : 'SSH Config 导入');
    setImportTags(prev => {
      if (!prev.some(t => t.toLowerCase() === prevDefault)) return prev;
      const replaced = prev.map(t => (t.toLowerCase() === prevDefault ? nextDefault : t));
      return replaced.filter((t, i) => replaced.findIndex(item => item.toLowerCase() === t.toLowerCase()) === i);
    });
    void scan(nextKind, undefined);
  }

  async function pickDirectory() {
    try {
      const chosen = await open({ multiple: false, directory: true });
      if (typeof chosen === 'string') {
        setCustomPath(chosen);
        await scan(sourceKind, chosen);
      }
    } catch (err) { setError(message(err)); }
  }

  async function pickFile() {
    try {
      const chosen = await open({
        multiple: false,
        filters: sourceKind === 'xshell' ? [{ name: 'Xshell 会话或导出包', extensions: ['xsh', 'xts', 'zip'] }] : undefined,
      });
      if (typeof chosen === 'string') {
        const nextKind: ImportSourceKind = sourceKind === 'ssh_config' && /\.(xsh|xts|zip)$/i.test(chosen) ? 'xshell' : sourceKind;
        if (nextKind !== sourceKind) {
          setSourceKind(nextKind);
          setNewFolderName('Xshell 导入');
        }
        setCustomPath(chosen);
        await scan(nextKind, chosen);
      }
    } catch (err) { setError(message(err)); }
  }

  async function applyImport() {
    if (!preview) return;
    setBusy(true);
    setError('');
    setResultMsg('');
    try {
      const selections = preview.candidates.map(c => ({
        candidateKey: c.candidateKey,
        selected: !!selected[c.candidateKey],
        conflictAction: conflicts[c.candidateKey] || 'skip',
      }));
      const action = sourceKind === 'xshell' ? 'xshell.apply' : 'ssh_config.apply';
      const res = await request<{ importedCount: number; updatedCount: number; skippedCount: number }>(action, {
        input: {
          sourcePath: preview.sourcePath,
          selections,
          folderId: folderChoice === '' || folderChoice === '__new__' ? null : folderChoice,
          createFolderName: folderChoice === '__new__' ? newFolderName : null,
          tagName: null,
          tagNames: importTags,
          preserveFolders: sourceKind === 'xshell' ? preserveFolders : null,
        },
      });
      imported();
      setResultMsg(`导入完成：新增 ${res.importedCount} 台，更新 ${res.updatedCount} 台，跳过 ${res.skippedCount} 台。`);
      await scan(sourceKind, preview.sourcePath, true);
    } catch (err) {
      setError(message(err));
    } finally {
      setBusy(false);
    }
  }

  const visibleCandidates = useMemo(() => {
    if (!preview) return [];
    const q = filter.trim().toLowerCase();
    if (!q) return preview.candidates;
    return preview.candidates.filter(c =>
      `${c.alias} ${c.host} ${c.username} ${c.relativeFolder || ''}`.toLowerCase().includes(q),
    );
  }, [preview, filter]);

  const selectedCount = useMemo(
    () => (preview ? preview.candidates.filter(c => selected[c.candidateKey]).length : 0),
    [preview, selected],
  );

  return (
    <ModalScrim dismissible={!busy} onClose={close}>
      <section className="dialog import-dialog" role="dialog" aria-modal="true" aria-labelledby="import-title">
        <div className="dialog-heading">
          <div>
            <h2 id="import-title">{sourceKind === 'xshell' ? '从 Xshell 导入主机' : '从 SSH Config 导入主机'}</h2>
            <small className="mono-path">{preview?.sourcePath || (sourceKind === 'xshell' ? '自动扫描默认 Sessions 目录，或手动选择 .xsh / .xts 文件' : '~/.ssh/config')}</small>
          </div>
          <div className="toolbar">
            <div className="segmented" role="group" aria-label="导入来源">
              <button type="button" aria-pressed={sourceKind === 'xshell'} onClick={() => switchSource('xshell')}>Xshell 会话</button>
              <button type="button" aria-pressed={sourceKind === 'ssh_config'} onClick={() => switchSource('ssh_config')}>SSH Config</button>
            </div>
            <button type="button" className="dialog-close" aria-label="关闭导入弹窗" onClick={close}>×</button>
          </div>
        </div>

        <div className="import-body">
          <div className="toolbar import-toolbar">
            {sourceKind === 'xshell' && <button type="button" disabled={busy} onClick={() => void pickDirectory()}>选择 Sessions 目录…</button>}
            <button type="button" disabled={busy} onClick={() => void pickFile()}>{sourceKind === 'xshell' ? '选择 .xsh / .xts…' : '选择文件…'}</button>
            <button type="button" disabled={busy} onClick={() => void scan(sourceKind, customPath)}>重新扫描</button>
            <input className="import-filter" aria-label="筛选候选主机" placeholder="筛选名称、主机或目录…" value={filter} onChange={e => setFilter(e.target.value)} />
          </div>

          {error && <p className="error" role="alert">{error}</p>}
          {preview && preview.warnings.length > 0 && (
            <div className="warn-banner">{preview.warnings.map((w, i) => <div key={i}>⚠ {w}</div>)}</div>
          )}

          <div className="toolbar import-selbar">
            <button type="button" disabled={!preview?.candidates.length} onClick={() => {
              if (!preview) return;
              const next: Record<string, boolean> = {};
              for (const c of preview.candidates) next[c.candidateKey] = c.status !== 'unsupported';
              setSelected(next);
            }}>全选可导入项</button>
            <button type="button" disabled={!preview?.candidates.length} onClick={() => setSelected({})}>取消全选</button>
            <span className="spacer" />
            <small className="muted">已选 {selectedCount} / {preview?.candidates.length ?? 0}</small>
          </div>

          <div className="import-list">
            {busy && !preview ? (
              <p className="muted import-empty">正在扫描配置文件…</p>
            ) : visibleCandidates.length === 0 ? (
              <p className="muted import-empty">未发现可导入的主机条目，请点击上方按钮选择目录或配置文件。</p>
            ) : (
              visibleCandidates.map(c => (
                <div className="import-row" key={c.candidateKey}>
                  <input
                    type="checkbox"
                    aria-label={`选择 ${c.alias}`}
                    disabled={c.status === 'unsupported'}
                    checked={!!selected[c.candidateKey]}
                    onChange={e => {
                      const checked = e.target.checked;
                      setSelected(prev => ({ ...prev, [c.candidateKey]: checked }));
                      if (checked && c.status === 'conflict_existing' && (conflicts[c.candidateKey] || 'skip') === 'skip') {
                        setConflicts(prev => ({ ...prev, [c.candidateKey]: 'update_non_secret_fields' }));
                      }
                    }}
                  />
                  <div className="import-row-main">
                    <div className="import-row-title">
                      <strong>{c.alias}</strong>
                      <span className={`import-badge ${c.status}`}>{c.status === 'new' ? '新增' : c.status === 'conflict_existing' ? '冲突' : '不支持'}</span>
                      {c.relativeFolder && <span className="import-pill">{c.relativeFolder}</span>}
                      {c.proxyJumpDisplay && <span className="import-pill jump">跳板: {c.proxyJumpDisplay}</span>}
                    </div>
                    <div className="import-row-sub">
                      {c.username}@{c.host}:{c.port} · {c.authType === 'key' ? '私钥文件' : '密码待补全'}
                      {c.existingServerName ? ` · 匹配已有: ${c.existingServerName}` : ''}
                    </div>
                    {c.warnings.length > 0 && <div className="import-row-warn">{c.warnings.join('；')}</div>}
                  </div>
                  {c.status === 'conflict_existing' && (
                    <select
                      aria-label={`冲突处理 ${c.alias}`}
                      value={conflicts[c.candidateKey] || 'skip'}
                      onChange={e => {
                        const val = e.target.value as 'skip' | 'import_as_copy' | 'update_non_secret_fields';
                        setConflicts(prev => ({ ...prev, [c.candidateKey]: val }));
                        setSelected(prev => ({ ...prev, [c.candidateKey]: val !== 'skip' }));
                      }}
                    >
                      <option value="skip">跳过</option>
                      <option value="import_as_copy">作为副本导入</option>
                      <option value="update_non_secret_fields">更新非密钥字段</option>
                    </select>
                  )}
                </div>
              ))
            )}
          </div>

          <div className="toolbar import-options">
            <label className="inline-label">
              目标目录
              <select aria-label="目标目录" value={folderChoice} onChange={e => setFolderChoice(e.target.value)}>
                <option value="">不归入目录</option>
                <option value="__new__">新建目录「{newFolderName}」</option>
                {folders.map(f => <option key={f.id} value={f.id}>{f.name}</option>)}
              </select>
            </label>
            {sourceKind === 'xshell' && (
              <label className="check"><input type="checkbox" checked={preserveFolders} onChange={e => setPreserveFolders(e.target.checked)} />保留 Xshell 目录层级</label>
            )}
          </div>
          <div className="import-tag-row">
            <span className="row-label">导入标签</span>
            <div className="tag-editor">
              <div className="tag-chip-list">
                {importTags.map(tag => (
                  <button
                    type="button"
                    key={tag}
                    className="tag-pill removable"
                    aria-label={`移除导入标签 ${tag}`}
                    onClick={() => setImportTags(prev => prev.filter(item => item !== tag))}
                  >
                    {tag} ×
                  </button>
                ))}
                {existingTags
                  .filter(t => !importTags.some(item => item.toLowerCase() === t.name.toLowerCase()))
                  .map(t => (
                    <button
                      type="button"
                      key={t.id}
                      className="tag-chip"
                      aria-pressed={false}
                      onClick={() => addImportTag(t.name)}
                    >
                      + {t.name}
                    </button>
                  ))}
              </div>
              <div className="tag-inline-create">
                <input
                  aria-label="导入附加标签"
                  placeholder="输入自定义标签后回车，如：测试主机"
                  value={customTagInput}
                  onChange={e => setCustomTagInput(e.target.value)}
                  onKeyDown={e => { if (e.key === 'Enter') { e.preventDefault(); addImportTag(customTagInput); } }}
                />
                <button type="button" disabled={!customTagInput.trim()} onClick={() => addImportTag(customTagInput)}>添加标签</button>
              </div>
            </div>
          </div>
          {resultMsg && <p className="success-banner" role="status">{resultMsg}</p>}
        </div>

        <div className="dialog-actions">
          <button type="button" onClick={close}>关闭</button>
          <button type="button" className="primary" disabled={busy || selectedCount === 0} onClick={() => void applyImport()}>
            {busy ? '导入中…' : `开始导入 (${selectedCount})`}
          </button>
        </div>
      </section>
    </ModalScrim>
  );
}

export type AssetManagerTab = 'servers' | 'folders' | 'tags' | 'credentials';

export function AssetManager({ servers, initialTab = 'servers', changed, close, edit }: { servers: Server[]; initialTab?: AssetManagerTab; changed: () => void; close: () => void; edit: (server: Server) => void }) {
  const [tab, setTab] = useState<AssetManagerTab>(initialTab);
  const [organization, setOrganization] = useState<Organization>({ folders: [], tags: [], tag_links: [] });
  const [credentials, setCredentials] = useState<Credential[]>([]);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [pickedTagIds, setPickedTagIds] = useState<string[]>([]);
  const [folderFilter, setFolderFilter] = useState('all');
  const [tagFilter, setTagFilter] = useState('all');
  const [search, setSearch] = useState('');
  const [quickTagName, setQuickTagName] = useState('');
  const [newTagName, setNewTagName] = useState('');
  const [credential, setCredential] = useState<Credential | 'new' | null>(null);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const [busy, setBusy] = useState(false);
  const [name, setName] = useState('');
  const [parent, setParent] = useState('');
  const folderNameRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    setTab(initialTab);
  }, [initialTab]);

  const load = async () => {
    const [org, groups] = await Promise.all([request<Organization>('organization.list'), request<Credential[]>('credentials.list')]);
    setOrganization(org || { folders: [], tags: [], tag_links: [] });
    setCredentials(groups || []);
  };

  useEffect(() => { void load().catch(error => setError(message(error))); }, []);
  const run = async (action: string, args: Record<string, unknown>, successText?: string) => {
    setBusy(true);
    setError('');
    setNotice('');
    try {
      await request(action, args);
      await load();
      changed();
      window.dispatchEvent(new Event('orbit-assets-changed'));
      if (successText) setNotice(successText);
    } catch (error) {
      setError(message(error));
    } finally {
      setBusy(false);
    }
  };

  const folderSubtreeIds = (rootId: string) => {
    const ids = new Set([rootId]);
    const queue = [rootId];
    while (queue.length) {
      const current = queue.pop()!;
      for (const folder of organization.folders) {
        if (folder.parent_id === current && !ids.has(folder.id)) {
          ids.add(folder.id);
          queue.push(folder.id);
        }
      }
    }
    return ids;
  };

  const folderLabel = (folderId: string) => {
    const byId = new Map(organization.folders.map(f => [f.id, f]));
    const folder = byId.get(folderId);
    if (!folder) return '';
    const parts = [folder.name];
    const visited = new Set([folder.id]);
    let current = folder;
    while (current.parent_id && byId.has(current.parent_id) && !visited.has(current.parent_id)) {
      const parent = byId.get(current.parent_id)!;
      visited.add(parent.id);
      parts.push(parent.name);
      current = parent;
    }
    return parts.reverse().join(' / ');
  };

  const tagsByServerId = useMemo(() => {
    const byId = new Map(organization.tags.map(t => [t.id, t]));
    const map = new Map<string, { id: string; name: string }[]>();
    for (const link of organization.tag_links) {
      const tag = byId.get(link.tag_id);
      if (!tag) continue;
      const list = map.get(link.server_id);
      if (list) list.push(tag);
      else map.set(link.server_id, [tag]);
    }
    return map;
  }, [organization.tags, organization.tag_links]);

  const sortedTags = useMemo(() => [...organization.tags].sort((a, b) => a.name.localeCompare(b.name)), [organization.tags]);

  const filteredServers = useMemo(() => {
    const q = search.trim().toLowerCase();
    const subtree = folderFilter !== 'all' && folderFilter !== 'uncategorized' ? folderSubtreeIds(folderFilter) : null;
    return servers.filter(server => {
      if (folderFilter === 'uncategorized' && server.folder_id) return false;
      if (subtree && (!server.folder_id || !subtree.has(server.folder_id))) return false;
      const serverTags = tagsByServerId.get(server.id) || [];
      if (tagFilter === 'untagged' && serverTags.length > 0) return false;
      if (tagFilter !== 'all' && tagFilter !== 'untagged' && !serverTags.some(t => t.id === tagFilter)) return false;
      if (!q) return true;
      return `${server.name} ${server.host} ${server.username} ${serverTags.map(t => t.name).join(' ')}`.toLowerCase().includes(q);
    });
  }, [servers, organization.folders, folderFilter, tagFilter, search, tagsByServerId]);

  const singleServer = selectedIds.length === 1 ? servers.find(s => s.id === selectedIds[0]) : undefined;

  const createQuickTag = async () => {
    const trimmed = quickTagName.trim();
    if (!trimmed) return;
    setBusy(true);
    setError('');
    try {
      const tag = await request<{ id: string; name: string }>('tag.create', { name: trimmed });
      await load();
      window.dispatchEvent(new Event('orbit-assets-changed'));
      if (tag?.id) setPickedTagIds(prev => (prev.includes(tag.id) ? prev : [...prev, tag.id]));
      setQuickTagName('');
    } catch (err) {
      setError(message(err));
    } finally {
      setBusy(false);
    }
  };

  const folderDepth = (folderId: string) => {
    const byId = new Map(organization.folders.map(f => [f.id, f]));
    let depth = 0;
    const visited = new Set<string>();
    let current = byId.get(folderId);
    while (current && !visited.has(current.id)) {
      visited.add(current.id);
      depth += 1;
      current = current.parent_id ? byId.get(current.parent_id) : undefined;
    }
    return depth || 1;
  };

  const eligibleParents = useMemo(
    () => organization.folders.filter(f => folderDepth(f.id) < 3).sort((a, b) => folderLabel(a.id).localeCompare(folderLabel(b.id))),
    [organization.folders],
  );

  const renderFolderTreeRows = (parentId: string | null, depth: number): React.ReactNode => {
    const children = organization.folders
      .filter(f => (f.parent_id || null) === parentId)
      .sort((a, b) => (a.sort_order - b.sort_order) || a.name.localeCompare(b.name));
    return children.map(folder => {
      const hostCount = servers.filter(s => s.folder_id === folder.id).length;
      const canAddChild = depth + 1 < 3;
      return (
        <React.Fragment key={folder.id}>
          <div className="folder-tree-row" style={{ marginLeft: depth * 18 }}>
            <span className="folder-tree-name">
              <Icon name="folder" />
              <strong>{folder.name}</strong>
              <small className="muted">{hostCount} 台</small>
            </span>
            {canAddChild && (
              <button
                type="button"
                onClick={() => {
                  setParent(folder.id);
                  folderNameRef.current?.focus();
                }}
              >
                + 子目录
              </button>
            )}
            <button
              type="button"
              onClick={() => {
                const next = window.prompt('目录名称', folder.name);
                if (next?.trim()) void run('folder.rename', { id: folder.id, input: { name: next.trim() } });
              }}
            >
              重命名
            </button>
            <button
              type="button"
              onClick={() => {
                const destination = parent && parent !== folder.id ? parent : null;
                if (window.confirm(`删除目录“${folder.name}”？${destination ? '服务器移入上方选中的目标目录。' : '仅能删除空目录；非空目录请先在上方选择目标目录。'}`)) {
                  void run('folder.delete', { id: folder.id, input: { destination_folder_id: destination, delete_servers: false } });
                }
              }}
            >
              删除目录
            </button>
          </div>
          {depth + 1 < 3 && renderFolderTreeRows(folder.id, depth + 1)}
        </React.Fragment>
      );
    });
  };

  return (
    <ModalScrim dismissible={!busy} onClose={close}>
      <section className="dialog wide asset-manager-dialog" role="dialog" aria-modal="true" aria-label="资产管理">
        <div className="dialog-heading">
          <h2>资产管理</h2>
          <button disabled={busy} onClick={close}>关闭</button>
        </div>
        <div className="asset-manager-tabs" role="tablist" aria-label="资产管理分类">
          {([
            { id: 'servers', label: `主机与标签 (${servers.length})` },
            { id: 'folders', label: `目录树 (${organization.folders.length})` },
            { id: 'tags', label: `标签管理 (${organization.tags.length})` },
            { id: 'credentials', label: `共享凭据 (${credentials.length})` },
          ] as const).map(item => (
            <button
              key={item.id}
              type="button"
              role="tab"
              aria-selected={tab === item.id}
              className={tab === item.id ? 'active' : ''}
              onClick={() => setTab(item.id)}
            >
              {item.label}
            </button>
          ))}
        </div>
        <div className="asset-manager-body">
          {error && <p className="error" role="alert">{error}</p>}
          {notice && <p className="success-banner" role="status">{notice}</p>}
          {tab === 'servers' && (
            <fieldset disabled={busy}>
              <legend>批量打标签与服务器管理</legend>
              <div className="toolbar">
                <select aria-label="按目录筛选" value={folderFilter} onChange={e => setFolderFilter(e.target.value)}>
                  <option value="all">全部目录</option>
                  <option value="uncategorized">未分类</option>
                  {organization.folders.map(folder => <option key={folder.id} value={folder.id}>{folderLabel(folder.id)}</option>)}
                </select>
                <select aria-label="按标签筛选" value={tagFilter} onChange={e => setTagFilter(e.target.value)}>
                  <option value="all">全部标签</option>
                  <option value="untagged">未打标</option>
                  {sortedTags.map(tag => <option key={tag.id} value={tag.id}>{tag.name}</option>)}
                </select>
                <input aria-label="筛选主机" placeholder="筛选主机名或地址…" value={search} onChange={e => setSearch(e.target.value)} />
              </div>
              <div className="toolbar">
                <button type="button" onClick={() => setSelectedIds(filteredServers.map(s => s.id))}>全选当前筛选</button>
                <button type="button" onClick={() => setSelectedIds([])}>取消全选</button>
                <span className="spacer" />
                <small className="muted">已选 {selectedIds.length} / {filteredServers.length} 台</small>
              </div>
              <div className="bulk-server-list">
                {filteredServers.length === 0 ? <p className="muted">无匹配服务器</p> : filteredServers.map(server => {
                  const checked = selectedIds.includes(server.id);
                  const serverTags = tagsByServerId.get(server.id) || [];
                  return (
                    <div className="bulk-server-row" key={server.id}>
                      <label className="check bulk-server-check">
                        <input
                          type="checkbox"
                          aria-label={`选择主机 ${server.name}`}
                          checked={checked}
                          onChange={e => setSelectedIds(prev => e.target.checked ? [...prev, server.id] : prev.filter(id => id !== server.id))}
                        />
                        <span className="bulk-server-name">{server.name}</span>
                        <small className="muted">{server.host}</small>
                        <span className="agent-server-badges">
                          {serverTags.map(tag => <span className="tag-pill" key={tag.id}>{tag.name}</span>)}
                        </span>
                      </label>
                      <button type="button" onClick={() => edit(server)}>编辑</button>
                    </div>
                  );
                })}
              </div>
              <div className="bulk-tag-bar">
                <div className="tag-chip-list">
                  {sortedTags.map(tag => {
                    const active = pickedTagIds.includes(tag.id);
                    return (
                      <button
                        type="button"
                        key={tag.id}
                        className="tag-chip"
                        aria-pressed={active}
                        onClick={() => setPickedTagIds(prev => active ? prev.filter(id => id !== tag.id) : [...prev, tag.id])}
                      >
                        {active ? '✓ ' : ''}{tag.name}
                      </button>
                    );
                  })}
                </div>
                <div className="toolbar">
                  <input
                    aria-label="快速新建标签"
                    placeholder="新建标签（如：生产主机）"
                    value={quickTagName}
                    onChange={e => setQuickTagName(e.target.value)}
                    onKeyDown={e => { if (e.key === 'Enter') { e.preventDefault(); void createQuickTag(); } }}
                  />
                  <button type="button" disabled={!quickTagName.trim()} onClick={() => void createQuickTag()}>新建并选中</button>
                  <span className="spacer" />
                  <button
                    type="button"
                    className="primary"
                    disabled={!selectedIds.length || !pickedTagIds.length}
                    onClick={() => void run('server.batch_tags', { server_ids: selectedIds, add_tag_ids: pickedTagIds, remove_tag_ids: [] }, `已为 ${selectedIds.length} 台主机添加 ${pickedTagIds.length} 个标签`)}
                  >
                    批量添加标签 ({selectedIds.length})
                  </button>
                  <button
                    type="button"
                    disabled={!selectedIds.length || !pickedTagIds.length}
                    onClick={() => void run('server.batch_tags', { server_ids: selectedIds, add_tag_ids: [], remove_tag_ids: pickedTagIds }, `已从 ${selectedIds.length} 台主机移除 ${pickedTagIds.length} 个标签`)}
                  >
                    批量移除标签 ({selectedIds.length})
                  </button>
                </div>
              </div>
              {singleServer && (
                <div className="stack">
                  <div className="toolbar">
                    <button onClick={() => edit(singleServer)}>编辑连接</button>
                    <button onClick={() => void run('server.duplicate', { id: singleServer.id, name: `${singleServer.name} 副本` })}>复制服务器</button>
                    <button onClick={() => void run('server.test', { id: singleServer.id })}>测试连接</button>
                    <button onClick={() => void run('server.pin', { id: singleServer.id, is_pinned: !singleServer.is_pinned })}>{singleServer.is_pinned ? '取消置顶' : '置顶'}</button>
                    <select aria-label="移动目录" value={singleServer.folder_id || ''} onChange={event => void run('server.move', { id: singleServer.id, folder_id: event.target.value || null })}>
                      <option value="">根目录</option>
                      {organization.folders.map(folder => <option key={folder.id} value={folder.id}>{folderLabel(folder.id)}</option>)}
                    </select>
                  </div>
                  <p className="muted">最近连接：{singleServer.last_connected_at || '尚未连接'} · {singleServer.last_connection_result || ''} {singleServer.last_connection_error || ''}</p>
                </div>
              )}
            </fieldset>
          )}
          {tab === 'folders' && (
            <fieldset disabled={busy}>
              <legend>目录树（最多 3 级）</legend>
              <div className="toolbar">
                <input
                  ref={folderNameRef}
                  aria-label="目录名称"
                  value={name}
                  onChange={event => setName(event.target.value)}
                  onKeyDown={event => {
                    if (event.key === 'Enter' && name.trim()) {
                      event.preventDefault();
                      void run('folder.create', { input: { name: name.trim(), parent_id: parent || null } }, `已创建目录「${name.trim()}」`).then(() => setName(''));
                    }
                  }}
                  placeholder="输入目录名称"
                />
                <select aria-label="上级目录" value={parent} onChange={event => setParent(event.target.value)}>
                  <option value="">根目录（一级目录）</option>
                  {eligibleParents.map(folder => <option key={folder.id} value={folder.id}>{folderLabel(folder.id)}</option>)}
                </select>
                <button
                  type="button"
                  className="primary"
                  disabled={!name.trim()}
                  onClick={() => void run('folder.create', { input: { name: name.trim(), parent_id: parent || null } }, `已创建目录「${name.trim()}」`).then(() => setName(''))}
                >
                  新建目录
                </button>
              </div>
              <div className="folder-tree-list">
                {organization.folders.length === 0 ? <p className="muted">暂无目录，请在上方新建</p> : renderFolderTreeRows(null, 0)}
              </div>
            </fieldset>
          )}
          {tab === 'tags' && (
            <fieldset disabled={busy}>
              <legend>标签管理</legend>
              <div className="toolbar">
                <input
                  aria-label="新标签名称"
                  value={newTagName}
                  onChange={event => setNewTagName(event.target.value)}
                  onKeyDown={event => {
                    if (event.key === 'Enter' && newTagName.trim()) {
                      event.preventDefault();
                      void run('tag.create', { name: newTagName.trim() }, `已创建标签「${newTagName.trim()}」`).then(() => setNewTagName(''));
                    }
                  }}
                  placeholder="输入新标签名称"
                />
                <button
                  type="button"
                  className="primary"
                  disabled={!newTagName.trim()}
                  onClick={() => void run('tag.create', { name: newTagName.trim() }, `已创建标签「${newTagName.trim()}」`).then(() => setNewTagName(''))}
                >
                  新建标签
                </button>
              </div>
              {sortedTags.length === 0 ? <p className="muted">暂无标签</p> : sortedTags.map(tag => {
                const count = organization.tag_links.filter(link => link.tag_id === tag.id).length;
                return (
                  <div className="row" key={tag.id}>
                    <span><span className="tag-pill">{tag.name}</span> <small className="muted">{count} 台主机</small></span>
                    <button type="button" onClick={() => { if (window.confirm(`删除标签“${tag.name}”？`)) void run('tag.delete', { id: tag.id }); }}>删除</button>
                  </div>
                );
              })}
            </fieldset>
          )}
          {tab === 'credentials' && (
            <fieldset disabled={busy}>
              <legend>共享凭据</legend>
              <button onClick={() => setCredential('new')}>添加凭据组</button>
              {credentials.length === 0 ? <p className="muted">暂无凭据组</p> : credentials.map(group => (
                <div className="row" key={group.id}>
                  <span>{group.name} · {group.username} · {group.auth_type}</span>
                  <button onClick={() => setCredential(group)}>编辑</button>
                  <button onClick={() => { if (window.confirm(`删除凭据组“${group.name}”？`)) void run('credentials.delete', { id: group.id }); }}>删除</button>
                </div>
              ))}
            </fieldset>
          )}
        </div>
        {credential && <ServerDialog servers={servers} credentialsOnly credential={credential === 'new' ? undefined : credential} close={() => setCredential(null)} created={() => void load().catch(error => setError(message(error)))} />}
      </section>
    </ModalScrim>
  );
}
