/** Utilidades IPv4 para validar formularios (las mismas reglas que el motor). */

export function parseIpv4(s: string): number | null {
  const parts = s.trim().split(".");
  if (parts.length !== 4) return null;
  let v = 0;
  for (const p of parts) {
    if (!/^(0|[1-9]\d{0,2})$/.test(p)) return null;
    const n = Number(p);
    if (n > 255) return null;
    v = v * 256 + n;
  }
  return v >>> 0;
}

export function formatIpv4(v: number): string {
  return [24, 16, 8, 0].map((s) => (v >>> s) & 255).join(".");
}

export function lenToMask(len: number): number {
  const l = Math.max(0, Math.min(32, Math.trunc(len)));
  return l === 0 ? 0 : (0xffffffff << (32 - l)) >>> 0;
}

/** Longitud de una máscara contigua, o null. */
export function maskToLen(mask: string): number | null {
  const m = parseIpv4(mask);
  if (m === null) return null;
  for (let len = 0; len <= 32; len++) if (lenToMask(len) === m) return len;
  return null;
}

export function networkOf(ip: number, len: number): number {
  return (ip & lenToMask(len)) >>> 0;
}

export function sameSubnet(a: number, b: number, len: number): boolean {
  return networkOf(a, len) === networkOf(b, len);
}

export type AddrError = "bad-ip" | "bad-mask" | "not-host";

/** Valida IP + máscara de una interfaz. */
export function validateHostAddress(
  ip: string,
  mask: string,
): { ok: true; ip: number; len: number } | { ok: false; error: AddrError } {
  const v = parseIpv4(ip);
  if (v === null) return { ok: false, error: "bad-ip" };
  const len = maskToLen(mask);
  if (len === null) return { ok: false, error: "bad-mask" };
  if (len <= 30) {
    const net = networkOf(v, len);
    const bcast = (net | (~lenToMask(len) >>> 0)) >>> 0;
    if (v === net || v === bcast) return { ok: false, error: "not-host" };
  } else if (len === 32) {
    return { ok: false, error: "not-host" };
  }
  return { ok: true, ip: v, len };
}
