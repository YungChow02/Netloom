/**
 * Validación de direcciones IPv6 para los formularios. El motor hace el análisis completo;
 * aquí basta con rechazar lo que no lo es antes de guardarlo en el documento.
 */

/** Grupos de 16 bits de una dirección (`::` expandido), o null si no es válida. */
export function parseIpv6(s: string): number[] | null {
  const text = s.trim().toLowerCase();
  if (!text || text.includes(":::")) return null;
  const halves = text.split("::");
  if (halves.length > 2) return null;
  const groups = (h: string | undefined) => (h ? h.split(":") : []);
  const head = groups(halves[0]);
  const tail = groups(halves[1]);
  const all = [...head, ...tail];
  if (!all.every((g) => /^[0-9a-f]{1,4}$/.test(g))) return null;
  const missing = 8 - all.length;
  if (halves.length === 1 ? missing !== 0 : missing < 1) return null;
  const nums = (gs: string[]) => gs.map((g) => Number.parseInt(g, 16));
  return [
    ...nums(head),
    ...Array<number>(halves.length === 2 ? missing : 0).fill(0),
    ...nums(tail),
  ];
}

export type Ipv6Error = "bad-ipv6" | "bad-prefix" | "link-local" | "multicast";

/** `2001:db8::1/64` → dirección y prefijo, o el motivo del rechazo. */
export function parseIpv6Cidr(
  s: string,
): { ok: true; address: string; len: number } | { ok: false; error: Ipv6Error } {
  const [addr = "", len = "", extra] = s.trim().split("/");
  if (extra !== undefined || !/^\d{1,3}$/.test(len)) return { ok: false, error: "bad-prefix" };
  const n = Number(len);
  if (n > 128) return { ok: false, error: "bad-prefix" };
  const g = parseIpv6(addr);
  if (!g) return { ok: false, error: "bad-ipv6" };
  const first = g[0] ?? 0;
  if ((first & 0xffc0) === 0xfe80) return { ok: false, error: "link-local" };
  if ((first & 0xff00) === 0xff00) return { ok: false, error: "multicast" };
  return { ok: true, address: addr.trim().toLowerCase(), len: n };
}
