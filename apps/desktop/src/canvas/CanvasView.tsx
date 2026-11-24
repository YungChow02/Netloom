import { PcGlyph, RouterGlyph, SwitchGlyph } from "@netloom/design-system";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { SIM_SLOWDOWN } from "../engine/runner.ts";
import { i18next } from "../i18n/index.ts";
import { reportError, useToasts } from "../lib/errors.ts";
import { addDevice } from "../model/actions.ts";
import { isPlaceable } from "../model/catalog.ts";
import { useCanvas } from "../store/canvas.ts";
import { useDocument } from "../store/document.ts";
import { useEditor } from "../store/editor.ts";
import {
  currentResolvedTheme,
  prefersReducedMotion,
  subscribeReducedMotion,
  useResolvedTheme,
} from "../store/prefs.ts";
import { useSim, virtualRate } from "../store/sim.ts";
import { Minimap } from "./Minimap.tsx";
import { createScene, type SceneHandle } from "./scene.ts";
import "./canvas.css";

export const DEVICE_DRAG_TYPE = "application/x-netloom-device";

/** Conecta la escena con los stores sin pasar por el render de React. */
function bindScene(scene: SceneHandle): () => void {
  scene.setDocument(useDocument.getState().doc);
  const ed = useEditor.getState();
  scene.setSelection(ed.selection, ed.selectedLink);
  scene.setLinkStates(useSim.getState().links);
  scene.setWireless(useSim.getState().wireless);

  const now = () => {
    const s = useSim.getState();
    return s.clock.nowNs + (performance.now() - s.clockAt) * virtualRate(s.clock, SIM_SLOWDOWN);
  };
  const pushHops = () => {
    const s = useSim.getState();
    // En tiempo real los saltos duran 1 ms: no se animan.
    const animate = s.clock.mode === "simulation";
    scene.setHops(animate ? Object.values(s.hops) : [], now);
  };
  pushHops();

  const unsubs = [
    useDocument.subscribe((s, prev) => {
      if (s.doc !== prev.doc) scene.setDocument(s.doc);
    }),
    useEditor.subscribe((s, prev) => {
      if (s.selection !== prev.selection || s.selectedLink !== prev.selectedLink) {
        scene.setSelection(s.selection, s.selectedLink);
      }
    }),
    useSim.subscribe((s, prev) => {
      if (s.links !== prev.links) scene.setLinkStates(s.links);
      if (s.wireless !== prev.wireless) scene.setWireless(s.wireless);
      if (s.hops !== prev.hops || s.clock.mode !== prev.clock.mode) pushHops();
    }),
  ];
  return () => {
    for (const u of unsubs) u();
  };
}

export function connectFailureText(reason: string): string {
  return i18next.t(`canvas.connectFailed.${reason}` as "canvas.connectFailed.missing");
}

export function CanvasView() {
  const { t } = useTranslation();
  const hostRef = useRef<HTMLDivElement>(null);
  const sceneRef = useRef<SceneHandle | null>(null);
  const [scene, setScene] = useState<SceneHandle | null>(null);
  const theme = useResolvedTheme();
  const tool = useEditor((s) => s.tool);
  const empty = useDocument((s) => Object.keys(s.doc.devices).length === 0);
  // Los errores asíncronos se relanzan durante el render para que los capture el
  // ErrorBoundary de la región del lienzo.
  const [, setAsyncError] = useState<null>(null);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let disposed = false;
    let handle: SceneHandle | null = null;
    let unbind: (() => void) | null = null;
    let lastZoom = -1;

    createScene({
      host,
      theme: currentResolvedTheme(),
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
      onConnectFailed: (reason) => {
        useToasts.getState().push({
          id: `connect-${Date.now()}`,
          title: i18next.t("canvas.connectFailed.title"),
          body: connectFailureText(reason),
        });
      },
    })
      .then((h) => {
        if (disposed) {
          h.destroy();
          return;
        }
        handle = h;
        sceneRef.current = h;
        unbind = bindScene(h);
        if (window.__netloom) {
          window.__netloom.worldToClient = (x, y) => {
            const r = host.getBoundingClientRect();
            const c = h.controller.camera;
            return { x: r.left + x * c.zoom + c.x, y: r.top + y * c.zoom + c.y };
          };
        }
        setScene(h);
        useCanvas.setState({
          renderer: h.rendererName,
          commands: {
            zoomIn: () => h.controller.zoomIn(),
            zoomOut: () => h.controller.zoomOut(),
            resetView: () => h.controller.resetView(),
            viewCenter: () => {
              const v = h.view();
              return h.clientToWorld(
                host.getBoundingClientRect().left + v.width / 2,
                host.getBoundingClientRect().top + v.height / 2,
              );
            },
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
      unbind?.();
      handle?.destroy();
      sceneRef.current = null;
      setScene(null);
      useCanvas.setState({ renderer: null, fps: null, commands: null });
    };
  }, []);

  useEffect(() => {
    sceneRef.current?.setTheme(theme);
  }, [theme]);

  const onDrop = (e: React.DragEvent) => {
    const kind = e.dataTransfer.getData(DEVICE_DRAG_TYPE);
    const s = sceneRef.current;
    if (!s || !isPlaceable(kind)) return;
    e.preventDefault();
    try {
      const id = addDevice(kind, s.clientToWorld(e.clientX, e.clientY));
      useEditor.getState().select([id]);
      hostRef.current?.focus({ preventScroll: true });
    } catch (err) {
      reportError(err, "canvas:drop");
    }
  };

  return (
    <div className="nl-canvas" data-tool={tool}>
      <div
        ref={hostRef}
        className="nl-canvas__host"
        role="application"
        aria-label={t("canvas.label")}
        aria-roledescription="canvas"
        // biome-ignore lint/a11y/noNoninteractiveTabindex: role="application" con teclado propio (flechas, +, −, 0, Supr, V, C).
        tabIndex={0}
        data-testid="canvas"
        onDragOver={(e) => {
          if (e.dataTransfer.types.includes(DEVICE_DRAG_TYPE)) {
            e.preventDefault();
            e.dataTransfer.dropEffect = "copy";
          }
        }}
        onDrop={onDrop}
      />
      {empty ? (
        <div className="nl-canvas__empty" aria-hidden="true">
          <div className="nl-canvas__glyphs">
            <PcGlyph size={28} />
            <span className="nl-canvas__wire" />
            <SwitchGlyph size={28} />
            <span className="nl-canvas__wire" />
            <RouterGlyph size={28} />
          </div>
          <p className="nl-canvas__empty-title">{t("canvas.emptyTitle")}</p>
          <p className="nl-canvas__empty-hint">{t("canvas.emptyHint")}</p>
        </div>
      ) : null}
      {scene ? <Minimap scene={scene} /> : null}
    </div>
  );
}
