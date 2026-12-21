import React, { useEffect, useRef } from 'react';
import { createPortal } from 'react-dom';

const FOCUSABLE = 'input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), button:not([disabled]), [tabindex]:not([tabindex="-1"])';

export function ModalScrim({
  className,
  onClose,
  dismissible = true,
  children,
}: {
  className?: string;
  onClose?: () => void;
  dismissible?: boolean;
  children: React.ReactNode;
}) {
  const scrimRef = useRef<HTMLDivElement>(null);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;

  useEffect(() => {
    const scrim = scrimRef.current;
    if (!scrim) return;
    const prev = document.activeElement as HTMLElement | null;
    if (!scrim.contains(document.activeElement)) {
      prev?.blur();
      const target = scrim.querySelector<HTMLElement>(FOCUSABLE) || scrim.querySelector<HTMLElement>('[role="dialog"]') || scrim;
      target.focus();
    }
    return () => {
      if (prev && prev.isConnected) prev.focus();
    };
  }, []);

  useEffect(() => {
    if (!dismissible) return;
    const handler = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || !closeRef.current) return;
      const scrims = document.querySelectorAll('.scrim');
      if (scrims[scrims.length - 1] !== scrimRef.current) return;
      event.preventDefault();
      closeRef.current();
    };
    window.addEventListener('keydown', handler);
    return () => window.removeEventListener('keydown', handler);
  }, [dismissible]);

  const container = document.querySelector('.app') || document.body;
  return createPortal(
    <div
      ref={scrimRef}
      tabIndex={-1}
      className={className ? `scrim ${className}` : 'scrim'}
      onMouseDown={event => {
        if (dismissible && closeRef.current && event.target === event.currentTarget) {
          closeRef.current();
        }
      }}
    >
      {children}
    </div>,
    container,
  );
}
