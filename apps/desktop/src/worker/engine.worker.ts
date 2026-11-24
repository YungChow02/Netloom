/**
 * Web Worker del motor. Todo el cálculo de simulación ocurre aquí, nunca en el hilo
 * de la interfaz. Publica los eventos en lotes, como mucho uno por tick (~60 Hz).
 */

import {
  type EngineRequest,
  type EngineResult,
  parseEngineError,
  type ToWorker,
} from "../engine/protocol.ts";
import { SimRunner } from "../engine/runner.ts";
import type { Completion, DeviceTables, LabReport } from "../engine/types.ts";
import init, {
  Engine,
  engineVersion,
  normalizeJson,
  schemaVersion,
} from "../engine/wasm-pkg/netsim_wasm.js";

const TICK_MS = 16;

const ready: Promise<unknown> = init();
let engine: Engine | null = null;
let runner: SimRunner | null = null;

function getEngine(): { engine: Engine; runner: SimRunner } {
  if (!engine || !runner) {
    engine = new Engine("netloom");
    runner = new SimRunner(engine);
  }
  return { engine, runner };
}

function publish(force = false): void {
  if (!runner) return;
  const batch = runner.collect(force);
  if (batch) self.postMessage({ batch: true, ...batch });
}

function handle(req: EngineRequest): EngineResult {
  switch (req.t) {
    case "hello":
      return { t: "hello", engineVersion: engineVersion(), schemaVersion: schemaVersion() };
    case "validate": {
      // Migra y valida (lanza si no es válido), y comprueba que el motor lo carga.
      const normalized = normalizeJson(req.json);
      const probe = new Engine("validate");
      try {
        const summary = JSON.parse(probe.loadJson(normalized)) as {
          schemaVersion: number;
          devices: number;
          links: number;
        };
        return { t: "validate", ...summary, normalized };
      } finally {
        probe.free();
      }
    }
    case "load": {
      const { engine: e, runner: r } = getEngine();
      const summary = JSON.parse(e.loadJson(req.json)) as Omit<
        Extract<EngineResult, { t: "load" }>,
        "t"
      >;
      r.afterLoad();
      publish(true);
      return { t: "load", ...summary };
    }
    case "complete": {
      const completion = JSON.parse(
        getEngine().engine.complete(req.device, req.line),
      ) as Completion;
      return { t: "complete", completion };
    }
    case "tables": {
      const tables = JSON.parse(getEngine().engine.tables(req.device)) as DeviceTables | null;
      return { t: "tables", tables };
    }
    case "check-lab": {
      const report = JSON.parse(getEngine().engine.checkLab(JSON.stringify(req.lab))) as LabReport;
      return { t: "check-lab", report };
    }
  }
}

self.addEventListener("message", (ev: MessageEvent<ToWorker>) => {
  const msg = ev.data;
  ready
    .then(() => {
      if ("post" in msg) {
        const { engine: e, runner: r } = getEngine();
        const p = msg.post;
        switch (p.t) {
          case "cmd":
            e.apply(JSON.stringify(p.cmd));
            break;
          case "set-mode":
            r.setMode(p.mode);
            break;
          case "play":
            r.play();
            break;
          case "pause":
            r.pause();
            break;
          case "step-forward":
            r.stepForward();
            break;
          case "step-back":
            r.stepBack();
            break;
          case "seek":
            r.seek(p.step);
            break;
          case "set-speed":
            r.setSpeed(p.speed);
            break;
        }
        publish(true);
        return;
      }
      try {
        self.postMessage({ id: msg.id, ok: true, result: handle(msg) });
      } catch (err) {
        self.postMessage({ id: msg.id, ok: false, error: parseEngineError(err) });
      }
    })
    .catch((err: unknown) => {
      if (!("post" in msg)) {
        self.postMessage({ id: msg.id, ok: false, error: parseEngineError(err) });
      }
    });
});

// Bucle de simulación.
let last = performance.now();
ready
  .then(() => {
    getEngine();
    setInterval(() => {
      const now = performance.now();
      const dt = now - last;
      last = now;
      try {
        runner?.tick(dt);
        publish();
      } catch (err) {
        self.postMessage({ batch: false, fatal: parseEngineError(err) });
      }
    }, TICK_MS);
  })
  .catch(() => {
    // El fallo de carga ya se comunica en la respuesta a "hello".
  });
