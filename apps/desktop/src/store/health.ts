import { useEffect } from 'react';
import { create } from 'zustand';
import type { HealthLevel, ProjectHealth } from '../bindings';
import { api, unwrap } from '../ipc';
import { useProjectStore } from './project';
import { useStaticsStore } from './statics';

interface HealthState {
  /** `null` while no project is open. */
  health: ProjectHealth | null;
  refresh: () => Promise<void>;
}

/** Read-only projection of the project's health computed in Rust. */
export const useHealthStore = create<HealthState>()((set) => {
  // Only the latest request's answer is kept (commands follow each other quickly).
  let latest = 0;
  return {
    health: null,
    refresh: async () => {
      const ticket = ++latest;
      if (!useProjectStore.getState().summary) {
        set({ health: null });
        return;
      }
      try {
        const health = await unwrap(api.projectHealth());
        if (ticket === latest) set({ health });
      } catch {
        // No project (closed meanwhile): nothing to show.
        if (ticket === latest) set({ health: null });
      }
    },
  };
});

/** Rank of a level, for sorting and for the most serious one. */
export function rank(level: HealthLevel | null | undefined): number {
  return level === 'error' ? 3 : level === 'warning' ? 2 : level === 'todo' ? 1 : 0;
}

/** Recomputes the health after every command and every statics result (debounced). */
export function useHealthSync(): void {
  const summary = useProjectStore((s) => s.summary);
  const counters = useProjectStore((s) => s.counters);
  const fields = useStaticsStore((s) => s.fields);
  useEffect(() => {
    const timer = setTimeout(() => void useHealthStore.getState().refresh(), 250);
    return () => {
      clearTimeout(timer);
    };
  }, [summary, counters, fields]);
}
