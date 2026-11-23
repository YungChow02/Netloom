import "@fontsource-variable/inter";
import "@fontsource-variable/jetbrains-mono";
import "@netloom/design-system/tokens.css";
import "@netloom/design-system/base.css";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./app/App.tsx";
import { installBenchmarkHook } from "./app/bench.ts";
import { offerRecovery, startAutosave } from "./app/documentActions.ts";
import { installShortcuts } from "./app/shortcuts.ts";
import { connectEngine } from "./engine/bridge.ts";
import { EngineRequestError, startEngine } from "./engine/client.ts";
import { i18next, initI18n } from "./i18n/index.ts";
import { installGlobalErrorHandlers, reportError } from "./lib/errors.ts";
import { useDocument } from "./store/document.ts";
import { applyThemeAttribute, usePrefs } from "./store/prefs.ts";

const toastTitle = () => i18next.t("errors.toastTitle");

async function boot(): Promise<void> {
  installGlobalErrorHandlers(toastTitle);

  const { theme, locale } = usePrefs.getState();
  applyThemeAttribute(theme);
  await initI18n(locale);

  const container = document.getElementById("root");
  if (!container) throw new Error("No se encontró el elemento #root");

  createRoot(container, {
    // Errores que ningún ErrorBoundary capturó: se registran y se avisa al usuario.
    onUncaughtError: (error) => reportError(error, "react:uncaught", { toastTitle: toastTitle() }),
    onRecoverableError: (error) => reportError(error, "react:recoverable", { toast: false }),
  }).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );

  installShortcuts();
  installBenchmarkHook();
  // Si el usuario elige un documento nuevo, que salga en su idioma.
  if (!useDocument.getState().doc.meta.title) {
    useDocument.setState((s) => ({ doc: { ...s.doc, meta: { ...s.doc.meta, locale } } }));
  }

  // El motor arranca en paralelo: la interfaz no espera por él.
  startEngine()
    .then((client) => {
      connectEngine(client, (err) => reportError(err, "engine", { toastTitle: toastTitle() }));
    })
    .catch((err: unknown) => {
      let shown: unknown = err;
      if (err instanceof EngineRequestError) {
        if (err.failure.code === "unavailable") shown = i18next.t("errors.engineMissing");
        else if (err.failure.code === "timeout") shown = i18next.t("errors.engineTimeout");
      }
      reportError(shown, "engine", { toastTitle: toastTitle() });
    })
    // La recuperación se ofrece con el motor listo, para poder validar el archivo.
    .finally(() => {
      void offerRecovery().finally(() => startAutosave());
    });
}

boot().catch((err: unknown) => {
  reportError(err, "boot", { toast: false });
  const root = document.getElementById("root");
  if (root) {
    root.innerHTML = "";
    const p = document.createElement("p");
    p.style.cssText = "padding:24px;font-family:system-ui";
    p.textContent = `Netloom could not start / Netloom no pudo iniciarse: ${String(err)}`;
    root.appendChild(p);
  }
});
