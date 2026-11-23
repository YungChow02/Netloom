import { isTauri } from "@tauri-apps/api/core";

type Level = "error" | "warn" | "info";

/**
 * Registro unificado. Dentro de Tauri escribe en el archivo de log rotado del proceso
 * nativo; en el navegador, en la consola. Nunca lanza: un fallo al registrar no puede
 * convertirse en un segundo error.
 */
export async function log(level: Level, message: string): Promise<void> {
  try {
    if (isTauri()) {
      const plugin = await import("@tauri-apps/plugin-log");
      await plugin[level](message);
      return;
    }
  } catch {
    // Si el plugin no está disponible, se recurre a la consola.
  }
  console[level](message);
}
