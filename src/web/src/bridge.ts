import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

type EventCallback = (data: any) => void;

class TauriBridge {
  call<T = any>(action: string, payload?: Record<string, unknown>): Promise<T> {
    return invoke<T>(action, payload ?? {});
  }

  on(event: string, cb: EventCallback): () => void {
    let unlistenFn: (() => void) | null = null;
    let disposed = false;

    listen(event, (ev) => {
      if (!disposed) {
        cb(ev.payload);
      }
    }).then((unlisten) => {
      if (disposed) unlisten();
      else unlistenFn = unlisten;
    });

    return () => {
      disposed = true;
      if (unlistenFn) unlistenFn();
    };
  }
}

export const bridge = new TauriBridge();

export function resolveMediaUrl(baseUrl: string, relUrl?: string | null): string {
  if (!relUrl) return '';
  if (relUrl.startsWith('http://') || relUrl.startsWith('https://')) return relUrl;
  return `${baseUrl}${relUrl.startsWith('/') ? '' : '/'}${relUrl}`;
}

export function formatDuration(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(rem).padStart(2, '0')}`;
  return `${String(m).padStart(2, '0')}:${String(rem).padStart(2, '0')}`;
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}
