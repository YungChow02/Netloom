/**
 * Vista de la topología en PixiJS: dispositivos (sprite + etiqueta), cables con puntos de
 * estado en cada extremo, selección y etiquetas de puerto. También resuelve qué hay bajo
 * el cursor (hit-testing en coordenadas de mundo, sin el sistema de eventos de Pixi, que
 * a esta escala es más lento que un recorrido lineal).
 */
import { glyphFor, type ThemeName } from "@netloom/design-system";
import type { Device, Link, ProjectFile } from "@netloom/schema-ts";
import { BitmapText, Container, Graphics, Sprite } from "pixi.js";
import type { LinkInfo, WifiLink } from "../engine/types.ts";
import { distToSegment, type Rect } from "./geometry.ts";
import { type CanvasPalette, deviceTexture, TILE } from "./textures.ts";

interface Node {
  device: Device;
  sprite: Sprite;
  label: BitmapText;
}

const LABEL_STYLE = {
  fontFamily: "Inter Variable, Segoe UI, sans-serif",
  fontSize: 12,
  fill: 0xffffff,
};
const PORT_STYLE = {
  fontFamily: "Inter Variable, Segoe UI, sans-serif",
  fontSize: 9,
  fill: 0xffffff,
};
/** Distancia del punto de estado al centro del dispositivo. */
const DOT_OFFSET = TILE / 2 + 9;
/** A partir de este zoom se muestran los nombres de puerto. */
export const PORT_LABEL_ZOOM = 1.15;

export class TopologyView {
  readonly root = new Container({ label: "topology" });
  private readonly linkLines = new Graphics();
  private readonly linkDots = new Graphics();
  private readonly selectionG = new Graphics();
  private readonly nodesC = new Container({ label: "devices" });
  private readonly portLabelsC = new Container({ label: "port-labels", visible: false });
  private readonly portLabels: BitmapText[] = [];
  private nodes = new Map<string, Node>();
  private doc: ProjectFile | null = null;
  private links: Record<string, LinkInfo> = {};
  private wireless: WifiLink[] = [];
  private selection = new Set<string>();
  private selectedLink: string | null = null;
  private palette: CanvasPalette;
  private theme: ThemeName;
  private zoom = 1;

  constructor(theme: ThemeName, palette: CanvasPalette) {
    this.theme = theme;
    this.palette = palette;
    this.root.addChild(
      this.linkLines,
      this.linkDots,
      this.selectionG,
      this.nodesC,
      this.portLabelsC,
    );
  }

  setTheme(theme: ThemeName, palette: CanvasPalette): void {
    this.theme = theme;
    this.palette = palette;
    for (const n of this.nodes.values()) {
      n.sprite.texture = deviceTexture(glyphFor(n.device.kind), theme);
      n.label.tint = palette.label;
    }
    for (const l of this.portLabels) l.tint = palette.link;
    this.redrawLinks();
    this.redrawSelection();
  }

  /** Sincroniza con el documento comparando por identidad (Immer comparte lo no cambiado). */
  setDocument(doc: ProjectFile): void {
    const t0 = performance.now();
    const prev = this.doc;
    this.doc = doc;
    if (!prev || prev.devices !== doc.devices) {
      for (const [id, n] of this.nodes) {
        if (!doc.devices[id]) {
          n.sprite.destroy();
          n.label.destroy();
          this.nodes.delete(id);
        }
      }
      for (const d of Object.values(doc.devices)) {
        const n = this.nodes.get(d.id);
        if (!n) {
          const sprite = new Sprite({
            texture: deviceTexture(glyphFor(d.kind), this.theme),
            anchor: 0.5,
          });
          sprite.width = TILE;
          sprite.height = TILE;
          const label = new BitmapText({
            text: d.name,
            style: LABEL_STYLE,
            anchor: { x: 0.5, y: 0 },
          });
          label.tint = this.palette.label;
          sprite.alpha = d.powered ? 1 : 0.45;
          this.nodesC.addChild(sprite, label);
          this.nodes.set(d.id, { device: d, sprite, label });
          this.place(d.id);
        } else if (n.device !== d) {
          if (n.device.name !== d.name) n.label.text = d.name;
          if (n.device.kind !== d.kind)
            n.sprite.texture = deviceTexture(glyphFor(d.kind), this.theme);
          n.device = d;
          n.sprite.alpha = d.powered ? 1 : 0.45;
          this.place(d.id);
        }
      }
    }
    const t1 = performance.now();
    this.redrawLinks();
    this.redrawSelection();
    performance.measure("nl:topology:nodes", { start: t0, end: t1 });
    performance.measure("nl:topology:links", { start: t1 });
  }

  private place(id: string): void {
    const n = this.nodes.get(id);
    if (!n) return;
    const { x, y } = n.device.position;
    n.sprite.position.set(x, y);
    n.label.position.set(x, y + TILE / 2 + 5);
  }

  setLinkStates(links: Record<string, LinkInfo>): void {
    if (links === this.links) return;
    this.links = links;
    this.redrawLinks();
  }

  setWireless(links: WifiLink[]): void {
    if (links === this.wireless) return;
    this.wireless = links;
    this.redrawLinks();
  }

  setSelection(selection: string[], selectedLink: string | null): void {
    this.selection = new Set(selection);
    this.selectedLink = selectedLink;
    this.redrawLinks();
    this.redrawSelection();
  }

  setZoom(zoom: number): void {
    const wasVisible = this.zoom >= PORT_LABEL_ZOOM;
    this.zoom = zoom;
    const visible = zoom >= PORT_LABEL_ZOOM;
    if (visible !== wasVisible) {
      this.portLabelsC.visible = visible;
      if (visible) this.redrawLinks();
    }
  }

  center(id: string): { x: number; y: number } | null {
    return this.nodes.get(id)?.device.position ?? null;
  }

  private endpoints(l: Link) {
    const a = this.nodes.get(l.a.device)?.device.position;
    const b = this.nodes.get(l.b.device)?.device.position;
    return a && b ? { a, b } : null;
  }

  private redrawLinks(): void {
    const doc = this.doc;
    const lines = this.linkLines;
    const dots = this.linkDots;
    lines.clear();
    dots.clear();
    if (!doc) return;
    const p = this.palette;
    const byColor = new Map<number, [number, number][]>();
    const dashed: [number, number, number, number][] = [];
    const fiber: [number, number, number, number][] = [];
    const serial: [number, number, number, number][] = [];
    const showPorts = this.zoom >= PORT_LABEL_ZOOM;
    let portIdx = 0;
    let solidCount = 0;
    let selectedSeg: [number, number, number, number] | null = null;
    for (const l of Object.values(doc.links)) {
      const e = this.endpoints(l);
      if (!e) continue;
      const { a, b } = e;
      if (l.id === this.selectedLink) selectedSeg = [a.x, a.y, b.x, b.y];
      if (l.cable === "copper-cross") {
        dashed.push([a.x, a.y, b.x, b.y]);
      } else if (l.cable === "fiber") {
        fiber.push([a.x, a.y, b.x, b.y]);
      } else if (l.cable === "serial-dce-dte") {
        serial.push([a.x, a.y, b.x, b.y]);
      } else {
        lines.moveTo(a.x, a.y).lineTo(b.x, b.y);
        solidCount++;
      }
      const len = Math.hypot(b.x - a.x, b.y - a.y) || 1;
      const ux = (b.x - a.x) / len;
      const uy = (b.y - a.y) / len;
      const info = this.links[l.id];
      const base =
        info?.state === "up" ? p.up : info?.state === "negotiating" ? p.negotiating : p.down;
      // Un extremo de switch que el árbol de expansión no deja reenviar se ve en ámbar.
      const end = (stp: string | undefined) =>
        info?.state === "up" && stp && stp !== "forwarding" ? p.negotiating : base;
      if (len > DOT_OFFSET * 2) {
        for (const [color, x, y] of [
          [end(info?.stpA), a.x + ux * DOT_OFFSET, a.y + uy * DOT_OFFSET],
          [end(info?.stpB), b.x - ux * DOT_OFFSET, b.y - uy * DOT_OFFSET],
        ] as const) {
          const list = byColor.get(color) ?? [];
          list.push([x, y]);
          byColor.set(color, list);
        }
      }
      if (showPorts && len > DOT_OFFSET * 3) {
        const off = DOT_OFFSET + 16;
        for (const [pt, port, sign] of [
          [a, l.a.port, 1],
          [b, l.b.port, -1],
        ] as const) {
          const label = this.portLabel(portIdx++);
          label.text = port;
          label.position.set(pt.x + ux * off * sign, pt.y + uy * off * sign - 12);
        }
      }
    }
    if (solidCount > 0) lines.stroke({ width: 2, color: p.link, alpha: 0.85 });
    for (const [x1, y1, x2, y2] of dashed) dashLine(lines, x1, y1, x2, y2, 7, 5);
    if (dashed.length) lines.stroke({ width: 2, color: p.link, alpha: 0.85 });
    // Fibra: trazo grueso. Serie: guion corto.
    for (const [x1, y1, x2, y2] of fiber) lines.moveTo(x1, y1).lineTo(x2, y2);
    if (fiber.length) lines.stroke({ width: 4, color: p.link, alpha: 0.6 });
    for (const [x1, y1, x2, y2] of serial) dashLine(lines, x1, y1, x2, y2, 3, 3);
    if (serial.length) lines.stroke({ width: 2.5, color: p.link, alpha: 0.9 });
    // Radio: puntos finos del color del estado de la asociación.
    for (const state of ["up", "negotiating", "down"] as const) {
      let any = false;
      for (const w of this.wireless) {
        if (w.state !== state) continue;
        const a = this.nodes.get(w.station)?.device.position;
        const b = this.nodes.get(w.ap)?.device.position;
        if (!a || !b) continue;
        dashLine(lines, a.x, a.y, b.x, b.y, 2, 5);
        any = true;
      }
      if (any) {
        const color = state === "up" ? p.up : state === "negotiating" ? p.negotiating : p.down;
        lines.stroke({ width: 2, color, alpha: 0.9 });
      }
    }
    if (selectedSeg) {
      const [x1, y1, x2, y2] = selectedSeg;
      lines.moveTo(x1, y1).lineTo(x2, y2).stroke({ width: 4, color: p.accent, alpha: 0.9 });
    }
    for (const [color, pts] of byColor) {
      if (!pts.length) continue;
      for (const [x, y] of pts) dots.circle(x, y, 4.5);
      dots.fill({ color });
    }
    for (let i = portIdx; i < this.portLabels.length; i++) {
      const lbl = this.portLabels[i];
      if (lbl) lbl.visible = false;
    }
  }

  private portLabel(i: number): BitmapText {
    let l = this.portLabels[i];
    if (!l) {
      l = new BitmapText({ text: "", style: PORT_STYLE, anchor: 0.5 });
      l.tint = this.palette.link;
      this.portLabels.push(l);
      this.portLabelsC.addChild(l);
    }
    l.visible = true;
    return l;
  }

  private redrawSelection(): void {
    const g = this.selectionG;
    g.clear();
    if (this.selection.size === 0) return;
    const half = TILE / 2 + 5;
    for (const id of this.selection) {
      const pos = this.nodes.get(id)?.device.position;
      if (pos) g.roundRect(pos.x - half, pos.y - half, half * 2, half * 2, 15);
    }
    g.stroke({ width: 2.5, color: this.palette.accent });
    for (const id of this.selection) {
      const pos = this.nodes.get(id)?.device.position;
      if (pos) g.roundRect(pos.x - half, pos.y - half, half * 2, half * 2, 15);
    }
    g.fill({ color: this.palette.accent, alpha: 0.08 });
  }

  /** Dispositivo bajo el punto (el de encima si se solapan). */
  hitDevice(x: number, y: number): string | null {
    const half = TILE / 2 + 2;
    let hit: string | null = null;
    for (const [id, n] of this.nodes) {
      const p = n.device.position;
      if (Math.abs(x - p.x) <= half && Math.abs(y - p.y) <= half + 14) hit = id;
    }
    return hit;
  }

  hitLink(x: number, y: number, tolerance: number): string | null {
    const doc = this.doc;
    if (!doc) return null;
    let best: string | null = null;
    let bestD = tolerance;
    for (const l of Object.values(doc.links)) {
      const e = this.endpoints(l);
      if (!e) continue;
      const d = distToSegment(x, y, e.a.x, e.a.y, e.b.x, e.b.y);
      if (d <= bestD) {
        bestD = d;
        best = l.id;
      }
    }
    return best;
  }

  /** Dispositivos cuyo centro cae dentro del rectángulo. */
  devicesIn(r: Rect): string[] {
    const out: string[] = [];
    for (const [id, n] of this.nodes) {
      const p = n.device.position;
      if (p.x >= r.x && p.x <= r.x + r.w && p.y >= r.y && p.y <= r.y + r.h) out.push(id);
    }
    return out;
  }

  /** Rectángulo que contiene todos los dispositivos, o null si no hay ninguno. */
  bounds(): Rect | null {
    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;
    for (const n of this.nodes.values()) {
      const { x, y } = n.device.position;
      minX = Math.min(minX, x);
      minY = Math.min(minY, y);
      maxX = Math.max(maxX, x);
      maxY = Math.max(maxY, y);
    }
    if (minX === Infinity) return null;
    const pad = TILE;
    return { x: minX - pad, y: minY - pad, w: maxX - minX + pad * 2, h: maxY - minY + pad * 2 };
  }

  /** Posiciones de todos los dispositivos (para el minimapa y las guías). */
  positions(): IterableIterator<[string, { x: number; y: number }]> {
    const it = this.nodes.entries();
    return (function* () {
      for (const [id, n] of it) yield [id, n.device.position] as [string, { x: number; y: number }];
    })();
  }

  destroy(): void {
    this.root.destroy({ children: true });
    this.nodes.clear();
  }
}

function dashLine(
  g: Graphics,
  x1: number,
  y1: number,
  x2: number,
  y2: number,
  dash: number,
  gap: number,
): void {
  const len = Math.hypot(x2 - x1, y2 - y1);
  if (len === 0) return;
  const ux = (x2 - x1) / len;
  const uy = (y2 - y1) / len;
  for (let d = 0; d < len; d += dash + gap) {
    const e = Math.min(d + dash, len);
    g.moveTo(x1 + ux * d, y1 + uy * d).lineTo(x1 + ux * e, y1 + uy * e);
  }
}
