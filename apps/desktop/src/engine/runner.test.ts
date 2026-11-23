import { describe, expect, it } from "vitest";
import { type EngineLike, MAX_TICK_MS, SIM_SLOWDOWN, SimRunner } from "./runner.ts";

/** Motor falso: una cola de eventos con instantes en ms y "vuelos" de 1 ms. */
class FakeEngine implements EngineLike {
  now = 0;
  processedCount = 0;
  queue: number[] = [];
  flightUntil = -1;
  recording = -1;
  outbox: unknown[] = [];
  seeks: number[] = [];

  advance(ms: number) {
    const until = this.now + ms;
    let n = 0;
    while (this.queue.length && (this.queue[0] ?? Infinity) <= until) {
      this.step();
      n++;
    }
    this.now = Math.max(this.now, until);
    return n;
  }
  step() {
    const t = this.queue.shift();
    if (t === undefined) return false;
    this.now = Math.max(this.now, t);
    this.processedCount++;
    this.flightUntil = this.now + 1;
    this.outbox.push({ t: "trace", step: this.processedCount });
    return true;
  }
  hasInflight() {
    return this.now < this.flightUntil;
  }
  nowNs() {
    return this.now * 1e6;
  }
  processed() {
    return this.processedCount;
  }
  beginRecording() {
    this.recording = this.processedCount;
  }
  endRecording() {
    this.recording = -1;
  }
  recordingStart() {
    return this.recording;
  }
  seek(t: number) {
    this.seeks.push(t);
    this.processedCount = t;
    return t;
  }
  drain() {
    const s = JSON.stringify(this.outbox);
    this.outbox = [];
    return s;
  }
}

describe("SimRunner", () => {
  it("en tiempo real avanza al ritmo del reloj por la velocidad", () => {
    const e = new FakeEngine();
    const r = new SimRunner(e);
    r.setSpeed(2);
    r.tick(100);
    expect(e.now).toBe(200);
    r.tick(10_000); // el Worker estuvo dormido: se limita el salto
    expect(e.now).toBe(200 + MAX_TICK_MS * 2);
  });

  it("al entrar en simulación graba y queda en pausa", () => {
    const e = new FakeEngine();
    e.queue = [5, 3000];
    const r = new SimRunner(e);
    r.setMode("simulation");
    expect(e.recording).toBe(0);
    expect(r.playing).toBe(false);
    r.tick(16);
    expect(e.processedCount).toBe(0);
    expect(r.clock()).toMatchObject({ mode: "simulation", playing: false, recordingStart: 0 });
  });

  it("reproduciendo: salta el tiempo muerto y ralentiza los vuelos", () => {
    const e = new FakeEngine();
    e.queue = [5, 3000];
    const r = new SimRunner(e);
    r.setMode("simulation");
    r.play();
    r.tick(16); // sin vuelos: salta al evento de t=5
    expect(e.processedCount).toBe(1);
    expect(e.now).toBe(5);
    expect(r.clock().hasInflight).toBe(true);
    // Medio milisegundo virtual en dos ticks (cada tick se limita a MAX_TICK_MS).
    r.tick(SIM_SLOWDOWN / 4);
    r.tick(SIM_SLOWDOWN / 4);
    expect(e.now).toBeCloseTo(5.5);
    for (let i = 0; i < 10 && e.hasInflight(); i++) r.tick(MAX_TICK_MS);
    expect(e.hasInflight()).toBe(false);
    r.tick(16); // salta 3 s de golpe
    expect(e.now).toBe(3000);
  });

  it("pasos adelante y atrás respetan el inicio de la grabación", () => {
    const e = new FakeEngine();
    e.queue = [1, 2, 3];
    const r = new SimRunner(e);
    r.stepBack(); // sin grabar: no hace nada
    expect(e.seeks).toEqual([]);
    r.setMode("simulation");
    expect(r.stepForward()).toBe(true);
    expect(r.stepForward()).toBe(true);
    r.stepBack();
    expect(e.seeks).toEqual([1]);
    r.stepBack();
    r.stepBack();
    expect(e.seeks).toEqual([1, 0]);
    r.seek(2);
    expect(e.seeks).toEqual([1, 0, 2]);
  });

  it("volver a tiempo real termina la grabación y reanuda", () => {
    const e = new FakeEngine();
    const r = new SimRunner(e);
    r.setMode("simulation");
    r.pause();
    r.setMode("realtime");
    expect(e.recording).toBe(-1);
    expect(r.playing).toBe(true);
    r.pause(); // en tiempo real no se pausa
    expect(r.playing).toBe(true);
    r.setMode("realtime");
    r.afterLoad();
    expect(e.recording).toBe(-1);
  });

  it("solo publica cuando algo cambia", () => {
    const e = new FakeEngine();
    e.queue = [1];
    const r = new SimRunner(e);
    expect(r.collect()).not.toBeNull();
    expect(r.collect()).toBeNull();
    expect(r.collect(true)).not.toBeNull();
    r.tick(5);
    const c = r.collect();
    expect(c?.events).toHaveLength(1);
    expect(c?.clock.processed).toBe(1);
  });

  it("valida la velocidad", () => {
    const r = new SimRunner(new FakeEngine());
    r.setSpeed(-1);
    r.setSpeed(Number.NaN);
    expect(r.speed).toBe(1);
    r.setSpeed(100);
    expect(r.speed).toBe(16);
  });
});
