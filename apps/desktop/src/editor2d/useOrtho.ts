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

/** One request per location for the whole app (the plan and the 3-D view share it). */
const requests = new Map<string, Promise<Ortho | null>>();

function request(key: string): Promise<Ortho | null> {
  let r = requests.get(key);
  if (!r) {
    r = unwrap(api.siteOrtho());
    requests.set(key, r);
    // A failure may be the network: try again next time.
    r.catch(() => requests.delete(key));
  }
  return r;
}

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
    request(key)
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
