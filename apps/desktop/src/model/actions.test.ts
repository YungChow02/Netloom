import { beforeEach, describe, expect, it } from "vitest";
import { diffCommands } from "../engine/bridge.ts";
import { useDocument } from "../store/document.ts";
import {
  addDevice,
  applyEngineConfig,
  connect,
  deleteElements,
  renameDevice,
  setCable,
  setPositions,
  setPowered,
  updateConfig,
} from "./actions.ts";
import { newProject } from "./catalog.ts";

const doc = () => useDocument.getState().doc;

beforeEach(() => {
  useDocument.getState().replace(newProject("es", "t", "0.1.0"), null);
});

describe("acciones de edición", () => {
  it("añade y conecta con el cable y puertos correctos", () => {
    const pc = addDevice("pc", { x: 0, y: 0 });
    const sw = addDevice("switch-l2", { x: 100, y: 0 });
    const r = addDevice("router", { x: 200, y: 0 });
    const a = connect(pc, sw);
    const b = connect(r, sw);
    const c = connect(pc, r);
    expect(a.ok && b.ok).toBe(true);
    const links = Object.values(doc().links);
    expect(links.map((l) => [l.a.port, l.b.port, l.cable])).toEqual([
      ["eth0", "f0/1", "copper-straight"],
      ["g0/0", "f0/2", "copper-straight"],
    ]);
    // El PC solo tiene un puerto y ya está ocupado.
    expect(c).toEqual({ ok: false, reason: "no-free-port" });
    expect(connect(pc, pc)).toEqual({ ok: false, reason: "same-device" });
    expect(connect(pc, "nadie")).toEqual({ ok: false, reason: "missing" });
  });

  it("impide bucles de capa 2 entre switches", () => {
    const s1 = addDevice("switch-l2", { x: 0, y: 0 });
    const s2 = addDevice("switch-l2", { x: 0, y: 0 });
    const s3 = addDevice("switch-l2", { x: 0, y: 0 });
    expect(connect(s1, s2).ok).toBe(true);
    expect(connect(s2, s3).ok).toBe(true);
    expect(connect(s3, s1)).toEqual({ ok: false, reason: "l2-loop" });
    expect(connect(s1, s2)).toEqual({ ok: false, reason: "l2-loop" });
    // Un router en medio separa los dominios: no hay bucle.
    const r = addDevice("router", { x: 0, y: 0 });
    expect(connect(r, s1).ok).toBe(true);
    expect(connect(r, s3).ok).toBe(true);
  });

  it("borrar un dispositivo borra sus cables", () => {
    const a = addDevice("pc", { x: 0, y: 0 });
    const b = addDevice("switch-l2", { x: 0, y: 0 });
    connect(a, b);
    deleteElements([b], []);
    expect(Object.keys(doc().links)).toHaveLength(0);
    expect(Object.keys(doc().devices)).toEqual([a]);
    useDocument.getState().undo();
    expect(Object.keys(doc().links)).toHaveLength(1);
    // añadir, añadir, conectar (el borrado quedó en "rehacer"); vaciar no añade pasos.
    deleteElements([], []);
    expect(useDocument.getState().past).toHaveLength(3);
  });

  it("mover, renombrar, configurar, cable y energía", () => {
    const a = addDevice("router", { x: 0, y: 0 });
    setPositions(new Map([[a, { x: 10.6, y: 20.2 }]]), "g1");
    expect(doc().devices[a]?.position).toEqual({ x: 11, y: 20 });
    renameDevice(a, "Borde");
    expect(doc().devices[a]?.config.hostname).toBe("Borde");
    updateConfig(a, "history.iface", (c) => {
      c.interfaces["g0/0"] = { shutdown: false };
    });
    expect(doc().devices[a]?.config.interfaces["g0/0"]?.shutdown).toBe(false);
    applyEngineConfig(a, { hostname: "Core", interfaces: {}, staticRoutes: [] });
    expect(doc().devices[a]?.name).toBe("Core");
    setPowered(a, false);
    expect(doc().devices[a]?.powered).toBe(false);
    const b = addDevice("router", { x: 0, y: 0 });
    const l = connect(a, b);
    if (!l.ok) throw new Error("debería conectar");
    setCable(l.linkId, "copper-straight");
    expect(doc().links[l.linkId]?.cable).toBe("copper-straight");
  });
});

describe("diffCommands", () => {
  it("emite solo lo que cambió y en orden seguro", () => {
    const a = addDevice("pc", { x: 0, y: 0 });
    const b = addDevice("switch-l2", { x: 0, y: 0 });
    const before = doc();
    connect(a, b);
    const afterConnect = doc();
    expect(diffCommands(before, afterConnect).map((c) => c.t)).toEqual(["upsert-link"]);

    setPositions(new Map([[a, { x: 50, y: 50 }]]), "g");
    expect(diffCommands(afterConnect, doc())).toEqual([]);

    const beforeDelete = doc();
    deleteElements([b], []);
    expect(diffCommands(beforeDelete, doc()).map((c) => c.t)).toEqual([
      "remove-link",
      "remove-device",
    ]);

    const beforeRename = doc();
    renameDevice(a, "Equipo");
    expect(diffCommands(beforeRename, doc()).map((c) => c.t)).toEqual(["upsert-device"]);
    expect(diffCommands(doc(), doc())).toEqual([]);
  });
});
