/** Búsqueda tolerante a tildes y mayúsculas (paleta de comandos). */

export interface Searchable {
  label: string;
  /** Texto extra que también se busca. */
  keywords?: string;
}

/** Minúsculas y sin tildes, para que «simulacion» encuentre «Simulación». */
export function normalize(s: string): string {
  return s
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();
}

/**
 * Filtra y ordena: cada palabra de la búsqueda debe aparecer en el texto o las palabras
 * clave; primero las que empiezan por la búsqueda, luego las que la contienen al inicio de
 * una palabra y después el resto, conservando el orden del catálogo.
 */
export function filterByQuery<T extends Searchable>(items: T[], query: string): T[] {
  const q = normalize(query.trim());
  if (!q) return items;
  const words = q.split(/\s+/);
  const scored: [number, number, T][] = [];
  items.forEach((c, i) => {
    const label = normalize(c.label);
    const hay = `${label} ${normalize(c.keywords ?? "")}`;
    if (!words.every((w) => hay.includes(w))) return;
    const score = label.startsWith(q)
      ? 0
      : new RegExp(`\\b${escapeRe(words[0] ?? "")}`).test(label)
        ? 1
        : 2;
    scored.push([score, i, c]);
  });
  return scored.sort((a, b) => a[0] - b[0] || a[1] - b[1]).map((x) => x[2]);
}

function escapeRe(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}
