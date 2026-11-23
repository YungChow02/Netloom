import { hexToNumber, PcGlyph, RouterGlyph, SwitchGlyph, themes } from "@netloom/design-system";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useCanvas } from "../store/canvas.ts";
import {
  currentResolvedTheme,
  prefersReducedMotion,
  subscribeReducedMotion,
  useResolvedTheme,
} from "../store/prefs.ts";
import { createScene, type SceneColors, type SceneHandle } from "./scene.ts";
import "./canvas.css";

function colorsFor(theme: "light" | "dark"): SceneColors {
  const t = themes[theme];
  return { background: hexToNumber(t["canvas-bg"]), grid: hexToNumber(t["canvas-grid"]) };
}

export function CanvasView() {
  const { t } = useTranslation();
  const hostRef = useRef<HTMLDivElement>(null);
  const sceneRef = useRef<SceneHandle | null>(null);
  const theme = useResolvedTheme();
  // Los errores asíncronos se relanzan durante el render para que los capture el
  // ErrorBoundary de la región del lienzo.
  const [, setAsyncError] = useState<null>(null);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let disposed = false;
    let handle: SceneHandle | null = null;
    let lastZoom = -1;

    createScene({
      host,
      colors: colorsFor(currentResolvedTheme()),
      reducedMotion: prefersReducedMotion(),
      onStats: ({ fps, zoom }) => {
        const rounded = Math.round(zoom * 100) / 100;
        if (rounded !== lastZoom) {
          lastZoom = rounded;
          useCanvas.setState({ fps, zoom: rounded });
        } else {
          useCanvas.setState({ fps });
        }
      },
    })
      .then((h) => {
        if (disposed) {
          h.destroy();
          return;
        }
        handle = h;
        sceneRef.current = h;
        useCanvas.setState({
          renderer: h.rendererName,
          commands: {
            zoomIn: () => h.controller.zoomIn(),
            zoomOut: () => h.controller.zoomOut(),
            resetView: () => h.controller.resetView(),
          },
        });
      })
      .catch((err: unknown) => {
        if (!disposed) {
          setAsyncError(() => {
            throw err instanceof Error ? err : new Error(String(err));
          });
        }
      });

    const unsubscribeMotion = subscribeReducedMotion((v) => handle?.setReducedMotion(v));

    return () => {
      disposed = true;
      unsubscribeMotion();
      handle?.destroy();
      sceneRef.current = null;
      useCanvas.setState({ renderer: null, fps: null, commands: null });
    };
  }, []);

  useEffect(() => {
    sceneRef.current?.setColors(colorsFor(theme));
  }, [theme]);

  return (
    <div className="nl-canvas">
      <div
        ref={hostRef}
        className="nl-canvas__host"
        role="application"
        aria-label={t("canvas.label")}
        aria-roledescription="canvas"
        // biome-ignore lint/a11y/noNoninteractiveTabindex: role="application" con teclado propio (flechas, +, −, 0).
        tabIndex={0}
        data-testid="canvas"
      />
      <div className="nl-canvas__empty" aria-hidden="true">
        <div className="nl-canvas__glyphs">
          <PcGlyph size={28} />
          <span className="nl-canvas__wire" />
          <SwitchGlyph size={28} />
          <span className="nl-canvas__wire" />
          <RouterGlyph size={28} />
        </div>
        <p className="nl-canvas__empty-title">{t("canvas.emptyTitle")}</p>
        <p className="nl-canvas__empty-hint">{t("canvas.emptyHint", { shortcut: "0" })}</p>
      </div>
    </div>
  );
}
