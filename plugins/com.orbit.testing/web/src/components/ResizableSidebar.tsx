import { useEffect, useRef, useState } from 'react';
import { ChevronLeft, ChevronRight } from 'lucide-react';

interface ResizableSidebarProps {
  width: number;
  onWidthChange: (width: number) => void;
  collapsed?: boolean;
  onCollapsedChange?: (collapsed: boolean) => void;
  collapseLabel?: string;
  minWidth?: number;
  maxWidth?: number;
  defaultWidth?: number;
  reservedWidth?: number;
  children: React.ReactNode;
}

export function ResizableSidebar({
  width,
  onWidthChange,
  collapsed = false,
  onCollapsedChange,
  collapseLabel = '展开左侧栏',
  minWidth = 180,
  maxWidth = 520,
  defaultWidth = 248,
  reservedWidth = 360,
  children,
}: ResizableSidebarProps) {
  const [dragging, setDragging] = useState(false);
  const [viewportWidth, setViewportWidth] = useState<number>(() => window.innerWidth);
  const startRef = useRef<{ x: number; width: number } | null>(null);

  useEffect(() => {
    const onResize = () => setViewportWidth(window.innerWidth);
    window.addEventListener('resize', onResize);
    return () => {
      window.removeEventListener('resize', onResize);
      document.body.style.cursor = '';
      document.body.style.userSelect = '';
    };
  }, []);

  const clampWidth = (next: number) => {
    const viewportCap = Math.min(maxWidth, Math.max(minWidth, window.innerWidth - reservedWidth));
    return Math.round(Math.min(viewportCap, Math.max(minWidth, next)));
  };

  const effectiveWidth = Math.round(
    Math.min(width, Math.min(maxWidth, Math.max(minWidth, viewportWidth - reservedWidth))),
  );

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    startRef.current = { x: e.clientX, width };
    setDragging(true);
    document.body.style.cursor = 'col-resize';
    document.body.style.userSelect = 'none';
    e.currentTarget.setPointerCapture(e.pointerId);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!startRef.current) return;
    const delta = e.clientX - startRef.current.x;
    onWidthChange(clampWidth(startRef.current.width + delta));
  };

  const finishDrag = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!startRef.current) return;
    startRef.current = null;
    setDragging(false);
    document.body.style.cursor = '';
    document.body.style.userSelect = '';
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
  };

  if (collapsed) {
    return (
      <div className="edge-rail edge-rail-left">
        <button
          type="button"
          className="edge-arrow-btn edge-arrow-left-open"
          title={collapseLabel}
          onClick={() => onCollapsedChange?.(false)}
        >
          <ChevronRight size={13} />
        </button>
      </div>
    );
  }

  return (
    <>
      <aside className="sidebar" style={{ width: effectiveWidth }}>
        {children}
      </aside>
      <div
        className={`pane-resizer ${dragging ? 'dragging' : ''}`}
        title="拖拽调整左侧宽度，双击重置"
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={finishDrag}
        onPointerCancel={finishDrag}
        onDoubleClick={() => onWidthChange(clampWidth(defaultWidth))}
      >
        {onCollapsedChange && (
          <button
            type="button"
            className="edge-arrow-btn edge-arrow-on-resizer"
            title="收起左侧栏"
            onPointerDown={(e) => e.stopPropagation()}
            onClick={(e) => {
              e.stopPropagation();
              onCollapsedChange(true);
            }}
          >
            <ChevronLeft size={12} />
          </button>
        )}
      </div>
    </>
  );
}
