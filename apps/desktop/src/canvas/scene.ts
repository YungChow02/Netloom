/**
 * Escena PixiJS v8. Prefiere WebGPU y, si no está disponible, PixiJS recurre a WebGL.
 *
 * Pinta bajo demanda: el bucle de `requestAnimationFrame` corre siempre (es barato y
 * sirve para medir la fluidez del hilo principal), pero `renderer.render` solo se llama
 * cuando algo cambió o hay sobres en movimiento.
 */
// Sustituye la generación de código en tiempo de ejecución de PixiJS para cumplir la CSP
// sin 'unsafe-eval'.
import "pixi.js/unsafe-eval";
import type { ThemeName } from "@netloom/design-system";
import type { ProjectFile } from "@netloom/schema-ts";
import { Application, Container, Graphics, Texture, TilingSprite } from "pixi.js";
import type { Hop, LinkInfo, WifiLink } from "../engine/types.ts";
import { screenToWorld } from "./camera.ts";
import { CameraController } from "./controller.ts";
import { Interaction, type Overlay } from "./interaction.ts";
import { PacketView } from "./packets.ts";
import { type CanvasPalette, paletteFor } from "./textures.ts";
import { TopologyView } from "./topology.ts";

export interface SceneStats {
  fps: number;
  zoom: number;
}

/** Vista actual, para el minimapa. */
export interface ViewInfo {
  camera: { x: number; y: number; zoom: number };
  width: number;
  height: number;
}

export interface SceneHandle {
  readonly rendererName: string;
  readonly controller: CameraController;
  readonly topology: TopologyView;
  setTheme(theme: ThemeName): void;
  setReducedMotion(v: boolean): void;
  setDocument(doc: ProjectFile): void;
  setLinkStates(links: Record<string, LinkInfo>): void;
  /** Asociaciones de radio: se dibujan como líneas de puntos. */
  setWireless(links: WifiLink[]): void;
  setSelection(selection: string[], selectedLink: string | null): void;
  /** Tramas en vuelo y función que da el instante virtual estimado ahora. */
  setHops(hops: Hop[], now: () => number): void;
  clientToWorld(clientX: number, clientY: number): { x: number; y: number };
  view(): ViewInfo;
  onView(cb: () => void): () => void;
  destroy(): void;
}

export interface SceneOptions {
  host: HTMLElement;
  theme: ThemeName;
  reducedMotion: boolean;
  onStats: (s: SceneStats) => void;
  onConnectFailed: (reason: string) => void;
}

/** Separación de la rejilla en unidades de mundo. */
const GRID = 24;
const STATS_INTERVAL_MS = 500;
const PERF_BUFFER = 600;

/** Datos de rendimiento expuestos para las pruebas E2E y el diagnóstico. */
export interface PerfProbe {
  /** Duraciones de los últimos frames, en ms. */
  frameTimes(): number[];
  /** Fuerza pintar en cada frame (para medir el peor caso). */
  setContinuous(v: boolean): void;
  rendererName: string;
}

declare global {
  interface Window {
    __netloomPerf?: PerfProbe;
  }
}

/**
 * Textura del punto de la rejilla, compartida durante toda la sesión. Es diminuta
 * (48×48 px) y nunca se destruye: PixiJS guarda referencias a las texturas en su caché
 * global de bind groups de lotes, así que destruirla al desmontar el lienzo produce avisos
 * y, recrearla en cada montaje, crecería esa caché. Una sola instancia mantiene la memoria
 * constante.
 */
let sharedDotTexture: Texture | null = null;
function dotTexture(): Texture {
  sharedDotTexture ??= makeDotTexture();
  return sharedDotTexture;
}

function makeDotTexture(): Texture {
  const scale = 2;
  const c = document.createElement("canvas");
  c.width = GRID * scale;
  c.height = GRID * scale;
  const g = c.getContext("2d");
  if (g) {
    g.fillStyle = "#ffffff";
    g.beginPath();
    g.arc(scale, scale, 1.1 * scale, 0, Math.PI * 2);
    g.fill();
  }
  return Texture.from(c);
}

export async function createScene(opts: SceneOptions): Promise<SceneHandle> {
  const { host } = opts;
  // Las etiquetas usan fuentes bitmap generadas al vuelo: hay que esperar a la fuente.
  await document.fonts?.ready;
  let palette: CanvasPalette = paletteFor(opts.theme);
  const app = new Application();
  await app.init({
    preference: "webgpu",
    width: Math.max(1, host.clientWidth),
    height: Math.max(1, host.clientHeight),
    background: palette.bg,
    antialias: true,
    autoDensity: true,
    resolution: window.devicePixelRatio || 1,
    autoStart: false,
    sharedTicker: false,
  });
  app.ticker.stop();

  const canvas = app.canvas;
  canvas.style.display = "block";
  canvas.style.width = "100%";
  canvas.style.height = "100%";
  host.appendChild(canvas);

  const grid = new TilingSprite({
    texture: dotTexture(),
    width: app.screen.width,
    height: app.screen.height,
  });
  grid.tint = palette.grid;
  const world = new Container({ label: "world" });
  const topology = new TopologyView(opts.theme, palette);
  const packets = new PacketView(palette);
  const overlayG = new Graphics();
  world.addChild(topology.root, packets.root, overlayG);
  app.stage.addChild(grid, world);

  let dirty = true;
  let continuous = false;
  const markDirty = () => {
    dirty = true;
  };
  const viewListeners = new Set<() => void>();

  const controller = new CameraController({
    element: host,
    reducedMotion: opts.reducedMotion,
    onChange: markDirty,
  });
  controller.contentBounds = () => topology.bounds();

  let overlay: Overlay = { marquee: null, guides: { x: null, y: null }, rubber: null };
  const drawOverlay = () => {
    overlayG.clear();
    const z = controller.camera.zoom;
    const { marquee, guides, rubber } = overlay;
    if (marquee) {
      overlayG
        .rect(marquee.x, marquee.y, marquee.w, marquee.h)
        .fill({ color: palette.accent, alpha: 0.08 })
        .stroke({ width: 1 / z, color: palette.accent, alpha: 0.9 });
    }
    if (guides.x !== null || guides.y !== null) {
      const tl = screenToWorld(controller.camera, 0, 0);
      const br = screenToWorld(controller.camera, app.screen.width, app.screen.height);
      if (guides.x !== null) overlayG.moveTo(guides.x, tl.y).lineTo(guides.x, br.y);
      if (guides.y !== null) overlayG.moveTo(tl.x, guides.y).lineTo(br.x, guides.y);
      overlayG.stroke({ width: 1 / z, color: palette.accent, alpha: 0.7 });
    }
    if (rubber) {
      overlayG
        .moveTo(rubber.from.x, rubber.from.y)
        .lineTo(rubber.to.x, rubber.to.y)
        .stroke({ width: 2 / z, color: palette.accent, alpha: 0.9 });
      overlayG.circle(rubber.to.x, rubber.to.y, 4 / z).fill({ color: palette.accent });
    }
  };

  const interaction = new Interaction({
    element: host,
    controller,
    topology,
    setOverlay(o) {
      overlay = o;
      drawOverlay();
      markDirty();
    },
    notify(_kind, reason) {
      opts.onConnectFailed(reason);
    },
  });

  let lastZoom = -1;
  const applyCamera = () => {
    const { x, y, zoom } = controller.camera;
    world.position.set(x, y);
    world.scale.set(zoom);
    // La textura mide GRID*2 px y representa GRID unidades de mundo.
    grid.tileScale.set(zoom / 2);
    grid.tilePosition.set(x, y);
    // La rejilla se desvanece al alejarse para no convertirse en ruido.
    grid.alpha = Math.min(1, Math.max(0, (zoom - 0.3) / 0.4)) * 0.9;
    if (zoom !== lastZoom) {
      lastZoom = zoom;
      topology.setZoom(zoom);
      if (
        overlay.marquee ||
        overlay.rubber ||
        overlay.guides.x !== null ||
        overlay.guides.y !== null
      ) {
        drawOverlay();
      }
    }
    for (const cb of viewListeners) cb();
  };

  let hops: Hop[] = [];
  let nowFn: () => number = () => 0;
  const position = (id: string) => topology.center(id);

  const resize = new ResizeObserver(() => {
    const w = Math.max(1, host.clientWidth);
    const h = Math.max(1, host.clientHeight);
    app.renderer.resize(w, h);
    grid.width = w;
    grid.height = h;
    markDirty();
  });
  resize.observe(host);

  const frameTimes = new Float32Array(PERF_BUFFER);
  let frameIndex = 0;
  let frameCount = 0;
  let last = performance.now();
  let statsFrames = 0;
  let statsStart = last;
  let raf = 0;

  const loop = (now: number) => {
    const dt = now - last;
    last = now;
    frameTimes[frameIndex] = dt;
    frameIndex = (frameIndex + 1) % PERF_BUFFER;
    frameCount = Math.min(frameCount + 1, PERF_BUFFER);

    if (controller.update(dt)) dirty = true;
    const moving = hops.length > 0 && packets.update(hops, nowFn(), position) > 0;
    if (dirty || continuous || moving) {
      dirty = false;
      applyCamera();
      app.renderer.render(app.stage);
    }

    statsFrames++;
    if (now - statsStart >= STATS_INTERVAL_MS) {
      opts.onStats({
        fps: Math.round((statsFrames * 1000) / (now - statsStart)),
        zoom: controller.camera.zoom,
      });
      statsFrames = 0;
      statsStart = now;
    }
    raf = requestAnimationFrame(loop);
  };
  raf = requestAnimationFrame(loop);

  const rendererName = app.renderer.name;
  window.__netloomPerf = {
    rendererName,
    frameTimes: () => {
      const out: number[] = [];
      for (let i = 0; i < frameCount; i++) {
        out.push(frameTimes[(frameIndex - frameCount + i + PERF_BUFFER) % PERF_BUFFER] ?? 0);
      }
      return out;
    },
    setContinuous: (v) => {
      continuous = v;
    },
  };

  let destroyed = false;
  return {
    rendererName,
    controller,
    topology,
    setTheme(theme) {
      palette = paletteFor(theme);
      app.renderer.background.color = palette.bg;
      grid.tint = palette.grid;
      topology.setTheme(theme, palette);
      packets.setPalette(palette);
      drawOverlay();
      markDirty();
    },
    setReducedMotion(v) {
      controller.setReducedMotion(v);
    },
    setDocument(doc) {
      topology.setDocument(doc);
      markDirty();
    },
    setLinkStates(links) {
      topology.setLinkStates(links);
      markDirty();
    },
    setWireless(links) {
      topology.setWireless(links);
      markDirty();
    },
    setSelection(selection, selectedLink) {
      topology.setSelection(selection, selectedLink);
      markDirty();
    },
    setHops(next, now) {
      hops = next;
      nowFn = now;
      if (next.length === 0) packets.update([], 0, position);
      markDirty();
    },
    clientToWorld(clientX, clientY) {
      const r = host.getBoundingClientRect();
      return screenToWorld(controller.camera, clientX - r.left, clientY - r.top);
    },
    view() {
      return { camera: controller.camera, width: app.screen.width, height: app.screen.height };
    },
    onView(cb) {
      viewListeners.add(cb);
      return () => viewListeners.delete(cb);
    },
    destroy() {
      if (destroyed) return;
      destroyed = true;
      cancelAnimationFrame(raf);
      resize.disconnect();
      interaction.destroy();
      controller.destroy();
      viewListeners.clear();
      delete window.__netloomPerf;
      // Destruye renderizador, escena y sprites; las texturas compartidas se conservan.
      app.destroy({ removeView: true }, { children: true });
    },
  };
}
