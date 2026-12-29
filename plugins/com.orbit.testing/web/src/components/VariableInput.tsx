import { useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { ChevronDown, Search } from 'lucide-react';
import type { VariableOption } from '../variableOptions';

interface Props {
  value: string;
  onChange: (value: string) => void;
  options?: VariableOption[];
  preferKey?: string;
  placeholder?: string;
  mono?: boolean;
  style?: React.CSSProperties;
  className?: string;
}

interface PopoverCoords {
  left: number;
  width: number;
  top?: number;
  bottom?: number;
  maxHeight: number;
}

const GROUP_RANK: Record<VariableOption['group'], number> = {
  node: 0,
  env: 1,
  js: 2,
};

export function VariableInput({
  value,
  onChange,
  options,
  preferKey,
  placeholder,
  mono,
  style,
  className,
}: Props) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const popoverRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const [open, setOpen] = useState(false);
  const [openMode, setOpenMode] = useState<'button' | 'inline'>('button');
  const [filterText, setFilterText] = useState('');
  const [inlineQuery, setInlineQuery] = useState('');
  const [coords, setCoords] = useState<PopoverCoords | null>(null);

  const hasOptions = Boolean(options && options.length > 0);

  const updateCoords = () => {
    const el = wrapRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const width = Math.min(Math.max(rect.width, 320), Math.min(440, window.innerWidth - 16));
    const left = Math.max(8, Math.min(rect.right - width, window.innerWidth - width - 8));
    const spaceBelow = window.innerHeight - rect.bottom - 12;
    const spaceAbove = rect.top - 12;
    if (spaceBelow >= 240 || spaceBelow >= spaceAbove) {
      setCoords({
        left,
        width,
        top: rect.bottom + 4,
        maxHeight: Math.max(160, Math.min(300, spaceBelow)),
      });
    } else {
      setCoords({
        left,
        width,
        bottom: window.innerHeight - rect.top + 4,
        maxHeight: Math.max(160, Math.min(300, spaceAbove)),
      });
    }
  };

  useEffect(() => {
    if (!open) return;
    updateCoords();
    if (openMode === 'button') {
      window.setTimeout(() => searchRef.current?.focus(), 0);
    }
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as Node | null;
      if (wrapRef.current?.contains(target) || popoverRef.current?.contains(target)) {
        return;
      }
      setOpen(false);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setOpen(false);
        inputRef.current?.focus();
      }
    };
    const onScroll = (e: Event) => {
      const target = e.target as Node | null;
      if (target && popoverRef.current?.contains(target)) return;
      updateCoords();
    };
    window.addEventListener('pointerdown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('resize', updateCoords);
    window.addEventListener('scroll', onScroll, true);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('resize', updateCoords);
      window.removeEventListener('scroll', onScroll, true);
    };
  }, [open, openMode]);

  const { recommended, groups } = useMemo(() => {
    const list = options ?? [];
    const q = (openMode === 'inline' ? inlineQuery : filterText).trim().toLowerCase();
    const matched = q
      ? list.filter((opt) =>
          opt.displayPath.toLowerCase().includes(q) ||
          opt.fieldName.toLowerCase().includes(q) ||
          opt.expression.toLowerCase().includes(q) ||
          opt.groupLabel.toLowerCase().includes(q) ||
          (opt.previewValue ?? '').toLowerCase().includes(q),
        )
      : list;

    const pk = (preferKey || '').trim().toLowerCase();
    const rec: VariableOption[] = [];
    const rest: VariableOption[] = [];

    for (const opt of matched) {
      const fn = opt.fieldName.toLowerCase();
      const isMatch =
        pk.length >= 2 &&
        !opt.isEnvelope &&
        (fn === pk || (pk.length >= 3 && (fn.includes(pk) || pk.includes(fn))));
      if (isMatch) {
        rec.push(opt);
      } else {
        rest.push(opt);
      }
    }

    rec.sort((a, b) => {
      const aExact = a.fieldName.toLowerCase() === pk ? 0 : 1;
      const bExact = b.fieldName.toLowerCase() === pk ? 0 : 1;
      if (aExact !== bExact) return aExact - bExact;
      return GROUP_RANK[a.group] - GROUP_RANK[b.group];
    });

    const map = new Map<string, VariableOption[]>();
    for (const opt of rest) {
      const arr = map.get(opt.groupLabel) || [];
      arr.push(opt);
      map.set(opt.groupLabel, arr);
    }
    const grouped = Array.from(map.entries()).map(([label, items]) => ({
      label,
      items: [
        ...items.filter((i) => !i.isEnvelope),
        ...items.filter((i) => i.isEnvelope),
      ],
    }));
    return { recommended: rec, groups: grouped };
  }, [filterText, inlineQuery, openMode, options, preferKey]);

  const handleInputChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const next = e.target.value;
    onChange(next);
    if (!hasOptions) return;
    const cursor = e.target.selectionStart ?? next.length;
    const before = next.slice(0, cursor);
    const lastOpen = before.lastIndexOf('{{');
    const lastClose = before.lastIndexOf('}}');
    if (lastOpen > lastClose) {
      setOpenMode('inline');
      setInlineQuery(before.slice(lastOpen + 2).trim());
      setOpen(true);
    } else if (open && openMode === 'inline') {
      setOpen(false);
    }
  };

  const applyOption = (opt: VariableOption) => {
    if (openMode === 'inline') {
      const cursor = inputRef.current?.selectionStart ?? value.length;
      const before = value.slice(0, cursor);
      const after = value.slice(cursor);
      const lastOpen = before.lastIndexOf('{{');
      const lastClose = before.lastIndexOf('}}');
      if (lastOpen > lastClose) {
        const nextVal = `${before.slice(0, lastOpen)}${opt.expression}${after}`;
        onChange(nextVal);
        setOpen(false);
        const nextPos = lastOpen + opt.expression.length;
        window.setTimeout(() => {
          inputRef.current?.focus();
          inputRef.current?.setSelectionRange(nextPos, nextPos);
        }, 0);
        return;
      }
    }
    if (value.endsWith('{{')) {
      onChange(`${value.slice(0, -2)}${opt.expression}`);
    } else {
      onChange(opt.expression);
    }
    setOpen(false);
    window.setTimeout(() => inputRef.current?.focus(), 0);
  };

  const renderRow = (opt: VariableOption, highlight = false) => (
    <button
      key={`${highlight ? 'rec' : 'grp'}-${opt.expression}`}
      type="button"
      className={`var-dropdown-item ${highlight ? 'recommended' : ''} ${value === opt.expression ? 'active' : ''}`}
      onMouseDown={(e) => e.preventDefault()}
      onClick={() => applyOption(opt)}
      title={opt.expression}
    >
      <div className="var-dropdown-item-top">
        <span className="var-dropdown-path">{opt.displayPath}</span>
        {opt.previewValue && (
          <span className="var-dropdown-preview">{opt.previewValue}</span>
        )}
      </div>
      <div className="var-dropdown-expr">{opt.expression}</div>
    </button>
  );

  return (
    <div ref={wrapRef} className="var-input-wrap" style={style}>
      <input
        ref={inputRef}
        className={`field-input var-input-field ${hasOptions ? 'with-trigger' : ''} ${className || ''}`}
        style={mono ? { fontFamily: 'var(--orbit-font-mono)' } : undefined}
        value={value}
        placeholder={placeholder}
        onChange={handleInputChange}
      />
      {hasOptions && (
        <button
          type="button"
          className={`var-input-trigger ${open ? 'open' : ''}`}
          tabIndex={-1}
          title="下拉选择变量（也支持直接手动输入，输入 {{ 自动联想）"
          onClick={() => {
            if (open && openMode === 'button') {
              setOpen(false);
              return;
            }
            setOpenMode('button');
            setFilterText('');
            setOpen(true);
          }}
        >
          <ChevronDown size={12} />
        </button>
      )}
      {open &&
        coords &&
        createPortal(
          <div
            ref={popoverRef}
            className="var-dropdown"
            style={{
              left: coords.left,
              width: coords.width,
              top: coords.top,
              bottom: coords.bottom,
              maxHeight: coords.maxHeight,
            }}
          >
            {openMode === 'button' && (
              <div className="var-dropdown-search">
                <Search size={12} color="var(--orbit-subtext)" />
                <input
                  ref={searchRef}
                  value={filterText}
                  placeholder="搜索字段名、节点、变量或值预览…"
                  onChange={(e) => setFilterText(e.target.value)}
                />
              </div>
            )}
            <div className="var-dropdown-scroll">
              {recommended.length > 0 && (
                <div className="var-dropdown-section">
                  <div className="var-dropdown-group">
                    <span>智能推荐（匹配 {preferKey}）</span>
                  </div>
                  {recommended.map((opt) => renderRow(opt, true))}
                </div>
              )}
              {groups.map((grp) => (
                <div key={grp.label} className="var-dropdown-section">
                  <div className="var-dropdown-group">
                    <span>{grp.label}</span>
                  </div>
                  {grp.items.map((opt) => renderRow(opt, false))}
                </div>
              ))}
              {recommended.length === 0 && groups.length === 0 && (
                <div className="var-dropdown-empty">未匹配到可用变量，可直接在输入框手动填写</div>
              )}
            </div>
          </div>,
          document.body,
        )}
    </div>
  );
}
