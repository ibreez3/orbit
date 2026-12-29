import { Plus, Trash2 } from 'lucide-react';
import { uid, type AssertionRule, type ResponseExtractor } from '../types';

interface AssertionProps {
  rules: AssertionRule[];
  onChange: (next: AssertionRule[]) => void;
  addLabel?: string;
}

export function AssertionsEditor({ rules, onChange, addLabel = '添加断言' }: AssertionProps) {
  const update = (id: string, patch: Partial<AssertionRule>) => {
    onChange(rules.map((r) => (r.id === id ? { ...r, ...patch } : r)));
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
      {rules.map((rule) => (
        <div
          key={rule.id}
          style={{
            display: 'grid',
            gridTemplateColumns: '20px minmax(64px, 78px) minmax(0, 1fr) minmax(66px, 82px) minmax(0, 1fr) 24px',
            gap: 5,
            alignItems: 'center',
          }}
        >
          <input
            type="checkbox"
            checked={rule.enabled}
            onChange={(e) => update(rule.id, { enabled: e.target.checked })}
          />
          <select
            className="field-select"
            value={rule.source}
            onChange={(e) => update(rule.id, { source: e.target.value as AssertionRule['source'] })}
          >
            <option value="status">状态码</option>
            <option value="json">JSON</option>
            <option value="header">Header</option>
            <option value="body">文本</option>
            <option value="duration_ms">耗时ms</option>
          </select>
          <input
            className="field-input"
            value={rule.path}
            placeholder={rule.source === 'json' ? 'data.status' : rule.source === 'header' ? 'content-type' : '-'}
            disabled={rule.source === 'status' || rule.source === 'body' || rule.source === 'duration_ms'}
            onChange={(e) => update(rule.id, { path: e.target.value })}
          />
          <select
            className="field-select"
            value={rule.operator}
            onChange={(e) => update(rule.id, { operator: e.target.value as AssertionRule['operator'] })}
          >
            <option value="eq">等于</option>
            <option value="ne">不等于</option>
            <option value="contains">包含</option>
            <option value="not_contains">不包含</option>
            <option value="gt">大于</option>
            <option value="lt">小于</option>
            <option value="exists">存在</option>
            <option value="not_empty">非空</option>
          </select>
          <input
            className="field-input"
            value={rule.expected}
            placeholder={rule.operator === 'exists' || rule.operator === 'not_empty' ? '-' : '期望值'}
            disabled={rule.operator === 'exists' || rule.operator === 'not_empty'}
            onChange={(e) => update(rule.id, { expected: e.target.value })}
          />
          <button
            type="button"
            className="btn btn-ghost btn-xs"
            onClick={() => onChange(rules.filter((r) => r.id !== rule.id))}
          >
            <Trash2 size={13} />
          </button>
        </div>
      ))}
      <div>
        <button
          type="button"
          className="btn btn-xs"
          onClick={() =>
            onChange([
              ...rules,
              {
                id: uid('as'),
                enabled: true,
                source: 'json',
                path: 'code',
                operator: 'eq',
                expected: '0',
              },
            ])
          }
        >
          <Plus size={12} /> {addLabel}
        </button>
      </div>
    </div>
  );
}

interface ExtractorProps {
  extractors: ResponseExtractor[];
  onChange: (next: ResponseExtractor[]) => void;
}

export function ExtractorsEditor({ extractors, onChange }: ExtractorProps) {
  const update = (id: string, patch: Partial<ResponseExtractor>) => {
    onChange(extractors.map((r) => (r.id === id ? { ...r, ...patch } : r)));
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
      {extractors.map((ext) => (
        <div
          key={ext.id}
          style={{ display: 'grid', gridTemplateColumns: 'minmax(0, 1fr) minmax(68px, 82px) minmax(0, 1.2fr) 24px', gap: 6, alignItems: 'center' }}
        >
          <input
            className="field-input"
            value={ext.varName}
            placeholder="变量名 (如 token)"
            onChange={(e) => update(ext.id, { varName: e.target.value })}
          />
          <select
            className="field-select"
            value={ext.source}
            onChange={(e) => update(ext.id, { source: e.target.value as ResponseExtractor['source'] })}
          >
            <option value="json">JSON</option>
            <option value="header">Header</option>
            <option value="status">状态码</option>
            <option value="body">全文</option>
          </select>
          <input
            className="field-input"
            value={ext.path}
            placeholder="data.token"
            disabled={ext.source === 'status' || ext.source === 'body'}
            onChange={(e) => update(ext.id, { path: e.target.value })}
          />
          <button
            type="button"
            className="btn btn-ghost btn-xs"
            onClick={() => onChange(extractors.filter((r) => r.id !== ext.id))}
          >
            <Trash2 size={13} />
          </button>
        </div>
      ))}
      <div>
        <button
          type="button"
          className="btn btn-xs"
          onClick={() =>
            onChange([
              ...extractors,
              { id: uid('ext'), varName: '', source: 'json', path: 'data.id' },
            ])
          }
        >
          <Plus size={12} /> 添加变量提取
        </button>
      </div>
    </div>
  );
}
