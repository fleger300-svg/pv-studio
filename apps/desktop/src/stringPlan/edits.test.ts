import { describe, expect, it, vi } from 'vitest';
import type { PlanItem } from '../bindings';
import {
  applyEdits,
  itemKey,
  editsOf,
  NO_EDITS,
  NOTE_LAYER,
  pick,
  takeLocalEdits,
  vertexAt,
  withEdits,
  withPoint,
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

  it('writes a hand dimension in cm at the plan scale, readable', () => {
    // 10 mm on the sheet per metre: a 25 mm line is 250 cm.
    const dim = {
      id: 'd',
      kind: 'dim' as const,
      points: [
        [10, 50],
        [10, 25],
      ] as [number, number][],
      color: '#000000',
    };
    const shown = applyEdits({ ...sheet, scale: 10 }, { ...NO_EDITS, notes: [dim] });
    const t = shown.items.find((it) => it.layer === NOTE_LAYER && it.type === 'text');
    expect(t && text(t)).toBe('250');
    // A vertical dimension reads from below, never upside down.
    expect(t?.type === 'text' && t.angle).toBe(90);
    expect(pick({ ...sheet, scale: 10 }, { ...NO_EDITS, notes: [dim] }, [10, 40], text)).toEqual({
      kind: 'note',
      id: 'd',
    });
  });

  it('drags one point of a note alone', () => {
    const line = {
      id: 'l',
      kind: 'line' as const,
      points: [
        [0, 0],
        [10, 0],
        [10, 10],
      ] as [number, number][],
      color: '#000000',
    };
    expect(vertexAt(line, [10.5, 0.4])).toBe(1);
    expect(vertexAt(line, [5, 5])).toBeNull();
    expect(vertexAt({ ...line, kind: 'text' }, [0, 0])).toBeNull();
    expect(withPoint(line, 1, [12, 1]).points).toEqual([
      [0, 0],
      [12, 1],
      [10, 10],
    ]);
  });
});

describe('retouches in the project', () => {
  it('are kept per plan and sheet, and an empty sheet is dropped', () => {
    const e: PlanEdits = { ...NO_EDITS, hidden: ['x'] };
    const plans = withEdits(undefined, 'strings', 1, e);
    expect(Object.keys(plans.sheets)).toEqual(['strings.1']);
    expect(editsOf(plans, 'strings', 1)).toEqual(e);
    expect(editsOf(plans, 'strings', 0)).toEqual(NO_EDITS);
    expect(editsOf(plans, 'ballast', 1)).toEqual(NO_EDITS);
    expect(withEdits(plans, 'strings', 1, NO_EDITS).sheets).toEqual({});
  });

  it('moves what the first version kept on this computer, once', () => {
    const data = new Map<string, string>([
      [
        'pv.plans.edits.p.ballast.0',
        JSON.stringify({ notes: [], moved: { k: [1, 2] }, hidden: [] }),
      ],
      ['pv.other', '1'],
    ]);
    vi.stubGlobal('localStorage', {
      getItem: (k: string) => data.get(k) ?? null,
      removeItem: (k: string) => data.delete(k),
      get length() {
        return data.size;
      },
      key: (i: number) => [...data.keys()][i] ?? null,
    });
    const taken = takeLocalEdits('p');
    expect(taken).toEqual([
      { kind: 'ballast', page: 0, edits: { notes: [], moved: { k: [1, 2] }, hidden: [] } },
    ]);
    expect([...data.keys()]).toEqual(['pv.other']);
  });
});
