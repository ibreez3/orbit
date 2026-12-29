import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Check, ChevronRight } from 'lucide-react';

export type ContextMenuEntry =
  | { kind: 'divider' }
  | {
      kind?: 'item';
      label: string;
      icon?: React.ReactNode;
      danger?: boolean;
      disabled?: boolean;
      checked?: boolean;
      onSelect?: () => void;
      children?: ContextMenuEntry[];
    };

interface Props {
  x: number;
  y: number;
  items: ContextMenuEntry[];
  onClose: () => void;
}

function SubmenuPanel({
  items,
  anchorRect,
  onClose,
}: {
  items: ContextMenuEntry[];
  anchorRect: DOMRect;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number }>({
    left: anchorRect.right - 2,
    top: anchorRect.top - 4,
  });

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    let left = anchorRect.right - 2;
    if (left + rect.width > window.innerWidth - 8) {
      left = Math.max(8, anchorRect.left - rect.width + 2);
    }
    let top = anchorRect.top - 4;
    if (top + rect.height > window.innerHeight - 8) {
      top = Math.max(8, window.innerHeight - rect.height - 8);
    }
    setPos({ left, top });
  }, [anchorRect]);

  return createPortal(
    <div
      ref={ref}
      className="ctx-menu ctx-submenu"
      style={{ left: pos.left, top: pos.top }}
      onContextMenu={(e) => e.preventDefault()}
    >
      <MenuEntries items={items} onClose={onClose} />
    </div>,
    document.body,
  );
}

function MenuEntries({
  items,
  onClose,
}: {
  items: ContextMenuEntry[];
  onClose: () => void;
}) {
  const [openSubIdx, setOpenSubIdx] = useState<number | null>(null);
  const [anchorRect, setAnchorRect] = useState<DOMRect | null>(null);

  return (
    <>
      {items.map((entry, idx) => {
        if (entry.kind === 'divider') {
          return <div key={`div-${idx}`} className="ctx-menu-divider" />;
        }
        const hasChildren = Boolean(entry.children && entry.children.length > 0);
        return (
          <div
            key={`${entry.label}-${idx}`}
            className="ctx-submenu-wrap"
            onMouseEnter={(e) => {
              if (hasChildren && !entry.disabled) {
                setOpenSubIdx(idx);
                setAnchorRect(e.currentTarget.getBoundingClientRect());
              } else {
                setOpenSubIdx(null);
                setAnchorRect(null);
              }
            }}
          >
            <button
              type="button"
              disabled={entry.disabled}
              className={`ctx-menu-item ${entry.danger ? 'danger' : ''} ${entry.disabled ? 'disabled' : ''}`}
              onClick={(e) => {
                e.stopPropagation();
                if (entry.disabled) return;
                if (hasChildren) {
                  setOpenSubIdx(idx);
                  setAnchorRect(e.currentTarget.getBoundingClientRect());
                  return;
                }
                entry.onSelect?.();
                onClose();
              }}
            >
              <span className="ctx-menu-icon">
                {entry.checked ? <Check size={12} /> : entry.icon ?? null}
              </span>
              <span className="ctx-menu-label">{entry.label}</span>
              {hasChildren && <ChevronRight size={12} className="ctx-menu-arrow" />}
            </button>
            {hasChildren && openSubIdx === idx && anchorRect && (
              <SubmenuPanel
                items={entry.children!}
                anchorRect={anchorRect}
                onClose={onClose}
              />
            )}
          </div>
        );
      })}
    </>
  );
}

export function ContextMenu({ x, y, items, onClose }: Props) {
  const menuRef = useRef<HTMLDivElement>(null);
  const [coords, setCoords] = useState<{ left: number; top: number }>({ left: x, top: y });

  useLayoutEffect(() => {
    const el = menuRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const left = Math.max(8, Math.min(x, window.innerWidth - rect.width - 8));
    const top = Math.max(8, Math.min(y, window.innerHeight - rect.height - 8));
    setCoords({ left, top });
  }, [x, y, items]);

  useEffect(() => {
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as Node | null;
      if (target && (target as Element).closest?.('.ctx-menu')) return;
      onClose();
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        onClose();
      }
    };
    const onWindowChange = () => onClose();
    window.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('keydown', onKeyDown, true);
    window.addEventListener('resize', onWindowChange);
    window.addEventListener('blur', onWindowChange);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('keydown', onKeyDown, true);
      window.removeEventListener('resize', onWindowChange);
      window.removeEventListener('blur', onWindowChange);
    };
  }, [onClose]);

  return createPortal(
    <div
      ref={menuRef}
      className="ctx-menu"
      style={{ left: coords.left, top: coords.top }}
      onContextMenu={(e) => e.preventDefault()}
    >
      <MenuEntries items={items} onClose={onClose} />
    </div>,
    document.body,
  );
}
