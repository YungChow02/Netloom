import type { ThemeName } from "@netloom/design-system";
import { useSyncExternalStore } from "react";
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import { type AppLocale, detectLocale, SUPPORTED_LOCALES } from "../i18n/index.ts";
import { safeLocalStorage } from "../lib/safeStorage.ts";

export type ThemePreference = "system" | ThemeName;

interface PrefsState {
  theme: ThemePreference;
  locale: AppLocale;
  setTheme: (t: ThemePreference) => void;
  setLocale: (l: AppLocale) => void;
}

export const usePrefs = create<PrefsState>()(
  persist(
    (set) => ({
      theme: "system",
      locale: detectLocale(globalThis.navigator?.languages ?? []),
      setTheme: (theme) => set({ theme }),
      setLocale: (locale) => set({ locale }),
    }),
    {
      name: "netloom.prefs",
      version: 1,
      storage: createJSONStorage(() => safeLocalStorage),
      partialize: (s) => ({ theme: s.theme, locale: s.locale }),
      // Descarta valores corruptos o de versiones futuras en lugar de romper el arranque.
      merge: (persisted, current) => {
        const p = (persisted ?? {}) as Partial<PrefsState>;
        return {
          ...current,
          theme: isTheme(p.theme) ? p.theme : current.theme,
          locale: isLocale(p.locale) ? p.locale : current.locale,
        };
      },
    },
  ),
);

export function isTheme(v: unknown): v is ThemePreference {
  return v === "system" || v === "light" || v === "dark";
}

export function isLocale(v: unknown): v is AppLocale {
  return typeof v === "string" && (SUPPORTED_LOCALES as readonly string[]).includes(v);
}

export function resolveTheme(pref: ThemePreference, systemDark: boolean): ThemeName {
  if (pref === "system") return systemDark ? "dark" : "light";
  return pref;
}

const DARK_QUERY = "(prefers-color-scheme: dark)";

function subscribeSystemDark(cb: () => void): () => void {
  const mq = globalThis.matchMedia?.(DARK_QUERY);
  mq?.addEventListener("change", cb);
  return () => mq?.removeEventListener("change", cb);
}

const getSystemDark = () => globalThis.matchMedia?.(DARK_QUERY).matches ?? false;

/** Tema efectivo, reactivo a la preferencia del usuario y a la del sistema operativo. */
export function useResolvedTheme(): ThemeName {
  const pref = usePrefs((s) => s.theme);
  const systemDark = useSyncExternalStore(subscribeSystemDark, getSystemDark, () => false);
  return resolveTheme(pref, systemDark);
}

/** Tema efectivo en este momento, para código fuera del ciclo de render. */
export function currentResolvedTheme(): ThemeName {
  return resolveTheme(usePrefs.getState().theme, getSystemDark());
}

/** Aplica la preferencia al documento: sin atributo, el CSS sigue al sistema. */
export function applyThemeAttribute(pref: ThemePreference): void {
  const root = document.documentElement;
  if (pref === "system") delete root.dataset["theme"];
  else root.dataset["theme"] = pref;
}

const REDUCED_MOTION_QUERY = "(prefers-reduced-motion: reduce)";

export function prefersReducedMotion(): boolean {
  return globalThis.matchMedia?.(REDUCED_MOTION_QUERY).matches ?? false;
}

export function subscribeReducedMotion(cb: (reduced: boolean) => void): () => void {
  const mq = globalThis.matchMedia?.(REDUCED_MOTION_QUERY);
  const handler = () => cb(mq?.matches ?? false);
  mq?.addEventListener("change", handler);
  return () => mq?.removeEventListener("change", handler);
}
