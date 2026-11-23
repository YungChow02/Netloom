import { describe, expect, it } from "vitest";
import { distToSegment, normRect, snapToGuides } from "./geometry.ts";

describe("guías magnéticas", () => {
  it("ajusta a la x e y más cercanas dentro de la tolerancia", () => {
    const others = [
      { x: 100, y: 0 },
      { x: 300, y: 205 },
      { x: 103, y: 500 },
    ];
    const r = snapToGuides({ x: 104, y: 200 }, others, 8);
    expect(r).toEqual({ x: 103, y: 205, guideX: 103, guideY: 205 });
  });

  it("no ajusta fuera de la tolerancia", () => {
    const r = snapToGuides({ x: 50, y: 50 }, [{ x: 70, y: 80 }], 8);
    expect(r).toEqual({ x: 50, y: 50, guideX: null, guideY: null });
  });
});

describe("geometría", () => {
  it("normaliza rectángulos arrastrados en cualquier dirección", () => {
    expect(normRect({ x: 10, y: 20 }, { x: 0, y: 5 })).toEqual({ x: 0, y: 5, w: 10, h: 15 });
  });

  it("distancia de un punto a un segmento", () => {
    expect(distToSegment(5, 5, 0, 0, 10, 0)).toBe(5);
    expect(distToSegment(-3, 4, 0, 0, 10, 0)).toBe(5);
    expect(distToSegment(13, 4, 0, 0, 10, 0)).toBe(5);
    expect(distToSegment(1, 1, 0, 0, 0, 0)).toBeCloseTo(Math.SQRT2);
  });
});
