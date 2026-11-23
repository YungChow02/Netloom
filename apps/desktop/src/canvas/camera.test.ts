import { describe, expect, it } from "vitest";
import {
  type Camera,
  clampZoom,
  homeCamera,
  Inertia,
  panBy,
  screenToWorld,
  wheelZoomFactor,
  worldToScreen,
  ZOOM_MAX,
  ZOOM_MIN,
  ZoomAnimator,
  zoomAround,
} from "./camera.ts";

const cam: Camera = { x: 100, y: 50, zoom: 2 };

describe("transformaciones", () => {
  it("screenToWorld y worldToScreen son inversas", () => {
    for (const [sx, sy] of [
      [0, 0],
      [123.5, -77],
      [1920, 1080],
    ] as const) {
      const w = screenToWorld(cam, sx, sy);
      const s = worldToScreen(cam, w.x, w.y);
      expect(s.x).toBeCloseTo(sx);
      expect(s.y).toBeCloseTo(sy);
    }
  });

  it("zoomAround mantiene fijo el punto bajo el cursor", () => {
    const before = screenToWorld(cam, 400, 300);
    const next = zoomAround(cam, 400, 300, 3.3);
    const after = screenToWorld(next, 400, 300);
    expect(after.x).toBeCloseTo(before.x);
    expect(after.y).toBeCloseTo(before.y);
    expect(next.zoom).toBe(3.3);
  });

  it("el zoom se limita al rango permitido", () => {
    expect(clampZoom(100)).toBe(ZOOM_MAX);
    expect(clampZoom(0)).toBe(ZOOM_MIN);
    expect(zoomAround(cam, 0, 0, 999).zoom).toBe(ZOOM_MAX);
  });

  it("panBy desplaza sin cambiar el zoom", () => {
    expect(panBy(cam, 10, -5)).toEqual({ x: 110, y: 45, zoom: 2 });
  });

  it("homeCamera centra el origen", () => {
    const h = homeCamera(800, 600);
    expect(worldToScreen(h, 0, 0)).toEqual({ x: 400, y: 300 });
  });
});

describe("wheelZoomFactor", () => {
  it("rueda hacia arriba acerca y hacia abajo aleja", () => {
    expect(wheelZoomFactor(-100, 0)).toBeGreaterThan(1);
    expect(wheelZoomFactor(100, 0)).toBeLessThan(1);
    expect(wheelZoomFactor(0, 0)).toBe(1);
  });

  it("es simétrico", () => {
    expect(wheelZoomFactor(-50, 0) * wheelZoomFactor(50, 0)).toBeCloseTo(1);
  });

  it("normaliza modos de línea y página y limita saltos", () => {
    expect(wheelZoomFactor(3, 1)).toBeCloseTo(wheelZoomFactor(48, 0));
    expect(wheelZoomFactor(1, 2)).toBeCloseTo(wheelZoomFactor(240, 0));
    expect(wheelZoomFactor(10_000, 0)).toBeCloseTo(wheelZoomFactor(240, 0));
  });
});

describe("Inertia", () => {
  it("sin movimiento no hay inercia", () => {
    const i = new Inertia();
    expect(i.release(0)).toBe(false);
    expect(i.step(16)).toBeNull();
  });

  it("un arrastre rápido produce inercia que decae hasta detenerse", () => {
    const i = new Inertia();
    for (let t = 0; t <= 64; t += 16) i.track(16, 0, t); // 1 px/ms
    expect(i.release(64)).toBe(true);
    let total = 0;
    let prev = Number.POSITIVE_INFINITY;
    let frames = 0;
    for (let d = i.step(16); d; d = i.step(16)) {
      expect(d.dx).toBeLessThan(prev);
      prev = d.dx;
      total += d.dx;
      frames++;
      expect(frames).toBeLessThan(500);
    }
    // Distancia total ≈ v·τ = 1 px/ms · 325 ms (menos la cola recortada).
    expect(total).toBeGreaterThan(280);
    expect(total).toBeLessThan(340);
    expect(i.active).toBe(false);
  });

  it("muestras antiguas no cuentan para la velocidad", () => {
    const i = new Inertia();
    i.track(500, 0, 0);
    i.track(0.1, 0, 400);
    i.track(0.1, 0, 416);
    expect(i.release(420)).toBe(false);
  });

  it("soltar tras quedarse quieto no lanza el lienzo", () => {
    const i = new Inertia();
    for (let t = 0; t <= 64; t += 16) i.track(16, 0, t);
    expect(i.release(300)).toBe(false);
  });

  it("stop detiene en seco", () => {
    const i = new Inertia();
    i.track(20, 20, 0);
    i.track(20, 20, 16);
    i.release(16);
    i.stop();
    expect(i.step(16)).toBeNull();
  });
});

describe("ZoomAnimator", () => {
  it("converge al objetivo y se detiene", () => {
    const a = new ZoomAnimator();
    let c: Camera = { x: 0, y: 0, zoom: 1 };
    a.zoomBy(c, 2, 0, 0);
    let elapsed = 0;
    while (a.active) {
      c = a.step(c, 16);
      elapsed += 16;
      expect(elapsed).toBeLessThan(1000);
    }
    expect(c.zoom).toBe(2);
    expect(elapsed).toBeGreaterThanOrEqual(150);
    expect(elapsed).toBeLessThanOrEqual(600);
  });

  it("acumula pasos sobre el objetivo pendiente", () => {
    const a = new ZoomAnimator();
    const c: Camera = { x: 0, y: 0, zoom: 1 };
    a.zoomBy(c, 2, 0, 0);
    a.zoomBy(c, 2, 0, 0);
    let cur = c;
    while (a.active) cur = a.step(cur, 16);
    expect(cur.zoom).toBe(4);
  });

  it("sin objetivo no cambia la cámara", () => {
    const a = new ZoomAnimator();
    expect(a.step(cam, 16)).toBe(cam);
  });
});
