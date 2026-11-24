/**
 * Escena de rendimiento: rejilla de switches con ~500 dispositivos y ~1000 cables, para
 * medir la meta de 60 FPS (docs/00-arquitectura.md, 2.5). Es una prueba de dibujo: la
 * rejilla tiene bucles de capa 2, así que no está pensada para generar tráfico.
 */
import type { Link, ProjectFile } from "@netloom/schema-ts";
import { createDevice, newProject } from "../model/catalog.ts";
import { APP_VERSION, useDocument } from "../store/document.ts";
import { useEditor } from "../store/editor.ts";

export function benchmarkProject(cols = 25, rows = 20): ProjectFile {
  const p = newProject("es", "benchmark", APP_VERSION);
  const id = (c: number, r: number) => `b-${c}-${r}`;
  const names: string[] = [];
  for (let r = 0; r < rows; r++) {
    for (let c = 0; c < cols; c++) {
      const d = createDevice("switch-l2", id(c, r), { x: c * 140, y: r * 120 }, names);
      names.push(d.name);
      p.devices[d.id] = d;
    }
  }
  const nextPort = new Map<string, number>();
  const port = (dev: string) => {
    const n = nextPort.get(dev) ?? 0;
    nextPort.set(dev, n + 1);
    return `f0/${n + 1}`;
  };
  const add = (a: string, b: string) => {
    const link: Link = {
      id: `bl-${a}-${b}`,
      a: { device: a, port: port(a) },
      b: { device: b, port: port(b) },
      cable: "copper-cross",
    };
    p.links[link.id] = link;
  };
  for (let r = 0; r < rows; r++) {
    for (let c = 0; c < cols; c++) {
      if (c + 1 < cols) add(id(c, r), id(c + 1, r));
      if (r + 1 < rows) add(id(c, r), id(c, r + 1));
    }
  }
  // Diagonales hasta llegar a 1000 cables.
  for (let r = 0; r + 1 < rows && Object.keys(p.links).length < 1000; r++) {
    for (let c = 0; c + 1 < cols && Object.keys(p.links).length < 1000; c += 2) {
      add(id(c, r), id(c + 1, r + 1));
    }
  }
  return p;
}

/** Ganchos de inspección para las pruebas E2E y el diagnóstico (sin efectos por sí mismos). */
export interface NetloomHooks {
  loadBenchmark(): { devices: number; links: number };
  /** Documento actual (solo lectura). */
  doc(): ProjectFile;
  /** Dispositivos seleccionados. */
  selection(): string[];
  /** Convierte coordenadas de mundo a coordenadas de cliente (píxeles de la ventana). */
  worldToClient?: (x: number, y: number) => { x: number; y: number };
}

declare global {
  interface Window {
    __netloom?: NetloomHooks;
  }
}

export function installBenchmarkHook(): void {
  window.__netloom = {
    doc: () => useDocument.getState().doc,
    selection: () => useEditor.getState().selection,
    loadBenchmark() {
      const p = benchmarkProject();
      useDocument.getState().replace(p, null);
      return { devices: Object.keys(p.devices).length, links: Object.keys(p.links).length };
    },
  };
}
