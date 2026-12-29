declare global {
  interface Window {
    orbit?: {
      call<T = unknown>(method: string, params?: Record<string, unknown>): Promise<T>;
      copyText(text: string): Promise<boolean>;
      readClipboard(): Promise<string>;
      getTheme(): Record<string, string>;
    };
  }
}

export async function orbitCall<T = unknown>(
  method: string,
  params: Record<string, unknown> = {},
): Promise<T> {
  if (!window.orbit?.call) {
    throw new Error('Hostwren 插件桥接未就绪');
  }
  return window.orbit.call<T>(method, params);
}

export async function copyText(text: string): Promise<void> {
  if (window.orbit?.copyText) {
    await window.orbit.copyText(text);
    return;
  }
  await navigator.clipboard?.writeText(text);
}

export function applyOrbitTheme(theme?: Record<string, string>) {
  if (!theme) return;
  const root = document.documentElement;
  Object.entries(theme).forEach(([k, v]) => {
    if (k.startsWith('--orbit-')) {
      root.style.setProperty(k, v);
    }
  });
  if (theme.colorScheme === 'light' || theme.colorScheme === 'dark') {
    root.dataset.theme = theme.colorScheme;
  }
}
