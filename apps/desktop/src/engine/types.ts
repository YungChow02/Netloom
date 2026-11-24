/**
 * Tipos del contrato con el motor (espejo de `crates/netsim-core/src/api.rs`).
 * Los tipos del documento vienen generados desde Rust en `@netloom/schema-ts`.
 */
import type { Device, DeviceConfig, Link } from "@netloom/schema-ts";

export type Protocol =
  | "arp"
  | "icmp"
  | "dhcp"
  | "dns"
  | "tcp"
  | "http"
  | "stp"
  | "rip"
  | "ospf"
  | "icmpv6"
  | "ndp"
  | "lacp"
  | "wlan";
export const PROTOCOLS: Protocol[] = [
  "arp",
  "icmp",
  "dhcp",
  "dns",
  "tcp",
  "http",
  "stp",
  "rip",
  "ospf",
  "icmpv6",
  "ndp",
  "lacp",
  "wlan",
];
/** Estado del árbol de expansión en un extremo de cable. */
export type StpPortState =
  | "forwarding"
  | "learning"
  | "listening"
  | "blocking"
  | "discarding"
  | "disabled";
export type LinkStatus = "up" | "down" | "negotiating";
export type LinkDownReason =
  | "admin-down"
  | "powered-off"
  | "wrong-cable"
  | "media-mismatch"
  | "missing-device"
  | "pending"
  | "wireless-auto"
  | "wifi-auth-failed"
  | "wifi-security-mismatch"
  | "wifi-no-ap";

/** Asociación de radio entre una estación y su punto de acceso (id `wifi:<estación>`). */
export interface WifiLink {
  link: string;
  station: string;
  ap: string;
  state: LinkStatus;
  reason?: LinkDownReason;
}

export interface LinkInfo {
  link: string;
  state: LinkStatus;
  reason?: LinkDownReason;
  /** Estado STP de cada extremo si es un switch. */
  stpA?: StpPortState;
  stpB?: StpPortState;
}

export interface Hop {
  hop: number;
  link: string;
  from: string;
  to: string;
  startNs: number;
  endNs: number;
  protocol: Protocol;
  step: number;
}

export interface Layer {
  osi: number;
  name: string;
  /** Pares [clave estable, valor]. La UI traduce la clave. */
  fields: [string, string][];
}

export interface TraceEntry {
  step: number;
  timeNs: number;
  device: string;
  port?: string;
  direction: "in" | "out" | "drop";
  protocol: Protocol;
  layers: Layer[];
  decision: { code: string; args: string[] };
}

export type EngineOut =
  | ({ t: "link-state" } & LinkInfo)
  | ({ t: "packet-hop" } & Hop)
  | ({ t: "trace" } & TraceEntry)
  | { t: "terminal"; device: string; text: string }
  | { t: "terminal-state"; device: string; prompt: string; busy: boolean }
  | { t: "config-changed"; device: string; config: DeviceConfig }
  | {
      t: "sync";
      nowNs: number;
      processed: number;
      inflight: Hop[];
      links: LinkInfo[];
      wireless: WifiLink[];
    }
  | { t: "wireless"; links: WifiLink[] }
  | {
      t: "browser";
      device: string;
      url: string;
      status?: number | null;
      body?: string | null;
      error?: BrowserError | null;
    };

/** Resultado de comprobar una actividad (`lab.rs`). */
export interface LabReport {
  results: {
    id: string;
    passed: boolean;
    points: number;
    /** Motivo, traducible con `lab.detail.<code>` y los argumentos {{0}}, {{1}}… */
    detail?: { code: string; args: string[] };
  }[];
  score: number;
  total: number;
}

/** Motivos de fallo del navegador (claves de traducción `browser.error.*`). */
export type BrowserError =
  | "dns-nx"
  | "dns-timeout"
  | "no-dns"
  | "refused"
  | "prohibited"
  | "timeout"
  | "no-route"
  | "bad-url";

export type EngineCommand =
  | { t: "set-locale"; locale: "es" | "en" }
  | { t: "upsert-device"; device: Device }
  | { t: "remove-device"; id: string }
  | { t: "upsert-link"; link: Link }
  | { t: "remove-link"; id: string }
  | { t: "terminal-open"; device: string }
  | { t: "terminal-input"; device: string; line: string }
  | { t: "terminal-interrupt"; device: string }
  | { t: "browse"; device: string; url: string };

export interface Completion {
  line: string;
  options: string[];
}

export interface RouteRow {
  code: "C" | "S" | "R" | "O" | "O IA";
  prefix: string;
  nextHop?: string;
  port?: string;
  distance?: number;
  metric?: number;
}

export interface OspfTable {
  processId: number;
  routerId: string;
  /** Router frontera de área. */
  abr: boolean;
  neighbors: {
    routerId: string;
    address: string;
    iface: string;
    area: number;
    state: "init" | "full";
    role: string;
    deadS: number;
  }[];
  lsas: number;
  areas: { area: number; routerLsas: number; summaryLsas: number }[];
}

export interface DeviceTables {
  macTable: { vlan: number; mac: string; port: string; ageS: number }[];
  arp: { ip: string; mac: string; port: string; ageS: number }[];
  routes: RouteRow[];
  interfaces: { name: string; ip?: string; prefixLen?: number; dhcp: boolean; up: boolean }[];
  gateway?: string;
  dns?: string;
  leases: { ip: string; mac: string; pool: string }[];
  stp?: {
    mode: "stp" | "rstp";
    bridge: string;
    root: string;
    isRoot: boolean;
    rootCost: number;
    rootPort?: string;
    topologyChanges: number;
    ports: {
      port: string;
      role: "root" | "designated" | "alternate" | "backup" | "disabled";
      state: StpPortState;
      cost: number;
      id: string;
      edge: boolean;
    }[];
  };
  ospf?: OspfTable;
  ospf3?: OspfTable;
  ipv6: {
    name: string;
    addresses: {
      address: string;
      prefixLen: number;
      origin: "link-local" | "manual" | "eui-64" | "slaac";
    }[];
    up: boolean;
    slaac: boolean;
  }[];
  gateway6?: string;
  routes6: RouteRow[];
  neighbors6: { ip: string; mac: string; port: string; router: boolean; ageS: number }[];
  channels: {
    group: number;
    lacp: boolean;
    up: boolean;
    ports: { port: string; flag: "P" | "I" | "s" | "D" }[];
  }[];
  wireless?: {
    ssid: string;
    security: "open" | "wpa2-psk";
    ap?: string;
    state?: LinkStatus;
    reason?: LinkDownReason;
    clients: { device: string; mac: string; state: LinkStatus; reason?: LinkDownReason }[];
  };
  acls: {
    name: string;
    extended: boolean;
    entries: { text: string; matches: number }[];
    implicitMatches: number;
  }[];
  nat: {
    protocol?: "icmp" | "tcp" | "udp";
    insideGlobal: string;
    insideLocal: string;
    outside?: string;
    fixed: boolean;
  }[];
}

export type SimMode = "realtime" | "simulation";

/** Estado del reloj que el Worker publica en cada tick. */
export interface ClockState {
  nowNs: number;
  processed: number;
  mode: SimMode;
  playing: boolean;
  speed: number;
  /** Primer paso al que se puede retroceder (solo en simulación). */
  recordingStart: number | null;
  hasInflight: boolean;
}
