/**
 * Documento abierto e historial de deshacer/rehacer.
 *
 * Cada cambio se registra como parches de Immer (ida y vuelta). Los gestos continuos
 * (arrastrar) se fusionan en un solo paso con `coalesceKey`. El historial no tiene límite
 * de pasos, pero sí de memoria (ver docs/00-arquitectura.md, 4.2): al superarlo se
 * descartan los pasos más antiguos.
 */
import type { ProjectFile } from "@netloom/schema-ts";
import { applyPatches, enablePatches, type Patch, produceWithPatches } from "immer";
import { create } from "zustand";
import { newProject } from "../model/catalog.ts";

enablePatches();

export const HISTORY_BUDGET_BYTES = 64 * 1024 * 1024;

export interface HistoryEntry {
  /** Clave i18n de la acción ("history.move", …). */
  label: string;
  patches: Patch[];
  inverse: Patch[];
  coalesceKey?: string;
  bytes: number;
}

interface DocState {
  doc: ProjectFile;
  /** Ruta del archivo en disco (null si nunca se guardó). */
  filePath: string | null;
  /** Revisión actual y la última guardada: si difieren, hay cambios sin guardar. */
  revision: number;
  savedRevision: number;
  past: HistoryEntry[];
  future: HistoryEntry[];
  historyBytes: number;
  /** El historial alcanzó el límite de memoria y se descartaron pasos antiguos. */
  historyTrimmed: boolean;
}

interface DocActions {
  /** Aplica un cambio con nombre. No hace nada si la receta no modifica el documento. */
  apply(label: string, recipe: (draft: ProjectFile) => void, opts?: { coalesceKey?: string }): void;
  undo(): void;
  redo(): void;
  /** Sustituye el documento completo (abrir, nuevo, recuperar). Vacía el historial. */
  replace(doc: ProjectFile, filePath: string | null, opts?: { dirty?: boolean }): void;
  markSaved(filePath: string): void;
}

export type DocumentStore = DocState & DocActions;

function estimateBytes(patches: Patch[], inverse: Patch[]): number {
  // JSON en UTF-16: 2 bytes por carácter.
  return (JSON.stringify(patches).length + JSON.stringify(inverse).length) * 2;
}

export function createDocumentStore(initial: ProjectFile, budget = HISTORY_BUDGET_BYTES) {
  return create<DocumentStore>()((set, get) => ({
    doc: initial,
    filePath: null,
    revision: 0,
    savedRevision: 0,
    past: [],
    future: [],
    historyBytes: 0,
    historyTrimmed: false,

    apply(label, recipe, opts = {}) {
      const s = get();
      const [next, patches, inverse] = produceWithPatches(s.doc, recipe);
      if (patches.length === 0) return;
      const past = s.past.slice();
      let bytes = s.historyBytes;
      const last = past.at(-1);
      if (opts.coalesceKey && last?.coalesceKey === opts.coalesceKey && s.future.length === 0) {
        bytes -= last.bytes;
        const merged: HistoryEntry = {
          ...last,
          patches: [...last.patches, ...patches],
          inverse: [...inverse, ...last.inverse],
          bytes: 0,
        };
        merged.bytes = estimateBytes(merged.patches, merged.inverse);
        past[past.length - 1] = merged;
        bytes += merged.bytes;
      } else {
        const entry: HistoryEntry = {
          label,
          patches,
          inverse,
          bytes: estimateBytes(patches, inverse),
          ...(opts.coalesceKey ? { coalesceKey: opts.coalesceKey } : {}),
        };
        past.push(entry);
        bytes += entry.bytes;
      }
      for (const f of s.future) bytes -= f.bytes;
      let trimmed = s.historyTrimmed;
      while (bytes > budget && past.length > 1) {
        const dropped = past.shift();
        bytes -= dropped?.bytes ?? 0;
        trimmed = true;
      }
      set({
        doc: next,
        past,
        future: [],
        historyBytes: bytes,
        historyTrimmed: trimmed,
        revision: s.revision + 1,
      });
    },

    undo() {
      const s = get();
      const entry = s.past.at(-1);
      if (!entry) return;
      set({
        doc: applyPatches(s.doc, entry.inverse),
        past: s.past.slice(0, -1),
        future: [entry, ...s.future],
        revision: s.revision + 1,
      });
    },

    redo() {
      const s = get();
      const entry = s.future[0];
      if (!entry) return;
      // Tras rehacer, un gesto nuevo no debe fusionarse con este paso.
      const { coalesceKey: _drop, ...plain } = entry;
      set({
        doc: applyPatches(s.doc, entry.patches),
        past: [...s.past, plain],
        future: s.future.slice(1),
        revision: s.revision + 1,
      });
    },

    replace(doc, filePath, opts = {}) {
      const s = get();
      const revision = s.revision + 1;
      set({
        doc,
        filePath,
        revision,
        savedRevision: opts.dirty ? -1 : revision,
        past: [],
        future: [],
        historyBytes: 0,
        historyTrimmed: false,
      });
    },

    markSaved(filePath) {
      set((s) => ({ filePath, savedRevision: s.revision }));
    },
  }));
}

export const APP_VERSION = "0.1.0";

export const useDocument = createDocumentStore(newProject("es", "", APP_VERSION));

export function isDirty(s: DocState): boolean {
  return s.revision !== s.savedRevision;
}
