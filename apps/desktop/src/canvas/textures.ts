/**
 * Paleta del lienzo y texturas rasterizadas. Las texturas se generan una vez por tema
 * con Canvas 2D (a resolución alta para verse nítidas con zoom) y se comparten.
 */
import {
  GLYPHS,
  type GlyphName,
  hexToNumber,
  type ProtocolName,
  protocolColors,
  type ThemeName,
  themes,
} from "@netloom/design-system";
import { CanvasSource, Texture } from "pixi.js";

/** Lado del icono de dispositivo en unidades de mundo. */
export const TILE = 52;
/** Resolución de las texturas respecto a las unidades de mundo (zoom máximo = 4). */
const RES = 4;

export interface CanvasPalette {
  bg: number;
  grid: number;
  label: number;
  link: number;
  accent: number;
  up: number;
  down: number;
  negotiating: number;
  /** Color de cada protocolo (sobres). */
  proto: Record<ProtocolName, number>;
}

export function paletteFor(theme: ThemeName): CanvasPalette {
  const t = themes[theme];
  return {
    bg: hexToNumber(t["canvas-bg"]),
    grid: hexToNumber(t["canvas-grid"]),
    label: hexToNumber(t.text),
    link: hexToNumber(t["text-subtle"]),
    accent: hexToNumber(t["focus-ring"]),
    up: hexToNumber(t["link-up"]),
    down: hexToNumber(t["link-down"]),
    negotiating: hexToNumber(t["link-negotiating"]),
    proto: Object.fromEntries(
      Object.entries(protocolColors[theme]).map(([k, v]) => [k, hexToNumber(v)]),
    ) as Record<ProtocolName, number>,
  };
}

function canvas(w: number, h: number): [HTMLCanvasElement, CanvasRenderingContext2D | null] {
  const c = document.createElement("canvas");
  c.width = Math.ceil(w * RES);
  c.height = Math.ceil(h * RES);
  const g = c.getContext("2d");
  g?.scale(RES, RES);
  return [c, g];
}

const deviceCache = new Map<string, Texture>();

/** Icono de dispositivo: baldosa redondeada con el glifo encima. */
export function deviceTexture(glyph: GlyphName, theme: ThemeName): Texture {
  const key = `${glyph}|${theme}`;
  const hit = deviceCache.get(key);
  if (hit) return hit;
  const t = themes[theme];
  const [c, g] = canvas(TILE, TILE);
  if (g) {
    g.beginPath();
    g.roundRect(1, 1, TILE - 2, TILE - 2, 12);
    g.fillStyle = t["surface-raised"];
    g.fill();
    g.lineWidth = 1.5;
    g.strokeStyle = t["border-strong"];
    g.stroke();
    const size = TILE * 0.6;
    const scale = size / 24;
    g.save();
    g.translate((TILE - size) / 2, (TILE - size) / 2);
    g.scale(scale, scale);
    g.lineWidth = 1.6;
    g.lineCap = "round";
    g.lineJoin = "round";
    g.strokeStyle = t.text;
    for (const d of GLYPHS[glyph]) g.stroke(new Path2D(d));
    g.restore();
  }
  const tex = new Texture({ source: new CanvasSource({ resource: c, resolution: RES }) });
  deviceCache.set(key, tex);
  return tex;
}

export const ENVELOPE_W = 16;
export const ENVELOPE_H = 11;
let envelope: Texture | null = null;

/** Sobre blanco con solapa gris: se tiñe con el color del protocolo. */
export function envelopeTexture(): Texture {
  if (envelope) return envelope;
  const [c, g] = canvas(ENVELOPE_W, ENVELOPE_H);
  if (g) {
    g.beginPath();
    g.roundRect(0.75, 0.75, ENVELOPE_W - 1.5, ENVELOPE_H - 1.5, 2);
    g.fillStyle = "#ffffff";
    g.fill();
    g.beginPath();
    g.moveTo(1.5, 1.5);
    g.lineTo(ENVELOPE_W / 2, ENVELOPE_H * 0.6);
    g.lineTo(ENVELOPE_W - 1.5, 1.5);
    g.lineWidth = 1.2;
    g.strokeStyle = "#7a7a7a";
    g.stroke();
  }
  envelope = new Texture({ source: new CanvasSource({ resource: c, resolution: RES }) });
  return envelope;
}
