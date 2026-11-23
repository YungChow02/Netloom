import { describe, expect, it } from "vitest";
import { isEngineResponse, parseEngineError } from "./protocol.ts";

describe("parseEngineError", () => {
  it("interpreta el JSON estructurado del motor", () => {
    const err = new Error(
      JSON.stringify({
        code: "invalid",
        message: "el documento tiene 1 problema(s)",
        issues: [{ code: "link-unknown-device", subject: "l1:x" }, null, { nope: 1 }],
      }),
    );
    expect(parseEngineError(err)).toEqual({
      code: "invalid",
      message: "el documento tiene 1 problema(s)",
      issues: [{ code: "link-unknown-device", subject: "l1:x" }],
    });
  });

  it("clasifica errores no estructurados como internos", () => {
    expect(parseEngineError(new Error("unreachable executed"))).toEqual({
      code: "internal",
      message: "unreachable executed",
      issues: [],
    });
    expect(parseEngineError("texto")).toMatchObject({ code: "internal", message: "texto" });
    expect(parseEngineError(42)).toMatchObject({ code: "internal", message: "42" });
    expect(parseEngineError(new Error('{"foo":1}'))).toMatchObject({ code: "internal" });
  });
});

describe("isEngineResponse", () => {
  it("reconoce respuestas válidas", () => {
    expect(isEngineResponse({ id: 1, ok: true, result: {} })).toBe(true);
    expect(isEngineResponse({ id: "1", ok: true })).toBe(false);
    expect(isEngineResponse(null)).toBe(false);
    expect(isEngineResponse({ id: 1 })).toBe(false);
  });
});
