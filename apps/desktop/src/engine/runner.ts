/**
 * Bucle de simulación que corre dentro del Worker.
 *
 * - Tiempo real: el reloj virtual avanza al ritmo del reloj de pared × velocidad.
 * - Simulación: con tramas en vuelo, el tiempo avanza a cámara lenta para que los sobres
 *   se vean recorrer el cable; sin tramas en vuelo, salta directamente al siguiente evento
 *   (no hay que esperar el segundo entre dos pings). Se puede pausar, avanzar un evento,
 *   retroceder y saltar a un paso concreto.
 */
import type { ClockState, EngineOut, SimMode } from "./types.ts";

/** Lo que el bucle necesita del motor WASM (permite probarlo con un doble). */
export interface EngineLike {
  advance(deltaMs: number): number;
  step(): boolean;
  hasInflight(): boolean;
  nowNs(): number;
  processed(): number;
  beginRecording(): void;
  endRecording(): void;
  recordingStart(): number;
  seek(target: number): number;
  drain(): string;
}

/** En simulación, un milisegundo virtual dura esto en tiempo real (a velocidad 1). */
export const SIM_SLOWDOWN = 700;
/** Un tick nunca avanza más que esto (si el Worker estuvo dormido, no se dispara). */
export const MAX_TICK_MS = 250;
export const SPEEDS = [0.25, 0.5, 1, 2, 4] as const;

export class SimRunner {
  mode: SimMode = "realtime";
  playing = true;
  speed = 1;
  private lastClockKey = "";

  constructor(private readonly engine: EngineLike) {}

  setMode(mode: SimMode): void {
    if (mode === this.mode) return;
    if (mode === "simulation") {
      this.engine.beginRecording();
      this.playing = false;
    } else {
      this.engine.endRecording();
      this.playing = true;
    }
    this.mode = mode;
  }

  /** Tras cargar un documento: el motor descarta la grabación, así que se reabre. */
  afterLoad(): void {
    if (this.mode === "simulation") this.engine.beginRecording();
  }

  play(): void {
    if (this.mode === "simulation") this.playing = true;
  }

  pause(): void {
    if (this.mode === "simulation") this.playing = false;
  }

  setSpeed(speed: number): void {
    if (Number.isFinite(speed) && speed > 0) this.speed = Math.min(16, Math.max(0.05, speed));
  }

  /** Procesa exactamente un evento (en pausa). */
  stepForward(): boolean {
    return this.engine.step();
  }

  stepBack(): void {
    const start = this.engine.recordingStart();
    const p = this.engine.processed();
    if (start >= 0 && p > start) this.engine.seek(p - 1);
  }

  seek(step: number): void {
    if (this.engine.recordingStart() >= 0) this.engine.seek(step);
  }

  tick(realDtMs: number): void {
    const dt = Math.min(Math.max(0, realDtMs), MAX_TICK_MS);
    if (this.mode === "realtime") {
      this.engine.advance(dt * this.speed);
      return;
    }
    if (!this.playing) return;
    if (this.engine.hasInflight()) {
      this.engine.advance((dt * this.speed) / SIM_SLOWDOWN);
    } else {
      // Sin nada en el cable: salta al siguiente evento.
      this.engine.step();
    }
  }

  clock(): ClockState {
    const start = this.engine.recordingStart();
    return {
      nowNs: this.engine.nowNs(),
      processed: this.engine.processed(),
      mode: this.mode,
      playing: this.playing,
      speed: this.speed,
      recordingStart: start >= 0 ? start : null,
      hasInflight: this.engine.hasInflight(),
    };
  }

  /**
   * Eventos acumulados y estado del reloj, o null si no hay nada nuevo que contar.
   * Evita mensajes vacíos 60 veces por segundo cuando la simulación está quieta.
   */
  collect(force = false): { events: EngineOut[]; clock: ClockState } | null {
    const events = JSON.parse(this.engine.drain()) as EngineOut[];
    const clock = this.clock();
    const key = `${clock.nowNs}|${clock.processed}|${clock.mode}|${clock.playing}|${clock.speed}|${clock.hasInflight}|${clock.recordingStart}`;
    if (!force && events.length === 0 && key === this.lastClockKey) return null;
    this.lastClockKey = key;
    return { events, clock };
  }
}
