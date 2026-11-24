/**
 * Catálogo de dispositivos y reglas de cableado.
 * Los modelos son propios de Netloom (no imitan productos reales).
 */
import type {
  CableKind,
  Device,
  DeviceConfig,
  DeviceKind,
  InterfaceConfig,
  Link,
  PortMedia,
  ProjectFile,
} from "@netloom/schema-ts";

export type PlaceableKind =
  | "pc"
  | "laptop"
  | "server"
  | "switch-l2"
  | "switch-l3"
  | "router"
  | "ap";
export const PLACEABLE: PlaceableKind[] = [
  "pc",
  "laptop",
  "server",
  "switch-l2",
  "switch-l3",
  "router",
  "ap",
];

interface PortSpec {
  name: string;
  media: PortMedia;
  speedMbps: number;
}

interface Model {
  kind: PlaceableKind;
  model: string;
  /** Prefijo del nombre automático: PC1, SW1, R1… */
  prefix: string;
  ports: PortSpec[];
}

const port = (name: string, media: PortMedia, speedMbps: number): PortSpec => ({
  name,
  media,
  speedMbps,
});
const copper = (name: string, speedMbps: number) => port(name, "copper", speedMbps);

/** 24 puertos de cobre de acceso y 2 uplinks de fibra. */
const switchPorts = (): PortSpec[] => [
  ...Array.from({ length: 24 }, (_, i) => copper(`f0/${i + 1}`, 100)),
  port("g0/1", "fiber", 1000),
  port("g0/2", "fiber", 1000),
];

export const MODELS: Record<PlaceableKind, Model> = {
  pc: { kind: "pc", model: "PC-1", prefix: "PC", ports: [copper("eth0", 1000)] },
  laptop: {
    kind: "laptop",
    model: "NB-1",
    prefix: "Laptop",
    ports: [copper("eth0", 1000), port("wlan0", "wireless", 300)],
  },
  server: { kind: "server", model: "SRV-1", prefix: "Server", ports: [copper("eth0", 1000)] },
  "switch-l2": { kind: "switch-l2", model: "S-24", prefix: "SW", ports: switchPorts() },
  "switch-l3": { kind: "switch-l3", model: "S-24L3", prefix: "MLS", ports: switchPorts() },
  router: {
    kind: "router",
    model: "R-3G2S",
    prefix: "R",
    ports: [
      copper("g0/0", 1000),
      copper("g0/1", 1000),
      copper("g0/2", 1000),
      port("s0/0/0", "serial", 2),
      port("s0/0/1", "serial", 2),
    ],
  },
  ap: {
    kind: "ap",
    model: "AP-1",
    prefix: "AP",
    ports: [copper("eth0", 1000), port("wlan0", "wireless", 300)],
  },
};

export function isPlaceable(k: string): k is PlaceableKind {
  return (PLACEABLE as string[]).includes(k);
}

/** FNV-1a de 32 bits: estable entre plataformas. */
export function fnv1a(s: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h >>> 0;
}

/** MAC administrada localmente (02:…), derivada del id del dispositivo y del puerto. */
export function macFor(deviceId: string, portIndex: number): string {
  const h = fnv1a(deviceId);
  const bytes = [
    0x02,
    (h >>> 24) & 255,
    (h >>> 16) & 255,
    (h >>> 8) & 255,
    h & 255,
    portIndex & 255,
  ];
  return bytes.map((b) => b.toString(16).padStart(2, "0")).join(":");
}

export function nextName(prefix: string, taken: Iterable<string>): string {
  const set = new Set(taken);
  for (let n = 1; ; n++) {
    const name = `${prefix}${n}`;
    if (!set.has(name)) return name;
  }
}

let idCounter = 0;
/** Identificador único legible: prefijo + tiempo + contador + azar. */
export function newId(prefix: string): string {
  idCounter = (idCounter + 1) % 1296;
  const rnd = new Uint32Array(1);
  globalThis.crypto.getRandomValues(rnd);
  return `${prefix}-${Date.now().toString(36)}${idCounter.toString(36).padStart(2, "0")}${((rnd[0] ?? 0) % 46656).toString(36).padStart(3, "0")}`;
}

function defaultConfig(kind: PlaceableKind, hostname: string, ports: PortSpec[]): DeviceConfig {
  const interfaces: Record<string, InterfaceConfig> = {};
  if (kind === "router") {
    // Como en el hardware real, las interfaces de un router empiezan apagadas.
    for (const p of ports) interfaces[p.name] = { shutdown: true };
  } else if (kind === "pc" || kind === "laptop" || kind === "server" || kind === "ap") {
    for (const p of ports) interfaces[p.name] = { shutdown: false };
  }
  return {
    hostname,
    interfaces,
    staticRoutes: [],
    ipRouting: false,
    ipv6Routing: false,
    ipv6Routes: [],
    // Un punto de acceso nuevo emite una red abierta con un nombre reconocible.
    ...(kind === "ap" ? { wireless: { ssid: "Netloom", security: "open" as const } } : {}),
    vlans: [],
    subinterfaces: [],
    vlanInterfaces: [],
    dhcpPools: [],
    dhcpExcluded: [],
    dnsRecords: [],
    // Un servidor nuevo sirve una página de ejemplo para probar el navegador al momento.
    httpPages:
      kind === "server"
        ? [{ path: "/", content: `${hostname}\nPágina de ejemplo servida por ${hostname}.` }]
        : [],
    stp: { mode: "rstp", priority: 32768 },
    acls: [],
    nat: { statics: [], pools: [], dynamics: [] },
  };
}

export function createDevice(
  kind: PlaceableKind,
  id: string,
  position: { x: number; y: number },
  takenNames: Iterable<string>,
): Device {
  const m = MODELS[kind];
  const name = nextName(m.prefix, takenNames);
  return {
    id,
    kind,
    model: m.model,
    name,
    position: { x: Math.round(position.x), y: Math.round(position.y) },
    ports: m.ports.map((p, i) => ({
      id: p.name,
      name: p.name,
      media: p.media,
      mac: macFor(id, i),
      speedMbps: p.speedMbps,
    })),
    config: defaultConfig(kind, name, m.ports),
    powered: true,
  };
}

/** Los conmutadores cruzan los pares internamente (MDI-X); el resto no (MDI). */
export function isMdix(kind: DeviceKind): boolean {
  return kind === "switch-l2" || kind === "switch-l3";
}

/** Cable correcto entre dos dispositivos de cobre: directo entre clases distintas. */
export function cableFor(a: DeviceKind, b: DeviceKind): CableKind {
  return isMdix(a) === isMdix(b) ? "copper-cross" : "copper-straight";
}

/** Cable para un medio: fibra y serie tienen su propio tipo; el cobre depende de los equipos. */
export function cableForMedia(media: PortMedia, a: DeviceKind, b: DeviceKind): CableKind {
  if (media === "fiber") return "fiber";
  if (media === "serial") return "serial-dce-dte";
  return cableFor(a, b);
}

/** Cables que encajan en un par de puertos del medio dado (para el inspector). */
export function cablesForMedia(media: PortMedia): CableKind[] {
  // La radio no lleva cable: los clientes se asocian solos al punto de acceso.
  if (media === "wireless") return [];
  if (media === "fiber") return ["fiber"];
  if (media === "serial") return ["serial-dce-dte"];
  return ["copper-straight", "copper-cross"];
}

export function usedPorts(links: Iterable<Link>): Set<string> {
  const used = new Set<string>();
  for (const l of links) {
    used.add(`${l.a.device}|${l.a.port}`);
    used.add(`${l.b.device}|${l.b.port}`);
  }
  return used;
}

/** Primer puerto libre de un dispositivo (opcionalmente de un medio), o null. */
export function freePort(device: Device, used: Set<string>, media?: PortMedia): string | null {
  return (
    device.ports.find(
      (p) =>
        !used.has(`${device.id}|${p.id}`) && (media ? p.media === media : p.media !== "wireless"),
    )?.id ?? null
  );
}

/**
 * Elige un par de puertos libres del mismo medio, prefiriendo cobre, luego fibra y luego
 * serie. Devuelve null si no hay ningún medio con puerto libre en ambos lados.
 */
export function pickPorts(
  a: Device,
  b: Device,
  used: Set<string>,
): { pa: string; pb: string; media: PortMedia } | null {
  for (const media of ["copper", "fiber", "serial"] as const) {
    const pa = freePort(a, used, media);
    const pb = freePort(b, used, media);
    if (pa && pb) return { pa, pb, media };
  }
  return null;
}

export function newProject(locale: "es" | "en", title: string, appVersion: string): ProjectFile {
  const now = new Date().toISOString();
  const seed = new Uint32Array(2);
  globalThis.crypto.getRandomValues(seed);
  return {
    format: "netloom-topology",
    schemaVersion: 5,
    appVersion,
    meta: { id: newId("p"), title, createdAt: now, updatedAt: now, locale },
    sim: { seed: Array.from(seed, (v) => v.toString(16)).join(""), speed: 1 },
    devices: {},
    links: {},
    annotations: {},
    groups: {},
  };
}

/** Configuración vacía con todos los campos del formato actual. */
export function emptyConfig(hostname: string): DeviceConfig {
  return {
    hostname,
    interfaces: {},
    staticRoutes: [],
    ipRouting: false,
    ipv6Routing: false,
    ipv6Routes: [],
    vlans: [],
    subinterfaces: [],
    vlanInterfaces: [],
    dhcpPools: [],
    dhcpExcluded: [],
    dnsRecords: [],
    httpPages: [],
    stp: { mode: "rstp", priority: 32768 },
    acls: [],
    nat: { statics: [], pools: [], dynamics: [] },
  };
}
