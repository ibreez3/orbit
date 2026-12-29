import { Plus, Trash2 } from 'lucide-react';
import { emptyKv, type KeyValueItem } from '../types';
import type { VariableOption } from '../variableOptions';
import { VariableInput } from './VariableInput';

interface Props {
  items: KeyValueItem[];
  onChange: (next: KeyValueItem[]) => void;
  keyPlaceholder?: string;
  valuePlaceholder?: string;
  showDescription?: boolean;
  addLabel?: string;
  variableOptions?: VariableOption[];
}

export function KvEditor({
  items,
  onChange,
  keyPlaceholder = '键',
  valuePlaceholder = '值',
  showDescription = false,
  addLabel = '添加一行',
  variableOptions,
}: Props) {
  const update = (id: string, patch: Partial<KeyValueItem>) => {
    onChange(items.map((item) => (item.id === id ? { ...item, ...patch } : item)));
  };

  const remove = (id: string) => {
    onChange(items.filter((item) => item.id !== id));
  };

  return (
    <div className="kv-table">
      {items.map((item) => (
        <div key={item.id} className={showDescription ? 'kv-row-desc' : 'kv-row'}>
          <input
            type="checkbox"
            checked={item.enabled}
            onChange={(e) => update(item.id, { enabled: e.target.checked })}
          />
          <input
            className="field-input"
            value={item.key}
            placeholder={keyPlaceholder}
            onChange={(e) => update(item.id, { key: e.target.value })}
          />
          <VariableInput
            value={item.value}
            placeholder={valuePlaceholder}
            options={variableOptions}
            preferKey={item.key}
            onChange={(val) => update(item.id, { value: val })}
          />
          {showDescription && (
            <input
              className="field-input"
              value={item.description}
              placeholder="说明"
              onChange={(e) => update(item.id, { description: e.target.value })}
            />
          )}
          <button
            type="button"
            className="btn btn-ghost btn-xs"
            onClick={() => remove(item.id)}
            title="删除"
          >
            <Trash2 size={13} />
          </button>
        </div>
      ))}
      <div>
        <button
          type="button"
          className="btn btn-xs"
          onClick={() => onChange([...items, emptyKv()])}
        >
          <Plus size={12} /> {addLabel}
        </button>
      </div>
    </div>
  );
}
