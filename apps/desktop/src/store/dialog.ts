/** Diálogo de confirmación modal, accesible y basado en promesas. */
import { create } from "zustand";

export interface ConfirmRequest {
  title: string;
  body: string;
  confirm: string;
  cancel: string;
  /** Acción destructiva: el botón principal se pinta en rojo. */
  danger?: boolean;
}

interface DialogState {
  current: (ConfirmRequest & { resolve: (ok: boolean) => void }) | null;
  ask(req: ConfirmRequest): Promise<boolean>;
  answer(ok: boolean): void;
}

export const useDialog = create<DialogState>()((set, get) => ({
  current: null,
  ask(req) {
    // Si había otro abierto, se resuelve como cancelado.
    get().current?.resolve(false);
    return new Promise<boolean>((resolve) => set({ current: { ...req, resolve } }));
  },
  answer(ok) {
    const c = get().current;
    set({ current: null });
    c?.resolve(ok);
  },
}));
