import type { Link } from "@netloom/schema-ts";
import { describe, expect, it } from "vitest";
import {
  cableFor,
  cableForMedia,
  cablesForMedia,
  createDevice,
  fnv1a,
  freePort,
  isPlaceable,
  macFor,
  newId,
  newProject,
  nextName,
  pickPorts,
  usedPorts,
} from "./catalog.ts";

describe("catálogo", () => {
  it("crea dispositivos con puertos, MAC y configuración por defecto", () => {
    const r = createDevice("router", "d1", { x: 10.4, y: 20.6 }, ["R1"]);
    expect(r.name).toBe("R2");
    expect(r.config.hostname).toBe("R2");
    expect(r.position).toEqual({ x: 10, y: 21 });
    expect(r.ports.map((p) => p.id)).toEqual(["g0/0", "g0/1", "g0/2", "s0/0/0", "s0/0/1"]);
    expect(r.ports.filter((p) => p.media === "serial")).toHaveLength(2);
    expect(r.config.interfaces["g0/0"]).toEqual({ shutdown: true });
    const pc = createDevice("pc", "d2", { x: 0, y: 0 }, []);
    expect(pc.config.interfaces["eth0"]).toEqual({ shutdown: false });
    const sw = createDevice("switch-l2", "d3", { x: 0, y: 0 }, []);
    expect(sw.ports).toHaveLength(26);
    expect(sw.config.interfaces).toEqual({});
    expect(new Set(sw.ports.map((p) => p.mac)).size).toBe(26);
  });

  it("MAC deterministas y administradas localmente", () => {
    expect(macFor("abc", 3)).toBe(macFor("abc", 3));
    expect(macFor("abc", 3)).not.toBe(macFor("abd", 3));
    expect(macFor("abc", 3)).toMatch(/^02(:[0-9a-f]{2}){5}$/);
    expect(fnv1a("")).toBe(0x811c9dc5);
  });

  it("elige el cable correcto", () => {
    expect(cableFor("pc", "switch-l2")).toBe("copper-straight");
    expect(cableFor("router", "switch-l2")).toBe("copper-straight");
    expect(cableFor("pc", "router")).toBe("copper-cross");
    expect(cableFor("pc", "pc")).toBe("copper-cross");
    expect(cableFor("switch-l2", "switch-l3")).toBe("copper-cross");
  });

  it("encuentra puertos libres", () => {
    const sw = createDevice("switch-l2", "s", { x: 0, y: 0 }, []);
    const links: Link[] = [
      {
        id: "l",
        a: { device: "s", port: "f0/1" },
        b: { device: "x", port: "eth0" },
        cable: "copper-straight",
      },
    ];
    expect(freePort(sw, usedPorts(links))).toBe("f0/2");
    const pc = createDevice("pc", "x", { x: 0, y: 0 }, []);
    expect(freePort(pc, usedPorts(links))).toBeNull();
  });

  it("modelos de la Fase 2: portátil, servidor y switch L3", () => {
    const srv = createDevice("server", "v", { x: 0, y: 0 }, []);
    expect(srv.name).toBe("Server1");
    expect(srv.config.httpPages).toHaveLength(1);
    expect(srv.config.httpPages[0]?.path).toBe("/");
    expect(srv.config.dhcpPools).toEqual([]);
    const nb = createDevice("laptop", "n", { x: 0, y: 0 }, []);
    // Fase 5: el portátil tiene también radio; sin red configurada no se asocia.
    expect(nb.ports.map((p) => [p.id, p.media])).toEqual([
      ["eth0", "copper"],
      ["wlan0", "wireless"],
    ]);
    expect(nb.config.wireless).toBeUndefined();
    const l3 = createDevice("switch-l3", "m", { x: 0, y: 0 }, []);
    expect(l3.ports.filter((p) => p.media === "fiber").map((p) => p.id)).toEqual(["g0/1", "g0/2"]);
    expect(l3.config.ipRouting).toBe(false);
  });

  it("punto de acceso de la Fase 5", () => {
    const ap = createDevice("ap", "a", { x: 0, y: 0 }, []);
    expect(ap.name).toBe("AP1");
    expect(ap.config.wireless).toEqual({ ssid: "Netloom", security: "open" });
    expect(ap.config.interfaces["wlan0"]).toEqual({ shutdown: false });
    expect(cablesForMedia("wireless")).toEqual([]);
    // La radio nunca se elige para un cable.
    const nb = createDevice("laptop", "n", { x: 0, y: 0 }, []);
    expect(freePort(nb, usedPorts([]))).toBe("eth0");
    expect(freePort(nb, new Set(["n|eth0"]))).toBeNull();
  });

  it("cables según el medio y elección de puertos", () => {
    expect(cableForMedia("fiber", "switch-l2", "switch-l3")).toBe("fiber");
    expect(cableForMedia("serial", "router", "router")).toBe("serial-dce-dte");
    expect(cableForMedia("copper", "pc", "switch-l2")).toBe("copper-straight");
    expect(cablesForMedia("copper")).toEqual(["copper-straight", "copper-cross"]);
    expect(cablesForMedia("fiber")).toEqual(["fiber"]);
    const a = createDevice("router", "a", { x: 0, y: 0 }, []);
    const b = createDevice("router", "b", { x: 0, y: 0 }, []);
    const used = new Set(["a|g0/0", "a|g0/1", "a|g0/2"]);
    expect(pickPorts(a, b, used)).toEqual({ pa: "s0/0/0", pb: "s0/0/0", media: "serial" });
    expect(pickPorts(a, b, new Set())).toEqual({ pa: "g0/0", pb: "g0/0", media: "copper" });
    const pc = createDevice("pc", "p", { x: 0, y: 0 }, []);
    expect(pickPorts(pc, a, new Set(["p|eth0"]))).toBeNull();
  });

  it("nombres, ids y proyectos", () => {
    expect(nextName("PC", ["PC1", "PC3"])).toBe("PC2");
    expect(newId("d")).not.toBe(newId("d"));
    expect(newId("d")).toMatch(/^d-[0-9a-z]+$/);
    const p = newProject("es", "Sin título", "0.1.0");
    expect(p.schemaVersion).toBe(5);
    expect(p.meta.locale).toBe("es");
    expect(p.sim.seed).toMatch(/^[0-9a-f]+$/);
    expect(isPlaceable("router")).toBe(true);
    expect(isPlaceable("cloud")).toBe(false);
  });
});
