/**
 * Estado de la simulación tal como lo publica el motor: enlaces, tramas en vuelo,
 * línea de tiempo y consolas. Se actualiza una vez por lote del Worker (~60 Hz máx.).
 */
import { create } from "zustand";
import type { EngineBatch } from "../engine/protocol.ts";
import type {
  BrowserError,
  ClockState,
  Hop,
  LinkInfo,
  Protocol,
  TraceEntry,
  WifiLink,
} from "../engine/types.ts";

export const TRACE_LIMIT = 5_000;
export const TERMINAL_LIMIT = 200_000;

export interface TerminalBuffer {
  text: string;
  prompt: string;
  busy: boolean;
}

export interface SimState {
  links: Record<string, LinkInfo>;
  /** Asociaciones de radio (no son cables del documento). */
  wireless: WifiLink[];
  hops: Record<number, Hop>;
  trace: TraceEntry[];
  clock: ClockState;
  /** `performance.now()` al recibir `clock`, para extrapolar la animación. */
  clockAt: number;
  terminals: Record<string, TerminalBuffer>;
  filter: Record<Protocol, boolean>;
  /** Entrada seleccionada en la línea de tiempo (para el inspector por capas). */
  selected: TraceEntry | null;
  /** Aumenta cada vez que se carga otro documento (las consolas vuelven a empezar). */
  generation: number;
  /** Última página pedida por el navegador de cada equipo. */
  browser: Record<string, BrowserPage>;
}

export interface BrowserPage {
  url: string;
  loading: boolean;
  status?: number;
  body?: string;
  error?: BrowserError;
}

interface SimActions {
  ingest(b: Pick<EngineBatch, "events" | "clock">, at?: number): void;
  echo(device: string, text: string): void;
  clearTerminal(device: string): void;
  toggleFilter(p: Protocol): void;
  select(e: TraceEntry | null): void;
  /** El navegador empieza a cargar una URL. */
  browse(device: string, url: string): void;
  reset(): void;
}

const initialClock: ClockState = {
  nowNs: 0,
  processed: 0,
  mode: "realtime",
  playing: true,
  speed: 1,
  recordingStart: null,
  hasInflight: false,
};

const empty = (): SimState => ({
  links: {},
  wireless: [],
  hops: {},
  trace: [],
  clock: initialClock,
  clockAt: 0,
  terminals: {},
  filter: {
    arp: true,
    icmp: true,
    dhcp: true,
    dns: true,
    tcp: true,
    http: true,
    stp: true,
    rip: true,
    ospf: true,
    icmpv6: true,
    ndp: true,
    lacp: true,
    wlan: true,
  },
  selected: null,
  generation: 0,
  browser: {},
});

function appendCapped(prev: string, add: string): string {
  const next = prev + add;
  return next.length > TERMINAL_LIMIT ? next.slice(next.length - TERMINAL_LIMIT) : next;
}

export const useSim = create<SimState & SimActions>()((set) => ({
  ...empty(),

  ingest(b, at = globalThis.performance?.now() ?? 0) {
    set((s) => {
      let links = s.links;
      let wireless = s.wireless;
      let hops = s.hops;
      let trace = s.trace;
      let terminals = s.terminals;
      let selected = s.selected;
      let browser = s.browser;
      let traceAdds = null as TraceEntry[] | null;
      const touchTerm = (device: string): TerminalBuffer => {
        if (terminals === s.terminals) terminals = { ...s.terminals };
        const cur = terminals[device] ?? { text: "", prompt: "", busy: false };
        return cur;
      };
      for (const ev of b.events) {
        switch (ev.t) {
          case "link-state": {
            if (links === s.links) links = { ...s.links };
            const { t: _t, ...info } = ev;
            links[ev.link] = info;
            break;
          }
          case "packet-hop": {
            if (hops === s.hops) hops = { ...s.hops };
            const { t: _t, ...hop } = ev;
            hops[ev.hop] = hop;
            break;
          }
          case "trace": {
            const { t: _t, ...entry } = ev;
            traceAdds ??= [];
            traceAdds.push(entry);
            break;
          }
          case "terminal": {
            const cur = touchTerm(ev.device);
            terminals[ev.device] = { ...cur, text: appendCapped(cur.text, ev.text) };
            break;
          }
          case "terminal-state": {
            const cur = touchTerm(ev.device);
            terminals[ev.device] = { ...cur, prompt: ev.prompt, busy: ev.busy };
            break;
          }
          case "sync": {
            links = Object.fromEntries(ev.links.map((l) => [l.link, l]));
            wireless = ev.wireless;
            hops = Object.fromEntries(ev.inflight.map((h) => [h.hop, h]));
            trace = trace.filter((e) => e.step <= ev.processed);
            traceAdds = traceAdds?.filter((e) => e.step <= ev.processed) ?? null;
            if (selected && selected.step > ev.processed) selected = null;
            break;
          }
          case "wireless":
            wireless = ev.links;
            break;
          case "browser": {
            if (browser === s.browser) browser = { ...s.browser };
            const page: BrowserPage = { url: ev.url, loading: false };
            if (ev.status != null) page.status = ev.status;
            if (ev.body != null) page.body = ev.body;
            if (ev.error != null) page.error = ev.error;
            browser[ev.device] = page;
            break;
          }
          case "config-changed":
            // Lo procesa el puente con el documento (engine/bridge.ts).
            break;
        }
      }
      if (traceAdds?.length) {
        trace = trace.concat(traceAdds);
        if (trace.length > TRACE_LIMIT) trace = trace.slice(trace.length - TRACE_LIMIT);
      }
      // Las tramas que ya llegaron dejan de dibujarse.
      const now = b.clock.nowNs;
      for (const key of Object.keys(hops)) {
        const h = hops[Number(key)];
        if (h && h.endNs <= now) {
          if (hops === s.hops) hops = { ...s.hops };
          delete hops[Number(key)];
        }
      }
      return {
        links,
        wireless,
        hops,
        trace,
        terminals,
        selected,
        browser,
        clock: b.clock,
        clockAt: at,
      };
    });
  },

  echo(device, text) {
    set((s) => {
      const cur = s.terminals[device] ?? { text: "", prompt: "", busy: false };
      return {
        terminals: { ...s.terminals, [device]: { ...cur, text: appendCapped(cur.text, text) } },
      };
    });
  },

  clearTerminal(device) {
    set((s) => {
      const cur = s.terminals[device];
      if (!cur) return {};
      return { terminals: { ...s.terminals, [device]: { ...cur, text: "" } } };
    });
  },

  toggleFilter(p) {
    set((s) => ({ filter: { ...s.filter, [p]: !s.filter[p] } }));
  },

  select(e) {
    set({ selected: e });
  },

  browse(device, url) {
    set((s) => ({ browser: { ...s.browser, [device]: { url, loading: true } } }));
  },

  reset() {
    set((s) => ({
      ...empty(),
      generation: s.generation + 1,
      clock: { ...s.clock, nowNs: 0, processed: 0, hasInflight: false },
    }));
  },
}));

/** Nanosegundos virtuales por milisegundo real según el modo, para extrapolar. */
export function virtualRate(c: ClockState, slowdown: number): number {
  if (c.mode === "realtime") return 1_000_000 * c.speed;
  if (!c.playing || !c.hasInflight) return 0;
  return (1_000_000 * c.speed) / slowdown;
}
