import { create } from "zustand";
import { log } from "./logger.ts";

export interface ErrorReport {
  /** Código corto que el usuario puede citar; también aparece en el log. */
  id: string;
  message: string;
  context: string;
  time: number;
}

export interface Toast {
  id: string;
  title: string;
  body: string;
  /** Por defecto, error. */
  kind?: "error" | "success" | "info";
}

interface ToastState {
  toasts: Toast[];
  push: (t: Toast) => void;
  dismiss: (id: string) => void;
}

const MAX_TOASTS = 4;
export const TOAST_TIMEOUT_MS = 6_000;

export const useToasts = create<ToastState>()((set) => ({
  toasts: [],
  push: (t) =>
    set((s) => ({ toasts: [...s.toasts.filter((x) => x.id !== t.id), t].slice(-MAX_TOASTS) })),
  dismiss: (id) => set((s) => ({ toasts: s.toasts.filter((x) => x.id !== id) })),
}));

/** Convierte cualquier valor lanzado en un mensaje legible. */
export function describeError(error: unknown): string {
  if (error instanceof Error) return error.message || error.name;
  if (typeof error === "string") return error;
  try {
    return JSON.stringify(error) ?? String(error);
  } catch {
    return String(error);
  }
}

let counter = 0;
function shortId(): string {
  counter = (counter + 1) % 0x1000;
  const t = Date.now().toString(36).slice(-5);
  return `E-${t}${counter.toString(36).padStart(2, "0")}`.toUpperCase();
}

const recent = new Map<string, number>();
const DEDUPE_MS = 2_000;

export interface ReportOptions {
  /** Muestra un aviso flotante. Las regiones con su propia interfaz de error lo desactivan. */
  toast?: boolean;
  /** Título del aviso ya traducido. */
  toastTitle?: string;
}

/**
 * Registra un error y, si procede, muestra un aviso. Errores idénticos en menos de 2 s
 * se registran una sola vez para no inundar el log ni la pantalla.
 */
export function reportError(
  error: unknown,
  context: string,
  opts: ReportOptions = {},
): ErrorReport {
  const message = describeError(error);
  const report: ErrorReport = { id: shortId(), message, context, time: Date.now() };
  const key = `${context}|${message}`;
  const last = recent.get(key);
  if (last !== undefined && report.time - last < DEDUPE_MS) return report;
  recent.set(key, report.time);
  if (recent.size > 100) recent.clear();

  const stack = error instanceof Error && error.stack ? `\n${error.stack}` : "";
  void log("error", `[${report.id}] [${context}] ${message}${stack}`);

  if (opts.toast !== false) {
    useToasts.getState().push({ id: report.id, title: opts.toastTitle ?? "Error", body: message });
  }
  return report;
}

/** Captura errores no manejados del hilo principal. Devuelve la función para desinstalar. */
export function installGlobalErrorHandlers(toastTitle: () => string): () => void {
  const onError = (e: ErrorEvent) => {
    reportError(e.error ?? e.message, "window", { toastTitle: toastTitle() });
  };
  const onRejection = (e: PromiseRejectionEvent) => {
    reportError(e.reason, "promise", { toastTitle: toastTitle() });
  };
  window.addEventListener("error", onError);
  window.addEventListener("unhandledrejection", onRejection);
  return () => {
    window.removeEventListener("error", onError);
    window.removeEventListener("unhandledrejection", onRejection);
  };
}

/** Solo para pruebas. */
export function __resetErrorState(): void {
  recent.clear();
  useToasts.setState({ toasts: [] });
}
