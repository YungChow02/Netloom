/**
 * Escena PixiJS v8. Prefiere WebGPU y, si no está disponible, PixiJS recurre a WebGL.
 *
 * Pinta bajo demanda: el bucle de `requestAnimationFrame` corre siempre (es barato y
 * sirve para medir la fluidez del hilo principal), pero `renderer.render` solo se llama
 * cuando algo cambió. Así la app no gasta GPU ni batería con el lienzo quieto.
 */
// Sustituye la generación de código en tiempo de ejecución de PixiJS para cumplir la CSP
// sin 'unsafe-eval'.
import "pixi.js/unsafe-eval";
import { Application, Container, Texture, TilingSprite } from "pixi.js";
import { CameraController } from "./controller.ts";

export interface SceneColors {
  background: number;
  grid: number;
}

export interface SceneStats {
  fps: number;
  zoom: number;
}

export interface SceneHandle {
  readonly rendererName: string;
  readonly controller: CameraController;
  setColors(c: SceneColors): void;
  setReducedMotion(v: boolean): void;
  destroy(): void;
}

export interface SceneOptions {
  host: HTMLElement;
  colors: SceneColors;
  reducedMotion: boolean;
  onStats: (s: SceneStats) => void;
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
  const app = new Application();
  await app.init({
    preference: "webgpu",
    width: Math.max(1, host.clientWidth),
    height: Math.max(1, host.clientHeight),
    background: opts.colors.background,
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
  grid.tint = opts.colors.grid;
  const world = new Container({ label: "world" });
  app.stage.addChild(grid, world);

  let dirty = true;
  let continuous = false;
  const markDirty = () => {
    dirty = true;
  };

  const controller = new CameraController({
    element: host,
    reducedMotion: opts.reducedMotion,
    onChange: markDirty,
  });

  const applyCamera = () => {
    const { x, y, zoom } = controller.camera;
    world.position.set(x, y);
    world.scale.set(zoom);
    // La textura mide GRID*2 px y representa GRID unidades de mundo.
    grid.tileScale.set(zoom / 2);
    grid.tilePosition.set(x, y);
    // La rejilla se desvanece al alejarse para no convertirse en ruido.
    grid.alpha = Math.min(1, Math.max(0, (zoom - 0.3) / 0.4)) * 0.9;
  };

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
    if (dirty || continuous) {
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
    setColors(c) {
      app.renderer.background.color = c.background;
      grid.tint = c.grid;
      markDirty();
    },
    setReducedMotion(v) {
      controller.setReducedMotion(v);
    },
    destroy() {
      if (destroyed) return;
      destroyed = true;
      cancelAnimationFrame(raf);
      resize.disconnect();
      controller.destroy();
      delete window.__netloomPerf;
      // Destruye renderizador, escena y sprites; la textura compartida se conserva.
      app.destroy({ removeView: true }, { children: true });
    },
  };
}
