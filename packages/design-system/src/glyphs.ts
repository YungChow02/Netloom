/**
 * Glifos de dispositivos como datos (trazados SVG en una rejilla de 24 px), para que la
 * interfaz (SVG) y el lienzo (texturas rasterizadas con Path2D) dibujen exactamente lo mismo.
 */
export type GlyphName = "pc" | "laptop" | "server" | "switch" | "mlswitch" | "router" | "ap";

export const GLYPHS: Record<GlyphName, readonly string[]> = {
  router: [
    "M3.5 9a8.5 3.5 0 1 0 17 0a8.5 3.5 0 1 0 -17 0",
    "M3.5 9v5c0 1.9 3.8 3.5 8.5 3.5s8.5-1.6 8.5-3.5V9",
    "M9 8l1.5 1L9 10M15 8l-1.5 1L15 10",
  ],
  switch: [
    "M4.5 7h15a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2z",
    "M6 12h12M15.5 10l2.5 2-2.5 2M8.5 10 6 12l2.5 2",
  ],
  mlswitch: [
    "M4.5 7h15a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2z",
    "M6 10.5h9M13 8.5l2 2-2 2M18 13.5H9M11 11.5l-2 2 2 2",
    "M12 3.5v3.5M10.5 5h3",
  ],
  ap: [
    "M5 14h14a1.5 1.5 0 0 1 1.5 1.5v2A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5v-2A1.5 1.5 0 0 1 5 14z",
    "M12 14v-3.5M7 16.5h.01",
    "M9 8.2a4.2 4.2 0 0 1 6 0M6.5 5.6a7.8 7.8 0 0 1 11 0",
  ],
  laptop: ["M5.5 5h13a1 1 0 0 1 1 1v8.5h-15V6a1 1 0 0 1 1-1z", "M2.5 17.5h19l-1.5 1.5H4z"],
  server: [
    "M6 3h12a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1z",
    "M8 7h8M8 11h8M8 15h3",
    "M15.5 17.5h.01",
  ],
  pc: [
    "M4.5 4h11a1.5 1.5 0 0 1 1.5 1.5v7a1.5 1.5 0 0 1-1.5 1.5h-11a1.5 1.5 0 0 1-1.5-1.5v-7a1.5 1.5 0 0 1 1.5-1.5z",
    "M7 18h6M10 14v4",
    "M20 6h.5a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H20a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1z",
  ],
};

/** Glifo para un tipo de dispositivo del documento. */
export function glyphFor(kind: string): GlyphName {
  if (kind === "router" || kind === "firewall") return "router";
  if (kind === "switch-l3") return "mlswitch";
  if (kind === "ap") return "ap";
  if (kind.startsWith("switch")) return "switch";
  if (kind === "laptop") return "laptop";
  if (kind === "server") return "server";
  return "pc";
}
