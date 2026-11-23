/**
 * Matemática de la cámara del lienzo, sin dependencias de DOM ni de PixiJS.
 *
 * Convención: `pantalla = mundo * zoom + (x, y)`.
 */

export interface Camera {
  x: number;
  y: number;
  zoom: number;
}

export const ZOOM_MIN = 0.1;
export const ZOOM_MAX = 4;
export const ZOOM_STEP = 1.2;

export const clampZoom = (z: number): number => Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, z));

export function screenToWorld(c: Camera, sx: number, sy: number): { x: number; y: number } {
  return { x: (sx - c.x) / c.zoom, y: (sy - c.y) / c.zoom };
}

export function worldToScreen(c: Camera, wx: number, wy: number): { x: number; y: number } {
  return { x: wx * c.zoom + c.x, y: wy * c.zoom + c.y };
}

/** Cambia el zoom manteniendo fijo el punto del mundo que está bajo (sx, sy). */
export function zoomAround(c: Camera, sx: number, sy: number, zoom: number): Camera {
  const z = clampZoom(zoom);
  const w = screenToWorld(c, sx, sy);
  return { zoom: z, x: sx - w.x * z, y: sy - w.y * z };
}

export function panBy(c: Camera, dx: number, dy: number): Camera {
  return { zoom: c.zoom, x: c.x + dx, y: c.y + dy };
}

/** Cámara que centra el origen del mundo en un viewport de `w` × `h` con zoom 1. */
export function homeCamera(w: number, h: number): Camera {
  return { x: w / 2, y: h / 2, zoom: 1 };
}

/**
 * Cámara que encuadra el rectángulo de mundo `b` en un viewport de `w` × `h`, sin pasar
 * del 100 % (una topología pequeña no se agiganta).
 */
export function fitCamera(
  b: { x: number; y: number; w: number; h: number },
  w: number,
  h: number,
): Camera {
  const zoom = clampZoom(Math.min(1, w / Math.max(1, b.w), h / Math.max(1, b.h)));
  return { zoom, x: w / 2 - (b.x + b.w / 2) * zoom, y: h / 2 - (b.y + b.h / 2) * zoom };
}

/**
 * Factor de zoom para un evento de rueda. Normaliza líneas y páginas a píxeles y limita
 * cada evento para que una rueda "rápida" no salte varios niveles de golpe.
 */
export function wheelZoomFactor(deltaY: number, deltaMode: number): number {
  const px = deltaMode === 1 ? deltaY * 16 : deltaMode === 2 ? deltaY * 800 : deltaY;
  const limited = Math.max(-240, Math.min(240, px));
  return Math.exp(-limited * 0.0015);
}

/**
 * Inercia tras soltar un arrastre. Estima la velocidad con las muestras de los últimos
 * 80 ms y la amortigua exponencialmente (constante de tiempo de 325 ms).
 */
export class Inertia {
  static readonly SAMPLE_WINDOW_MS = 80;
  static readonly TAU_MS = 325;
  static readonly MIN_SPEED = 0.02; // px/ms

  private samples: { dx: number; dy: number; t: number }[] = [];
  private vx = 0;
  private vy = 0;

  get active(): boolean {
    return this.vx !== 0 || this.vy !== 0;
  }

  track(dx: number, dy: number, t: number): void {
    this.samples.push({ dx, dy, t });
    const cutoff = t - Inertia.SAMPLE_WINDOW_MS * 2;
    while (this.samples.length > 0 && (this.samples[0]?.t ?? t) < cutoff) this.samples.shift();
  }

  /** Calcula la velocidad de salida. Devuelve true si hay inercia que aplicar. */
  release(t: number): boolean {
    const recent = this.samples.filter((s) => t - s.t <= Inertia.SAMPLE_WINDOW_MS);
    this.samples = [];
    const first = recent[0];
    const last = recent.at(-1);
    if (!first || !last || recent.length < 2) return this.stopAndReport();
    // El desplazamiento de la primera muestra ocurrió antes de su marca de tiempo,
    // así que se excluye: velocidad = Σ dx(muestras 2..n) / (t_n − t_1).
    const span = Math.max(16, last.t - first.t);
    let dx = 0;
    let dy = 0;
    for (const s of recent.slice(1)) {
      dx += s.dx;
      dy += s.dy;
    }
    this.vx = dx / span;
    this.vy = dy / span;
    if (Math.hypot(this.vx, this.vy) < Inertia.MIN_SPEED) return this.stopAndReport();
    return true;
  }

  /** Avanza `dtMs` y devuelve el desplazamiento a aplicar, o null si ya se detuvo. */
  step(dtMs: number): { dx: number; dy: number } | null {
    if (!this.active) return null;
    const dt = Math.min(dtMs, 64);
    const decay = Math.exp(-dt / Inertia.TAU_MS);
    // Integral exacta de v·e^(-t/τ) en el intervalo: τ·v·(1 − e^(−dt/τ)).
    const k = Inertia.TAU_MS * (1 - decay);
    const out = { dx: this.vx * k, dy: this.vy * k };
    this.vx *= decay;
    this.vy *= decay;
    if (Math.hypot(this.vx, this.vy) < Inertia.MIN_SPEED / 2) this.stop();
    return out;
  }

  stop(): void {
    this.vx = 0;
    this.vy = 0;
  }

  private stopAndReport(): false {
    this.stop();
    return false;
  }
}

/**
 * Animación suave de zoom hacia un objetivo, en espacio logarítmico para que acercar y
 * alejar se perciban simétricos. Constante de tiempo de 70 ms: llega en unos 250 ms.
 */
export class ZoomAnimator {
  static readonly TAU_MS = 70;
  private target: number | null = null;
  private anchor = { x: 0, y: 0 };

  get active(): boolean {
    return this.target !== null;
  }

  /** Multiplica el objetivo actual (o el zoom actual si no hay animación) por `factor`. */
  zoomBy(current: Camera, factor: number, ax: number, ay: number): void {
    const base = this.target ?? current.zoom;
    this.target = clampZoom(base * factor);
    this.anchor = { x: ax, y: ay };
  }

  step(c: Camera, dtMs: number): Camera {
    if (this.target === null) return c;
    const t = 1 - Math.exp(-Math.min(dtMs, 64) / ZoomAnimator.TAU_MS);
    const logZ = Math.log(c.zoom);
    const logT = Math.log(this.target);
    const next = Math.exp(logZ + (logT - logZ) * t);
    const done = Math.abs(logT - Math.log(next)) < 0.002;
    const z = done ? this.target : next;
    if (done) this.target = null;
    return zoomAround(c, this.anchor.x, this.anchor.y, z);
  }

  stop(): void {
    this.target = null;
  }
}
