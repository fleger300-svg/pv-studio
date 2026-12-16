import { describe, expect, it } from 'vitest';
import { useStringPaintStore } from './stringPaint';

describe('string painting', () => {
  it('keeps the modules in click order, once each', () => {
    const s = useStringPaintStore.getState();
    s.start('inv', 2);
    s.add(5);
    s.add(3);
    s.add(5);
    s.add(9);
    expect(useStringPaintStore.getState().paint).toEqual({
      inverter: 'inv',
      tracker: 2,
      ids: [5, 3, 9],
    });
    s.removeLast();
    expect(useStringPaintStore.getState().paint?.ids).toEqual([5, 3]);
    s.cancel();
    expect(useStringPaintStore.getState().paint).toBeNull();
    s.add(1);
    expect(useStringPaintStore.getState().paint).toBeNull();
  });
});
