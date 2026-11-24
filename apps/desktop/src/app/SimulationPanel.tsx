/**
 * Modo simulación: controles de reproducción, filtro por protocolo, lista de eventos
 * (virtualizada) e inspector por capas OSI del evento seleccionado.
 */
import {
  PauseIcon,
  PlayIcon,
  protocolColors,
  StepBackIcon,
  StepForwardIcon,
  themes,
} from "@netloom/design-system";
import { useLayoutEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { engineClient } from "../engine/client.ts";
import type { EnginePost } from "../engine/protocol.ts";
import { SPEEDS } from "../engine/runner.ts";
import { PROTOCOLS, type TraceEntry } from "../engine/types.ts";
import { useDocument } from "../store/document.ts";
import { useResolvedTheme } from "../store/prefs.ts";
import { useSim } from "../store/sim.ts";

const ROW = 28;

export function control(p: EnginePost): void {
  engineClient()?.post(p);
}

export function formatTime(ns: number): string {
  return `${(ns / 1e6).toFixed(3)} ms`;
}

/** Texto traducido de una decisión del motor. */
export function useDecisionText() {
  const { t } = useTranslation();
  return (e: TraceEntry) =>
    t(`decision.${e.decision.code}` as "decision.sw-filter", {
      ...Object.fromEntries(e.decision.args.map((a, i) => [String(i), a])),
      defaultValue: e.decision.code,
    });
}

function EventList({ entries, names }: { entries: TraceEntry[]; names: Record<string, string> }) {
  const { t } = useTranslation();
  const selected = useSim((s) => s.selected);
  const select = useSim((s) => s.select);
  const decision = useDecisionText();
  const theme = useResolvedTheme();
  const ref = useRef<HTMLDivElement>(null);
  const [scroll, setScroll] = useState({ top: 0, height: 200 });
  const stick = useRef(true);

  // Si el usuario está al final, sigue los eventos nuevos.
  // biome-ignore lint/correctness/useExhaustiveDependencies: depende solo del número de eventos.
  useLayoutEffect(() => {
    const el = ref.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [entries.length]);

  const first = Math.max(0, Math.floor(scroll.top / ROW) - 5);
  const last = Math.min(entries.length, Math.ceil((scroll.top + scroll.height) / ROW) + 5);
  const visible = entries.slice(first, last);

  // Sin eventos no hay opciones: un listbox vacío con un párrafo dentro no es válido.
  if (entries.length === 0) {
    return (
      <div className="nl-events" data-testid="event-list">
        <p className="nl-events__empty">{t("sim.noEvents")}</p>
      </div>
    );
  }

  return (
    <div
      ref={ref}
      className="nl-events"
      role="listbox"
      aria-label={t("sim.events")}
      tabIndex={0}
      data-testid="event-list"
      onScroll={(e) => {
        const el = e.currentTarget;
        stick.current = el.scrollTop + el.clientHeight >= el.scrollHeight - ROW;
        setScroll({ top: el.scrollTop, height: el.clientHeight });
      }}
      onKeyDown={(e) => {
        if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
        e.preventDefault();
        const idx = selected ? entries.indexOf(selected) : -1;
        const next =
          entries[
            Math.max(0, Math.min(entries.length - 1, idx + (e.key === "ArrowDown" ? 1 : -1)))
          ];
        if (next) select(next);
      }}
    >
      {entries.length === 0 ? (
        <p className="nl-events__empty">{t("sim.noEvents")}</p>
      ) : (
        <div style={{ height: entries.length * ROW, position: "relative" }}>
          {visible.map((e, i) => {
            const idx = first + i;
            return (
              <div
                key={`${e.step}-${idx}`}
                role="option"
                aria-selected={selected === e}
                tabIndex={-1}
                className="nl-events__row"
                data-direction={e.direction}
                style={{ top: idx * ROW }}
                onClick={() => select(e)}
                onKeyDown={(ev) => {
                  if (ev.key === "Enter") select(e);
                }}
              >
                <span className="nl-events__time">{formatTime(e.timeNs)}</span>
                <span className="nl-events__dev">{names[e.device] ?? e.device}</span>
                <span
                  className="nl-proto"
                  data-proto={e.protocol}
                  style={{
                    background: protocolColors[theme][e.protocol],
                    color: themes[theme].surface,
                  }}
                >
                  {e.protocol.toUpperCase()}
                </span>
                <span className="nl-events__text">{decision(e)}</span>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

function PacketInspector({ names }: { names: Record<string, string> }) {
  const { t } = useTranslation();
  const e = useSim((s) => s.selected);
  const decision = useDecisionText();
  if (!e) return <p className="nl-osi__empty">{t("sim.pickEvent")}</p>;
  return (
    <div className="nl-osi" data-testid="osi-inspector">
      <p className="nl-osi__summary">
        <strong>{names[e.device] ?? e.device}</strong>
        {e.port ? ` · ${e.port}` : ""} · {t(`sim.direction.${e.direction}`)} ·{" "}
        {formatTime(e.timeNs)}
      </p>
      <p className="nl-osi__decision">{decision(e)}</p>
      {[...e.layers].reverse().map((l) => (
        <details key={`${l.osi}-${l.name}`} className="nl-osi__layer" open>
          <summary>
            <span className="nl-osi__badge">L{l.osi}</span> {l.name}
          </summary>
          <dl>
            {l.fields.map(([k, v]) => (
              <div key={k} className="nl-osi__field">
                <dt>{t(`field.${k}` as "field.ttl", { defaultValue: k })}</dt>
                <dd>{v}</dd>
              </div>
            ))}
          </dl>
        </details>
      ))}
    </div>
  );
}

export function SimulationPanel() {
  const { t } = useTranslation();
  const clock = useSim((s) => s.clock);
  const trace = useSim((s) => s.trace);
  const filter = useSim((s) => s.filter);
  const toggle = useSim((s) => s.toggleFilter);
  const devices = useDocument((s) => s.doc.devices);
  const theme = useResolvedTheme();
  const names = useMemo(
    () => Object.fromEntries(Object.values(devices).map((d) => [d.id, d.name])),
    [devices],
  );
  const entries = useMemo(() => trace.filter((e) => filter[e.protocol]), [trace, filter]);
  const sim = clock.mode === "simulation";
  const canBack = sim && clock.recordingStart !== null && clock.processed > clock.recordingStart;

  return (
    <div className="nl-sim">
      <div className="nl-sim__bar">
        <div className="nl-sim__controls" role="toolbar" aria-label={t("sim.controls")}>
          <button
            type="button"
            className="nl-button"
            data-size="icon"
            disabled={!canBack}
            title={t("sim.back")}
            aria-label={t("sim.back")}
            onClick={() => control({ t: "step-back" })}
          >
            <StepBackIcon size={16} />
          </button>
          {clock.playing && sim ? (
            <button
              type="button"
              className="nl-button"
              data-variant="primary"
              data-size="icon"
              title={t("sim.pause")}
              aria-label={t("sim.pause")}
              onClick={() => control({ t: "pause" })}
              data-testid="sim-pause"
            >
              <PauseIcon size={16} />
            </button>
          ) : (
            <button
              type="button"
              className="nl-button"
              data-variant="primary"
              data-size="icon"
              disabled={!sim}
              title={t("sim.play")}
              aria-label={t("sim.play")}
              onClick={() => control({ t: "play" })}
              data-testid="sim-play"
            >
              <PlayIcon size={16} />
            </button>
          )}
          <button
            type="button"
            className="nl-button"
            data-size="icon"
            disabled={!sim}
            title={t("sim.forward")}
            aria-label={t("sim.forward")}
            onClick={() => control({ t: "step-forward" })}
            data-testid="sim-forward"
          >
            <StepForwardIcon size={16} />
          </button>
          <label className="nl-sim__speed">
            <span>{t("sim.speed")}</span>
            <select
              className="nl-select"
              value={clock.speed}
              onChange={(e) => control({ t: "set-speed", speed: Number(e.target.value) })}
            >
              {SPEEDS.map((s) => (
                <option key={s} value={s}>
                  {s}×
                </option>
              ))}
            </select>
          </label>
        </div>
        <fieldset className="nl-sim__filters">
          <legend className="nl-sr-only">{t("sim.filter")}</legend>
          {PROTOCOLS.map((p) => (
            <button
              key={p}
              type="button"
              className="nl-chip"
              aria-pressed={filter[p]}
              data-proto={p}
              style={
                filter[p]
                  ? { background: protocolColors[theme][p], color: themes[theme].surface }
                  : undefined
              }
              onClick={() => toggle(p)}
            >
              {p.toUpperCase()}
            </button>
          ))}
        </fieldset>
        <span className="nl-sim__status" data-testid="sim-status">
          {sim
            ? t("sim.position", { step: clock.processed, time: formatTime(clock.nowNs) })
            : t("sim.realtimeHint")}
        </span>
      </div>
      <div className="nl-sim__body">
        <EventList entries={entries} names={names} />
        <PacketInspector names={names} />
      </div>
    </div>
  );
}
