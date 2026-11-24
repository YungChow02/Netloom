/** Estado de la actividad: último resultado de la comprobación y modo de edición. */
import { create } from "zustand";
import { engineClient } from "../engine/client.ts";
import type { LabReport } from "../engine/types.ts";
import { reportError } from "../lib/errors.ts";
import { useDocument } from "./document.ts";

interface LabState {
  report: LabReport | null;
  /** Documento al que pertenece `report` (se descarta al abrir otro). */
  reportFor: string | null;
  checking: boolean;
  editing: boolean;
  check(): Promise<void>;
  setEditing(on: boolean): void;
}

export const useLab = create<LabState>()((set) => ({
  report: null,
  reportFor: null,
  checking: false,
  editing: false,
  async check() {
    const doc = useDocument.getState().doc;
    const client = engineClient();
    if (!doc.lab || !client) return;
    set({ checking: true });
    try {
      const r = await client.request({ t: "check-lab", lab: doc.lab });
      set({ report: r.report, reportFor: doc.meta.id });
    } catch (err) {
      reportError(err, "lab:check");
    } finally {
      set({ checking: false });
    }
  },
  setEditing(editing) {
    set({ editing });
  },
}));
