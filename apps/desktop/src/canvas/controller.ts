/**
 * Traduce ratón, rueda, trackpad y teclado en movimientos de cámara.
 * No toca React: escribe directamente en la cámara y avisa con `onChange`, para que la
 * interacción responda en el mismo frame.
 */
import {
  type Camera,
  homeCamera,
  Inertia,
  panBy,
  wheelZoomFactor,
  ZOOM_STEP,
  ZoomAnimator,
  zoomAround,
} from "./camera.ts";

export interface CameraControllerOptions {
  element: HTMLElement;
  reducedMotion: boolean;
  onChange: () => void;
}

const KEY_PAN_PX = 48;

export class CameraController {
  camera: Camera;
  private readonly el: HTMLElement;
  private readonly onChange: () => void;
  private reducedMotion: boolean;
  private readonly inertia = new Inertia();
  private readonly zoomAnim = new ZoomAnimator();
  private drag: { id: number; x: number; y: number } | null = null;
  private readonly abort = new AbortController();

  constructor(opts: CameraControllerOptions) {
    this.el = opts.element;
    this.onChange = opts.onChange;
    this.reducedMotion = opts.reducedMotion;
    this.camera = homeCamera(this.el.clientWidth, this.el.clientHeight);

    const o = { signal: this.abort.signal };
    this.el.addEventListener("pointerdown", this.onPointerDown, o);
    this.el.addEventListener("pointermove", this.onPointerMove, o);
    this.el.addEventListener("pointerup", this.onPointerUp, o);
    this.el.addEventListener("pointercancel", this.onPointerUp, o);
    this.el.addEventListener("wheel", this.onWheel, { ...o, passive: false });
    this.el.addEventListener("keydown", this.onKeyDown, o);
  }

  /** true mientras haya inercia o zoom animado: el lienzo debe seguir pintando. */
  get animating(): boolean {
    return this.inertia.active || this.zoomAnim.active;
  }

  setReducedMotion(v: boolean): void {
    this.reducedMotion = v;
    if (v) {
      this.inertia.stop();
      this.zoomAnim.stop();
    }
  }

  /** Avanza animaciones. Devuelve true si la cámara cambió. */
  update(dtMs: number): boolean {
    let changed = false;
    const d = this.inertia.step(dtMs);
    if (d) {
      this.camera = panBy(this.camera, d.dx, d.dy);
      changed = true;
    }
    if (this.zoomAnim.active) {
      this.camera = this.zoomAnim.step(this.camera, dtMs);
      changed = true;
    }
    return changed;
  }

  zoomIn(): void {
    this.zoomCentered(ZOOM_STEP);
  }

  zoomOut(): void {
    this.zoomCentered(1 / ZOOM_STEP);
  }

  resetView(): void {
    this.inertia.stop();
    this.zoomAnim.stop();
    this.camera = homeCamera(this.el.clientWidth, this.el.clientHeight);
    this.onChange();
  }

  destroy(): void {
    this.abort.abort();
  }

  private zoomCentered(factor: number): void {
    this.zoomBy(factor, this.el.clientWidth / 2, this.el.clientHeight / 2);
  }

  private zoomBy(factor: number, ax: number, ay: number): void {
    this.inertia.stop();
    if (this.reducedMotion) {
      this.camera = zoomAround(this.camera, ax, ay, this.camera.zoom * factor);
    } else {
      this.zoomAnim.zoomBy(this.camera, factor, ax, ay);
    }
    this.onChange();
  }

  private readonly onPointerDown = (e: PointerEvent) => {
    // Izquierdo o central. En la Fase 1 el izquierdo sobre un dispositivo lo seleccionará.
    if (e.button !== 0 && e.button !== 1) return;
    e.preventDefault();
    this.el.focus({ preventScroll: true });
    this.inertia.stop();
    this.zoomAnim.stop();
    this.drag = { id: e.pointerId, x: e.clientX, y: e.clientY };
    this.el.setPointerCapture(e.pointerId);
    this.el.dataset["dragging"] = "true";
  };

  private readonly onPointerMove = (e: PointerEvent) => {
    if (!this.drag || e.pointerId !== this.drag.id) return;
    const dx = e.clientX - this.drag.x;
    const dy = e.clientY - this.drag.y;
    this.drag.x = e.clientX;
    this.drag.y = e.clientY;
    this.camera = panBy(this.camera, dx, dy);
    this.inertia.track(dx, dy, e.timeStamp);
    this.onChange();
  };

  private readonly onPointerUp = (e: PointerEvent) => {
    if (!this.drag || e.pointerId !== this.drag.id) return;
    this.drag = null;
    delete this.el.dataset["dragging"];
    if (this.el.hasPointerCapture(e.pointerId)) this.el.releasePointerCapture(e.pointerId);
    if (!this.reducedMotion && this.inertia.release(e.timeStamp)) this.onChange();
    else this.inertia.stop();
  };

  private readonly onWheel = (e: WheelEvent) => {
    e.preventDefault();
    const rect = this.el.getBoundingClientRect();
    if (e.shiftKey) {
      this.inertia.stop();
      this.camera = panBy(this.camera, -(e.deltaY || e.deltaX), 0);
      this.onChange();
      return;
    }
    this.zoomBy(
      wheelZoomFactor(e.deltaY, e.deltaMode),
      e.clientX - rect.left,
      e.clientY - rect.top,
    );
  };

  private readonly onKeyDown = (e: KeyboardEvent) => {
    const step = e.shiftKey ? KEY_PAN_PX * 4 : KEY_PAN_PX;
    switch (e.key) {
      case "ArrowLeft":
        this.camera = panBy(this.camera, step, 0);
        break;
      case "ArrowRight":
        this.camera = panBy(this.camera, -step, 0);
        break;
      case "ArrowUp":
        this.camera = panBy(this.camera, 0, step);
        break;
      case "ArrowDown":
        this.camera = panBy(this.camera, 0, -step);
        break;
      case "+":
      case "=":
        this.zoomIn();
        e.preventDefault();
        return;
      case "-":
        this.zoomOut();
        e.preventDefault();
        return;
      case "0":
        this.resetView();
        e.preventDefault();
        return;
      default:
        return;
    }
    e.preventDefault();
    this.inertia.stop();
    this.onChange();
  };
}
