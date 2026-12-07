import { useEffect, useState } from 'react';
import type { GeoLocation, Ortho } from '../bindings';
import { api, unwrap } from '../ipc';

export interface LoadedOrtho {
  ortho: Ortho;
  image: HTMLImageElement;
}

export type OrthoState =
  | { status: 'none' }
  | { status: 'loading' }
  | { status: 'ready'; value: LoadedOrtho }
  | { status: 'failed' };

/**
 * The aerial photo around the project location, loaded when `enabled` and the location
 * changes (the back-end caches it on disk: offline after the first time).
 */
export function useOrtho(location: GeoLocation | null, enabled: boolean): OrthoState {
  // The outcome of the last request, tagged with its location key: a stale one reads as
  // loading.
  const [done, setDone] = useState<{ key: string; state: OrthoState } | null>(null);
  const key = location && enabled ? `${String(location.eastM)}_${String(location.northM)}` : null;
  useEffect(() => {
    if (key === null) return;
    let live = true;
    const finish = (state: OrthoState) => {
      if (live) setDone({ key, state });
    };
    unwrap(api.siteOrtho())
      .then((ortho) => {
        if (!ortho) {
          finish({ status: 'none' });
          return;
        }
        const image = new Image();
        image.onload = () => {
          finish({ status: 'ready', value: { ortho, image } });
        };
        image.onerror = () => {
          finish({ status: 'failed' });
        };
        image.src = ortho.dataUrl;
      })
      .catch(() => {
        finish({ status: 'failed' });
      });
    return () => {
      live = false;
    };
  }, [key]);
  if (key === null) return { status: 'none' };
  return done?.key === key ? done.state : { status: 'loading' };
}
