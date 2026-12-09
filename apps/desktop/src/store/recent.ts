import { create } from 'zustand';

const KEY = 'pv.recentProjects';
/** How many recent projects the home screen keeps. */
export const MAX_RECENT = 8;

/** A project file opened before. */
export interface RecentProject {
  path: string;
  name: string;
  /** When it was last opened (ISO 8601). */
  openedAt: string;
}

/** `list` with `entry` first, without its older copy, cut to `MAX_RECENT`. Pure, for tests. */
export function remember(list: readonly RecentProject[], entry: RecentProject): RecentProject[] {
  const same = (p: string) => p.toLowerCase() === entry.path.toLowerCase();
  return [entry, ...list.filter((r) => !same(r.path))].slice(0, MAX_RECENT);
}

function load(): RecentProject[] {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]');
    if (!Array.isArray(raw)) return [];
    return raw.filter(
      (r): r is RecentProject =>
        typeof r === 'object' &&
        r !== null &&
        typeof (r as RecentProject).path === 'string' &&
        typeof (r as RecentProject).name === 'string' &&
        typeof (r as RecentProject).openedAt === 'string',
    );
  } catch {
    return [];
  }
}

interface RecentState {
  projects: RecentProject[];
  add: (path: string, name: string) => void;
  remove: (path: string) => void;
}

/** Recently opened project files (UI state, kept in the WebView's local storage). */
export const useRecentStore = create<RecentState>()((set, get) => {
  const save = (projects: RecentProject[]) => {
    localStorage.setItem(KEY, JSON.stringify(projects));
    set({ projects });
  };
  return {
    projects: load(),
    add: (path, name) => {
      save(remember(get().projects, { path, name, openedAt: new Date().toISOString() }));
    },
    remove: (path) => {
      save(get().projects.filter((r) => r.path !== path));
    },
  };
});
