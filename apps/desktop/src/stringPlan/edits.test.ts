import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { PlanItem } from '../bindings';
import {
  applyEdits,
  itemKey,
  loadEdits,
  NO_EDITS,
  NOTE_LAYER,
  pick,
  storeEdits,
  touches,
  type PlanEdits,
} from './edits';
import type { Sheet } from './model';

const label: PlanItem = {
  type: 'text',
  layer: 'PV-STRING-LABELS',
  at: [100, 50],
  size: 3,
  anchor: 'start',
  color: '#000000',
  bold: false,
  text: { kind: 'plain', value: '1.1.1' },
  angle: 0,
};
const module: PlanItem = {
  type: 'poly',
  layer: 'PV-MODULES',
  points: [
    [90, 40],
    [130, 40],
    [130, 60],
    [90, 60],
  ],
  closed: true,
  fill: '#cccccc',
  stroke: '#000000',
  width: 0.2,
};
const sheet: Sheet = { width: 420, height: 297, items: [module, label] };
const text = (it: PlanItem) =>
  it.type === 'text' && it.text.kind === 'plain' ? it.text.value : '';

describe('plan retouches', () => {
  it('moves and hides generated items by their key and adds notes on top', () => {
    const e: PlanEdits = {
      notes: [
        {
          id: 'n',
          kind: 'rect',
          points: [
            [10, 10],
            [20, 30],
          ],
          color: '#d32f2f',
        },
      ],
      moved: { [itemKey(label)]: [5, -2] },
      hidden: [itemKey(module)],
    };
    const out = applyEdits(sheet, e);
    expect(out.items).toHaveLength(2);
    const [moved, note] = out.items;
    expect(moved?.type === 'text' && moved.at).toEqual([105, 48]);
    expect(note?.layer).toBe(NOTE_LAYER);
    expect(note?.type === 'poly' && note.points).toHaveLength(4);
    expect(applyEdits(sheet, NO_EDITS)).toBe(sheet);
  });

  it('picks the label before the module under it, and notes first', () => {
    expect(pick(sheet, NO_EDITS, [101, 49], text)).toEqual({ kind: 'item', key: itemKey(label) });
    expect(pick(sheet, NO_EDITS, [125, 58], text)).toEqual({ kind: 'item', key: itemKey(module) });
    expect(pick(sheet, NO_EDITS, [300, 200], text)).toBeNull();
    const e: PlanEdits = {
      ...NO_EDITS,
      notes: [
        {
          id: 'n',
          kind: 'line',
          points: [
            [95, 49],
            [120, 49],
          ],
          color: '#000000',
        },
      ],
    };
    expect(pick(sheet, e, [110, 49.5], text)).toEqual({ kind: 'note', id: 'n' });
    // A hidden layer is not picked.
    expect(pick(sheet, NO_EDITS, [101, 49], text, new Set(['PV-STRING-LABELS']))?.kind).toBe(
      'item',
    );
  });

  it('measures a text from its anchor and angle', () => {
    expect(touches(label, [104, 49], '1.1.1', 0)).toBe(true);
    expect(touches(label, [96, 49], '1.1.1', 0)).toBe(false);
    const turned: PlanItem = { ...label, angle: 90 };
    // Turned a quarter anticlockwise: the text runs up the sheet from its anchor.
    expect(touches(turned, [99, 45], '1.1.1', 0)).toBe(true);
    expect(touches(turned, [104, 49], '1.1.1', 0)).toBe(false);
  });
});

describe('stored retouches', () => {
  beforeEach(() => {
    const data = new Map<string, string>();
    vi.stubGlobal('localStorage', {
      getItem: (k: string) => data.get(k) ?? null,
      setItem: (k: string, v: string) => data.set(k, v),
      removeItem: (k: string) => data.delete(k),
      get length() {
        return data.size;
      },
    });
  });
  it('are kept per project, plan and sheet, and dropped when empty', () => {
    const e: PlanEdits = { ...NO_EDITS, hidden: ['x'] };
    storeEdits('p', 'strings', 1, e);
    expect(loadEdits('p', 'strings', 1)).toEqual(e);
    expect(loadEdits('p', 'strings', 0)).toEqual(NO_EDITS);
    expect(loadEdits('p', 'ballast', 1)).toEqual(NO_EDITS);
    storeEdits('p', 'strings', 1, NO_EDITS);
    expect(localStorage.length).toBe(0);
  });
});
