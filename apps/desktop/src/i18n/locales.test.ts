import { describe, expect, it } from "vitest";
import { detectLocale } from "./index.ts";
import en from "./locales/en.json";
import es from "./locales/es.json";

type Tree = { [k: string]: string | Tree };

function flatten(tree: Tree, prefix = ""): Map<string, string> {
  const out = new Map<string, string>();
  for (const [k, v] of Object.entries(tree)) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (typeof v === "string") out.set(key, v);
    else for (const [ik, iv] of flatten(v, key)) out.set(ik, iv);
  }
  return out;
}

const vars = (s: string) => [...s.matchAll(/\{\{(\w+)\}\}/g)].map((m) => m[1]).sort();

describe("traducciones", () => {
  const fes = flatten(es);
  const fen = flatten(en);

  it("es y en tienen exactamente las mismas claves", () => {
    expect([...fen.keys()].sort()).toEqual([...fes.keys()].sort());
  });

  it("ningún texto está vacío", () => {
    for (const [k, v] of [...fes, ...fen]) expect(v.trim(), k).not.toBe("");
  });

  it("las variables de interpolación coinciden entre idiomas", () => {
    for (const [k, v] of fes) expect(vars(fen.get(k) ?? ""), k).toEqual(vars(v));
  });
});

describe("detectLocale", () => {
  it.each([
    [["es-MX", "en-US"], "es"],
    [["en-GB"], "en"],
    [["fr-FR", "es-ES"], "es"],
    [["de-DE"], "en"],
    [[], "en"],
  ] as const)("%j → %s", (langs, expected) => {
    expect(detectLocale(langs)).toBe(expected);
  });
});
