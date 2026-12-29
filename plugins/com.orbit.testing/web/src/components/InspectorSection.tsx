import type { ReactNode } from 'react';
import { ChevronDown, ChevronRight } from 'lucide-react';

interface Props {
  title: string;
  badge?: ReactNode;
  actions?: ReactNode;
  open: boolean;
  onToggle: () => void;
  children: ReactNode;
}

export function InspectorSection({
  title,
  badge,
  actions,
  open,
  onToggle,
  children,
}: Props) {
  return (
    <section className={`inspector-section ${open ? 'open' : 'collapsed'}`}>
      <div className="inspector-section-header">
        <button
          type="button"
          className="inspector-section-toggle"
          aria-expanded={open}
          onClick={onToggle}
        >
          <span className="inspector-section-chevron">
            {open ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
          </span>
          <span className="inspector-section-title">{title}</span>
          {badge !== undefined && badge !== null && badge !== false && (
            <span className="inspector-section-badge">{badge}</span>
          )}
        </button>
        {actions && (
          <div className="inspector-section-actions" onClick={(e) => e.stopPropagation()}>
            {actions}
          </div>
        )}
      </div>
      {open && <div className="inspector-section-body">{children}</div>}
    </section>
  );
}
