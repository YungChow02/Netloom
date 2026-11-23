import { describe, expect, it } from "vitest";
import { createDevice, newProject } from "../model/catalog.ts";
import { createDocumentStore, isDirty } from "./document.ts";

const fresh = () => createDocumentStore(newProject("es", "t", "0.1.0"));

describe("documento e historial", () => {
  it("aplica, deshace y rehace", () => {
    const s = fresh();
    const d = createDevice("pc", "d1", { x: 0, y: 0 }, []);
    s.getState().apply("history.add", (doc) => {
      doc.devices[d.id] = d;
    });
    expect(Object.keys(s.getState().doc.devices)).toEqual(["d1"]);
    expect(isDirty(s.getState())).toBe(true);
    s.getState().undo();
    expect(s.getState().doc.devices).toEqual({});
    s.getState().redo();
    expect(s.getState().doc.devices["d1"]?.name).toBe("PC1");
    s.getState().redo(); // sin futuro: no hace nada
    expect(s.getState().past).toHaveLength(1);
  });

  it("ignora recetas que no cambian nada", () => {
    const s = fresh();
    s.getState().apply("x", () => {});
    expect(s.getState().past).toHaveLength(0);
    expect(s.getState().revision).toBe(0);
  });

  it("fusiona un arrastre en un único paso", () => {
    const s = fresh();
    s.getState().apply("history.add", (doc) => {
      doc.devices["d1"] = createDevice("pc", "d1", { x: 0, y: 0 }, []);
    });
    for (let i = 1; i <= 20; i++) {
      s.getState().apply(
        "history.move",
        (doc) => {
          const dev = doc.devices["d1"];
          if (dev) dev.position = { x: i * 10, y: 0 };
        },
        { coalesceKey: "drag-1" },
      );
    }
    expect(s.getState().past).toHaveLength(2);
    s.getState().undo();
    expect(s.getState().doc.devices["d1"]?.position).toEqual({ x: 0, y: 0 });
    s.getState().redo();
    expect(s.getState().doc.devices["d1"]?.position).toEqual({ x: 200, y: 0 });
    // Un gesto nuevo con otra clave crea otro paso.
    s.getState().apply(
      "history.move",
      (doc) => {
        const dev = doc.devices["d1"];
        if (dev) dev.position = { x: 5, y: 5 };
      },
      { coalesceKey: "drag-1" },
    );
    expect(s.getState().past).toHaveLength(3);
  });

  it("un cambio nuevo descarta el futuro", () => {
    const s = fresh();
    s.getState().apply("a", (doc) => {
      doc.meta.title = "A";
    });
    s.getState().undo();
    s.getState().apply("b", (doc) => {
      doc.meta.title = "B";
    });
    expect(s.getState().future).toHaveLength(0);
    expect(s.getState().doc.meta.title).toBe("B");
  });

  it("respeta el presupuesto de memoria del historial", () => {
    const s = createDocumentStore(newProject("es", "t", "0.1.0"), 2_000);
    for (let i = 0; i < 50; i++) {
      s.getState().apply("t", (doc) => {
        doc.meta.title = `título ${i} ${"x".repeat(50)}`;
      });
    }
    const st = s.getState();
    expect(st.historyBytes).toBeLessThanOrEqual(2_000);
    expect(st.historyTrimmed).toBe(true);
    expect(st.past.length).toBeGreaterThan(0);
    expect(st.past.length).toBeLessThan(50);
  });

  it("sustituir y guardar controlan el estado sin guardar", () => {
    const s = fresh();
    s.getState().apply("a", (doc) => {
      doc.meta.title = "A";
    });
    s.getState().replace(newProject("en", "B", "0.1.0"), "C:/x.nlt");
    expect(isDirty(s.getState())).toBe(false);
    expect(s.getState().past).toHaveLength(0);
    expect(s.getState().filePath).toBe("C:/x.nlt");
    s.getState().replace(newProject("en", "R", "0.1.0"), null, { dirty: true });
    expect(isDirty(s.getState())).toBe(true);
    s.getState().markSaved("C:/y.nlt");
    expect(isDirty(s.getState())).toBe(false);
  });
});
