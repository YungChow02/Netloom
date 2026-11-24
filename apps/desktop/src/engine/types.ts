/**
 * Tipos del contrato con el motor (espejo de `crates/netsim-core/src/api.rs`).
 * Los tipos del documento vienen generados desde Rust en `@netloom/schema-ts`.
 */
import type { Device, DeviceConfig, Link } from "@netloom/schema-ts";

export type Protocol = "arp" | "icmp" | "dhcp" | "dns" | "tcp" | "http" | "stp" | "rip" | "ospf";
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
  | "pending";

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
  | { t: "sync"; nowNs: number; processed: number; inflight: Hop[]; links: LinkInfo[] }
  | {
      t: "browser";
      device: string;
      url: string;
      status?: number | null;
      body?: string | null;
      error?: BrowserError | null;
    };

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

export interface DeviceTables {
  macTable: { vlan: number; mac: string; port: string; ageS: number }[];
  arp: { ip: string; mac: string; port: string; ageS: number }[];
  routes: {
    code: "C" | "S" | "R" | "O";
    prefix: string;
    nextHop?: string;
    port?: string;
    distance?: number;
    metric?: number;
  }[];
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
  ospf?: {
    processId: number;
    routerId: string;
    neighbors: {
      routerId: string;
      address: string;
      iface: string;
      state: "init" | "full";
      role: string;
      deadS: number;
    }[];
    lsas: number;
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
