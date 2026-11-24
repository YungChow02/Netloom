import { beforeEach, describe, expect, it } from "vitest";
import type { ClockState, EngineOut, Hop, TraceEntry } from "../engine/types.ts";
import { emptyConfig } from "../model/catalog.ts";
import { TERMINAL_LIMIT, TRACE_LIMIT, useSim, virtualRate } from "./sim.ts";

const clock = (over: Partial<ClockState> = {}): ClockState => ({
  nowNs: 0,
  processed: 0,
  mode: "simulation",
  playing: true,
  speed: 1,
  recordingStart: 0,
  hasInflight: false,
  ...over,
});

const hop = (n: number, endNs: number): Hop => ({
  hop: n,
  link: "l1",
  from: "a",
  to: "b",
  startNs: endNs - 1_000_000,
  endNs,
  protocol: "arp",
  step: n,
});

const trace = (step: number): TraceEntry => ({
  step,
  timeNs: step,
  device: "a",
  direction: "in",
  protocol: "icmp",
  layers: [],
  decision: { code: "sw-filter", args: [] },
});

const ev = <T extends EngineOut["t"]>(o: Extract<EngineOut, { t: T }>) => o;

beforeEach(() => useSim.getState().reset());

describe("estado de simulación", () => {
  it("incorpora enlaces, saltos, trazas y consolas", () => {
    useSim.getState().ingest(
      {
        events: [
          ev({ t: "link-state", link: "l1", state: "up" }),
          ev({ t: "packet-hop", ...hop(1, 2_000_000) }),
          ev({ t: "trace", ...trace(1) }),
          ev({ t: "terminal", device: "a", text: "hola\n" }),
          ev({ t: "terminal-state", device: "a", prompt: "R1>", busy: true }),
          ev({
            t: "config-changed",
            device: "a",
            config: emptyConfig("x"),
          }),
        ],
        clock: clock({ nowNs: 1_500_000 }),
      },
      10,
    );
    const s = useSim.getState();
    expect(s.links["l1"]).toEqual({ link: "l1", state: "up" });
    expect(Object.keys(s.hops)).toEqual(["1"]);
    expect(s.trace).toHaveLength(1);
    expect(s.terminals["a"]).toEqual({ text: "hola\n", prompt: "R1>", busy: true });
    expect(s.clockAt).toBe(10);
  });

  it("los saltos que ya llegaron desaparecen", () => {
    useSim
      .getState()
      .ingest({ events: [ev({ t: "packet-hop", ...hop(1, 2_000_000) })], clock: clock() });
    useSim.getState().ingest({ events: [], clock: clock({ nowNs: 2_000_000 }) });
    expect(useSim.getState().hops).toEqual({});
  });

  it("sync recorta la línea de tiempo y la selección al retroceder", () => {
    const st = useSim.getState();
    st.ingest({ events: [1, 2, 3, 4].map((n) => ev({ t: "trace", ...trace(n) })), clock: clock() });
    st.select(useSim.getState().trace[3] ?? null);
    st.ingest({
      events: [
        ev({
          t: "sync",
          nowNs: 5,
          processed: 2,
          inflight: [hop(9, 10)],
          links: [{ link: "l2", state: "down", reason: "admin-down" }],
          wireless: [],
        }),
      ],
      clock: clock({ processed: 2 }),
    });
    const s = useSim.getState();
    expect(s.trace.map((e) => e.step)).toEqual([1, 2]);
    expect(s.selected).toBeNull();
    expect(Object.keys(s.hops)).toEqual(["9"]);
    expect(s.links).toEqual({ l2: { link: "l2", state: "down", reason: "admin-down" } });
  });

  it("limita la línea de tiempo y el texto de consola", () => {
    const events = Array.from({ length: TRACE_LIMIT + 10 }, (_, i) =>
      ev({ t: "trace", ...trace(i) }),
    );
    useSim.getState().ingest({ events, clock: clock() });
    expect(useSim.getState().trace).toHaveLength(TRACE_LIMIT);
    expect(useSim.getState().trace[0]?.step).toBe(10);
    useSim.getState().echo("a", "x".repeat(TERMINAL_LIMIT + 5));
    expect(useSim.getState().terminals["a"]?.text).toHaveLength(TERMINAL_LIMIT);
    useSim.getState().clearTerminal("a");
    expect(useSim.getState().terminals["a"]?.text).toBe("");
    useSim.getState().clearTerminal("nadie");
  });

  it("filtros y generación", () => {
    const g = useSim.getState().generation;
    useSim.getState().toggleFilter("arp");
    expect(useSim.getState().filter).toEqual({
      arp: false,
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
    });
    useSim.getState().reset();
    expect(useSim.getState().generation).toBe(g + 1);
    expect(useSim.getState().filter.arp).toBe(true);
  });

  it("ritmo virtual para extrapolar la animación", () => {
    expect(virtualRate(clock({ mode: "realtime", speed: 2 }), 700)).toBe(2_000_000);
    expect(virtualRate(clock({ playing: false }), 700)).toBe(0);
    expect(virtualRate(clock({ hasInflight: false }), 700)).toBe(0);
    expect(virtualRate(clock({ hasInflight: true }), 700)).toBeCloseTo(1_000_000 / 700);
  });
});

describe("asociaciones inalámbricas", () => {
  it("se sustituyen con cada evento y con la sincronización", () => {
    const st = useSim.getState();
    const link = { link: "wifi:nb", station: "nb", ap: "ap", state: "negotiating" as const };
    st.ingest({ events: [ev({ t: "wireless", links: [link] })], clock: clock() });
    expect(useSim.getState().wireless).toEqual([link]);
    st.ingest({
      events: [
        ev({
          t: "sync",
          nowNs: 1,
          processed: 0,
          inflight: [],
          links: [],
          wireless: [{ ...link, state: "down", reason: "wifi-auth-failed" }],
        }),
      ],
      clock: clock(),
    });
    expect(useSim.getState().wireless[0]?.reason).toBe("wifi-auth-failed");
    st.reset();
    expect(useSim.getState().wireless).toEqual([]);
  });
});
