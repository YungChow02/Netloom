import type { Device } from "@netloom/schema-ts";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { connectPorts } from "../model/actions.ts";
import { usedPorts } from "../model/catalog.ts";
import { useDocument } from "../store/document.ts";
import { useEditor } from "../store/editor.ts";
import { Modal } from "./Modal.tsx";

/**
 * Conectar dos puertos sin ratón: se eligen los dos equipos y sus interfaces libres. El
 * cable se elige solo según el medio (cobre directo o cruzado, fibra o serie).
 */
export function ConnectDialog() {
  const open = useEditor((s) => s.overlay === "connect");
  const setOverlay = useEditor((s) => s.setOverlay);
  const { t } = useTranslation();
  const close = () => setOverlay(null);
  return (
    <Modal open={open} title={t("connect.title")} onClose={close} testId="connect">
      {open && <ConnectForm onDone={close} />}
    </Modal>
  );
}

function freePorts(d: Device | undefined, used: Set<string>, media?: string) {
  return (d?.ports ?? []).filter(
    // La radio no lleva cable: los clientes se asocian solos al punto de acceso.
    (p) => p.media !== "wireless" && !used.has(`${d?.id}|${p.id}`) && (!media || p.media === media),
  );
}

function ConnectForm({ onDone }: { onDone: () => void }) {
  const { t } = useTranslation();
  const doc = useDocument((s) => s.doc);
  const devices = Object.values(doc.devices).sort((x, y) => x.name.localeCompare(y.name));
  const used = usedPorts(Object.values(doc.links));
  const sel = useEditor.getState().selection;
  const [a, setA] = useState(sel[0] ?? devices[0]?.id ?? "");
  const [b, setB] = useState(sel[1] ?? devices.find((d) => d.id !== a)?.id ?? "");
  const portsA = freePorts(doc.devices[a], used);
  const [pa, setPa] = useState(portsA[0]?.id ?? "");
  const mediaA = doc.devices[a]?.ports.find((p) => p.id === pa)?.media;
  const portsB = freePorts(doc.devices[b], used, mediaA);
  const [pbChoice, setPb] = useState("");
  const pb = portsB.some((p) => p.id === pbChoice) ? pbChoice : (portsB[0]?.id ?? "");
  const [error, setError] = useState<string | null>(null);

  const pickA = (id: string) => {
    setA(id);
    setPa(freePorts(doc.devices[id], used)[0]?.id ?? "");
  };

  const submit = () => {
    const r = connectPorts(a, pa, b, pb);
    if (!r.ok) {
      setError(t(`connect.error.${r.reason}`));
      return;
    }
    useEditor.getState().selectLink(r.linkId);
    onDone();
  };

  const media = (m: string) => t(`connect.media.${m}` as "connect.media.copper");

  if (devices.length < 2) {
    return (
      <>
        <p>{t("connect.needTwo")}</p>
        <div className="nl-modal__actions">
          <button type="button" className="nl-button" onClick={onDone} data-autofocus>
            {t("file.cancel")}
          </button>
        </div>
      </>
    );
  }

  return (
    <form
      className="nl-export"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <div className="nl-connect__grid">
        <label className="nl-field">
          <span className="nl-field__label">{t("connect.deviceA")}</span>
          <select
            className="nl-select"
            value={a}
            data-autofocus
            data-testid="connect-a"
            onChange={(e) => pickA(e.target.value)}
          >
            {devices.map((d) => (
              <option key={d.id} value={d.id}>
                {d.name}
              </option>
            ))}
          </select>
        </label>
        <label className="nl-field">
          <span className="nl-field__label">{t("connect.portA")}</span>
          <select
            className="nl-select"
            value={pa}
            data-testid="connect-pa"
            onChange={(e) => setPa(e.target.value)}
          >
            {portsA.length === 0 && <option value="">{t("connect.noPorts")}</option>}
            {portsA.map((p) => (
              <option key={p.id} value={p.id}>
                {`${p.name} · ${media(p.media)}`}
              </option>
            ))}
          </select>
        </label>
        <label className="nl-field">
          <span className="nl-field__label">{t("connect.deviceB")}</span>
          <select
            className="nl-select"
            value={b}
            data-testid="connect-b"
            onChange={(e) => setB(e.target.value)}
          >
            {devices.map((d) => (
              <option key={d.id} value={d.id} disabled={d.id === a}>
                {d.name}
              </option>
            ))}
          </select>
        </label>
        <label className="nl-field">
          <span className="nl-field__label">{t("connect.portB")}</span>
          <select
            className="nl-select"
            value={pb}
            data-testid="connect-pb"
            onChange={(e) => setPb(e.target.value)}
          >
            {portsB.length === 0 && <option value="">{t("connect.noPorts")}</option>}
            {portsB.map((p) => (
              <option key={p.id} value={p.id}>
                {`${p.name} · ${media(p.media)}`}
              </option>
            ))}
          </select>
        </label>
      </div>
      <p className="nl-inspector__muted">{t("connect.hint")}</p>
      {error && (
        <p className="nl-export__error" role="alert">
          {error}
        </p>
      )}
      <div className="nl-modal__actions">
        <button type="button" className="nl-button" onClick={onDone}>
          {t("file.cancel")}
        </button>
        <button
          type="submit"
          className="nl-button"
          data-variant="primary"
          disabled={!pa || !pb || a === b}
          data-testid="connect-run"
        >
          {t("connect.run")}
        </button>
      </div>
    </form>
  );
}
