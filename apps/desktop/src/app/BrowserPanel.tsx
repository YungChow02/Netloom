/**
 * Navegador web de un equipo final. Resuelve el nombre por DNS, abre una conexión TCP al
 * puerto 80 y muestra la página. El contenido es texto plano (la primera línea hace de
 * título): nunca se interpreta HTML, así que una página no puede ejecutar nada.
 */
import { ArrowRightIcon, GlobeIcon } from "@netloom/design-system";
import { type FormEvent, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { engineClient } from "../engine/client.ts";
import { useDocument } from "../store/document.ts";
import { useEditor } from "../store/editor.ts";
import { useSim } from "../store/sim.ts";

const HOSTS = new Set(["pc", "laptop", "server"]);

export function BrowserPanel() {
  const { t } = useTranslation();
  const devices = useDocument((s) => s.doc.devices);
  const selection = useEditor((s) => s.selection);
  const hosts = Object.values(devices)
    .filter((d) => HOSTS.has(d.kind))
    .sort((a, b) => a.name.localeCompare(b.name));
  const selected = selection.length === 1 ? devices[selection[0] ?? ""] : undefined;
  const [deviceId, setDeviceId] = useState<string>("");
  const effective =
    devices[deviceId] && HOSTS.has(devices[deviceId]?.kind ?? "")
      ? deviceId
      : selected && HOSTS.has(selected.kind)
        ? selected.id
        : "";
  const page = useSim((s) => (effective ? s.browser[effective] : undefined));
  const browse = useSim((s) => s.browse);
  const [url, setUrl] = useState("http://");

  useEffect(() => {
    if (page?.url) setUrl(page.url);
  }, [page?.url]);

  const go = (e: FormEvent) => {
    e.preventDefault();
    const target = url.trim();
    if (!effective || !target) return;
    browse(effective, target);
    engineClient()?.post({ t: "cmd", cmd: { t: "browse", device: effective, url: target } });
  };

  const [title, ...rest] = (page?.body ?? "").split("\n");

  return (
    <div className="nl-browser">
      <form className="nl-browser__bar" onSubmit={go}>
        <select
          className="nl-select"
          value={effective}
          aria-label={t("browser.device")}
          data-testid="browser-device"
          onChange={(e) => setDeviceId(e.target.value)}
        >
          <option value="">{t("browser.choose")}</option>
          {hosts.map((d) => (
            <option key={d.id} value={d.id}>
              {d.name}
            </option>
          ))}
        </select>
        <label className="nl-browser__url">
          <GlobeIcon size={15} />
          <input
            className="nl-input"
            data-mono
            value={url}
            aria-label={t("browser.address")}
            data-testid="browser-url"
            spellCheck={false}
            onChange={(e) => setUrl(e.target.value)}
          />
        </label>
        <button
          type="submit"
          className="nl-button"
          data-variant="primary"
          disabled={!effective}
          data-testid="browser-go"
        >
          <ArrowRightIcon size={15} />
          {t("browser.go")}
        </button>
      </form>
      <div className="nl-browser__page" data-testid="browser-page" aria-live="polite">
        {!effective ? (
          <p className="nl-browser__hint">{t("browser.pickHost")}</p>
        ) : !page ? (
          <p className="nl-browser__hint">{t("browser.idle")}</p>
        ) : page.loading ? (
          <p className="nl-browser__hint">{t("browser.loading", { url: page.url })}</p>
        ) : page.error ? (
          <div className="nl-browser__error" role="alert">
            <strong>{t("browser.cannotOpen")}</strong>
            <p>{t(`browser.error.${page.error}`)}</p>
          </div>
        ) : (
          <article>
            {page.status && page.status !== 200 ? (
              <p className="nl-browser__status">HTTP {page.status}</p>
            ) : null}
            <h3 className="nl-browser__title">{title}</h3>
            <p className="nl-browser__body">{rest.join("\n")}</p>
          </article>
        )}
      </div>
    </div>
  );
}
