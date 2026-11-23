/**
 * Contrato de mensajes entre la interfaz (hilo principal) y el motor (Web Worker).
 * Cada petición lleva un `id`; la respuesta repite ese `id`.
 */

export type EngineRequestBody = { t: "hello" } | { t: "validate"; json: string };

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
}

export type EngineResult = HelloResult | ValidateResult;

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
