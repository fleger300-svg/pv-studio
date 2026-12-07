import { create } from 'zustand';

/** Inverter placement by clicking the ground in the 3D view (step 4). */
interface CablingState {
  /** Id of the inverter waiting for its click, or `null`. */
  placing: string | null;
  setPlacing: (id: string | null) => void;
}

export const useCablingStore = create<CablingState>()((set) => ({
  placing: null,
  setPlacing: (placing) => {
    set({ placing });
  },
}));
