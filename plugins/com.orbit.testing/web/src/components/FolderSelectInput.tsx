import { useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Check, ChevronDown, Folder, FolderPlus, Search } from 'lucide-react';
import { normalizeFolderPath } from '../types';

interface Props {
  value: string;
  folders: string[];
  onChange: (raw: string) => void;
  onCommit: (normalized: string) => void;
  placeholder?: string;
  style?: React.CSSProperties;
}

interface PopoverCoords {
  left: number;
  width: number;
  top?: number;
  bottom?: number;
  maxHeight: number;
}

export function FolderSelectInput({
  value,
  folders,
  onChange,
  onCommit,
  placeholder,
  style,
}: Props) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const popoverRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const [open, setOpen] = useState(false);
  const [filterText, setFilterText] = useState('');
  const [coords, setCoords] = useState<PopoverCoords | null>(null);

  const normalizedValue = normalizeFolderPath(value);

  const updateCoords = () => {
    const el = wrapRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const width = Math.min(Math.max(rect.width, 280), Math.min(420, window.innerWidth - 16));
    const left = Math.max(8, Math.min(rect.left, window.innerWidth - width - 8));
    const spaceBelow = window.innerHeight - rect.bottom - 12;
    const spaceAbove = rect.top - 12;
    if (spaceBelow >= 220 || spaceBelow >= spaceAbove) {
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
    window.setTimeout(() => searchRef.current?.focus(), 0);
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as Node | null;
      if (wrapRef.current?.contains(target) || popoverRef.current?.contains(target)) return;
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
  }, [open]);

  const sortedFolders = useMemo(() => {
    const uniq = Array.from(new Set(folders.map((f) => normalizeFolderPath(f)).filter(Boolean)));
    uniq.sort((a, b) => a.localeCompare(b, 'zh-CN'));
    return uniq;
  }, [folders]);

  const filteredFolders = useMemo(() => {
    const q = filterText.trim().toLowerCase();
    if (!q) return sortedFolders;
    return sortedFolders.filter((fp) => fp.toLowerCase().includes(q));
  }, [filterText, sortedFolders]);

  const createCandidate = useMemo(() => {
    const fromFilter = normalizeFolderPath(filterText);
    if (fromFilter && !sortedFolders.includes(fromFilter)) return fromFilter;
    const fromValue = normalizeFolderPath(value);
    if (!filterText.trim() && fromValue && !sortedFolders.includes(fromValue)) return fromValue;
    return '';
  }, [filterText, sortedFolders, value]);

  const selectFolder = (target: string) => {
    const norm = normalizeFolderPath(target);
    onChange(norm);
    onCommit(norm);
    setOpen(false);
    setFilterText('');
    window.setTimeout(() => inputRef.current?.focus(), 0);
  };

  return (
    <div ref={wrapRef} className="var-input-wrap" style={style}>
      <input
        ref={inputRef}
        className="field-input var-input-field with-trigger"
        value={value}
        placeholder={placeholder}
        title="选择现有目录或直接输入多级目录路径（用 / 分隔）"
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            onCommit(normalizeFolderPath(value));
            setOpen(false);
          }
        }}
        onBlur={(e) => {
          const next = e.relatedTarget as Node | null;
          if (next && popoverRef.current?.contains(next)) return;
          onCommit(normalizeFolderPath(value));
        }}
      />
      <button
        type="button"
        className={`var-input-trigger ${open ? 'open' : ''}`}
        tabIndex={-1}
        title="下拉选择所属目录"
        onMouseDown={(e) => e.preventDefault()}
        onClick={() => {
          setOpen((prev) => {
            const next = !prev;
            if (next) setFilterText('');
            return next;
          });
        }}
      >
        <ChevronDown size={12} />
      </button>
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
            <div className="var-dropdown-search">
              <Search size={12} color="var(--orbit-subtext)" />
              <input
                ref={searchRef}
                value={filterText}
                placeholder="筛选目录或输入新多级目录名…"
                onChange={(e) => setFilterText(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && createCandidate) {
                    selectFolder(createCandidate);
                  }
                }}
              />
            </div>
            <div className="var-dropdown-scroll">
              <button
                type="button"
                className={`folder-dropdown-item ${normalizedValue === '' ? 'active' : ''}`}
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => selectFolder('')}
              >
                <Folder size={12} className="folder-dropdown-icon" />
                <span className="folder-dropdown-label">根目录（未分类）</span>
                {normalizedValue === '' && <Check size={12} className="folder-dropdown-check" />}
              </button>
              {filteredFolders.map((fp) => {
                const segs = fp.split('/');
                const depth = segs.length - 1;
                const leaf = segs[segs.length - 1];
                const isSelected = normalizedValue === fp;
                return (
                  <button
                    key={fp}
                    type="button"
                    className={`folder-dropdown-item ${isSelected ? 'active' : ''}`}
                    style={{ paddingLeft: 8 + depth * 14 }}
                    title={fp}
                    onMouseDown={(e) => e.preventDefault()}
                    onClick={() => selectFolder(fp)}
                  >
                    <Folder size={12} className="folder-dropdown-icon" />
                    <span className="folder-dropdown-label">{leaf}</span>
                    {depth > 0 && <span className="folder-dropdown-path">{fp}</span>}
                    {isSelected && <Check size={12} className="folder-dropdown-check" />}
                  </button>
                );
              })}
              {filteredFolders.length === 0 && !createCandidate && (
                <div className="var-dropdown-empty">未匹配到现有目录</div>
              )}
              {createCandidate && (
                <button
                  type="button"
                  className="folder-dropdown-item create"
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => selectFolder(createCandidate)}
                >
                  <FolderPlus size={12} className="folder-dropdown-icon" />
                  <span className="folder-dropdown-label">新建并归入目录「{createCandidate}」</span>
                </button>
              )}
            </div>
          </div>,
          document.body,
        )}
    </div>
  );
}
