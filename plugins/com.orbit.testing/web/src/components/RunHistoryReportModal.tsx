import { useEffect, useMemo, useState } from 'react';
import {
  AlertCircle,
  Clock,
  Copy,
  Download,
  Eye,
  EyeOff,
  FileText,
  History,
  Play,
  RefreshCw,
  Trash2,
  X,
} from 'lucide-react';
import { copyText, orbitCall } from '../bridge';
import type {
  FlowRunHistoryMeta,
  FlowRunSnapshot,
  FunctionalFlow,
  TestProject,
} from '../types';

function statusPillClass(status: string): string {
  if (status === 'passed') return 'success';
  if (status === 'failed') return 'danger';
  if (status === 'running') return 'warning';
  return '';
}

function statusLabel(status: string): string {
  if (status === 'passed') return '通过';
  if (status === 'failed') return '失败';
  if (status === 'running') return '运行中';
  if (status === 'cancelled') return '已取消';
  return status || '未知';
}

function triggerLabel(trigger: string): string {
  if (trigger === 'manual') return '手动';
  if (trigger === 'schedule') return '定时';
  if (trigger === 'cli') return 'CLI';
  if (trigger === 'dataset') return 'Dataset';
  if (trigger === 'subflow') return '主流程触发';
  return trigger || 'manual';
}

function extractSavedPath(res: {
  path?: string;
  filePath?: string;
  savedPath?: string;
}): string {
  return res.path || res.savedPath || res.filePath || '';
}

function extractSnapshot(
  res: FlowRunSnapshot | { run?: FlowRunSnapshot; snapshot?: FlowRunSnapshot },
): FlowRunSnapshot {
  if ('run' in res && res.run) return res.run;
  if ('snapshot' in res && res.snapshot) return res.snapshot;
  return res as FlowRunSnapshot;
}

export function RunHistoryReportModal(props: {
  project: TestProject;
  flow: FunctionalFlow;
  currentRun?: FlowRunSnapshot | null;
  onLoadRun: (snap: FlowRunSnapshot) => void;
  onClose: () => void;
  onToast: (msg: string) => void;
}) {
  const { project, flow, currentRun, onLoadRun, onClose, onToast } = props;
  const [history, setHistory] = useState<FlowRunHistoryMeta[]>([]);
  const [loading, setLoading] = useState<boolean>(true);
  const [errorText, setErrorText] = useState<string>('');
  const [selectedRunId, setSelectedRunId] = useState<string>(
    currentRun?.runId ?? '',
  );
  const [busyRunId, setBusyRunId] = useState<string>('');
  const [reportBusy, setReportBusy] = useState<string>('');
  const [showPreview, setShowPreview] = useState<boolean>(false);
  const [previewMap, setPreviewMap] = useState<Record<string, string>>({});

  const sortedHistory = useMemo(
    () =>
      [...history].sort((a, b) =>
        (b.startedAt || '').localeCompare(a.startedAt || ''),
      ),
    [history],
  );

  const loadHistory = async () => {
    setLoading(true);
    setErrorText('');
    try {
      const res = await orbitCall<{ history: FlowRunHistoryMeta[] }>(
        'flow.listHistory',
        { flowId: flow.id },
      );
      const list = Array.isArray(res.history) ? res.history : [];
      setHistory(list);
      setSelectedRunId((prev) => {
        if (prev && (prev === currentRun?.runId || list.some((r) => r.runId === prev))) {
          return prev;
        }
        if (currentRun?.runId) return currentRun.runId;
        const newest = [...list].sort((a, b) =>
          (b.startedAt || '').localeCompare(a.startedAt || ''),
        )[0];
        return newest?.runId ?? '';
      });
    } catch (err) {
      setErrorText(String(err));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void loadHistory();
  }, [flow.id]);

  const activeRunId =
    selectedRunId || currentRun?.runId || sortedHistory[0]?.runId || '';
  const activeRunMeta = sortedHistory.find((r) => r.runId === activeRunId) || null;
  const previewText = activeRunId ? previewMap[activeRunId] : undefined;

  const handleLoadRun = async (runId: string) => {
    setBusyRunId(runId);
    setErrorText('');
    try {
      const res = await orbitCall<
        FlowRunSnapshot | { run?: FlowRunSnapshot; snapshot?: FlowRunSnapshot }
      >('flow.getHistoryRun', { flowId: flow.id, runId });
      onLoadRun(extractSnapshot(res));
      onToast(`已加载历史运行 ${runId} 到画布`);
      onClose();
    } catch (err) {
      setErrorText(String(err));
    } finally {
      setBusyRunId('');
    }
  };

  const handleDeleteRun = async (runId: string) => {
    setBusyRunId(runId);
    setErrorText('');
    try {
      await orbitCall('flow.deleteHistoryRun', { flowId: flow.id, runId });
      const next = history.filter((item) => item.runId !== runId);
      setHistory(next);
      setPreviewMap((prev) => {
        const copy = { ...prev };
        delete copy[runId];
        return copy;
      });
      if (selectedRunId === runId) {
        const newest = [...next].sort((a, b) =>
          (b.startedAt || '').localeCompare(a.startedAt || ''),
        )[0];
        setSelectedRunId(currentRun?.runId === runId ? newest?.runId ?? '' : currentRun?.runId ?? newest?.runId ?? '');
      }
      onToast('已删除历史运行记录');
    } catch (err) {
      setErrorText(String(err));
    } finally {
      setBusyRunId('');
    }
  };

  const fetchMarkdownDryRun = async (runId: string): Promise<string> => {
    const res = await orbitCall<{ content?: string }>('flow.exportReport', {
      projectId: project.id,
      flowId: flow.id,
      runId,
      format: 'md',
      dryRun: true,
    });
    const content = res.content ?? '';
    setPreviewMap((prev) => ({ ...prev, [runId]: content }));
    return content;
  };

  const handleExport = async (format: 'html' | 'md') => {
    if (!activeRunId) return;
    setReportBusy(format);
    setErrorText('');
    try {
      const res = await orbitCall<{
        path?: string;
        filePath?: string;
        savedPath?: string;
      }>('flow.exportReport', {
        projectId: project.id,
        flowId: flow.id,
        runId: activeRunId,
        format,
      });
      const saved = extractSavedPath(res);
      const label = format === 'html' ? 'HTML' : 'Markdown';
      onToast(saved ? `已导出 ${label} 报告：${saved}` : `已导出 ${label} 报告`);
    } catch (err) {
      setErrorText(String(err));
    } finally {
      setReportBusy('');
    }
  };

  const handleCopyMarkdown = async () => {
    if (!activeRunId) return;
    setReportBusy('copy');
    setErrorText('');
    try {
      const content = await fetchMarkdownDryRun(activeRunId);
      await copyText(content);
      onToast('已复制 Markdown 报告');
    } catch (err) {
      setErrorText(String(err));
    } finally {
      setReportBusy('');
    }
  };

  const handleTogglePreview = async () => {
    if (!activeRunId) return;
    const nextOpen = !showPreview;
    setShowPreview(nextOpen);
    if (nextOpen && previewMap[activeRunId] === undefined) {
      setReportBusy('preview');
      setErrorText('');
      try {
        await fetchMarkdownDryRun(activeRunId);
      } catch (err) {
        setErrorText(String(err));
      } finally {
        setReportBusy('');
      }
    }
  };

  useEffect(() => {
    if (!showPreview || !activeRunId || previewMap[activeRunId] !== undefined) {
      return;
    }
    setReportBusy('preview');
    setErrorText('');
    void fetchMarkdownDryRun(activeRunId)
      .catch((err) => {
        setErrorText(String(err));
      })
      .finally(() => {
        setReportBusy('');
      });
  }, [activeRunId, showPreview]);

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(860px, 95vw)', height: 'min(660px, 88vh)', maxHeight: '88vh' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
            <History size={15} color="var(--orbit-accent)" />
            <span>运行历史与报告 · {flow.name}</span>
          </div>
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
            <button
              type="button"
              className="btn btn-xs"
              disabled={loading}
              onClick={() => void loadHistory()}
            >
              <RefreshCw size={12} /> 刷新
            </button>
            <button type="button" className="btn btn-ghost btn-xs" onClick={onClose}>
              <X size={15} />
            </button>
          </div>
        </div>

        <div
          className="modal-body"
          style={{ display: 'flex', flexDirection: 'column', gap: 12 }}
        >
          <div
            style={{
              padding: 10,
              borderRadius: 8,
              border: '1px solid var(--orbit-border)',
              background: 'var(--orbit-surface)',
              display: 'flex',
              flexDirection: 'column',
              gap: 8,
            }}
          >
            <div className="section-label" style={{ marginBottom: 0 }}>
              <span>
                当前报告目标：
                {activeRunId ? (
                  <code style={{ marginLeft: 6, fontFamily: 'var(--orbit-font-mono)' }}>
                    {activeRunId}
                  </code>
                ) : (
                  '未选择运行记录'
                )}
              </span>
              {activeRunMeta && (
                <span style={{ fontWeight: 400 }}>
                  {triggerLabel(activeRunMeta.trigger)} · {activeRunMeta.envName || '默认环境'}
                </span>
              )}
            </div>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
              <button
                type="button"
                className="btn btn-primary btn-xs"
                disabled={!activeRunId || Boolean(reportBusy)}
                onClick={() => void handleExport('html')}
              >
                <Download size={12} />
                {reportBusy === 'html' ? '导出中…' : '导出 HTML 报告'}
              </button>
              <button
                type="button"
                className="btn btn-xs"
                disabled={!activeRunId || Boolean(reportBusy)}
                onClick={() => void handleExport('md')}
              >
                <FileText size={12} />
                {reportBusy === 'md' ? '导出中…' : '导出 Markdown'}
              </button>
              <button
                type="button"
                className="btn btn-xs"
                disabled={!activeRunId || Boolean(reportBusy)}
                onClick={() => void handleCopyMarkdown()}
              >
                <Copy size={12} />
                {reportBusy === 'copy' ? '复制中…' : '复制 Markdown'}
              </button>
              <button
                type="button"
                className="btn btn-xs"
                disabled={!activeRunId}
                onClick={() => void handleTogglePreview()}
              >
                {showPreview ? <EyeOff size={12} /> : <Eye size={12} />}
                {showPreview ? '收起预览' : '预览 Markdown'}
              </button>
            </div>
            {showPreview && (
              <pre className="code-pre" style={{ maxHeight: 210 }}>
                {reportBusy === 'preview' && previewText === undefined
                  ? '正在生成 Markdown 预览…'
                  : previewText || '暂无报告内容'}
              </pre>
            )}
          </div>

          {errorText && (
            <div
              className="pill danger"
              style={{ borderRadius: 8, padding: '8px 12px', justifyContent: 'flex-start' }}
            >
              <AlertCircle size={14} style={{ flexShrink: 0 }} />
              <span style={{ wordBreak: 'break-word' }}>{errorText}</span>
            </div>
          )}

          <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
            <div className="section-label" style={{ marginBottom: 0 }}>
              <span>历史运行记录（最新在前，共 {sortedHistory.length} 条）</span>
            </div>
            {loading ? (
              <div className="empty-state" style={{ padding: 28 }}>
                <span>正在加载运行历史…</span>
              </div>
            ) : sortedHistory.length === 0 ? (
              <div className="empty-state" style={{ padding: 28 }}>
                <Clock size={24} color="var(--orbit-subtext)" />
                <span>暂无历史运行记录</span>
              </div>
            ) : (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                {sortedHistory.map((item) => {
                  const isSelected = activeRunId === item.runId;
                  const isBusy = busyRunId === item.runId;
                  return (
                    <div
                      key={item.runId}
                      className={`list-item ${isSelected ? 'active' : ''}`}
                      style={{
                        padding: '8px 10px',
                        borderColor: isSelected
                          ? 'color-mix(in srgb, var(--orbit-accent) 45%, transparent)'
                          : 'var(--orbit-border)',
                        background: isSelected ? undefined : 'var(--orbit-card)',
                        flexWrap: 'wrap',
                        gap: 8,
                      }}
                      onClick={() => setSelectedRunId(item.runId)}
                    >
                      <span className={`pill ${statusPillClass(item.status)}`}>
                        {statusLabel(item.status)}
                      </span>
                      <span className="pill accent">{triggerLabel(item.trigger)}</span>
                      <span
                        className="pill"
                        style={{ maxWidth: 160, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}
                      >
                        {item.envName || '默认环境'}
                      </span>
                      <span style={{ fontFamily: 'var(--orbit-font-mono)', fontSize: 11, color: 'var(--orbit-subtext)' }}>
                        {item.durationMs} ms
                      </span>
                      <span className="pill success">通过 {item.passedCount}</span>
                      <span className={`pill ${item.failedCount > 0 ? 'danger' : ''}`}>
                        失败 {item.failedCount}
                      </span>
                      {item.iterationCount > 0 && (
                        <span className="pill warning">迭代 {item.iterationCount}</span>
                      )}
                      <span
                        style={{
                          marginLeft: 'auto',
                          fontSize: 11,
                          color: 'var(--orbit-subtext)',
                          fontFamily: 'var(--orbit-font-mono)',
                        }}
                      >
                        {item.startedAt}
                      </span>
                      <div
                        style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}
                        onClick={(e) => e.stopPropagation()}
                      >
                        <button
                          type="button"
                          className="btn btn-xs"
                          disabled={isBusy}
                          onClick={() => void handleLoadRun(item.runId)}
                        >
                          <Play size={11} /> 在画布查看
                        </button>
                        <button
                          type="button"
                          className="btn btn-danger btn-xs"
                          disabled={isBusy}
                          onClick={() => void handleDeleteRun(item.runId)}
                        >
                          <Trash2 size={11} /> 删除
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
