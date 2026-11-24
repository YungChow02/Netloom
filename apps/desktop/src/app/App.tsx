import { MotionConfig } from "motion/react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { CanvasView } from "../canvas/CanvasView.tsx";
import { setLocale } from "../i18n/index.ts";
import { useDiagnostics } from "../store/diagnostics.ts";
import { applyThemeAttribute, usePrefs } from "../store/prefs.ts";
import { BottomPanel } from "./BottomPanel.tsx";
import { CommandPalette } from "./CommandPalette.tsx";
import { ConfirmDialog } from "./ConfirmDialog.tsx";
import { ConnectDialog } from "./ConnectDialog.tsx";
import { ErrorBoundary } from "./ErrorBoundary.tsx";
import { ExportDialog } from "./ExportDialog.tsx";
import { Inspector } from "./Inspector.tsx";
import { Palette } from "./Palette.tsx";
import { ShortcutsDialog } from "./ShortcutsDialog.tsx";
import { StatusBar } from "./StatusBar.tsx";
import { TemplatesDialog } from "./TemplatesDialog.tsx";
import { Toasts } from "./Toasts.tsx";
import { TopBar } from "./TopBar.tsx";
import { Tutorial } from "./Tutorial.tsx";
import "./app.css";
import "./panels.css";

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
        <div className="nl-workspace">
          <Palette />
          <div className="nl-center">
            <main className="nl-main">
              <ErrorBoundary region="canvas" onReset={clearDiagnostics}>
                <CrashProbe />
                <CanvasView />
              </ErrorBoundary>
            </main>
            <ErrorBoundary region="panel">
              <BottomPanel />
            </ErrorBoundary>
          </div>
          <ErrorBoundary region="panel">
            <Inspector />
          </ErrorBoundary>
        </div>
        <StatusBar />
      </div>
      <Toasts />
      <TemplatesDialog />
      <ExportDialog />
      <ConnectDialog />
      <CommandPalette />
      <ShortcutsDialog />
      <Tutorial />
      <ConfirmDialog />
    </MotionConfig>
  );
}
