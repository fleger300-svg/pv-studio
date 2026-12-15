import { create } from 'zustand';
import type { RouteKind } from '../bindings';

type P3 = [number, number, number];

/** A cable route being drawn in the 3D view. */
export interface RouteDraft {
  inverter: string;
  kind: RouteKind;
  /** Points clicked so far (world ENU, m). */
  points: P3[];
}

/** Clicks in the 3D view at step 4: inverter and board placement, routes drawn by hand. */
interface CablingState {
  /** Id of the inverter waiting for its click, or `null`. */
  placing: string | null;
  setPlacing: (id: string | null) => void;
  /** The main board waits for its click. */
  placingBoard: boolean;
  setPlacingBoard: (on: boolean) => void;
  /** The route being drawn, or `null`. */
  draft: RouteDraft | null;
  startDraft: (inverter: string, kind: RouteKind) => void;
  setDraftPoints: (points: P3[]) => void;
  cancelDraft: () => void;
}

export const useCablingStore = create<CablingState>()((set) => ({
  placing: null,
  setPlacing: (placing) => {
    set({ placing, placingBoard: false, draft: null });
  },
  placingBoard: false,
  setPlacingBoard: (placingBoard) => {
    set({ placingBoard, placing: null, draft: null });
  },
  draft: null,
  startDraft: (inverter, kind) => {
    set({ draft: { inverter, kind, points: [] }, placing: null, placingBoard: false });
  },
  setDraftPoints: (points) => {
    set((s) => (s.draft ? { draft: { ...s.draft, points } } : {}));
  },
  cancelDraft: () => {
    set({ draft: null });
  },
}));
