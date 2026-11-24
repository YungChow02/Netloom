/**
 * Edición directa sobre el lienzo con el botón izquierdo:
 * - Seleccionar: clic (Mayús alterna), marco de selección en vacío, arrastrar para mover
 *   con guías magnéticas de alineación, doble clic para abrir la consola.
 * - Conectar: clic en origen y clic en destino; se eligen puertos libres y el cable.
 * Teclado (con el lienzo enfocado): Supr borra, Esc cancela, V/C cambian de herramienta,
 * Ctrl+A selecciona todo, «.» y «,» recorren los dispositivos, las flechas mueven la
 * selección, Intro abre la consola, L abre el diálogo de conexión y «?» la ayuda.
 */
import { connect, deleteElements, nudge, setPositions } from "../model/actions.ts";
import { useDocument } from "../store/document.ts";
import { useEditor } from "../store/editor.ts";
import { screenToWorld, worldToScreen } from "./camera.ts";
import type { CameraController } from "./controller.ts";
import { normRect, type Rect, snapToGuides } from "./geometry.ts";
import type { TopologyView } from "./topology.ts";

/** Paso de las flechas al mover dispositivos (con Mayús, el largo). */
const NUDGE = 8;
const NUDGE_FAR = 40;
/** Margen (px) dentro del que un dispositivo se considera visible al recorrerlos con . y ,. */
const REVEAL_MARGIN = 48;

/** Distancia (en píxeles de pantalla) a la que una guía "atrae" al dispositivo. */
export const SNAP_PX = 8;

export interface Overlay {
  marquee: Rect | null;
  /** Líneas guía en coordenadas de mundo: verticales (x) y horizontales (y). */
  guides: { x: number | null; y: number | null };
  /** Cable provisional del modo conectar: origen y cursor. */
  rubber: { from: { x: number; y: number }; to: { x: number; y: number } } | null;
}

export interface InteractionHost {
  element: HTMLElement;
  controller: CameraController;
  topology: TopologyView;
  setOverlay(o: Overlay): void;
  notify(kind: "connect-failed", reason: string): void;
}

type Gesture =
  | { kind: "none" }
  | {
      kind: "move";
      id: number;
      key: string;
      primary: string;
      start: { x: number; y: number };
      origins: Map<string, { x: number; y: number }>;
      moved: boolean;
    }
  | { kind: "marquee"; id: number; start: { x: number; y: number }; additive: boolean };

let gestureCounter = 0;

export class Interaction {
  private gesture: Gesture = { kind: "none" };
  private connectFrom: string | null = null;
  private readonly abort = new AbortController();
  private overlay: Overlay = { marquee: null, guides: { x: null, y: null }, rubber: null };

  constructor(private readonly host: InteractionHost) {
    const el = host.element;
    const o = { signal: this.abort.signal };
    el.addEventListener("pointerdown", this.onDown, o);
    el.addEventListener("pointermove", this.onMove, o);
    el.addEventListener("pointerup", this.onUp, o);
    el.addEventListener("pointercancel", this.onCancel, o);
    el.addEventListener("dblclick", this.onDoubleClick, o);
    el.addEventListener("keydown", this.onKey, o);
    // Cambiar de herramienta cancela una conexión a medias.
    const unsub = useEditor.subscribe((s, prev) => {
      if (s.tool !== prev.tool) this.cancelConnect();
    });
    this.abort.signal.addEventListener("abort", unsub);
  }

  destroy(): void {
    this.abort.abort();
  }

  private world(e: { clientX: number; clientY: number }) {
    const r = this.host.element.getBoundingClientRect();
    return screenToWorld(this.host.controller.camera, e.clientX - r.left, e.clientY - r.top);
  }

  private setOverlay(patch: Partial<Overlay>): void {
    this.overlay = { ...this.overlay, ...patch };
    this.host.setOverlay(this.overlay);
  }

  private cancelConnect(): void {
    this.connectFrom = null;
    if (this.overlay.rubber) this.setOverlay({ rubber: null });
  }

  private readonly onDown = (e: PointerEvent) => {
    if (e.button !== 0 || this.host.controller.isPanGesture(e)) return;
    const el = this.host.element;
    el.focus({ preventScroll: true });
    const w = this.world(e);
    const topo = this.host.topology;
    const editor = useEditor.getState();
    const hit = topo.hitDevice(w.x, w.y);

    if (editor.tool === "connect") {
      if (!hit) {
        this.cancelConnect();
        return;
      }
      if (!this.connectFrom) {
        this.connectFrom = hit;
        editor.select([hit]);
        const c = topo.center(hit);
        if (c) this.setOverlay({ rubber: { from: c, to: w } });
        return;
      }
      const from = this.connectFrom;
      this.cancelConnect();
      if (from === hit) return;
      const res = connect(from, hit);
      if (res.ok) editor.selectLink(res.linkId);
      else this.host.notify("connect-failed", res.reason);
      return;
    }

    if (hit) {
      if (e.shiftKey) {
        editor.select([hit], "toggle");
        if (!useEditor.getState().selection.includes(hit)) return;
      } else if (!editor.selection.includes(hit)) {
        editor.select([hit]);
      }
      const doc = useDocument.getState().doc;
      const origins = new Map<string, { x: number; y: number }>();
      for (const id of useEditor.getState().selection) {
        const d = doc.devices[id];
        if (d) origins.set(id, { ...d.position });
      }
      this.gesture = {
        kind: "move",
        id: e.pointerId,
        key: `move-${++gestureCounter}`,
        primary: hit,
        start: w,
        origins,
        moved: false,
      };
      el.setPointerCapture(e.pointerId);
      return;
    }

    const link = topo.hitLink(w.x, w.y, 6 / this.host.controller.camera.zoom);
    if (link) {
      editor.selectLink(link);
      return;
    }
    if (!e.shiftKey) editor.clearSelection();
    this.gesture = { kind: "marquee", id: e.pointerId, start: w, additive: e.shiftKey };
    el.setPointerCapture(e.pointerId);
  };

  private readonly onMove = (e: PointerEvent) => {
    const w = this.world(e);
    const g = this.gesture;
    if (this.connectFrom && this.overlay.rubber) {
      this.setOverlay({ rubber: { from: this.overlay.rubber.from, to: w } });
    }
    if (g.kind === "none") {
      const hit = this.host.topology.hitDevice(w.x, w.y);
      this.host.element.dataset["hover"] = hit ? "device" : "";
      return;
    }
    if (e.pointerId !== g.id) return;
    if (g.kind === "move") {
      let dx = w.x - g.start.x;
      let dy = w.y - g.start.y;
      if (!g.moved && Math.hypot(dx, dy) * this.host.controller.camera.zoom < 3) return;
      g.moved = true;
      const origin = g.origins.get(g.primary);
      let guides: Overlay["guides"] = { x: null, y: null };
      if (origin) {
        const others: { x: number; y: number }[] = [];
        for (const [id, p] of this.host.topology.positions())
          if (!g.origins.has(id)) others.push(p);
        const snapped = snapToGuides(
          { x: origin.x + dx, y: origin.y + dy },
          others,
          SNAP_PX / this.host.controller.camera.zoom,
        );
        dx = snapped.x - origin.x;
        dy = snapped.y - origin.y;
        guides = { x: snapped.guideX, y: snapped.guideY };
      }
      const next = new Map<string, { x: number; y: number }>();
      for (const [id, o] of g.origins) next.set(id, { x: o.x + dx, y: o.y + dy });
      setPositions(next, g.key);
      this.setOverlay({ guides });
      return;
    }
    const r = normRect(g.start, w);
    this.setOverlay({ marquee: r });
  };

  private readonly onUp = (e: PointerEvent) => {
    const g = this.gesture;
    if (g.kind === "none" || e.pointerId !== g.id) return;
    this.gesture = { kind: "none" };
    const el = this.host.element;
    if (el.hasPointerCapture(e.pointerId)) el.releasePointerCapture(e.pointerId);
    if (g.kind === "marquee") {
      const r = normRect(g.start, this.world(e));
      if (r.w > 2 || r.h > 2) {
        useEditor
          .getState()
          .select(this.host.topology.devicesIn(r), g.additive ? "add" : "replace");
      }
    }
    this.setOverlay({ marquee: null, guides: { x: null, y: null } });
  };

  private readonly onCancel = (e: PointerEvent) => {
    if (this.gesture.kind !== "none" && e.pointerId === this.gesture.id) {
      this.gesture = { kind: "none" };
      this.setOverlay({ marquee: null, guides: { x: null, y: null } });
    }
  };

  private readonly onDoubleClick = (e: MouseEvent) => {
    const w = this.world(e);
    const hit = this.host.topology.hitDevice(w.x, w.y);
    if (hit) useEditor.getState().openConsole(hit);
  };

  /** Centra la vista en el dispositivo si está fuera de la pantalla. */
  private reveal(id: string): void {
    const d = useDocument.getState().doc.devices[id];
    if (!d) return;
    const c = this.host.controller;
    const s = worldToScreen(c.camera, d.position.x, d.position.y);
    const el = this.host.element;
    const inside =
      s.x > REVEAL_MARGIN &&
      s.y > REVEAL_MARGIN &&
      s.x < el.clientWidth - REVEAL_MARGIN &&
      s.y < el.clientHeight - REVEAL_MARGIN;
    if (!inside) c.centerOn(d.position.x, d.position.y);
  }

  private readonly onKey = (e: KeyboardEvent) => {
    const editor = useEditor.getState();
    const mod = e.ctrlKey || e.metaKey;
    if ((e.key === "Delete" || e.key === "Backspace") && !mod) {
      e.preventDefault();
      deleteElements(editor.selection, editor.selectedLink ? [editor.selectedLink] : []);
      return;
    }
    if (e.key === "Escape") {
      if (this.connectFrom) this.cancelConnect();
      else if (editor.tool !== "select") editor.setTool("select");
      else editor.clearSelection();
      return;
    }
    if (mod && e.key.toLowerCase() === "a") {
      e.preventDefault();
      editor.select(Object.keys(useDocument.getState().doc.devices));
      return;
    }
    if (mod || e.altKey) return;
    const devices = Object.values(useDocument.getState().doc.devices);
    if (e.key === "." || e.key === ",") {
      // Recorre los dispositivos de izquierda a derecha y de arriba abajo.
      e.preventDefault();
      if (devices.length === 0) return;
      const order = devices
        .slice()
        .sort((a, b) => a.position.y - b.position.y || a.position.x - b.position.x)
        .map((d) => d.id);
      const cur = order.indexOf(editor.selection.at(-1) ?? "");
      const step = e.key === "." ? 1 : -1;
      const next =
        cur === -1
          ? step === 1
            ? 0
            : order.length - 1
          : (cur + step + order.length) % order.length;
      const id = order[next];
      if (id) {
        editor.select([id]);
        this.reveal(id);
      }
      return;
    }
    if (e.key.startsWith("Arrow") && editor.selection.length > 0) {
      e.preventDefault();
      const d = e.shiftKey ? NUDGE_FAR : NUDGE;
      const [dx, dy] =
        e.key === "ArrowLeft"
          ? [-d, 0]
          : e.key === "ArrowRight"
            ? [d, 0]
            : e.key === "ArrowUp"
              ? [0, -d]
              : [0, d];
      nudge(editor.selection, dx, dy);
      return;
    }
    if (e.key === "Enter" && editor.selection.length === 1) {
      e.preventDefault();
      const id = editor.selection[0];
      if (id) editor.openConsole(id);
      return;
    }
    if ((e.key === "l" || e.key === "L") && devices.length >= 2) {
      e.preventDefault();
      editor.setOverlay("connect");
      return;
    }
    if (e.key === "?") {
      e.preventDefault();
      editor.setOverlay("shortcuts");
      return;
    }
    if (e.key === "v" || e.key === "V") editor.setTool("select");
    if (e.key === "c" || e.key === "C") editor.setTool("connect");
  };
}
