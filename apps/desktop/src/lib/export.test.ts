import type { ProjectFile } from "@netloom/schema-ts";
import { describe, expect, it } from "vitest";
import labAcl from "../../../../examples/lab-acl.nlt?raw";
import { bounds, jpegPdf, topologySvg } from "./export.ts";

const doc = JSON.parse(labAcl) as ProjectFile;

describe("exportar", () => {
  it("el SVG incluye cada dispositivo y cada cable", () => {
    const svg = topologySvg(doc, { theme: "light" });
    expect(svg.startsWith("<svg")).toBe(true);
    for (const d of Object.values(doc.devices)) expect(svg).toContain(`>${d.name}</text>`);
    expect(svg.match(/<line /g)?.length).toBe(Object.keys(doc.links).length);
    expect(svg).toContain("<rect");
  });

  it("el fondo transparente y los nombres de interfaz son opcionales", () => {
    const plain = topologySvg(doc, { theme: "dark", transparent: true });
    const ports = topologySvg(doc, { theme: "dark", ports: true });
    expect(plain.match(/<text /g)?.length).toBe(Object.keys(doc.devices).length);
    expect(ports.length).toBeGreaterThan(plain.length);
    expect(ports).toContain(">g0/0</text>");
  });

  it("escapa los nombres", () => {
    const d = structuredClone(doc);
    const first = Object.values(d.devices)[0];
    if (first) first.name = `<a&"b">`;
    expect(topologySvg(d, { theme: "light" })).toContain("&#60;a&#38;&#34;b&#34;&#62;");
  });

  it("la caja envuelve todos los dispositivos con margen", () => {
    const b = bounds(doc);
    for (const d of Object.values(doc.devices)) {
      expect(d.position.x).toBeGreaterThan(b.x);
      expect(d.position.x).toBeLessThan(b.x + b.w);
      expect(d.position.y).toBeGreaterThan(b.y);
      expect(d.position.y).toBeLessThan(b.y + b.h);
    }
  });

  it("el PDF tiene cabecera, xref con desplazamientos correctos y fin", () => {
    const jpeg = new Uint8Array([0xff, 0xd8, 1, 2, 3, 0xff, 0xd9]);
    const pdf = jpegPdf(jpeg, { w: 10, h: 5 }, { w: 7.5, h: 3.75 }, "Lab (á)");
    const text = new TextDecoder("latin1").decode(pdf);
    expect(text.startsWith("%PDF-1.4")).toBe(true);
    expect(text.trimEnd().endsWith("%%EOF")).toBe(true);
    const xrefAt = Number(/startxref\n(\d+)/.exec(text)?.[1]);
    expect(text.slice(xrefAt, xrefAt + 4)).toBe("xref");
    const offsets = [...text.slice(xrefAt).matchAll(/^(\d{10}) 00000 n $/gm)].map((m) =>
      Number(m[1]),
    );
    expect(offsets).toHaveLength(6);
    offsets.forEach((o, i) => {
      expect(text.slice(o, o + `${i + 1} 0 obj`.length)).toBe(`${i + 1} 0 obj`);
    });
    expect(text).toContain(String.raw`/Title (Lab \(?\))`);
    expect(text).toContain("/Width 10 /Height 5");
  });
});
