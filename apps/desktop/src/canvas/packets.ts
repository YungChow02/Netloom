/**
 * Sobres animados que recorren los cables en modo simulación. Usa un pool de sprites y
 * limita los visibles: con tráfico masivo se dibuja una muestra, sin perder nada en la
 * línea de tiempo (docs/00-arquitectura.md, 7.6).
 */
import { Container, Sprite } from "pixi.js";
import type { Hop } from "../engine/types.ts";
import { type CanvasPalette, ENVELOPE_H, ENVELOPE_W, envelopeTexture } from "./textures.ts";

export const MAX_ENVELOPES = 300;

export class PacketView {
  readonly root = new Container({ label: "packets" });
  private readonly pool: Sprite[] = [];
  private palette: CanvasPalette;

  constructor(palette: CanvasPalette) {
    this.palette = palette;
  }

  setPalette(p: CanvasPalette): void {
    this.palette = p;
  }

  /**
   * Coloca los sobres para el instante virtual `nowNs`. Devuelve cuántos están en
   * movimiento (si hay alguno, el lienzo debe seguir pintando).
   */
  update(
    hops: readonly Hop[],
    nowNs: number,
    position: (id: string) => { x: number; y: number } | null,
  ): number {
    let used = 0;
    for (const h of hops) {
      if (used >= MAX_ENVELOPES) break;
      const a = position(h.from);
      const b = position(h.to);
      if (!a || !b) continue;
      const span = h.endNs - h.startNs || 1;
      const t = Math.max(0, Math.min(1, (nowNs - h.startNs) / span));
      const s = this.sprite(used++);
      // Curva suave: arranca y llega con algo de inercia.
      const e = t < 0.5 ? 2 * t * t : 1 - (-2 * t + 2) ** 2 / 2;
      s.position.set(a.x + (b.x - a.x) * e, a.y + (b.y - a.y) * e);
      s.tint = h.protocol === "arp" ? this.palette.arp : this.palette.icmp;
      s.visible = true;
    }
    for (let i = used; i < this.pool.length; i++) {
      const s = this.pool[i];
      if (s) s.visible = false;
    }
    return used;
  }

  private sprite(i: number): Sprite {
    let s = this.pool[i];
    if (!s) {
      s = new Sprite({ texture: envelopeTexture(), anchor: 0.5 });
      s.width = ENVELOPE_W * 1.4;
      s.height = ENVELOPE_H * 1.4;
      this.pool.push(s);
      this.root.addChild(s);
    }
    return s;
  }

  destroy(): void {
    this.root.destroy({ children: true });
    this.pool.length = 0;
  }
}
