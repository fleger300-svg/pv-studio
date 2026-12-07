import { create } from 'zustand';
import type { Engine } from '../bindings';

const KEY = 'pv.assistantEngine';

function initial(): Engine {
  try {
    const raw = localStorage.getItem(KEY);
    if (raw) {
      const e = JSON.parse(raw) as { kind?: unknown; model?: unknown };
      if (e.kind === 'anthropic') return { kind: 'anthropic' };
      if (e.kind === 'local' && typeof e.model === 'string')
        return { kind: 'local', model: e.model };
      if (e.kind === 'ollamaCloud' && typeof e.model === 'string')
        return { kind: 'ollamaCloud', model: e.model };
    }
  } catch {
    // Per-computer preference only.
  }
  return { kind: 'anthropic' };
}

/**
 * Which model the assistant uses on this computer: Claude (API key), a local Ollama model, or a
 * model of the user's Ollama Cloud plan (Ollama key).
 */
interface EngineState {
  engine: Engine;
  setEngine: (engine: Engine) => void;
}

export const useEngineStore = create<EngineState>()((set) => ({
  engine: initial(),
  setEngine: (engine) => {
    try {
      localStorage.setItem(KEY, JSON.stringify(engine));
    } catch {
      // Per-computer preference only.
    }
    set({ engine });
  },
}));
