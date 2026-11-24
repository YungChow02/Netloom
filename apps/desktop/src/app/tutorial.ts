/** Estado del tutorial interactivo (los pasos están en `Tutorial.tsx`). */
import { create } from "zustand";

const SEEN_KEY = "netloom.tutorialSeen";

interface TutorialState {
  /** Paso actual, o `null` si el tutorial no está abierto. */
  step: number | null;
  setStep(step: number | null): void;
}

export const useTutorial = create<TutorialState>()((set) => ({
  step: null,
  setStep(step) {
    set({ step });
  },
}));

export function startTutorial(): void {
  useTutorial.getState().setStep(0);
}

export function finishTutorial(): void {
  useTutorial.getState().setStep(null);
  markTutorialSeen();
}

export function markTutorialSeen(): void {
  try {
    localStorage.setItem(SEEN_KEY, "1");
  } catch {
    // Sin almacenamiento (modo privado): se volverá a ofrecer, sin más.
  }
}

export function tutorialSeen(): boolean {
  try {
    return localStorage.getItem(SEEN_KEY) === "1";
  } catch {
    return true;
  }
}
