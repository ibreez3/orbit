import { useMemo, useState } from 'react';
import {
  ChevronDown,
  ChevronRight,
  Copy,
  Globe,
  Play,
  Plus,
  Trash2,
} from 'lucide-react';
import { copyText, orbitCall } from '../bridge';
import {
  createBlankScript,
  type JsScriptSpec,
  type TestProject,
} from '../types';

import { ResizableSidebar } from './ResizableSidebar';

interface Props {
  project: TestProject;
  globalScripts: JsScriptSpec[];
  sidebarWidth: number;
  onSidebarWidthChange: (width: number) => void;
  sidebarCollapsed: boolean;
  onSidebarCollapsedChange: (collapsed: boolean) => void;
  onUpdateProjectScripts: (scripts: JsScriptSpec[]) => void;
  onUpdateGlobalScripts: (scripts: JsScriptSpec[]) => void;
  onToast: (msg: string) => void;
}

type ScopeFilter = 'all' | 'project' | 'global';

interface PreviewResult {
  value: unknown;
  logs: string[];
  durationMs: number;
}

const PRESET_CATEGORIES = ['加解密与签名', '随机数据生成', '数据处理与清洗', '通用工具'];

const SNIPPETS = [
  { label: 'env 变量', code: `inputs.env.baseUrl` },
  { label: '上游节点', code: `inputs.nodes.step_1?.data?.id` },
  { label: 'AES-128-CBC', code: `crypto.aes128CbcHex(plainText, key)` },
  { label: 'HMAC-SHA256', code: `crypto.hmacSha256(secret, msg)` },
  { label: 'SHA256', code: `crypto.sha256(text)` },
  { label: 'MD5', code: `crypto.md5(text)` },
  { label: 'UUID', code: `uuid()` },
  { label: 'Base64', code: `btoa(text)` },
];

function collectResultPaths(value: unknown, prefix: string, out: string[], depth = 0) {
  if (depth > 2 || out.length >= 24 || value === null || value === undefined) return;
  if (typeof value === 'object' && !Array.isArray(value)) {
    for (const [k, v] of Object.entries(value as Record<string, unknown>)) {
      const next = prefix ? `${prefix}.${k}` : k;
      out.push(next);
      if (typeof v === 'object' && v !== null) {
        collectResultPaths(v, next, out, depth + 1);
      }
      if (out.length >= 24) break;
    }
  }
}

export function JsLibraryWorkbench({
  project,
  globalScripts,
  sidebarWidth,
  onSidebarWidthChange,
  sidebarCollapsed,
  onSidebarCollapsedChange,
  onUpdateProjectScripts,
  onUpdateGlobalScripts,
  onToast,
}: Props) {
  const [scopeFilter, setScopeFilter] = useState<ScopeFilter>('all');
  const [categoryFilter, setCategoryFilter] = useState<string>('ALL');
  const [search, setSearch] = useState('');
  const [selectedRef, setSelectedRef] = useState<{ scope: 'project' | 'global'; id: string } | null>(
    () => {
      if (project.scripts[0]) return { scope: 'project', id: project.scripts[0].id };
      if (globalScripts[0]) return { scope: 'global', id: globalScripts[0].id };
      return null;
    },
  );
  const [collapsedCats, setCollapsedCats] = useState<Record<string, boolean>>({});
  const [mockNodesText, setMockNodesText] = useState('{}');
  const [preview, setPreview] = useState<PreviewResult | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [running, setRunning] = useState(false);

  const combinedItems = useMemo(() => {
    const pItems = project.scripts.map((script) => ({ scope: 'project' as const, script }));
    const gItems = globalScripts.map((script) => ({ scope: 'global' as const, script }));
    if (scopeFilter === 'project') return pItems;
    if (scopeFilter === 'global') return gItems;
    return [...pItems, ...gItems];
  }, [globalScripts, project.scripts, scopeFilter]);

  const allCategories = useMemo(() => {
    const set = new Set<string>();
    for (const s of [...project.scripts, ...globalScripts]) {
      if (s.category.trim()) set.add(s.category.trim());
    }
    return Array.from(set);
  }, [globalScripts, project.scripts]);

  const grouped = useMemo(() => {
    const q = search.trim().toLowerCase();
    const map = new Map<string, { scope: 'project' | 'global'; script: JsScriptSpec }[]>();
    for (const item of combinedItems) {
      const cat = item.script.category.trim() || '未分类';
      if (categoryFilter !== 'ALL' && cat !== categoryFilter) continue;
      if (
        q &&
        !item.script.name.toLowerCase().includes(q) &&
        !item.script.key.toLowerCase().includes(q) &&
        !cat.toLowerCase().includes(q)
      ) {
        continue;
      }
      const list = map.get(cat) || [];
      list.push(item);
      map.set(cat, list);
    }
    return Array.from(map.entries());
  }, [categoryFilter, combinedItems, search]);

  const selectedEntry = useMemo(() => {
    if (selectedRef) {
      const list = selectedRef.scope === 'project' ? project.scripts : globalScripts;
      const found = list.find((s) => s.id === selectedRef.id);
      if (found) return { scope: selectedRef.scope, script: found };
    }
    return combinedItems[0] || null;
  }, [combinedItems, globalScripts, project.scripts, selectedRef]);

  const createScript = (scope: 'project' | 'global') => {
    const list = scope === 'project' ? project.scripts : globalScripts;
    const baseKey = scope === 'project' ? `proj_fn_${list.length + 1}` : `global_fn_${list.length + 1}`;
    const defaultCat =
      categoryFilter !== 'ALL'
        ? categoryFilter
        : scope === 'project'
          ? '通用工具'
          : '随机数据生成';
    const next = createBlankScript(
      baseKey,
      scope === 'project' ? `项目脚本 ${list.length + 1}` : `全局脚本 ${list.length + 1}`,
      defaultCat,
    );
    if (scope === 'project') {
      onUpdateProjectScripts([...project.scripts, next]);
    } else {
      onUpdateGlobalScripts([...globalScripts, next]);
    }
    setSelectedRef({ scope, id: next.id });
    setPreview(null);
    setPreviewError(null);
  };

  const updateSelected = (patch: Partial<JsScriptSpec>) => {
    if (!selectedEntry) return;
    if (selectedEntry.scope === 'project') {
      onUpdateProjectScripts(
        project.scripts.map((s) => (s.id === selectedEntry.script.id ? { ...s, ...patch } : s)),
      );
    } else {
      onUpdateGlobalScripts(
        globalScripts.map((s) => (s.id === selectedEntry.script.id ? { ...s, ...patch } : s)),
      );
    }
  };

  const switchScope = (targetScope: 'project' | 'global') => {
    if (!selectedEntry || selectedEntry.scope === targetScope) return;
    const moving = selectedEntry.script;
    if (targetScope === 'global') {
      onUpdateProjectScripts(project.scripts.filter((s) => s.id !== moving.id));
      onUpdateGlobalScripts([...globalScripts, moving]);
    } else {
      onUpdateGlobalScripts(globalScripts.filter((s) => s.id !== moving.id));
      onUpdateProjectScripts([...project.scripts, moving]);
    }
    setSelectedRef({ scope: targetScope, id: moving.id });
    onToast(targetScope === 'global' ? '已提升为全局共享脚本' : `已转为「${project.name}」专属脚本`);
  };

  const deleteSelected = () => {
    if (!selectedEntry) return;
    if (selectedEntry.scope === 'project') {
      onUpdateProjectScripts(project.scripts.filter((s) => s.id !== selectedEntry.script.id));
    } else {
      onUpdateGlobalScripts(globalScripts.filter((s) => s.id !== selectedEntry.script.id));
    }
    setSelectedRef(null);
    setPreview(null);
  };

  const runPreview = async () => {
    if (!selectedEntry) return;
    let mockNodes: Record<string, unknown> = {};
    const trimmed = mockNodesText.trim();
    if (trimmed) {
      try {
        mockNodes = JSON.parse(trimmed);
      } catch (err) {
        setPreviewError(`模拟上游节点 JSON 格式错误: ${String(err)}`);
        return;
      }
    }
    setRunning(true);
    setPreviewError(null);
    try {
      const res = await orbitCall<PreviewResult>('js.preview', {
        projectId: project.id,
        code: selectedEntry.script.code,
        mockNodes,
      });
      setPreview(res);
    } catch (err) {
      setPreview(null);
      setPreviewError(String(err));
    } finally {
      setRunning(false);
    }
  };

  const duplicateKeyConflict = selectedEntry
    ? (selectedEntry.scope === 'project' ? project.scripts : globalScripts).some(
        (s) => s.id !== selectedEntry.script.id && s.key === selectedEntry.script.key.trim(),
      )
    : false;

  const resultPaths = useMemo(() => {
    if (!preview || !selectedEntry) return [];
    const paths: string[] = [];
    collectResultPaths(preview.value, '', paths);
    return paths;
  }, [preview, selectedEntry]);

  return (
    <div className="workspace-body">
      <ResizableSidebar
        width={sidebarWidth}
        onWidthChange={onSidebarWidthChange}
        collapsed={sidebarCollapsed}
        onCollapsedChange={onSidebarCollapsedChange}
        collapseLabel="展开 JS 脚本库"
      >
        <div className="sidebar-section-header">
          <span>JS 脚本库 ({combinedItems.length})</span>
          <div style={{ display: 'flex', gap: 4 }}>
            <button type="button" className="btn btn-xs" onClick={() => createScript('project')} title="新建项目级脚本">
              <Plus size={11} /> 项目
            </button>
            <button type="button" className="btn btn-xs" onClick={() => createScript('global')} title="新建全局共享脚本">
              <Globe size={11} /> 全局
            </button>
          </div>
        </div>

        <div style={{ display: 'flex', gap: 4, padding: '0 10px 6px' }}>
          {(
            [
              ['all', '全部'],
              ['project', `项目(${project.scripts.length})`],
              ['global', `全局(${globalScripts.length})`],
            ] as [ScopeFilter, string][]
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              className={`btn btn-xs ${scopeFilter === id ? 'btn-primary' : ''}`}
              style={{ flex: 1, fontSize: 10.5 }}
              onClick={() => setScopeFilter(id)}
            >
              {label}
            </button>
          ))}
        </div>

        <input
          className="sidebar-search"
          value={search}
          placeholder="搜索脚本名 / key / 分类…"
          onChange={(e) => setSearch(e.target.value)}
        />

        {allCategories.length > 0 && (
          <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap', padding: '0 10px 6px' }}>
            <button
              type="button"
              className={`token-chip ${categoryFilter === 'ALL' ? 'active' : ''}`}
              style={categoryFilter === 'ALL' ? { borderColor: 'var(--orbit-accent)', fontWeight: 700 } : undefined}
              onClick={() => setCategoryFilter('ALL')}
            >
              全部分类
            </button>
            {allCategories.map((cat) => (
              <button
                key={cat}
                type="button"
                className="token-chip"
                style={categoryFilter === cat ? { borderColor: 'var(--orbit-accent)', fontWeight: 700 } : undefined}
                onClick={() => setCategoryFilter(cat)}
              >
                {cat}
              </button>
            ))}
          </div>
        )}

        <div className="sidebar-list">
          {grouped.length === 0 ? (
            <div style={{ color: 'var(--orbit-subtext)', fontSize: 11.5, padding: 12, textAlign: 'center' }}>
              暂无匹配的 JS 脚本
            </div>
          ) : (
            grouped.map(([cat, entries]) => {
              const collapsed = Boolean(collapsedCats[cat]);
              return (
                <div key={cat}>
                  <div
                    className="category-header"
                    onClick={() => setCollapsedCats((prev) => ({ ...prev, [cat]: !prev[cat] }))}
                  >
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
                      {collapsed ? <ChevronRight size={12} /> : <ChevronDown size={12} />}
                      {cat}
                    </span>
                    <span style={{ fontSize: 10 }}>{entries.length}</span>
                  </div>
                  {!collapsed &&
                    entries.map(({ scope, script }) => {
                      const active = selectedEntry?.scope === scope && selectedEntry.script.id === script.id;
                      return (
                        <div
                          key={`${scope}-${script.id}`}
                          className={`list-item ${active ? 'active' : ''}`}
                          onClick={() => {
                            setSelectedRef({ scope, id: script.id });
                            setPreview(null);
                            setPreviewError(null);
                          }}
                        >
                          <span className={`scope-badge ${scope}`}>
                            {scope === 'global' ? '全局' : '项目'}
                          </span>
                          <span className="list-item-title">{script.name}</span>
                        </div>
                      );
                    })}
                </div>
              );
            })
          )}
        </div>
      </ResizableSidebar>

      <div className="main-pane">
        {!selectedEntry ? (
          <div className="empty-state">
            <div>选择左侧脚本，或新建全局 / 项目级分类 JS 脚本</div>
            <div style={{ display: 'flex', gap: 8 }}>
              <button type="button" className="btn btn-primary" onClick={() => createScript('project')}>
                <Plus size={13} /> 新建项目脚本
              </button>
              <button type="button" className="btn" onClick={() => createScript('global')}>
                <Globe size={13} /> 新建全局脚本
              </button>
            </div>
          </div>
        ) : (
          <div className="split-panes" style={{ gridTemplateColumns: 'minmax(0, 1.25fr) minmax(0, 0.75fr)' }}>
            <div className="builder-pane" style={{ padding: 12, gap: 10, overflowY: 'auto' }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                <span className={`scope-badge ${selectedEntry.scope}`}>
                  {selectedEntry.scope === 'global' ? '全局共享脚本' : `项目：${project.name}`}
                </span>
                <button
                  type="button"
                  className="token-chip"
                  onClick={() => {
                    const expr = `{{inputs.js.${selectedEntry.script.key}}}`;
                    copyText(expr);
                    onToast(`已复制 ${expr}`);
                  }}
                >
                  <Copy size={10} style={{ marginRight: 4 }} />
                  {`{{inputs.js.${selectedEntry.script.key}}}`}
                </button>
                <div style={{ flex: 1 }} />
                <button
                  type="button"
                  className="btn btn-xs"
                  onClick={() => switchScope(selectedEntry.scope === 'project' ? 'global' : 'project')}
                >
                  {selectedEntry.scope === 'project' ? '提升为全局脚本' : '移入当前项目'}
                </button>
                <button type="button" className="btn btn-ghost btn-xs" onClick={deleteSelected}>
                  <Trash2 size={13} />
                </button>
              </div>

              {duplicateKeyConflict && (
                <div className="pill danger" style={{ borderRadius: 6, padding: '5px 8px' }}>
                  当前作用域下存在重复的脚本 key：{selectedEntry.script.key}，请修改以免引用歧义
                </div>
              )}

              <div style={{ display: 'grid', gridTemplateColumns: 'minmax(0, 1fr) minmax(0, 1fr)', gap: 8 }}>
                <label style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
                  <span className="section-label" style={{ marginBottom: 0 }}>脚本名称</span>
                  <input
                    className="field-input"
                    value={selectedEntry.script.name}
                    onChange={(e) => updateSelected({ name: e.target.value })}
                  />
                </label>
                <label style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
                  <span className="section-label" style={{ marginBottom: 0 }}>引用 Key（英文/数字/下划线）</span>
                  <input
                    className="field-input"
                    style={{ fontFamily: 'var(--orbit-font-mono)' }}
                    value={selectedEntry.script.key}
                    onChange={(e) => updateSelected({ key: e.target.value.replace(/\s+/g, '_') })}
                  />
                </label>
              </div>

              <div style={{ display: 'grid', gridTemplateColumns: 'minmax(0, 1fr) minmax(0, 1fr)', gap: 8 }}>
                <label style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
                  <span className="section-label" style={{ marginBottom: 0 }}>脚本分类</span>
                  <input
                    className="field-input"
                    list="js-categories-datalist"
                    value={selectedEntry.script.category}
                    placeholder="如 加解密与签名"
                    onChange={(e) => updateSelected({ category: e.target.value })}
                  />
                  <datalist id="js-categories-datalist">
                    {Array.from(new Set([...PRESET_CATEGORIES, ...allCategories])).map((cat) => (
                      <option key={cat} value={cat} />
                    ))}
                  </datalist>
                </label>
                <label style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
                  <span className="section-label" style={{ marginBottom: 0 }}>缓存策略</span>
                  <select
                    className="field-select"
                    value={selectedEntry.script.cachePolicy}
                    onChange={(e) =>
                      updateSelected({ cachePolicy: e.target.value as 'per_run' | 'per_request' })
                    }
                  >
                    <option value="per_run">同次编排复用（适合生成 chainName / nodeId）</option>
                    <option value="per_request">每次请求重算（适合签名 / 时间戳 / 加密密码）</option>
                  </select>
                </label>
              </div>

              <input
                className="field-input"
                value={selectedEntry.script.description}
                placeholder="脚本用途说明（可选）"
                onChange={(e) => updateSelected({ description: e.target.value })}
              />

              <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap', alignItems: 'center' }}>
                <span style={{ fontSize: 10.5, color: 'var(--orbit-subtext)' }}>快捷插入:</span>
                {SNIPPETS.map((sn) => (
                  <button
                    key={sn.label}
                    type="button"
                    className="token-chip"
                    onClick={() =>
                      updateSelected({
                        code: `${selectedEntry.script.code}${selectedEntry.script.code.endsWith('\n') ? '' : '\n'}${sn.code}`,
                      })
                    }
                  >
                    {sn.label}
                  </button>
                ))}
              </div>

              <textarea
                className="code-editor"
                style={{ flex: 1, minHeight: 260, fontSize: 12.5 }}
                value={selectedEntry.script.code}
                spellCheck={false}
                onChange={(e) => updateSelected({ code: e.target.value })}
              />
            </div>

            <div className="response-pane">
              <div className="response-header">
                <div style={{ display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: 6, minWidth: 0 }}>
                  <span style={{ fontWeight: 600, whiteSpace: 'nowrap' }}>沙箱试运行</span>
                  {preview && <span className="pill success">{preview.durationMs} ms</span>}
                </div>
                <button
                  type="button"
                  className="btn btn-primary btn-xs"
                  disabled={running}
                  onClick={runPreview}
                >
                  <Play size={11} /> {running ? '执行中…' : '试运行'}
                </button>
              </div>
              <div className="pane-scroll" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
                <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <span className="section-label" style={{ marginBottom: 0 }}>
                    模拟上游节点 JSON（可选，缺省自动合并最近一次编排运行输出）
                  </span>
                  <textarea
                    className="code-editor"
                    style={{ minHeight: 84, fontSize: 11.5 }}
                    value={mockNodesText}
                    onChange={(e) => setMockNodesText(e.target.value)}
                    placeholder='{ "step_1": { "data": { "token": "example-token" } } }'
                  />
                </label>

                {previewError && (
                  <div className="pill danger" style={{ borderRadius: 6, padding: '6px 9px', wordBreak: 'break-word' }}>
                    {previewError}
                  </div>
                )}

                {preview ? (
                  <>
                    <div>
                      <div className="section-label"><span>返回值</span></div>
                      <pre className="code-pre" style={{ maxHeight: 240 }}>
                        {JSON.stringify(preview.value, null, 2)}
                      </pre>
                    </div>
                    {resultPaths.length > 0 && (
                      <div>
                        <div className="section-label"><span>点击复制字段引用</span></div>
                        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
                          {resultPaths.map((p) => {
                            const expr = `{{inputs.js.${selectedEntry.script.key}.${p}}}`;
                            return (
                              <button
                                key={p}
                                type="button"
                                className="token-chip"
                                onClick={() => {
                                  copyText(expr);
                                  onToast(`已复制 ${expr}`);
                                }}
                              >
                                {expr}
                              </button>
                            );
                          })}
                        </div>
                      </div>
                    )}
                    {preview.logs.length > 0 && (
                      <div>
                        <div className="section-label"><span>Console 日志</span></div>
                        <pre className="code-pre" style={{ maxHeight: 140 }}>
                          {preview.logs.join('\n')}
                        </pre>
                      </div>
                    )}
                  </>
                ) : (
                  <div style={{ color: 'var(--orbit-subtext)', fontSize: 11.5 }}>
                    点击右上角「试运行」，可在隔离的原生 JS 沙箱中读取当前项目激活环境变量并预览返回 JSON。
                  </div>
                )}
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
