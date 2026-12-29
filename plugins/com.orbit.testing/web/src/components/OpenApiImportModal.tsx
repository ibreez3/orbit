import { useState } from 'react';
import {
  AlertCircle,
  CheckCircle2,
  FileCode2,
  Globe,
  RefreshCw,
  Upload,
  X,
} from 'lucide-react';
import { orbitCall } from '../bridge';
import type {
  ImportSummary,
  OrbitServer,
  TestProject,
  WorkspaceState,
} from '../types';

type SourceTab = 'url' | 'file' | 'paste';
type MergeMode = 'incremental' | 'append';

interface Props {
  project: TestProject;
  servers: OrbitServer[];
  onImported: (workspace: WorkspaceState, summary: ImportSummary) => void;
  onClose: () => void;
  onToast: (msg: string) => void;
}

export function OpenApiImportModal({
  project,
  servers,
  onImported,
  onClose,
  onToast,
}: Props) {
  const [sourceTab, setSourceTab] = useState<SourceTab>('url');
  const [url, setUrl] = useState<string>(project.openapiSource?.url || '');
  const [egressServerId, setEgressServerId] = useState<string>(
    project.openapiSource?.egressServerId || '',
  );
  const [saveSourceUrl, setSaveSourceUrl] = useState<boolean>(true);
  const [fileName, setFileName] = useState<string>('');
  const [fileContent, setFileContent] = useState<string>('');
  const [pasteContent, setPasteContent] = useState<string>('');
  const [mode, setMode] = useState<MergeMode>(
    project.openapiSource?.mergeMode || 'incremental',
  );
  const [updateBaseUrl, setUpdateBaseUrl] = useState<boolean>(true);
  const [submitting, setSubmitting] = useState<boolean>(false);
  const [errorText, setErrorText] = useState<string>('');
  const [summary, setSummary] = useState<ImportSummary | null>(null);

  const handleFileChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    setErrorText('');
    setSummary(null);
    const reader = new FileReader();
    reader.onload = () => {
      setFileName(file.name);
      setFileContent(typeof reader.result === 'string' ? reader.result : '');
    };
    reader.onerror = () => {
      setFileName('');
      setFileContent('');
      setErrorText('读取文件失败，请确认文件编码为 UTF-8 文本格式');
    };
    reader.readAsText(file);
  };

  const canSubmit = (() => {
    if (submitting) return false;
    if (sourceTab === 'url') return url.trim().length > 0;
    if (sourceTab === 'file') return fileContent.trim().length > 0;
    return pasteContent.trim().length > 0;
  })();

  const handleImport = async () => {
    setErrorText('');
    setSummary(null);

    const payloadUrl = sourceTab === 'url' ? url.trim() : '';
    const payloadContent =
      sourceTab === 'file'
        ? fileContent
        : sourceTab === 'paste'
          ? pasteContent
          : '';

    if (sourceTab === 'url' && !payloadUrl) {
      setErrorText('请输入 OpenAPI / Swagger 文档 URL');
      return;
    }
    if (sourceTab === 'file' && !payloadContent.trim()) {
      setErrorText('请先选择有效的 .json / .yaml / .yml 文件');
      return;
    }
    if (sourceTab === 'paste' && !payloadContent.trim()) {
      setErrorText('请先粘贴 OpenAPI / Swagger 或接口定义内容');
      return;
    }

    setSubmitting(true);
    try {
      const res = await orbitCall<{
        workspace: WorkspaceState;
        summary: ImportSummary;
      }>('api.importSpec', {
        projectId: project.id,
        content: payloadContent,
        url: payloadUrl,
        egressServerId: sourceTab === 'url' ? egressServerId || null : null,
        mode,
        updateBaseUrl,
        saveSourceUrl: sourceTab === 'url' ? saveSourceUrl : false,
      });
      setSummary(res.summary);
      onImported(res.workspace, res.summary);
      onToast(
        `导入成功：新增 ${res.summary.added}，更新 ${res.summary.updated}，未变化 ${res.summary.unchanged}`,
      );
    } catch (err) {
      setErrorText(String(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(720px, 94vw)', maxHeight: '88vh' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
            <FileCode2 size={15} color="var(--orbit-accent)" />
            <span>导入 / 同步 OpenAPI · Swagger 规范</span>
          </div>
          <button type="button" className="btn btn-ghost btn-xs" onClick={onClose}>
            <X size={15} />
          </button>
        </div>

        <div
          className="modal-body"
          style={{ display: 'flex', flexDirection: 'column', gap: 14 }}
        >
          <div className="segmented" style={{ alignSelf: 'flex-start', flexWrap: 'wrap' }}>
            <button
              type="button"
              className={`seg-btn ${sourceTab === 'url' ? 'active' : ''}`}
              onClick={() => {
                setSourceTab('url');
                setErrorText('');
              }}
            >
              <Globe size={12} /> 在线 URL
            </button>
            <button
              type="button"
              className={`seg-btn ${sourceTab === 'file' ? 'active' : ''}`}
              onClick={() => {
                setSourceTab('file');
                setErrorText('');
              }}
            >
              <Upload size={12} /> 上传文件 (.json/.yaml/.yml)
            </button>
            <button
              type="button"
              className={`seg-btn ${sourceTab === 'paste' ? 'active' : ''}`}
              onClick={() => {
                setSourceTab('paste');
                setErrorText('');
              }}
            >
              <FileCode2 size={12} /> 粘贴内容
            </button>
          </div>

          {sourceTab === 'url' && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                <div className="section-label" style={{ marginBottom: 0 }}>
                  <span>规范文档地址（JSON / YAML）</span>
                  {project.openapiSource?.lastSyncedAt && (
                    <span style={{ fontWeight: 400 }}>
                      上次同步：{project.openapiSource.lastSyncedAt}
                    </span>
                  )}
                </div>
                <input
                  className="field-input"
                  style={{ width: '100%', fontFamily: 'var(--orbit-font-mono)' }}
                  value={url}
                  placeholder="https://api.example.com/v3/api-docs"
                  onChange={(e) => setUrl(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' && canSubmit) handleImport();
                  }}
                />
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                <div className="section-label" style={{ marginBottom: 0 }}>
                  <span>网络出口（可选借道 SSH 服务器拉取内网文档）</span>
                </div>
                <select
                  className="field-select"
                  value={egressServerId}
                  onChange={(e) => setEgressServerId(e.target.value)}
                >
                  <option value="">本机直连</option>
                  {servers.map((srv) => (
                    <option key={srv.id} value={srv.id}>
                      SSH 隧道：{srv.name} ({srv.host})
                    </option>
                  ))}
                </select>
              </div>

              <label
                style={{
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: 7,
                  cursor: 'pointer',
                  fontSize: 12,
                }}
              >
                <input
                  type="checkbox"
                  checked={saveSourceUrl}
                  onChange={(e) => setSaveSourceUrl(e.target.checked)}
                />
                <span>保存 URL 供一键增量同步</span>
              </label>
            </div>
          )}

          {sourceTab === 'file' && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div
                style={{
                  padding: 16,
                  borderRadius: 8,
                  border: '1px dashed var(--orbit-border-strong)',
                  background: 'var(--orbit-card)',
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 10,
                  alignItems: 'flex-start',
                }}
              >
                <input
                  type="file"
                  accept=".json,.yaml,.yml,.txt"
                  onChange={handleFileChange}
                />
                {fileName ? (
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                    <span className="pill accent">{fileName}</span>
                    <span style={{ fontSize: 11.5, color: 'var(--orbit-subtext)' }}>
                      已读取 {fileContent.length} 字符
                    </span>
                  </div>
                ) : (
                  <div style={{ fontSize: 11.5, color: 'var(--orbit-subtext)' }}>
                    支持 OpenAPI 3.x、Swagger 2.0 等 JSON / YAML / TXT 文本文件。
                  </div>
                )}
              </div>
            </div>
          )}

          {sourceTab === 'paste' && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              <div className="section-label" style={{ marginBottom: 0 }}>
                <span>直接粘贴 OpenAPI / Swagger JSON 或 YAML 内容</span>
              </div>
              <textarea
                className="code-editor"
                style={{ minHeight: 220 }}
                value={pasteContent}
                placeholder={'{\n  "openapi": "3.0.3",\n  "info": { "title": "示例服务", "version": "1.0.0" },\n  "paths": {}\n}'}
                onChange={(e) => setPasteContent(e.target.value)}
              />
            </div>
          )}

          <div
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
            <div className="section-label" style={{ marginBottom: 0 }}>
              <span>合并策略</span>
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 7 }}>
              <label style={{ display: 'inline-flex', alignItems: 'center', gap: 7, cursor: 'pointer' }}>
                <input
                  type="radio"
                  name="openapi-merge-mode"
                  checked={mode === 'incremental'}
                  onChange={() => setMode('incremental')}
                />
                <span>增量同步（保留已有断言/变量提取/编排引用）</span>
              </label>
              <label style={{ display: 'inline-flex', alignItems: 'center', gap: 7, cursor: 'pointer' }}>
                <input
                  type="radio"
                  name="openapi-merge-mode"
                  checked={mode === 'append'}
                  onChange={() => setMode('append')}
                />
                <span>追加导入</span>
              </label>
            </div>
            <label
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 7,
                cursor: 'pointer',
                paddingTop: 6,
                borderTop: '1px solid var(--orbit-border)',
              }}
            >
              <input
                type="checkbox"
                checked={updateBaseUrl}
                onChange={(e) => setUpdateBaseUrl(e.target.checked)}
              />
              <span>同步更新当前环境 baseUrl</span>
            </label>
          </div>

          {errorText && (
            <div
              className="pill danger"
              style={{
                borderRadius: 8,
                padding: '8px 12px',
                justifyContent: 'flex-start',
                alignItems: 'flex-start',
              }}
            >
              <AlertCircle size={14} style={{ flexShrink: 0, marginTop: 1 }} />
              <span style={{ wordBreak: 'break-word' }}>{errorText}</span>
            </div>
          )}

          {summary && (
            <div
              className="pill success"
              style={{
                borderRadius: 8,
                padding: '10px 12px',
                display: 'flex',
                flexDirection: 'column',
                alignItems: 'stretch',
                gap: 8,
              }}
            >
              <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontWeight: 600 }}>
                <CheckCircle2 size={14} />
                <span>导入完成（解析共 {summary.totalParsed} 个接口）</span>
              </div>
              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                <span className="pill">格式：{summary.detectedFormat || '-'}</span>
                <span className="pill">标题：{summary.title || '-'}</span>
                <span className="pill success">新增：{summary.added}</span>
                <span className="pill accent">更新：{summary.updated}</span>
                <span className="pill">未变化：{summary.unchanged}</span>
                <span className="pill">新目录：{summary.foldersAdded}</span>
                {summary.baseUrl && (
                  <span className="pill" style={{ fontFamily: 'var(--orbit-font-mono)' }}>
                    baseUrl：{summary.baseUrl}
                  </span>
                )}
              </div>
            </div>
          )}
        </div>

        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'flex-end',
            gap: 8,
            padding: '10px 16px',
            borderTop: '1px solid var(--orbit-border)',
            background: 'var(--orbit-surface)',
            flexShrink: 0,
          }}
        >
          <button type="button" className="btn btn-xs" onClick={onClose}>
            {summary ? '完成' : '取消'}
          </button>
          <button
            type="button"
            className="btn btn-primary btn-xs"
            disabled={!canSubmit}
            onClick={handleImport}
          >
            <RefreshCw size={12} />
            {submitting ? '导入中…' : mode === 'incremental' ? '开始增量同步' : '开始追加导入'}
          </button>
        </div>
      </div>
    </div>
  );
}
