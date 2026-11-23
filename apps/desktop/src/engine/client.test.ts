import { afterEach, describe, expect, it, vi } from "vitest";
import { EngineClient, EngineRequestError, type WorkerLike } from "./client.ts";
import type { EngineRequest, EngineResponse } from "./protocol.ts";

class FakeWorker implements WorkerLike {
  sent: EngineRequest[] = [];
  terminated = false;
  private onMsg: ((e: MessageEvent<unknown>) => void) | null = null;
  private onErr: ((e: ErrorEvent) => void) | null = null;

  postMessage(msg: EngineRequest) {
    this.sent.push(msg);
  }
  addEventListener(type: "message" | "error", fn: (e: never) => void) {
    if (type === "message") this.onMsg = fn as (e: MessageEvent<unknown>) => void;
    else this.onErr = fn as (e: ErrorEvent) => void;
  }
  terminate() {
    this.terminated = true;
  }
  reply(r: EngineResponse | unknown) {
    this.onMsg?.({ data: r } as MessageEvent<unknown>);
  }
  crash(message: string) {
    this.onErr?.({ message } as ErrorEvent);
  }
}

afterEach(() => {
  vi.useRealTimers();
});

describe("EngineClient", () => {
  it("empareja respuestas por id aunque lleguen desordenadas", async () => {
    const w = new FakeWorker();
    const c = new EngineClient(w);
    const a = c.request({ t: "hello" });
    const b = c.request({ t: "validate", json: "{}" });
    expect(w.sent.map((m) => m.id)).toEqual([1, 2]);
    w.reply({ id: 2, ok: true, result: { t: "validate", schemaVersion: 1, devices: 3, links: 2 } });
    w.reply({ id: 1, ok: true, result: { t: "hello", engineVersion: "0.1.0", schemaVersion: 1 } });
    await expect(a).resolves.toEqual({ t: "hello", engineVersion: "0.1.0", schemaVersion: 1 });
    await expect(b).resolves.toMatchObject({ devices: 3, links: 2 });
  });

  it("propaga errores estructurados del motor", async () => {
    const w = new FakeWorker();
    const c = new EngineClient(w);
    const p = c.request({ t: "validate", json: "x" });
    w.reply({ id: 1, ok: false, error: { code: "schema", message: "no es JSON", issues: [] } });
    await expect(p).rejects.toMatchObject({ failure: { code: "schema" } });
  });

  it("ignora mensajes ajenos y ids desconocidos", async () => {
    const w = new FakeWorker();
    const c = new EngineClient(w);
    const p = c.request({ t: "hello" });
    w.reply("ruido");
    w.reply({ id: 99, ok: true, result: {} });
    w.reply({ id: 1, ok: true, result: { t: "hello", engineVersion: "x", schemaVersion: 1 } });
    await expect(p).resolves.toMatchObject({ engineVersion: "x" });
  });

  it("vence por tiempo", async () => {
    vi.useFakeTimers();
    const c = new EngineClient(new FakeWorker());
    const p = c.request({ t: "hello" }, 100);
    vi.advanceTimersByTime(101);
    await expect(p).rejects.toBeInstanceOf(EngineRequestError);
    await expect(p).rejects.toMatchObject({ failure: { code: "timeout" } });
  });

  it("si el worker cae, rechaza lo pendiente y lo futuro", async () => {
    const w = new FakeWorker();
    const c = new EngineClient(w);
    const p = c.request({ t: "hello" });
    w.crash("module not found");
    await expect(p).rejects.toMatchObject({
      failure: { code: "unavailable", message: "module not found" },
    });
    await expect(c.request({ t: "hello" })).rejects.toMatchObject({
      failure: { code: "unavailable" },
    });
  });

  it("terminate detiene el worker", async () => {
    const w = new FakeWorker();
    const c = new EngineClient(w);
    const p = c.request({ t: "hello" });
    c.terminate();
    expect(w.terminated).toBe(true);
    await expect(p).rejects.toBeInstanceOf(EngineRequestError);
  });
});
