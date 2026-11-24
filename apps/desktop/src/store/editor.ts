/** Estado del editor: selección, herramienta activa y paneles. No entra en el historial. */
import { create } from "zustand";

export type Tool = "select" | "connect";
export type BottomTab = "console" | "simulation" | "browser" | "lab";
/** Ventana flotante abierta (solo una a la vez). */
export type Overlay = "templates" | "export" | "palette" | "connect" | "shortcuts";

interface EditorState {
  /** Dispositivos seleccionados. */
  selection: string[];
  /** Enlace seleccionado (excluyente con la selección de dispositivos). */
  selectedLink: string | null;
  tool: Tool;
  bottomTab: BottomTab;
  bottomOpen: boolean;
  /** Dispositivo cuya consola está abierta. */
  consoleDevice: string | null;
  overlay: Overlay | null;
}

interface EditorActions {
  select(ids: string[], mode?: "replace" | "toggle" | "add"): void;
  selectLink(id: string | null): void;
  clearSelection(): void;
  setTool(t: Tool): void;
  openBottom(tab: BottomTab): void;
  toggleBottom(): void;
  openConsole(device: string): void;
  setOverlay(o: Overlay | null): void;
  /** Quita de la selección los elementos que ya no existen. */
  prune(devices: Set<string>, links: Set<string>): void;
}

export const useEditor = create<EditorState & EditorActions>()((set) => ({
  selection: [],
  selectedLink: null,
  tool: "select",
  bottomTab: "simulation",
  bottomOpen: true,
  consoleDevice: null,
  overlay: null,

  setOverlay(overlay) {
    set({ overlay });
  },
  select(ids, mode = "replace") {
    set((s) => {
      if (mode === "replace") return { selection: [...new Set(ids)], selectedLink: null };
      const cur = new Set(s.selection);
      for (const id of ids) {
        if (mode === "toggle" && cur.has(id)) cur.delete(id);
        else cur.add(id);
      }
      return { selection: [...cur], selectedLink: null };
    });
  },
  selectLink(id) {
    set({ selectedLink: id, selection: [] });
  },
  clearSelection() {
    set({ selection: [], selectedLink: null });
  },
  setTool(tool) {
    set({ tool });
  },
  openBottom(tab) {
    set({ bottomTab: tab, bottomOpen: true });
  },
  toggleBottom() {
    set((s) => ({ bottomOpen: !s.bottomOpen }));
  },
  openConsole(device) {
    set({ consoleDevice: device, bottomTab: "console", bottomOpen: true });
  },
  prune(devices, links) {
    set((s) => {
      const selection = s.selection.filter((id) => devices.has(id));
      const selectedLink = s.selectedLink && links.has(s.selectedLink) ? s.selectedLink : null;
      const consoleDevice =
        s.consoleDevice && devices.has(s.consoleDevice) ? s.consoleDevice : null;
      if (
        selection.length === s.selection.length &&
        selectedLink === s.selectedLink &&
        consoleDevice === s.consoleDevice
      ) {
        return {};
      }
      return { selection, selectedLink, consoleDevice };
    });
  },
}));
