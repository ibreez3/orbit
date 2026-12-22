import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';

export type ContextMenuState = {
  x: number;
  y: number;
  anchorTop?: number;
  label: string;
};

export function ContextMenu({
  state,
  onClose,
  children,
}: {
  state: ContextMenuState | null;
  onClose: () => void;
  children: React.ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ top: state?.y ?? 0, left: state?.x ?? 0 });

  useLayoutEffect(() => {
    if (!state || !ref.current) return;
    const { offsetWidth: w, offsetHeight: h } = ref.current;
    const left = Math.max(8, Math.min(state.x, window.innerWidth - w - 8));
    const top = state.y + h <= window.innerHeight - 8
      ? state.y
      : Math.max(8, (state.anchorTop ?? state.y) - h - 4);
    setPos({ top, left });
  }, [state]);

  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    if (!state) return;
    const close = () => onCloseRef.current();
    const dismiss = (event: PointerEvent) => {
      const target = event.target as Element | null;
      if (!target?.closest('.asset-menu')) close();
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === 'Escape') close();
    };
    const onResize = () => close();
    const onScroll = (event: Event) => {
      const target = event.target instanceof HTMLElement ? event.target : null;
      if (!target) {
        close();
        return;
      }
      if (target.closest('.asset-menu, .xterm')) return;
      const style = window.getComputedStyle(target);
      if (!/(auto|scroll|overlay)/.test(`${style.overflowX} ${style.overflowY}`)) return;
      close();
    };
    window.addEventListener('pointerdown', dismiss);
    window.addEventListener('keydown', escape);
    window.addEventListener('resize', onResize);
    window.addEventListener('scroll', onScroll, true);
    return () => {
      window.removeEventListener('pointerdown', dismiss);
      window.removeEventListener('keydown', escape);
      window.removeEventListener('resize', onResize);
      window.removeEventListener('scroll', onScroll, true);
    };
  }, [state]);

  if (!state) return null;

  return createPortal(
    <div
      ref={ref}
      className="asset-menu"
      role="menu"
      aria-label={state.label}
      style={{ top: pos.top, left: pos.left }}
      onContextMenu={event => event.preventDefault()}
    >
      {children}
    </div>,
    document.querySelector('.app') || document.body,
  );
}
