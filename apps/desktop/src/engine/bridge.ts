/**
 * Puente entre el documento (fuente de verdad de la UI) y el motor:
 * - cada cambio del documento se traduce en comandos mínimos (upsert/remove);
 * - cada lote del motor actualiza el estado de simulación;
 * - la configuración cambiada desde la CLI vuelve al documento como paso del historial.
 */
import type { Device, Link, ProjectFile } from "@netloom/schema-ts";
import { applyEngineConfig } from "../model/actions.ts";
import { useDocument } from "../store/document.ts";
import { useEditor } from "../store/editor.ts";
import { usePrefs } from "../store/prefs.ts";
import { useSim } from "../store/sim.ts";
import type { EngineClient } from "./client.ts";
import type { EngineCommand } from "./types.ts";

/** Comandos para pasar del documento `prev` al `next` (por identidad: Immer comparte). */
export function diffCommands(prev: ProjectFile, next: ProjectFile): EngineCommand[] {
  const out: EngineCommand[] = [];
  const changed = <T>(a: Record<string, T>, b: Record<string, T>) =>
    Object.keys(b).filter((id) => a[id] !== b[id]);
  const removed = <T>(a: Record<string, T>, b: Record<string, T>) =>
    Object.keys(a).filter((id) => !(id in b));
  if (prev.links !== next.links) {
    for (const id of removed(prev.links, next.links)) out.push({ t: "remove-link", id });
  }
  if (prev.devices !== next.devices) {
    for (const id of removed(prev.devices, next.devices)) out.push({ t: "remove-device", id });
    for (const id of changed(prev.devices, next.devices)) {
      const device = next.devices[id] as Device;
      const before = prev.devices[id];
      // Mover un dispositivo no interesa al motor.
      if (before && sameExceptPosition(before, device)) continue;
      out.push({ t: "upsert-device", device });
    }
  }
  if (prev.links !== next.links) {
    for (const id of changed(prev.links, next.links)) {
      out.push({ t: "upsert-link", link: next.links[id] as Link });
    }
  }
  return out;
}

function sameExceptPosition(a: Device, b: Device): boolean {
  return (
    a.config === b.config &&
    a.ports === b.ports &&
    a.powered === b.powered &&
    a.kind === b.kind &&
    a.name === b.name
  );
}

/** Conecta el motor con los stores. Devuelve la función de desconexión. */
export function connectEngine(client: EngineClient, onError: (e: unknown) => void): () => void {
  let current = useDocument.getState().doc;
  let docId = current.meta.id;

  const load = (doc: ProjectFile) => {
    useSim.getState().reset();
    client.request({ t: "load", json: JSON.stringify(doc) }).catch(onError);
  };

  client.post({ t: "cmd", cmd: { t: "set-locale", locale: usePrefs.getState().locale } });
  load(current);

  const unsubDoc = useDocument.subscribe((s) => {
    if (s.doc === current) return;
    const prev = current;
    current = s.doc;
    useEditor
      .getState()
      .prune(new Set(Object.keys(current.devices)), new Set(Object.keys(current.links)));
    if (current.meta.id !== docId) {
      docId = current.meta.id;
      load(current);
      return;
    }
    for (const cmd of diffCommands(prev, current)) client.post({ t: "cmd", cmd });
  });

  const unsubLocale = usePrefs.subscribe((s, old) => {
    if (s.locale !== old.locale) {
      client.post({ t: "cmd", cmd: { t: "set-locale", locale: s.locale } });
    }
  });

  const unsubBatch = client.onBatch((b) => {
    useSim.getState().ingest(b);
    for (const ev of b.events) {
      if (ev.t === "config-changed") applyEngineConfig(ev.device, ev.config);
    }
  });

  const unsubFatal = client.onFatal(onError);

  return () => {
    unsubDoc();
    unsubLocale();
    unsubBatch();
    unsubFatal();
  };
}
