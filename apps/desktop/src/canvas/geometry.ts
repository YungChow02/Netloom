/** Geometría pura del lienzo (sin PixiJS ni DOM), fácil de probar. */

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export function distToSegment(
  px: number,
  py: number,
  x1: number,
  y1: number,
  x2: number,
  y2: number,
): number {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const len2 = dx * dx + dy * dy;
  const t = len2 === 0 ? 0 : Math.max(0, Math.min(1, ((px - x1) * dx + (py - y1) * dy) / len2));
  return Math.hypot(px - (x1 + t * dx), py - (y1 + t * dy));
}

export function normRect(a: { x: number; y: number }, b: { x: number; y: number }): Rect {
  return {
    x: Math.min(a.x, b.x),
    y: Math.min(a.y, b.y),
    w: Math.abs(b.x - a.x),
    h: Math.abs(b.y - a.y),
  };
}

/**
 * Ajusta `pos` a las guías: si su x (o y) queda a menos de `tol` de la x (o y) de otro
 * dispositivo, se iguala. Devuelve la posición ajustada y las guías activas.
 */
export function snapToGuides(
  pos: { x: number; y: number },
  others: Iterable<{ x: number; y: number }>,
  tol: number,
): { x: number; y: number; guideX: number | null; guideY: number | null } {
  let bestX: number | null = null;
  let bestY: number | null = null;
  let dx = tol;
  let dy = tol;
  for (const o of others) {
    const ex = Math.abs(o.x - pos.x);
    const ey = Math.abs(o.y - pos.y);
    if (ex <= dx) {
      dx = ex;
      bestX = o.x;
    }
    if (ey <= dy) {
      dy = ey;
      bestY = o.y;
    }
  }
  return { x: bestX ?? pos.x, y: bestY ?? pos.y, guideX: bestX, guideY: bestY };
}
