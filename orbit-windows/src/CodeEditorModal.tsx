import React, { useMemo, useRef, useState } from 'react';
import { ModalScrim } from './ModalScrim';

export type CodeLanguage = 'json' | 'yaml' | 'toml' | 'ini' | 'nginx' | 'shell' | 'dockerfile' | 'sql' | 'code' | 'log' | 'plain';

export function detectLanguage(path: string): CodeLanguage {
  const name = (path.split('/').pop() || '').toLowerCase();
  if (name === 'dockerfile' || name.startsWith('dockerfile.')) return 'dockerfile';
  if (name.endsWith('.json')) return 'json';
  if (name.endsWith('.yml') || name.endsWith('.yaml')) return 'yaml';
  if (name.endsWith('.toml')) return 'toml';
  if (name.endsWith('.ini') || name.endsWith('.cfg') || name.endsWith('.env') || name === '.env') return 'ini';
  if (name.includes('nginx') || name.endsWith('.conf')) return 'nginx';
  if (name.endsWith('.sh') || name.endsWith('.bash') || name.endsWith('.zsh')) return 'shell';
  if (name.endsWith('.sql')) return 'sql';
  if (name.endsWith('.log')) return 'log';
  if (/\.(ts|tsx|js|jsx|py|rs|go|java|c|cpp|h|swift|rb|php|css|html|xml)$/.test(name)) return 'code';
  return 'plain';
}

export type OutlineItem = { line: number; title: string; depth: number };

export function extractOutline(content: string, lang: CodeLanguage): OutlineItem[] {
  const items: OutlineItem[] = [];
  const lines = content.split(/\r?\n/);
  for (let i = 0; i < lines.length; i++) {
    const raw = lines[i];
    const trimmed = raw.trim();
    if (!trimmed || trimmed.startsWith('#') || trimmed.startsWith('//')) continue;
    const indent = raw.length - raw.trimStart().length;
    const lineNo = i + 1;
    if ((lang === 'ini' || lang === 'toml') && /^\[.+\]$/.test(trimmed)) {
      items.push({ line: lineNo, title: trimmed, depth: 0 });
    } else if (lang === 'yaml' && indent <= 2 && /^[a-zA-Z0-9_.-]+\s*:/.test(trimmed)) {
      items.push({ line: lineNo, title: trimmed.split(':')[0], depth: indent > 0 ? 1 : 0 });
    } else if (lang === 'json' && indent <= 4 && /^"[^"]+"\s*:\s*[{\[]/.test(trimmed)) {
      const m = /^"([^"]+)"/.exec(trimmed);
      if (m) items.push({ line: lineNo, title: m[1], depth: indent > 2 ? 1 : 0 });
    } else if (lang === 'nginx' && /^(server|http|events|upstream|location\s+\S+)\s*\{/.test(trimmed)) {
      items.push({ line: lineNo, title: trimmed.replace(/\s*\{.*$/, ''), depth: trimmed.startsWith('location') ? 1 : 0 });
    } else if (lang === 'dockerfile' && /^(FROM|STAGE|WORKDIR|EXPOSE|ENTRYPOINT|CMD)\b/i.test(trimmed)) {
      items.push({ line: lineNo, title: trimmed.slice(0, 48), depth: 0 });
    } else if (lang === 'shell' && /^(function\s+\w+|\w+\s*\(\)\s*\{)/.test(trimmed)) {
      items.push({ line: lineNo, title: trimmed.replace(/\s*\{.*$/, ''), depth: 0 });
    } else if (lang === 'code' && /^(export\s+)?(async\s+)?(fn|func|function|def|class|struct|enum|interface|type)\s+[A-Za-z0-9_]+/.test(trimmed)) {
      items.push({ line: lineNo, title: trimmed.slice(0, 48), depth: indent > 0 ? 1 : 0 });
    }
    if (items.length >= 120) break;
  }
  return items;
}

function escapeHtml(text: string): string {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

function highlightLine(line: string, lang: CodeLanguage): string {
  const escaped = escapeHtml(line);
  if (!escaped) return ' ';
  if (lang === 'plain') return escaped;
  if (lang === 'log') {
    return escaped
      .replace(/\b(FATAL|ERROR|ERR|PANIC|CRITICAL)\b/g, '<span class="tok-err">$1</span>')
      .replace(/\b(WARN|WARNING)\b/g, '<span class="tok-warn">$1</span>')
      .replace(/\b(INFO|DEBUG|OK|SUCCESS)\b/g, '<span class="tok-ok">$1</span>')
      .replace(/\b(\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:\.\d+)?Z?)\b/g, '<span class="tok-num">$1</span>');
  }
  if (/^\s*(#|\/\/|--)/.test(line)) return `<span class="tok-com">${escaped}</span>`;
  if ((lang === 'ini' || lang === 'toml') && /^\s*\[.*\]\s*$/.test(line)) return `<span class="tok-sec">${escaped}</span>`;
  let out = escaped.replace(/(&quot;|"|')([^"'\\]*(?:\\.[^"'\\]*)*)\1/g, '<span class="tok-str">$&</span>');
  if (lang === 'json' || lang === 'yaml' || lang === 'toml' || lang === 'ini') {
    out = out.replace(/^(\s*)([A-Za-z0-9_.-]+)(\s*[:=])/g, '$1<span class="tok-key">$2</span>$3');
  }
  if (lang === 'shell' || lang === 'nginx' || lang === 'dockerfile' || lang === 'sql' || lang === 'code') {
    out = out.replace(
      /\b(if|then|else|elif|fi|for|do|done|while|case|esac|function|return|export|local|server|location|upstream|proxy_pass|listen|root|FROM|RUN|COPY|ADD|ENV|WORKDIR|EXPOSE|CMD|ENTRYPOINT|SELECT|FROM|WHERE|INSERT|UPDATE|DELETE|CREATE|TABLE|JOIN|ORDER|GROUP|LIMIT|const|let|var|async|await|fn|pub|struct|enum|impl|def|class|import|from|interface|type)\b/g,
      '<span class="tok-kw">$1</span>'
    );
  }
  out = out.replace(/\b(\d+(?:\.\d+)?)\b/g, '<span class="tok-num">$1</span>');
  return out;
}

export type EditorDoc = {
  path: string;
  content: string;
  original: string;
  sha256: string;
  permissions?: number;
  conflict?: boolean;
  readOnlyTail?: boolean;
};

export function CodeEditorModal({
  editor,
  busy,
  error,
  onChange,
  onSave,
  onReload,
  onClose,
}: {
  editor: EditorDoc;
  busy: boolean;
  error: string;
  onChange: (content: string) => void;
  onSave: (force: boolean) => void;
  onReload: () => void;
  onClose: () => void;
}) {
  const [language, setLanguage] = useState<CodeLanguage>(() => detectLanguage(editor.path));
  const [showOutline, setShowOutline] = useState(true);
  const [showFind, setShowFind] = useState(false);
  const [findText, setFindText] = useState('');
  const [replaceText, setReplaceText] = useState('');
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const gutterRef = useRef<HTMLDivElement>(null);
  const highlightRef = useRef<HTMLPreElement>(null);

  const lines = useMemo(() => editor.content.split(/\r?\n/), [editor.content]);
  const outline = useMemo(() => extractOutline(editor.content, language), [editor.content, language]);
  const highlightedHtml = useMemo(
    () => lines.map(line => highlightLine(line, language)).join('\n'),
    [lines, language]
  );

  function syncScroll() {
    const ta = textareaRef.current;
    if (!ta) return;
    if (gutterRef.current) gutterRef.current.scrollTop = ta.scrollTop;
    if (highlightRef.current) {
      highlightRef.current.scrollTop = ta.scrollTop;
      highlightRef.current.scrollLeft = ta.scrollLeft;
    }
  }

  function jumpToLine(lineNo: number) {
    const ta = textareaRef.current;
    if (!ta) return;
    let offset = 0;
    for (let i = 0; i < Math.min(lineNo - 1, lines.length); i++) offset += lines[i].length + 1;
    ta.focus();
    ta.setSelectionRange(offset, offset);
    ta.scrollTop = Math.max(0, (lineNo - 3) * 20);
    syncScroll();
  }

  function replaceAll() {
    if (!findText || editor.readOnlyTail) return;
    onChange(editor.content.split(findText).join(replaceText));
  }

  const dirty = !editor.readOnlyTail && editor.content !== editor.original;

  return (
    <ModalScrim dismissible={!busy} onClose={() => { if (!dirty || window.confirm('放弃未保存的修改？')) onClose(); }}>
      <section className="dialog file-editor code-editor-dialog" role="dialog" aria-label="远程文本编辑">
        <div className="dialog-heading">
          <div className="editor-title-wrap">
            <h2>{editor.path}{editor.permissions != null ? ` (${editor.permissions.toString(8).padStart(4, '0')})` : ''}</h2>
            {editor.readOnlyTail && <span className="stat-badge">只读尾部 256KB 预览</span>}
            {dirty && <span className="stat-badge">未保存</span>}
          </div>
          <div className="toolbar">
            <select aria-label="语法高亮语言" value={language} onChange={e => setLanguage(e.target.value as CodeLanguage)}>
              {(['plain', 'json', 'yaml', 'toml', 'ini', 'nginx', 'shell', 'dockerfile', 'sql', 'code', 'log'] as CodeLanguage[]).map(l => (
                <option key={l} value={l}>{l.toUpperCase()}</option>
              ))}
            </select>
            <button type="button" onClick={() => setShowFind(v => !v)}>查找/替换</button>
            {!!outline.length && <button type="button" onClick={() => setShowOutline(v => !v)}>{showOutline ? '隐藏大纲' : '结构大纲'}</button>}
          </div>
        </div>

        {showFind && (
          <div className="toolbar editor-find-bar">
            <input aria-label="查找文本" placeholder="查找..." value={findText} onChange={e => setFindText(e.target.value)} />
            {!editor.readOnlyTail && <>
              <input aria-label="替换为" placeholder="替换为..." value={replaceText} onChange={e => setReplaceText(e.target.value)} />
              <button type="button" disabled={!findText} onClick={replaceAll}>全部替换</button>
            </>}
            <small className="muted">{findText ? `${editor.content.split(findText).length - 1} 处匹配` : ''}</small>
          </div>
        )}

        <div className="code-editor-body">
          {showOutline && !!outline.length && (
            <aside className="code-outline" aria-label="代码结构大纲">
              <div className="code-outline-head">大纲 ({outline.length})</div>
              {outline.map((item, idx) => (
                <button key={`${item.line}-${idx}`} type="button" style={{ paddingLeft: 8 + item.depth * 12 }} onClick={() => jumpToLine(item.line)}>
                  <span>{item.title}</span><small>:{item.line}</small>
                </button>
              ))}
            </aside>
          )}
          <div className="code-surface">
            <div ref={gutterRef} className="code-gutter" aria-hidden="true">
              {lines.map((_, idx) => <div key={idx}>{idx + 1}</div>)}
            </div>
            <div className="code-input-stack">
              <pre ref={highlightRef} className="code-highlight" aria-hidden="true" dangerouslySetInnerHTML={{ __html: highlightedHtml + '\n' }} />
              <textarea
                ref={textareaRef}
                aria-label="文件内容"
                className="code-textarea"
                value={editor.content}
                disabled={busy}
                readOnly={!!editor.readOnlyTail}
                spellCheck={false}
                wrap="off"
                onScroll={syncScroll}
                onChange={event => onChange(event.target.value)}
              />
            </div>
          </div>
        </div>

        {error && <p className="error">{error}</p>}
        <div className="dialog-actions">
          <small className="muted" style={{ marginRight: 'auto' }}>{lines.length} 行 · {editor.content.length} 字符</small>
          <button type="button" disabled={busy} onClick={() => { if (!dirty || window.confirm('放弃未保存的修改？')) onClose(); }}>关闭编辑器</button>
          {editor.conflict && !editor.readOnlyTail && <>
            <button type="button" disabled={busy} onClick={onReload}>重新加载远端</button>
            <button type="button" disabled={busy} onClick={() => onSave(true)}>强制覆盖远端</button>
          </>}
          {!editor.readOnlyTail && (
            <button type="button" className="primary" disabled={busy || !dirty} onClick={() => onSave(false)}>保存到服务器</button>
          )}
        </div>
      </section>
    </ModalScrim>
  );
}
