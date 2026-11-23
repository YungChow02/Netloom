import { create } from "zustand";
import {
  type EngineBatch,
  type EngineFailure,
  type EnginePost,
  type EngineRequestBody,
  type EngineResponse,
  isEngineBatch,
  isEngineResponse,
  parseEngineError,
  type ResultFor,
  type ToWorker,
} from "./protocol.ts";

export class EngineRequestError extends Error {
  readonly failure: EngineFailure;
  constructor(failure: EngineFailure) {
    super(failure.message);
    this.name = "EngineRequestError";
    this.failure = failure;
  }
}

/** Mínimo que necesita el cliente de un Worker; permite probarlo sin un Worker real. */
export interface WorkerLike {
  postMessage(msg: ToWorker): void;
  addEventListener(type: "message", fn: (e: MessageEvent<unknown>) => void): void;
  addEventListener(type: "error", fn: (e: ErrorEvent) => void): void;
  terminate(): void;
}

interface Pending {
  resolve: (r: never) => void;
  reject: (e: EngineRequestError) => void;
  timer: ReturnType<typeof setTimeout>;
}

export const DEFAULT_TIMEOUT_MS = 10_000;

type BatchListener = (b: EngineBatch) => void;
type FatalListener = (f: EngineFailure) => void;

export class EngineClient {
  private nextId = 1;
  private readonly pending = new Map<number, Pending>();
  private readonly batchListeners = new Set<BatchListener>();
  private readonly fatalListeners = new Set<FatalListener>();
  private failed: EngineFailure | null = null;

  constructor(private readonly worker: WorkerLike) {
    worker.addEventListener("message", (e) => this.onMessage(e.data));
    worker.addEventListener("error", (e) => {
      this.failAll({ code: "unavailable", message: e.message || "worker error", issues: [] });
    });
  }

  request<T extends EngineRequestBody["t"]>(
    body: Extract<EngineRequestBody, { t: T }>,
    timeoutMs = DEFAULT_TIMEOUT_MS,
  ): Promise<ResultFor<T>> {
    if (this.failed) return Promise.reject(new EngineRequestError(this.failed));
    const id = this.nextId++;
    return new Promise<ResultFor<T>>((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new EngineRequestError({ code: "timeout", message: "timeout", issues: [] }));
      }, timeoutMs);
      this.pending.set(id, { resolve: resolve as (r: never) => void, reject, timer });
      this.worker.postMessage({ ...body, id } as ToWorker);
    });
  }

  /** Orden sin respuesta. Se ignora si el motor no está disponible. */
  post(p: EnginePost): void {
    if (!this.failed) this.worker.postMessage({ post: p });
  }

  onBatch(fn: BatchListener): () => void {
    this.batchListeners.add(fn);
    return () => this.batchListeners.delete(fn);
  }

  onFatal(fn: FatalListener): () => void {
    this.fatalListeners.add(fn);
    return () => this.fatalListeners.delete(fn);
  }

  get isFailed(): boolean {
    return this.failed !== null;
  }

  terminate(): void {
    this.failAll({ code: "unavailable", message: "terminated", issues: [] });
    this.worker.terminate();
  }

  private onMessage(data: unknown): void {
    if (isEngineBatch(data)) {
      for (const fn of this.batchListeners) fn(data);
      return;
    }
    if (data && typeof data === "object" && "fatal" in data) {
      const f = parseEngineError(new Error(JSON.stringify((data as { fatal: unknown }).fatal)));
      for (const fn of this.fatalListeners) fn(f);
      return;
    }
    if (!isEngineResponse(data)) return;
    const p = this.pending.get(data.id);
    if (!p) return;
    this.pending.delete(data.id);
    clearTimeout(p.timer);
    const res = data as EngineResponse;
    if (res.ok) p.resolve(res.result as never);
    else p.reject(new EngineRequestError(res.error));
  }

  private failAll(f: EngineFailure): void {
    this.failed = f;
    for (const p of this.pending.values()) {
      clearTimeout(p.timer);
      p.reject(new EngineRequestError(f));
    }
    this.pending.clear();
  }
}

export type EngineStatus =
  | { state: "starting" }
  | { state: "ready"; engineVersion: string; schemaVersion: number }
  | { state: "failed"; failure: EngineFailure };

export const useEngineStatus = create<{ status: EngineStatus }>()(() => ({
  status: { state: "starting" },
}));

let client: EngineClient | null = null;

/** Cliente ya iniciado, o null si el motor aún no arrancó. */
export function engineClient(): EngineClient | null {
  return client;
}

/** Arranca el Worker del motor (una sola vez) y hace el saludo inicial. */
export async function startEngine(): Promise<EngineClient> {
  if (client) return client;
  const worker = new Worker(new URL("../worker/engine.worker.ts", import.meta.url), {
    type: "module",
    name: "netsim-engine",
  });
  client = new EngineClient(worker as unknown as WorkerLike);
  try {
    const hello = await client.request({ t: "hello" });
    useEngineStatus.setState({
      status: {
        state: "ready",
        engineVersion: hello.engineVersion,
        schemaVersion: hello.schemaVersion,
      },
    });
  } catch (err) {
    const failure =
      err instanceof EngineRequestError
        ? err.failure
        : { code: "internal", message: String(err), issues: [] };
    useEngineStatus.setState({ status: { state: "failed", failure } });
    throw err;
  }
  return client;
}
