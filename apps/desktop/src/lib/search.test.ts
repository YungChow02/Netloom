import { describe, expect, it } from "vitest";
import { filterByQuery, normalize } from "./search.ts";

const items = [
  { label: "Guardar" },
  { label: "Modo simulación", keywords: "paso a paso" },
  { label: "Añadir Router", keywords: "router" },
  { label: "Exportar imagen", keywords: "png svg pdf" },
  { label: "Abrir la consola de R1" },
];
const labels = (q: string) => filterByQuery(items, q).map((x) => x.label);

describe("búsqueda de la paleta", () => {
  it("ignora tildes y mayúsculas", () => {
    expect(normalize("Añadir SIMULACIÓN")).toBe("anadir simulacion");
    expect(labels("simulacion")).toEqual(["Modo simulación"]);
    expect(labels("anadir")).toEqual(["Añadir Router"]);
  });

  it("busca también en las palabras clave y exige todas las palabras", () => {
    expect(labels("pdf")).toEqual(["Exportar imagen"]);
    expect(labels("paso modo")).toEqual(["Modo simulación"]);
    expect(labels("router pdf")).toEqual([]);
  });

  it("ordena por inicio del texto, luego inicio de palabra, luego el resto", () => {
    // «r» empieza «Añadir Router» en una palabra, «Guardar» la contiene en medio.
    expect(labels("r")).toEqual([
      "Añadir Router",
      "Abrir la consola de R1",
      "Guardar",
      "Exportar imagen",
    ]);
    expect(labels("")).toHaveLength(items.length);
  });

  it("los caracteres especiales no rompen la búsqueda", () => {
    expect(labels("(")).toEqual([]);
  });
});
