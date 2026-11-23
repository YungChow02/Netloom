/**
 * Web Worker del motor. Todo el cálculo de simulación ocurre aquí, nunca en el hilo
 * de la interfaz.
 */

import {
  type EngineRequest,
  type EngineResponse,
  type EngineResult,
  parseEngineError,
} from "../engine/protocol.ts";
import init, { Engine, engineVersion, schemaVersion } from "../engine/wasm-pkg/netsim_wasm.js";

const ready: Promise<unknown> = init();

function reply(msg: EngineResponse): void {
  self.postMessage(msg);
}

function handle(req: EngineRequest): EngineResult {
  switch (req.t) {
    case "hello":
      return { t: "hello", engineVersion: engineVersion(), schemaVersion: schemaVersion() };
    case "validate": {
      const engine = new Engine("validate");
      try {
        const summary = JSON.parse(engine.loadJson(req.json)) as {
          schemaVersion: number;
          devices: number;
          links: number;
        };
        return { t: "validate", ...summary };
      } finally {
        engine.free();
      }
    }
  }
}

self.addEventListener("message", (ev: MessageEvent<EngineRequest>) => {
  const req = ev.data;
  ready
    .then(() => reply({ id: req.id, ok: true, result: handle(req) }))
    .catch((err: unknown) => reply({ id: req.id, ok: false, error: parseEngineError(err) }));
});
