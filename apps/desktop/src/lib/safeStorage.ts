import type { StateStorage } from "zustand/middleware";

/**
 * `localStorage` que nunca lanza: en modo privado, con el almacenamiento bloqueado o
 * lleno, las lecturas devuelven null y las escrituras se ignoran. Solo se usa para
 * preferencias del usuario, nunca para datos que deban persistir con garantías.
 */
export const safeLocalStorage: StateStorage = {
  getItem(name) {
    try {
      return globalThis.localStorage?.getItem(name) ?? null;
    } catch {
      return null;
    }
  },
  setItem(name, value) {
    try {
      globalThis.localStorage?.setItem(name, value);
    } catch {
      // Sin almacenamiento disponible: la preferencia vive solo en esta sesión.
    }
  },
  removeItem(name) {
    try {
      globalThis.localStorage?.removeItem(name);
    } catch {
      // Igual que arriba.
    }
  },
};
