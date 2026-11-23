import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import {
  contrastRatio,
  hexToNumber,
  protocolColors,
  semanticNames,
  type ThemeName,
  themes,
} from "./tokens.ts";

const css = readFileSync(new URL("./tokens.css", import.meta.url), "utf8");

/** Extrae las variables `--nl-*` de un bloque CSS cuyo selector contiene `selector`. */
function block(selector: string): Record<string, string> {
  const start = css.indexOf(selector);
  if (start < 0) throw new Error(`No se encontró ${selector}`);
  const open = css.indexOf("{", start);
  const close = css.indexOf("}", open);
  const vars: Record<string, string> = {};
  for (const m of css.slice(open + 1, close).matchAll(/--nl-([\w-]+):\s*([^;]+);/g)) {
    if (m[1] && m[2]) vars[m[1]] = m[2].trim();
  }
  return vars;
}

const cssThemes: Record<ThemeName, Record<string, string>> = {
  light: block(':root[data-theme="light"]'),
  dark: block(':root[data-theme="dark"]'),
};
const cssSystemDark = block(':root:not([data-theme="light"])');

describe("tokens", () => {
  it.each(["light", "dark"] as const)("CSS y TS coinciden en el tema %s", (name) => {
    for (const token of semanticNames) {
      expect(cssThemes[name][token], `--nl-${token}`).toBe(themes[name][token]);
    }
  });

  it("el oscuro del sistema es idéntico al oscuro explícito", () => {
    expect(cssSystemDark).toEqual(cssThemes.dark);
  });

  // Pares texto/fondo que aparecen en la interfaz. AA: 4,5:1 texto normal.
  const textPairs: [string, string][] = [
    ["text", "bg"],
    ["text", "surface"],
    ["text-muted", "surface"],
    ["text-muted", "bg"],
    ["text-subtle", "surface"],
    ["text-on-accent", "accent"],
    ["text-on-accent", "accent-hover"],
    ["accent-text", "surface"],
    ["accent-text", "accent-soft"],
    ["danger", "surface"],
    ["danger", "danger-soft"],
    ["text", "canvas-bg"],
    ["text-muted", "canvas-bg"],
  ];

  it.each(["light", "dark"] as const)("contraste WCAG AA en el tema %s", (name) => {
    const t = themes[name];
    for (const [fg, bg] of textPairs) {
      const ratio = contrastRatio(t[fg as keyof typeof t], t[bg as keyof typeof t]);
      expect(ratio, `${fg} sobre ${bg} = ${ratio.toFixed(2)}`).toBeGreaterThanOrEqual(4.5);
    }
  });

  it.each(["light", "dark"] as const)("estados de enlace visibles (3:1) en el tema %s", (name) => {
    const t = themes[name];
    for (const s of ["link-up", "link-down", "link-negotiating", "focus-ring"] as const) {
      expect(contrastRatio(t[s], t["canvas-bg"]), s).toBeGreaterThanOrEqual(3);
    }
  });

  it.each(["light", "dark"] as const)("colores de protocolo legibles en el tema %s", (name) => {
    const t = themes[name];
    for (const [p, c] of Object.entries(protocolColors[name])) {
      // Sobre el lienzo (sobres): 3:1. Insignias: texto del color de la superficie, 4,5:1.
      expect(contrastRatio(c, t["canvas-bg"]), `${p} sobre lienzo`).toBeGreaterThanOrEqual(3);
      expect(contrastRatio(t.surface, c), `texto sobre insignia ${p}`).toBeGreaterThanOrEqual(4.5);
    }
  });

  it("hexToNumber convierte y valida", () => {
    expect(hexToNumber("#ff0080")).toBe(0xff0080);
    expect(() => hexToNumber("rgb(0,0,0)")).toThrow();
  });
});
