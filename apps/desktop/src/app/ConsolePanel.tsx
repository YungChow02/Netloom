/**
 * Consola de un dispositivo: CLI en routers y switches, símbolo del sistema en los PC.
 * Historial con ↑/↓, autocompletado con Tab, ayuda inmediata con «?», Ctrl+C para
 * interrumpir y «cls»/«clear» para limpiar.
 */
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { engineClient } from "../engine/client.ts";
import { useDocument } from "../store/document.ts";
import { useEditor } from "../store/editor.ts";
import { useSim } from "../store/sim.ts";

const HISTORY_LIMIT = 100;
const histories = new Map<string, string[]>();
/** Sesión ya abierta por dispositivo, con la generación de la simulación en que se abrió. */
const openedIn = new Map<string, number>();

function post(
  device: string,
  cmd: "terminal-input" | "terminal-interrupt" | "terminal-open",
  line = "",
) {
  const c = engineClient();
  if (!c) return;
  if (cmd === "terminal-input") c.post({ t: "cmd", cmd: { t: cmd, device, line } });
  else c.post({ t: "cmd", cmd: { t: cmd, device } });
}

function Terminal({ deviceId }: { deviceId: string }) {
  const { t } = useTranslation();
  const term = useSim((s) => s.terminals[deviceId]);
  const echo = useSim((s) => s.echo);
  const clear = useSim((s) => s.clearTerminal);
  const [line, setLine] = useState("");
  const [hint, setHint] = useState<string[]>([]);
  const historyPos = useRef(-1);
  const outRef = useRef<HTMLPreElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    // Primera vez (o tras cargar otro documento, que vacía las consolas): saludo y prompt.
    const generation = useSim.getState().generation;
    if (openedIn.get(deviceId) !== generation) {
      openedIn.set(deviceId, generation);
      post(deviceId, "terminal-open");
    }
    inputRef.current?.focus();
  }, [deviceId]);

  const text = term?.text ?? "";
  // biome-ignore lint/correctness/useExhaustiveDependencies: desplazar al final cada vez que llega texto.
  useLayoutEffect(() => {
    const el = outRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [text, hint]);

  const prompt = term?.prompt ?? "";
  const busy = term?.busy ?? false;

  const submit = () => {
    const h = histories.get(deviceId) ?? [];
    if (line.trim() && h.at(-1) !== line) {
      h.push(line);
      if (h.length > HISTORY_LIMIT) h.shift();
      histories.set(deviceId, h);
    }
    historyPos.current = -1;
    setHint([]);
    const cmd = line.trim().toLowerCase();
    if (cmd === "cls" || cmd === "clear") {
      clear(deviceId);
      setLine("");
      return;
    }
    echo(deviceId, `${prompt}${line}\n`);
    post(deviceId, "terminal-input", line);
    setLine("");
  };

  const onKeyDown = async (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "c" && e.ctrlKey) {
      e.preventDefault();
      if (busy) post(deviceId, "terminal-interrupt");
      else {
        echo(deviceId, `${prompt}${line}^C\n`);
        setLine("");
      }
      return;
    }
    if (busy) return;
    if (e.key === "Enter") {
      e.preventDefault();
      submit();
    } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      const h = histories.get(deviceId) ?? [];
      if (h.length === 0) return;
      let pos = historyPos.current;
      if (e.key === "ArrowUp") pos = pos === -1 ? h.length - 1 : Math.max(0, pos - 1);
      else pos = pos === -1 ? -1 : pos + 1 >= h.length ? -1 : pos + 1;
      historyPos.current = pos;
      setLine(pos === -1 ? "" : (h[pos] ?? ""));
    } else if (e.key === "Tab") {
      e.preventDefault();
      const c = engineClient();
      if (!c) return;
      const r = await c.request({ t: "complete", device: deviceId, line }).catch(() => null);
      if (!r) return;
      setLine(r.completion.line);
      setHint(r.completion.options);
    } else if (e.key === "?") {
      // Como en los equipos de red: la ayuda sale al instante y la línea se conserva.
      e.preventDefault();
      echo(deviceId, `${prompt}${line}?\n`);
      post(deviceId, "terminal-input", `${line}?`);
    }
  };

  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: el clic solo devuelve el foco a la línea de órdenes, que ya es accesible por teclado.
    // biome-ignore lint/a11y/noStaticElementInteractions: ver arriba.
    <div className="nl-terminal" onClick={() => inputRef.current?.focus()}>
      <pre
        ref={outRef}
        className="nl-terminal__out"
        data-testid="terminal-output"
        aria-live="polite"
      >
        {text}
        {hint.length ? `${hint.join("   ")}\n` : ""}
      </pre>
      <div className="nl-terminal__line">
        <span className="nl-terminal__prompt">{busy ? "" : prompt}</span>
        <input
          ref={inputRef}
          className="nl-terminal__input"
          value={line}
          disabled={false}
          readOnly={busy}
          aria-label={t("console.input")}
          data-testid="terminal-input"
          spellCheck={false}
          autoComplete="off"
          autoCapitalize="off"
          onChange={(e) => {
            setLine(e.target.value);
            historyPos.current = -1;
          }}
          onKeyDown={(e) => void onKeyDown(e)}
        />
        {busy ? <span className="nl-terminal__busy">{t("console.busy")}</span> : null}
      </div>
    </div>
  );
}

export function ConsolePanel() {
  const { t } = useTranslation();
  const consoleDevice = useEditor((s) => s.consoleDevice);
  const selection = useEditor((s) => s.selection);
  const openConsole = useEditor((s) => s.openConsole);
  const devices = useDocument((s) => s.doc.devices);
  const target = consoleDevice ?? (selection.length === 1 ? selection[0] : null) ?? null;
  const device = target ? devices[target] : undefined;
  const list = Object.values(devices).sort((a, b) => a.name.localeCompare(b.name));

  return (
    <div className="nl-console">
      <div className="nl-console__bar">
        <label className="nl-console__pick">
          <span>{t("console.device")}</span>
          <select
            className="nl-select"
            value={device?.id ?? ""}
            onChange={(e) => e.target.value && openConsole(e.target.value)}
            data-testid="console-device"
          >
            <option value="">{t("console.choose")}</option>
            {list.map((d) => (
              <option key={d.id} value={d.id}>
                {d.name}
              </option>
            ))}
          </select>
        </label>
        <span className="nl-console__hint">{t("console.hint")}</span>
      </div>
      {device ? (
        <Terminal key={device.id} deviceId={device.id} />
      ) : (
        <p className="nl-console__empty">{t("console.empty")}</p>
      )}
    </div>
  );
}
