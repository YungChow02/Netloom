/**
 * Exportación de la topología a SVG, PNG y PDF. El SVG se genera desde el documento (no
 * desde el lienzo WebGL), así sale nítido a cualquier tamaño y no depende de la vista.
 * El PNG rasteriza ese SVG y el PDF incrusta el PNG convertido a JPEG en una página del
 * tamaño del dibujo, sin dependencias.
 */
import { GLYPHS, glyphFor, type ThemeName, themes } from "@netloom/design-system";
import type { ProjectFile } from "@netloom/schema-ts";

export type ExportFormat = "svg" | "png" | "pdf";
export const EXPORT_FORMATS: ExportFormat[] = ["png", "svg", "pdf"];

const TILE = 52;
const PAD = 40;
const LABEL_GAP = 5;
const LABEL_SIZE = 12;
const FONT = "Inter Variable, Segoe UI, Helvetica, Arial, sans-serif";

export interface ExportOptions {
  theme: ThemeName;
  /** Fondo transparente (solo SVG y PNG). */
  transparent?: boolean;
  /** Incluye el nombre de las interfaces junto a cada extremo de cable. */
  ports?: boolean;
}

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

const n = (v: number) => (Math.round(v * 100) / 100).toString();

/** Caja que envuelve todos los dispositivos con sus etiquetas. */
export function bounds(doc: ProjectFile): { x: number; y: number; w: number; h: number } {
  const ds = Object.values(doc.devices);
  if (ds.length === 0) return { x: 0, y: 0, w: 2 * PAD + TILE, h: 2 * PAD + TILE };
  let x0 = Number.POSITIVE_INFINITY;
  let y0 = Number.POSITIVE_INFINITY;
  let x1 = Number.NEGATIVE_INFINITY;
  let y1 = Number.NEGATIVE_INFINITY;
  for (const d of ds) {
    // La etiqueta puede ser más ancha que la baldosa: se estima por caracteres.
    const half = Math.max(TILE / 2, (d.name.length * LABEL_SIZE * 0.6) / 2);
    x0 = Math.min(x0, d.position.x - half);
    x1 = Math.max(x1, d.position.x + half);
    y0 = Math.min(y0, d.position.y - TILE / 2);
    y1 = Math.max(y1, d.position.y + TILE / 2 + LABEL_GAP + LABEL_SIZE * 1.4);
  }
  return { x: x0 - PAD, y: y0 - PAD, w: x1 - x0 + 2 * PAD, h: y1 - y0 + 2 * PAD };
}

/** SVG autónomo de la topología. */
export function topologySvg(doc: ProjectFile, opts: ExportOptions): string {
  const t = themes[opts.theme];
  const b = bounds(doc);
  const out: string[] = [];
  out.push(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${n(b.x)} ${n(b.y)} ${n(b.w)} ${n(b.h)}" width="${Math.ceil(b.w)}" height="${Math.ceil(b.h)}" font-family="${esc(FONT)}">`,
  );
  out.push(`<title>${esc(doc.meta.title)}</title>`);
  if (!opts.transparent) {
    out.push(
      `<rect x="${n(b.x)}" y="${n(b.y)}" width="${n(b.w)}" height="${n(b.h)}" fill="${t["canvas-bg"]}"/>`,
    );
  }
  out.push(`<g stroke="${t["text-subtle"]}" stroke-linecap="round" fill="none">`);
  const portLabels: string[] = [];
  for (const l of Object.values(doc.links)) {
    const a = doc.devices[l.a.device]?.position;
    const z = doc.devices[l.b.device]?.position;
    if (!a || !z) continue;
    let style = 'stroke-width="2" stroke-opacity="0.85"';
    if (l.cable === "copper-cross") style += ' stroke-dasharray="7 5"';
    else if (l.cable === "fiber") style = 'stroke-width="4" stroke-opacity="0.6"';
    else if (l.cable === "serial-dce-dte")
      style = 'stroke-width="2.5" stroke-opacity="0.9" stroke-dasharray="3 3"';
    out.push(`<line x1="${n(a.x)}" y1="${n(a.y)}" x2="${n(z.x)}" y2="${n(z.y)}" ${style}/>`);
    const len = Math.hypot(z.x - a.x, z.y - a.y);
    if (opts.ports && len > TILE * 2) {
      const ux = (z.x - a.x) / len;
      const uy = (z.y - a.y) / len;
      const off = TILE / 2 + 14;
      for (const [p, port, s] of [
        [a, l.a.port, 1],
        [z, l.b.port, -1],
      ] as const) {
        portLabels.push(
          `<text x="${n(p.x + ux * off * s)}" y="${n(p.y + uy * off * s - 6)}">${esc(port)}</text>`,
        );
      }
    }
  }
  out.push("</g>");
  if (portLabels.length) {
    out.push(
      `<g font-size="10" fill="${t["text-muted"]}" text-anchor="middle">${portLabels.join("")}</g>`,
    );
  }
  const size = TILE * 0.6;
  const scale = size / 24;
  for (const d of Object.values(doc.devices)) {
    const x = d.position.x - TILE / 2;
    const y = d.position.y - TILE / 2;
    const glyph = GLYPHS[glyphFor(d.kind)].map((p) => `<path d="${p}"/>`).join("");
    out.push(
      `<g${d.powered ? "" : ' opacity="0.45"'}>`,
      `<rect x="${n(x + 1)}" y="${n(y + 1)}" width="${TILE - 2}" height="${TILE - 2}" rx="12" fill="${t["surface-raised"]}" stroke="${t["border-strong"]}" stroke-width="1.5"/>`,
      `<g transform="translate(${n(x + (TILE - size) / 2)} ${n(y + (TILE - size) / 2)}) scale(${n(scale)})" fill="none" stroke="${t.text}" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">${glyph}</g>`,
      `<text x="${n(d.position.x)}" y="${n(d.position.y + TILE / 2 + LABEL_GAP + LABEL_SIZE)}" font-size="${LABEL_SIZE}" text-anchor="middle" fill="${t.text}">${esc(d.name)}</text>`,
      "</g>",
    );
  }
  out.push("</svg>");
  return out.join("");
}

/** Rasteriza un SVG a un canvas de `scale` píxeles por unidad. */
async function rasterize(
  svg: string,
  scale: number,
  bg: string | null,
): Promise<HTMLCanvasElement> {
  const img = new Image();
  const url = URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" }));
  try {
    img.src = url;
    await img.decode();
  } finally {
    URL.revokeObjectURL(url);
  }
  const c = document.createElement("canvas");
  c.width = Math.max(1, Math.round(img.naturalWidth * scale));
  c.height = Math.max(1, Math.round(img.naturalHeight * scale));
  const g = c.getContext("2d");
  if (!g) throw new Error("canvas-2d");
  if (bg) {
    g.fillStyle = bg;
    g.fillRect(0, 0, c.width, c.height);
  }
  g.drawImage(img, 0, 0, c.width, c.height);
  return c;
}

function toBlob(c: HTMLCanvasElement, type: string, quality?: number): Promise<Blob> {
  return new Promise((resolve, reject) =>
    c.toBlob((b) => (b ? resolve(b) : reject(new Error("encode"))), type, quality),
  );
}

const enc = new TextEncoder();

/**
 * PDF de una página (en puntos, 1 unidad del dibujo = 0,75 pt) con una imagen JPEG.
 * Estructura mínima válida: catálogo, páginas, página, imagen y contenido, con su tabla xref.
 */
export function jpegPdf(
  jpeg: Uint8Array,
  px: { w: number; h: number },
  page: { w: number; h: number },
  title: string,
): Uint8Array {
  const chunks: Uint8Array[] = [];
  const offsets: number[] = [];
  let len = 0;
  const push = (b: Uint8Array | string) => {
    const u = typeof b === "string" ? enc.encode(b) : b;
    chunks.push(u);
    len += u.length;
  };
  const obj = (body: () => void) => {
    offsets.push(len);
    push(`${offsets.length} 0 obj\n`);
    body();
    push("\nendobj\n");
  };
  const pdfText = (s: string) =>
    `(${[...s]
      .map((ch) => (ch.charCodeAt(0) < 128 ? ch : "?"))
      .join("")
      .replace(/[\\()]/g, "\\$&")})`;
  const content = `q ${n(page.w)} 0 0 ${n(page.h)} 0 0 cm /Im0 Do Q`;
  // Cabecera con cuatro bytes > 127: marca el archivo como binario.
  push("%PDF-1.4\n%");
  push(new Uint8Array([0xe2, 0xe3, 0xcf, 0xd3, 0x0a]));
  obj(() => push("<< /Type /Catalog /Pages 2 0 R >>"));
  obj(() => push("<< /Type /Pages /Kids [3 0 R] /Count 1 >>"));
  obj(() =>
    push(
      `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${n(page.w)} ${n(page.h)}] /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>`,
    ),
  );
  obj(() => {
    push(
      `<< /Type /XObject /Subtype /Image /Width ${px.w} /Height ${px.h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length ${jpeg.length} >>\nstream\n`,
    );
    push(jpeg);
    push("\nendstream");
  });
  obj(() => push(`<< /Length ${content.length} >>\nstream\n${content}\nendstream`));
  obj(() => push(`<< /Title ${pdfText(title)} /Producer (Netloom) >>`));
  const xref = len;
  push(`xref\n0 ${offsets.length + 1}\n0000000000 65535 f \n`);
  for (const o of offsets) push(`${o.toString().padStart(10, "0")} 00000 n \n`);
  push(
    `trailer\n<< /Size ${offsets.length + 1} /Root 1 0 R /Info ${offsets.length} 0 R >>\nstartxref\n${xref}\n%%EOF\n`,
  );
  const outBuf = new Uint8Array(len);
  let p = 0;
  for (const c of chunks) {
    outBuf.set(c, p);
    p += c.length;
  }
  return outBuf;
}

export interface ExportResult {
  bytes: Uint8Array;
  mime: string;
  extension: ExportFormat;
}

/** Genera el archivo en el formato pedido. `scale` solo afecta a PNG y PDF. */
export async function exportTopology(
  doc: ProjectFile,
  format: ExportFormat,
  opts: ExportOptions & { scale?: number },
): Promise<ExportResult> {
  const transparent = format !== "pdf" && !!opts.transparent;
  const svg = topologySvg(doc, { ...opts, transparent });
  if (format === "svg") return { bytes: enc.encode(svg), mime: "image/svg+xml", extension: "svg" };
  const scale = opts.scale ?? 2;
  const bg = transparent ? null : themes[opts.theme]["canvas-bg"];
  const canvas = await rasterize(svg, scale, bg);
  if (format === "png") {
    const blob = await toBlob(canvas, "image/png");
    return { bytes: new Uint8Array(await blob.arrayBuffer()), mime: "image/png", extension: "png" };
  }
  const jpeg = new Uint8Array(await (await toBlob(canvas, "image/jpeg", 0.92)).arrayBuffer());
  const b = bounds(doc);
  const pdf = jpegPdf(
    jpeg,
    { w: canvas.width, h: canvas.height },
    { w: b.w * 0.75, h: b.h * 0.75 },
    doc.meta.title,
  );
  return { bytes: pdf, mime: "application/pdf", extension: "pdf" };
}
