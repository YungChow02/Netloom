import type { Link } from "@netloom/schema-ts";
import { describe, expect, it } from "vitest";
import {
  cableFor,
  createDevice,
  fnv1a,
  freePort,
  isPlaceable,
  macFor,
  newId,
  newProject,
  nextName,
  usedPorts,
} from "./catalog.ts";

describe("catálogo", () => {
  it("crea dispositivos con puertos, MAC y configuración por defecto", () => {
    const r = createDevice("router", "d1", { x: 10.4, y: 20.6 }, ["R1"]);
    expect(r.name).toBe("R2");
    expect(r.config.hostname).toBe("R2");
    expect(r.position).toEqual({ x: 10, y: 21 });
    expect(r.ports.map((p) => p.id)).toEqual(["g0/0", "g0/1", "g0/2"]);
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

  it("nombres, ids y proyectos", () => {
    expect(nextName("PC", ["PC1", "PC3"])).toBe("PC2");
    expect(newId("d")).not.toBe(newId("d"));
    expect(newId("d")).toMatch(/^d-[0-9a-z]+$/);
    const p = newProject("es", "Sin título", "0.1.0");
    expect(p.schemaVersion).toBe(1);
    expect(p.meta.locale).toBe("es");
    expect(p.sim.seed).toMatch(/^[0-9a-f]+$/);
    expect(isPlaceable("router")).toBe(true);
    expect(isPlaceable("cloud")).toBe(false);
  });
});
