import { create } from "zustand";

export interface CanvasCommands {
  zoomIn: () => void;
  zoomOut: () => void;
  resetView: () => void;
  /** Centro de la vista en coordenadas de mundo (para añadir dispositivos con un clic). */
  viewCenter: () => { x: number; y: number };
}

interface CanvasState {
  /** "webgpu" | "webgl" una vez iniciado el renderizador. */
  renderer: string | null;
  fps: number | null;
  /** Zoom actual (1 = 100 %), redondeado a 2 decimales para no re-renderizar en cada frame. */
  zoom: number;
  commands: CanvasCommands | null;
}

export const useCanvas = create<CanvasState>()(() => ({
  renderer: null,
  fps: null,
  zoom: 1,
  commands: null,
}));
