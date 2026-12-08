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

/** One request per key for the whole app (the plan and the 3-D view share it). */
const requests = new Map<string, Promise<Ortho | null>>();

function request(key: string, fetch: () => Promise<Ortho | null>): Promise<Ortho | null> {
  let r = requests.get(key);
  if (!r) {
    r = fetch();
    requests.set(key, r);
    // A failure may be the network: try again next time.
    r.catch(() => requests.delete(key));
  }
  return r;
}

/** An aerial image fetched with `fetch` and decoded, again whenever `key` changes. */
function useImage(key: string | null, fetch: () => Promise<Ortho | null>): OrthoState {
  // The outcome of the last request, tagged with its key: a stale one reads as loading.
  const [done, setDone] = useState<{ key: string; state: OrthoState } | null>(null);
  useEffect(() => {
    if (key === null) return;
    let live = true;
    const finish = (state: OrthoState) => {
      if (live) setDone({ key, state });
    };
    request(key, fetch)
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
    // `fetch` is a module-level call per hook: the key says when to fetch again.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  if (key === null) return { status: 'none' };
  return done?.key === key ? done.state : { status: 'loading' };
}

const fetchSwissimage = () => unwrap(api.siteOrtho());
const fetchDrone = () => unwrap(api.droneOrtho());

/**
 * The aerial photo around the project location, loaded when `enabled` and the location
 * changes (the back-end caches it on disk: offline after the first time).
 */
export function useOrtho(location: GeoLocation | null, enabled: boolean): OrthoState {
  const key = location && enabled ? `${String(location.eastM)}_${String(location.northM)}` : null;
  return useImage(key, fetchSwissimage);
}

/**
 * The orthophoto of the project's drone survey (`droneId`), loaded when `enabled`; placed
 * relative to the location.
 */
export function useDroneOrtho(
  location: GeoLocation | null,
  droneId: string | null,
  enabled: boolean,
): OrthoState {
  const key =
    location && droneId && enabled
      ? `drone_${droneId}_${String(location.eastM)}_${String(location.northM)}`
      : null;
  return useImage(key, fetchDrone);
}
