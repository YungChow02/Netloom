import "@fontsource-variable/inter";
import "@fontsource-variable/jetbrains-mono";
import "@netloom/design-system/tokens.css";
import "@netloom/design-system/base.css";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./app/App.tsx";
import { EngineRequestError, startEngine } from "./engine/client.ts";
import { i18next, initI18n } from "./i18n/index.ts";
import { installGlobalErrorHandlers, reportError } from "./lib/errors.ts";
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

  // El motor arranca en paralelo: la interfaz no espera por él.
  startEngine().catch((err: unknown) => {
    let shown: unknown = err;
    if (err instanceof EngineRequestError) {
      if (err.failure.code === "unavailable") shown = i18next.t("errors.engineMissing");
      else if (err.failure.code === "timeout") shown = i18next.t("errors.engineTimeout");
    }
    reportError(shown, "engine", { toastTitle: toastTitle() });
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
