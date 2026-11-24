/**
 * Contrato de mensajes entre la interfaz (hilo principal) y el motor (Web Worker).
 *
 * - Peticiones con `id` → respuesta con el mismo `id`.
 * - Órdenes sin respuesta (`post`): comandos del motor y controles de simulación.
 * - Avisos del Worker sin `id`: eventos del motor y estado del reloj.
 */
import type { LabDefinition } from "@netloom/schema-ts";
import type {
  ClockState,
  Completion,
  DeviceTables,
  EngineCommand,
  EngineOut,
  LabReport,
  SimMode,
} from "./types.ts";

export type EngineRequestBody =
  | { t: "hello" }
  | { t: "validate"; json: string }
  | { t: "load"; json: string }
  | { t: "complete"; device: string; line: string }
  | { t: "tables"; device: string }
  | { t: "check-lab"; lab: LabDefinition };

export type EngineRequest = EngineRequestBody & { id: number };

export interface HelloResult {
  t: "hello";
  engineVersion: string;
  schemaVersion: number;
}

export interface ValidateResult {
  t: "validate";
  schemaVersion: number;
  devices: number;
  links: number;
  /** Documento migrado a la versión actual y con todos sus campos. */
  normalized: string;
}

export interface LoadResult {
  t: "load";
  schemaVersion: number;
  devices: number;
  links: number;
}

export interface CompleteResult {
  t: "complete";
  completion: Completion;
}

export interface TablesResult {
  t: "tables";
  tables: DeviceTables | null;
}

export interface CheckLabResult {
  t: "check-lab";
  report: LabReport;
}

export type EngineResult =
  | CheckLabResult
  | HelloResult
  | ValidateResult
  | LoadResult
  | CompleteResult
  | TablesResult;

export interface EngineIssue {
  code: string;
  subject: string;
}

export interface EngineFailure {
  /** "schema" | "invalid" | "internal" | "timeout" | "unavailable" */
  code: string;
  message: string;
  issues: EngineIssue[];
}

export type EngineResponse =
  | { id: number; ok: true; result: EngineResult }
  | { id: number; ok: false; error: EngineFailure };

/** Órdenes sin respuesta. */
export type EnginePost =
  | { t: "cmd"; cmd: EngineCommand }
  | { t: "set-mode"; mode: SimMode }
  | { t: "play" }
  | { t: "pause" }
  | { t: "step-forward" }
  | { t: "step-back" }
  | { t: "seek"; step: number }
  | { t: "set-speed"; speed: number };

/** Mensajes del hilo principal al Worker. */
export type ToWorker = EngineRequest | { post: EnginePost };

/** Aviso del Worker con los eventos acumulados desde el último tick. */
export interface EngineBatch {
  batch: true;
  events: EngineOut[];
  clock: ClockState;
}

/** Mapa del tipo de petición a su resultado, para tipar `request()`. */
export type ResultFor<T extends EngineRequestBody["t"]> = Extract<EngineResult, { t: T }>;

/**
 * El motor WASM lanza errores cuyo mensaje es JSON `{ code, message, issues }`.
 * Cualquier otra cosa (pánico, error de JS) se clasifica como "internal".
 */
export function parseEngineError(err: unknown): EngineFailure {
  const raw = err instanceof Error ? err.message : typeof err === "string" ? err : String(err);
  try {
    const v: unknown = JSON.parse(raw);
    if (v && typeof v === "object" && "code" in v && "message" in v) {
      const o = v as { code: unknown; message: unknown; issues?: unknown };
      const issues = Array.isArray(o.issues)
        ? o.issues.filter(
            (i): i is EngineIssue =>
              !!i && typeof i === "object" && typeof (i as EngineIssue).code === "string",
          )
        : [];
      return { code: String(o.code), message: String(o.message), issues };
    }
  } catch {
    // No es JSON: se trata como error interno.
  }
  return { code: "internal", message: raw, issues: [] };
}

export function isEngineResponse(v: unknown): v is EngineResponse {
  return (
    !!v && typeof v === "object" && typeof (v as { id?: unknown }).id === "number" && "ok" in v
  );
}

export function isEngineBatch(v: unknown): v is EngineBatch {
  return !!v && typeof v === "object" && (v as { batch?: unknown }).batch === true;
}
