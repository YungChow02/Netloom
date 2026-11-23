import { create } from "zustand";

interface DiagnosticsState {
  /** Cuando es true, la región del lienzo lanza un error de prueba al renderizar. */
  crashCanvas: boolean;
  triggerCanvasCrash: () => void;
  clear: () => void;
}

export const useDiagnostics = create<DiagnosticsState>()((set) => ({
  crashCanvas: false,
  triggerCanvasCrash: () => set({ crashCanvas: true }),
  clear: () => set({ crashCanvas: false }),
}));
