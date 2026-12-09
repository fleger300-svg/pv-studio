import { describe, expect, it } from 'vitest';
import { MAX_RECENT, remember, type RecentProject } from './recent';

const entry = (path: string): RecentProject => ({ path, name: path, openedAt: '2026-12-08' });

describe('remember', () => {
  it('puts the project first and drops its older copy, whatever the case of the path', () => {
    const list = [entry('C:/a.pvproj'), entry('C:/b.pvproj')];
    const next = remember(list, entry('c:/B.pvproj'));
    expect(next.map((r) => r.path)).toEqual(['c:/B.pvproj', 'C:/a.pvproj']);
  });

  it('keeps at most MAX_RECENT projects', () => {
    let list: RecentProject[] = [];
    for (let i = 0; i < MAX_RECENT + 3; i++) list = remember(list, entry(`p${String(i)}`));
    expect(list).toHaveLength(MAX_RECENT);
    expect(list[0]?.path).toBe(`p${String(MAX_RECENT + 2)}`);
  });
});
