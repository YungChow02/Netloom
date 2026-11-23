/**
 * Acciones de edición sobre el documento. Cada una es un paso del historial con nombre.
 */
import type { CableKind, Device, DeviceConfig, Link, ProjectFile } from "@netloom/schema-ts";
import { useDocument } from "../store/document.ts";
import {
  cableForMedia,
  createDevice,
  isMdix,
  newId,
  type PlaceableKind,
  pickPorts,
  usedPorts,
} from "./catalog.ts";

const doc = () => useDocument.getState().doc;

export function addDevice(kind: PlaceableKind, position: { x: number; y: number }): string {
  const id = newId("d");
  const names = Object.values(doc().devices).map((d) => d.name);
  const device = createDevice(kind, id, position, names);
  useDocument.getState().apply("history.add", (d) => {
    d.devices[id] = device;
  });
  return id;
}

export type ConnectResult =
  | { ok: true; linkId: string }
  | { ok: false; reason: "same-device" | "no-free-port" | "l2-loop" | "missing" };

/** ¿Están `a` y `b` ya unidos por una cadena de switches? Entonces otro cable crea un bucle. */
export function wouldCreateL2Loop(p: ProjectFile, a: string, b: string): boolean {
  const da = p.devices[a];
  const db = p.devices[b];
  if (!da || !db || !isMdix(da.kind) || !isMdix(db.kind)) return false;
  const adj = new Map<string, string[]>();
  for (const l of Object.values(p.links)) {
    const x = p.devices[l.a.device];
    const y = p.devices[l.b.device];
    if (!x || !y || !isMdix(x.kind) || !isMdix(y.kind)) continue;
    adj.set(x.id, [...(adj.get(x.id) ?? []), y.id]);
    adj.set(y.id, [...(adj.get(y.id) ?? []), x.id]);
  }
  const seen = new Set([a]);
  const queue = [a];
  while (queue.length) {
    const cur = queue.shift() as string;
    if (cur === b) return true;
    for (const n of adj.get(cur) ?? []) {
      if (!seen.has(n)) {
        seen.add(n);
        queue.push(n);
      }
    }
  }
  return false;
}

/** Une dos dispositivos por sus primeros puertos libres con el cable correcto. */
export function connect(a: string, b: string): ConnectResult {
  const p = doc();
  const da = p.devices[a];
  const db = p.devices[b];
  if (!da || !db) return { ok: false, reason: "missing" };
  if (a === b) return { ok: false, reason: "same-device" };
  if (wouldCreateL2Loop(p, a, b)) return { ok: false, reason: "l2-loop" };
  const used = usedPorts(Object.values(p.links));
  // Un par de puertos del mismo medio (cobre, fibra o serie) con su cable correcto.
  const pick = pickPorts(da, db, used);
  if (!pick) return { ok: false, reason: "no-free-port" };
  const link: Link = {
    id: newId("l"),
    a: { device: a, port: pick.pa },
    b: { device: b, port: pick.pb },
    cable: cableForMedia(pick.media, da.kind, db.kind),
  };
  useDocument.getState().apply("history.connect", (d) => {
    d.links[link.id] = link;
  });
  return { ok: true, linkId: link.id };
}

export function deleteElements(devices: string[], links: string[]): void {
  if (devices.length === 0 && links.length === 0) return;
  const gone = new Set(devices);
  useDocument.getState().apply("history.delete", (d) => {
    for (const id of links) delete d.links[id];
    for (const [id, l] of Object.entries(d.links)) {
      if (gone.has(l.a.device) || gone.has(l.b.device)) delete d.links[id];
    }
    for (const id of devices) delete d.devices[id];
  });
}

/** Fija posiciones absolutas; los pasos de un mismo arrastre se fusionan. */
export function setPositions(
  positions: Map<string, { x: number; y: number }>,
  gesture: string,
): void {
  useDocument.getState().apply(
    "history.move",
    (d) => {
      for (const [id, pos] of positions) {
        const dev = d.devices[id];
        if (dev) dev.position = { x: Math.round(pos.x), y: Math.round(pos.y) };
      }
    },
    { coalesceKey: gesture },
  );
}

export function updateConfig(
  id: string,
  label: string,
  recipe: (c: DeviceConfig, dev: Device) => void,
): void {
  useDocument.getState().apply(label, (d) => {
    const dev = d.devices[id];
    if (dev) recipe(dev.config, dev);
  });
}

/** El nombre visible y el hostname son el mismo dato para el usuario. */
export function renameDevice(id: string, name: string): void {
  useDocument.getState().apply("history.rename", (d) => {
    const dev = d.devices[id];
    if (dev) {
      dev.name = name;
      dev.config.hostname = name;
    }
  });
}

/** Configuración que llega del motor (comandos de la CLI). */
export function applyEngineConfig(id: string, config: DeviceConfig): void {
  useDocument.getState().apply("history.cli", (d) => {
    const dev = d.devices[id];
    if (dev) {
      dev.config = config;
      dev.name = config.hostname;
    }
  });
}

export function setCable(linkId: string, cable: CableKind): void {
  useDocument.getState().apply("history.cable", (d) => {
    const l = d.links[linkId];
    if (l) l.cable = cable;
  });
}

export function setPowered(id: string, powered: boolean): void {
  useDocument.getState().apply("history.power", (d) => {
    const dev = d.devices[id];
    if (dev) dev.powered = powered;
  });
}
