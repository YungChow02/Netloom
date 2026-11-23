import { themes } from "@netloom/design-system";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { useDocument } from "../store/document.ts";
import { currentResolvedTheme } from "../store/prefs.ts";
import type { SceneHandle } from "./scene.ts";

const W = 180;
const H = 120;

/**
 * Minimapa: dibuja la topología completa y el rectángulo visible. Pulsar o arrastrar
 * dentro mueve la vista. Se pinta con Canvas 2D en su propio rAF, solo cuando cambia algo.
 */
export function Minimap({ scene }: { scene: SceneHandle }) {
  const { t } = useTranslation();
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const c = ref.current;
    const g = c?.getContext("2d");
    if (!c || !g) return;
    const dpr = window.devicePixelRatio || 1;
    c.width = W * dpr;
    c.height = H * dpr;
    let raf = 0;
    let frame = { sx: 0, sy: 0, scale: 1 };

    const draw = () => {
      raf = 0;
      const doc = useDocument.getState().doc;
      const palette = themes[currentResolvedTheme()];
      const view = scene.view();
      const devices = Object.values(doc.devices);
      // Mundo visible = contenido ∪ vista actual.
      const cam = view.camera;
      const vx = -cam.x / cam.zoom;
      const vy = -cam.y / cam.zoom;
      const vw = view.width / cam.zoom;
      const vh = view.height / cam.zoom;
      let minX = vx;
      let minY = vy;
      let maxX = vx + vw;
      let maxY = vy + vh;
      for (const d of devices) {
        minX = Math.min(minX, d.position.x - 40);
        minY = Math.min(minY, d.position.y - 40);
        maxX = Math.max(maxX, d.position.x + 40);
        maxY = Math.max(maxY, d.position.y + 40);
      }
      const scale = Math.min(W / (maxX - minX), H / (maxY - minY));
      const ox = (W - (maxX - minX) * scale) / 2 - minX * scale;
      const oy = (H - (maxY - minY) * scale) / 2 - minY * scale;
      frame = { sx: ox, sy: oy, scale };

      g.setTransform(dpr, 0, 0, dpr, 0, 0);
      g.clearRect(0, 0, W, H);
      g.strokeStyle = palette["text-subtle"];
      g.globalAlpha = 0.6;
      g.lineWidth = 1;
      g.beginPath();
      for (const l of Object.values(doc.links)) {
        const a = doc.devices[l.a.device]?.position;
        const b = doc.devices[l.b.device]?.position;
        if (!a || !b) continue;
        g.moveTo(ox + a.x * scale, oy + a.y * scale);
        g.lineTo(ox + b.x * scale, oy + b.y * scale);
      }
      g.stroke();
      g.globalAlpha = 1;
      g.fillStyle = palette.text;
      for (const d of devices) {
        g.fillRect(ox + d.position.x * scale - 1.5, oy + d.position.y * scale - 1.5, 3, 3);
      }
      g.strokeStyle = palette["focus-ring"];
      g.lineWidth = 1.5;
      g.strokeRect(ox + vx * scale, oy + vy * scale, vw * scale, vh * scale);
    };
    const schedule = () => {
      if (!raf) raf = requestAnimationFrame(draw);
    };
    schedule();
    const unView = scene.onView(schedule);
    const unDoc = useDocument.subscribe((s, p) => {
      if (s.doc !== p.doc) schedule();
    });

    let dragging = false;
    const move = (e: PointerEvent) => {
      const r = c.getBoundingClientRect();
      const wx = (e.clientX - r.left - frame.sx) / frame.scale;
      const wy = (e.clientY - r.top - frame.sy) / frame.scale;
      scene.controller.centerOn(wx, wy);
    };
    const down = (e: PointerEvent) => {
      dragging = true;
      c.setPointerCapture(e.pointerId);
      move(e);
    };
    const over = (e: PointerEvent) => {
      if (dragging) move(e);
    };
    const up = (e: PointerEvent) => {
      dragging = false;
      if (c.hasPointerCapture(e.pointerId)) c.releasePointerCapture(e.pointerId);
    };
    c.addEventListener("pointerdown", down);
    c.addEventListener("pointermove", over);
    c.addEventListener("pointerup", up);
    return () => {
      if (raf) cancelAnimationFrame(raf);
      unView();
      unDoc();
      c.removeEventListener("pointerdown", down);
      c.removeEventListener("pointermove", over);
      c.removeEventListener("pointerup", up);
    };
  }, [scene]);

  return (
    <canvas
      ref={ref}
      className="nl-minimap nl-glass"
      style={{ width: W, height: H }}
      aria-label={t("canvas.minimap")}
      role="img"
      data-testid="minimap"
    />
  );
}
