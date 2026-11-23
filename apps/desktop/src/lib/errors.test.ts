import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("./logger.ts", () => ({ log: vi.fn(async () => {}) }));

const { __resetErrorState, describeError, reportError, useToasts } = await import("./errors.ts");
const { log } = await import("./logger.ts");

describe("describeError", () => {
  it.each([
    [new Error("boom"), "boom"],
    [new TypeError(""), "TypeError"],
    ["texto", "texto"],
    [{ a: 1 }, '{"a":1}'],
    [undefined, "undefined"],
  ])("%o → %s", (input, expected) => {
    expect(describeError(input)).toBe(expected);
  });

  it("no falla con objetos circulares", () => {
    const o: Record<string, unknown> = {};
    o["self"] = o;
    expect(describeError(o)).toBe("[object Object]");
  });
});

describe("reportError", () => {
  beforeEach(() => {
    __resetErrorState();
    vi.mocked(log).mockClear();
  });

  it("registra, muestra un aviso y devuelve un código", () => {
    const r = reportError(new Error("fallo"), "test", { toastTitle: "Error" });
    expect(r.id).toMatch(/^E-[0-9A-Z]+$/);
    expect(log).toHaveBeenCalledWith("error", expect.stringContaining(`[${r.id}] [test] fallo`));
    expect(useToasts.getState().toasts).toEqual([{ id: r.id, title: "Error", body: "fallo" }]);
  });

  it("agrupa errores idénticos seguidos", () => {
    reportError("igual", "ctx");
    reportError("igual", "ctx");
    reportError("distinto", "ctx");
    expect(log).toHaveBeenCalledTimes(2);
    expect(useToasts.getState().toasts).toHaveLength(2);
  });

  it("puede no mostrar aviso", () => {
    reportError("silencioso", "ctx", { toast: false });
    expect(useToasts.getState().toasts).toHaveLength(0);
    expect(log).toHaveBeenCalledOnce();
  });

  it("limita el número de avisos visibles", () => {
    for (let i = 0; i < 10; i++) reportError(`e${i}`, "ctx");
    expect(useToasts.getState().toasts).toHaveLength(4);
    expect(useToasts.getState().toasts.at(-1)?.body).toBe("e9");
  });

  it("dismiss elimina el aviso", () => {
    const r = reportError("x", "ctx");
    useToasts.getState().dismiss(r.id);
    expect(useToasts.getState().toasts).toHaveLength(0);
  });
});
