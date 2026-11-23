import { MotionConfig } from "motion/react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { CanvasView } from "../canvas/CanvasView.tsx";
import { setLocale } from "../i18n/index.ts";
import { useDiagnostics } from "../store/diagnostics.ts";
import { applyThemeAttribute, usePrefs } from "../store/prefs.ts";
import { ErrorBoundary } from "./ErrorBoundary.tsx";
import { StatusBar } from "./StatusBar.tsx";
import { Toasts } from "./Toasts.tsx";
import { TopBar } from "./TopBar.tsx";
import "./app.css";

/** Lanza durante el render cuando el usuario pide probar la recuperación ante errores. */
function CrashProbe() {
  const { t } = useTranslation();
  const crash = useDiagnostics((s) => s.crashCanvas);
  if (crash) throw new Error(t("errors.testError"));
  return null;
}

export function App() {
  const theme = usePrefs((s) => s.theme);
  const locale = usePrefs((s) => s.locale);
  const clearDiagnostics = useDiagnostics((s) => s.clear);

  useEffect(() => {
    applyThemeAttribute(theme);
  }, [theme]);

  useEffect(() => {
    void setLocale(locale);
  }, [locale]);

  return (
    <MotionConfig reducedMotion="user">
      <div className="nl-shell">
        <TopBar />
        <main className="nl-main">
          <ErrorBoundary region="canvas" onReset={clearDiagnostics}>
            <CrashProbe />
            <CanvasView />
          </ErrorBoundary>
        </main>
        <StatusBar />
      </div>
      <Toasts />
    </MotionConfig>
  );
}
