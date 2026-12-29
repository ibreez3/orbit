import { useState } from 'react';
import { Copy, FolderKanban, Plus, Trash2, X } from 'lucide-react';
import { createBlankProject, uid, type TestProject } from '../types';

interface Props {
  projects: TestProject[];
  activeProjectId: string | null;
  onChange: (projects: TestProject[], activeProjectId: string) => void;
  onClose: () => void;
  onToast: (msg: string) => void;
}

export function ProjectModal({
  projects,
  activeProjectId,
  onChange,
  onClose,
  onToast,
}: Props) {
  const [selectedId, setSelectedId] = useState<string>(
    activeProjectId || projects[0]?.id || '',
  );
  const [newName, setNewName] = useState('');
  const [newBaseUrl, setNewBaseUrl] = useState('');

  const selected = projects.find((p) => p.id === selectedId) || projects[0];

  const handleCreate = () => {
    const name = newName.trim();
    if (!name) {
      onToast('请输入项目名称');
      return;
    }
    const rawUrl = newBaseUrl.trim().replace(/\/+$/, '');
    const normalizedUrl = rawUrl
      ? /^https?:\/\//i.test(rawUrl)
        ? rawUrl
        : `http://${rawUrl}`
      : '';
    const next = createBlankProject(name, normalizedUrl);
    onChange([...projects, next], next.id);
    setSelectedId(next.id);
    setNewName('');
    setNewBaseUrl('');
    onToast(`已创建并切换到项目「${name}」`);
  };

  const handleDuplicate = () => {
    if (!selected) return;
    const copy: TestProject = JSON.parse(JSON.stringify(selected));
    copy.id = uid('proj');
    copy.name = `${selected.name} (副本)`;
    onChange([...projects, copy], copy.id);
    setSelectedId(copy.id);
    onToast(`已复制项目「${copy.name}」`);
  };

  const handleDelete = (id: string) => {
    if (projects.length <= 1) return;
    const target = projects.find((p) => p.id === id);
    const updated = projects.filter((p) => p.id !== id);
    const nextActive = activeProjectId === id ? updated[0].id : activeProjectId || updated[0].id;
    onChange(updated, nextActive);
    if (selectedId === id) setSelectedId(updated[0].id);
    if (target) onToast(`已删除项目「${target.name}」`);
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
            <FolderKanban size={15} /> 项目管理（严格隔离接口 / 环境 / 编排 / 项目脚本）
          </span>
          <button type="button" className="btn btn-ghost btn-xs" onClick={onClose}>
            <X size={15} />
          </button>
        </div>

        <div className="modal-body" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
          <div
            style={{
              display: 'flex',
              gap: 8,
              alignItems: 'center',
              padding: 10,
              borderRadius: 8,
              background: 'var(--orbit-card)',
              border: '1px solid var(--orbit-border)',
            }}
          >
            <input
              className="field-input"
              style={{ width: 170 }}
              value={newName}
              placeholder="新项目名称，如 订单中心"
              onChange={(e) => setNewName(e.target.value)}
            />
            <input
              className="field-input"
              style={{ flex: 1, fontFamily: 'var(--orbit-font-mono)' }}
              value={newBaseUrl}
              placeholder="可选初始 baseUrl，如 http://127.0.0.1:8080"
              onKeyDown={(e) => {
                if (e.key === 'Enter') handleCreate();
              }}
              onChange={(e) => setNewBaseUrl(e.target.value)}
            />
            <button type="button" className="btn btn-primary btn-xs" onClick={handleCreate}>
              <Plus size={12} /> 新建并切换
            </button>
          </div>

          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            {projects.map((p) => (
              <button
                key={p.id}
                type="button"
                className={`btn btn-xs ${p.id === selected?.id ? 'btn-primary' : ''}`}
                onClick={() => setSelectedId(p.id)}
              >
                {p.name}
                <span style={{ opacity: 0.72, fontSize: 10 }}>
                  {p.requests.length} API · {p.flows.length} 编排
                </span>
              </button>
            ))}
          </div>

          {selected && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 10, paddingTop: 4 }}>
              <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
                <input
                  className="field-input"
                  style={{ flex: 1, fontWeight: 600 }}
                  value={selected.name}
                  onChange={(e) =>
                    onChange(
                      projects.map((p) =>
                        p.id === selected.id ? { ...p, name: e.target.value } : p,
                      ),
                      activeProjectId || projects[0].id,
                    )
                  }
                />
                <button
                  type="button"
                  className="btn btn-xs"
                  onClick={() => onChange(projects, selected.id)}
                >
                  {activeProjectId === selected.id ? '当前项目' : '切换至此项目'}
                </button>
                <button type="button" className="btn btn-xs" onClick={handleDuplicate}>
                  <Copy size={12} /> 复制
                </button>
                <button
                  type="button"
                  className="btn btn-ghost btn-xs"
                  disabled={projects.length <= 1}
                  onClick={() => handleDelete(selected.id)}
                  title="至少保留一个项目"
                >
                  <Trash2 size={13} />
                </button>
              </div>
              <textarea
                className="code-editor"
                style={{ minHeight: 72, fontFamily: 'inherit' }}
                value={selected.description}
                placeholder="项目说明（可选）"
                onChange={(e) =>
                  onChange(
                    projects.map((p) =>
                      p.id === selected.id ? { ...p, description: e.target.value } : p,
                    ),
                    activeProjectId || projects[0].id,
                  )
                }
              />
              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', color: 'var(--orbit-subtext)', fontSize: 11.5 }}>
                <span className="pill">环境 {selected.environments.length}</span>
                <span className="pill">API 请求 {selected.requests.length}</span>
                <span className="pill">项目脚本 {selected.scripts.length}</span>
                <span className="pill">功能编排 {selected.flows.length}</span>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
