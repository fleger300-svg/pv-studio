import { create } from 'zustand';
import { runApplied, toCommandError } from '../commands/runCommand';
import { api, unwrap } from '../ipc';
import { useToastStore } from './toast';
import { useViewStore } from './view';

/** A string being painted in the 3D view: the modules clicked so far, in wiring order. */
export interface StringPaint {
  inverter: string;
  tracker: number;
  ids: number[];
}

interface StringPaintState {
  paint: StringPaint | null;
  start: (inverter: string, tracker: number) => void;
  /** Adds a module at the end (a module already painted is ignored). */
  add: (id: number) => void;
  removeLast: () => void;
  cancel: () => void;
}

/** Shows the painted modules as the 3D selection (the selection colour marks them). */
function show(ids: number[]) {
  const editor = useViewStore.getState().editor;
  if (!editor) return;
  if (ids.length === 0) editor.clearSelection();
  else editor.select(ids);
}

export const useStringPaintStore = create<StringPaintState>()((set, get) => ({
  paint: null,
  start: (inverter, tracker) => {
    set({ paint: { inverter, tracker, ids: [] } });
    show([]);
  },
  add: (id) => {
    const p = get().paint;
    if (!p || p.ids.includes(id)) return;
    const ids = [...p.ids, id];
    set({ paint: { ...p, ids } });
    show(ids);
  },
  removeLast: () => {
    const p = get().paint;
    if (!p) return;
    const ids = p.ids.slice(0, -1);
    set({ paint: { ...p, ids } });
    show(ids);
  },
  cancel: () => {
    set({ paint: null });
    show([]);
  },
}));

/** Makes modules one locked string of a tracker (one undo step). */
export async function makeString(
  inverter: string,
  tracker: number,
  ids: number[],
  inPickOrder: boolean,
): Promise<void> {
  if (ids.length === 0) return;
  try {
    await runApplied('apply', () =>
      unwrap(api.wiringPaintString(inverter, tracker, ids, inPickOrder)),
    );
  } catch (e) {
    useToastStore.getState().push(toCommandError(e));
  }
}

/** Ends the painting: the modules clicked become the string (nothing when none). */
export async function finishPaint(): Promise<void> {
  const p = useStringPaintStore.getState().paint;
  if (!p) return;
  useStringPaintStore.getState().cancel();
  await makeString(p.inverter, p.tracker, p.ids, true);
}
