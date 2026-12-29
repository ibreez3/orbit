import { useState } from 'react';
import { AlertTriangle, Check, Copy } from 'lucide-react';
import { copyText } from '../bridge';
import type { SentRequestSnapshot } from '../types';

interface Props {
  snapshot: SentRequestSnapshot;
  compact?: boolean;
  onToast?: (msg: string) => void;
}

export function SentRequestPanel({ snapshot, compact = false, onToast }: Props) {
  const [view, setView] = useState<'curl' | 'detail'>('curl');
  const [redacted, setRedacted] = useState(true);
  const [copied, setCopied] = useState(false);

  const curlText = redacted ? snapshot.curlRedacted || snapshot.curl : snapshot.curl || snapshot.curlRedacted;

  const formattedBody = (() => {
    if (!snapshot.bodyText) return '';
    if (snapshot.bodyMode === 'json') {
      try {
        return JSON.stringify(JSON.parse(snapshot.bodyText), null, 2);
      } catch {
        return snapshot.bodyText;
      }
    }
    return snapshot.bodyText;
  })();

  const handleCopy = () => {
    copyText(curlText);
    setCopied(true);
    onToast?.(redacted ? '已复制脱敏 cURL 命令' : '已复制完整 cURL 命令（含密钥）');
    window.setTimeout(() => setCopied(false), 1400);
  };

  return (
    <div className={`sent-req-panel ${compact ? 'compact' : ''}`}>
      {snapshot.unreplacedVars && snapshot.unreplacedVars.length > 0 && (
        <div className="unreplaced-warning-banner">
          <AlertTriangle size={13} style={{ flexShrink: 0, marginTop: 1 }} />
          <div style={{ minWidth: 0 }}>
            <div style={{ fontWeight: 600 }}>检测到未解析变量（请检查变量路径或上游输出）：</div>
            <div className="unreplaced-var-list">
              {snapshot.unreplacedVars.map((tok) => (
                <code key={tok}>{tok}</code>
              ))}
            </div>
          </div>
        </div>
      )}

      <div className="sent-req-toolbar">
        <div className="segmented" style={{ padding: 1 }}>
          <button
            type="button"
            className={`seg-btn ${view === 'curl' ? 'active' : ''}`}
            style={{ padding: '2px 8px', fontSize: 11 }}
            onClick={() => setView('curl')}
          >
            cURL 命令
          </button>
          <button
            type="button"
            className={`seg-btn ${view === 'detail' ? 'active' : ''}`}
            style={{ padding: '2px 8px', fontSize: 11 }}
            onClick={() => setView('detail')}
          >
            请求明细
          </button>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
          {snapshot.egress && (
            <span className="pill" style={{ fontSize: 10 }}>
              出口: {snapshot.egress}
            </span>
          )}
          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4, fontSize: 11, cursor: 'pointer' }}>
            <input
              type="checkbox"
              checked={redacted}
              onChange={(e) => setRedacted(e.target.checked)}
            />
            脱敏
          </label>
          <button type="button" className="btn btn-xs" onClick={handleCopy}>
            {copied ? <Check size={11} /> : <Copy size={11} />}
            {copied ? '已复制' : '复制 cURL'}
          </button>
        </div>
      </div>

      {view === 'curl' ? (
        <pre className="code-pre" style={{ maxHeight: compact ? 220 : 480, fontSize: compact ? 10.5 : 11.5 }}>
          {curlText || '(无 cURL 内容)'}
        </pre>
      ) : (
        <div className="sent-req-detail">
          <div className="sent-req-url-line">
            <span className="method-badge" style={{ color: 'var(--orbit-accent)' }}>
              {snapshot.method}
            </span>
            <span style={{ fontFamily: 'var(--orbit-font-mono)', wordBreak: 'break-all', fontSize: compact ? 10.5 : 11.5 }}>
              {snapshot.url}
            </span>
          </div>
          {snapshot.headers.length > 0 && (
            <div className="sent-req-section">
              <div className="section-label" style={{ marginBottom: 4 }}>
                <span>请求头 ({snapshot.headers.length})</span>
              </div>
              <div className="sent-req-kv-list">
                {snapshot.headers.map(([k, v], idx) => (
                  <div key={`${k}-${idx}`} className="sent-req-kv-row">
                    <span className="sent-req-k">{k}</span>
                    <span className="sent-req-v">
                      {redacted && /^(authorization|proxy-authorization|cookie|set-cookie|x-api-key)$/i.test(k)
                        ? v.includes(' ')
                          ? `${v.split(' ')[0]} ***`
                          : '***'
                        : v}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}
          {formattedBody && (
            <div className="sent-req-section">
              <div className="section-label" style={{ marginBottom: 4 }}>
                <span>请求体 ({snapshot.bodyMode || 'raw'})</span>
              </div>
              <pre className="code-pre" style={{ maxHeight: compact ? 180 : 320, fontSize: compact ? 10.5 : 11.5 }}>
                {formattedBody}
              </pre>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
