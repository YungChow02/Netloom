import type { ThemeName } from "@netloom/design-system";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { EXPORT_FORMATS, type ExportFormat, exportTopology } from "../lib/export.ts";
import { fileService } from "../lib/files.ts";
import { useDocument } from "../store/document.ts";
import { useEditor } from "../store/editor.ts";
import { currentResolvedTheme } from "../store/prefs.ts";
import { documentTitle } from "./documentActions.ts";
import { Modal } from "./Modal.tsx";

const SCALES = [1, 2, 3];

/** Exportar la topología como imagen (PNG o SVG) o documento (PDF). */
export function ExportDialog() {
  const open = useEditor((s) => s.overlay === "export");
  const setOverlay = useEditor((s) => s.setOverlay);
  const { t } = useTranslation();
  const close = () => setOverlay(null);
  return (
    <Modal open={open} title={t("export.title")} onClose={close} testId="export">
      {open && <ExportForm onDone={close} />}
    </Modal>
  );
}

function ExportForm({ onDone }: { onDone: () => void }) {
  const { t } = useTranslation();
  const [format, setFormat] = useState<ExportFormat>("png");
  const [theme, setTheme] = useState<ThemeName>(currentResolvedTheme);
  const [scale, setScale] = useState(2);
  const [transparent, setTransparent] = useState(false);
  const [ports, setPorts] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(false);
  const empty = useDocument((s) => Object.keys(s.doc.devices).length === 0);

  const run = async () => {
    setBusy(true);
    setError(false);
    try {
      const doc = useDocument.getState().doc;
      const r = await exportTopology(doc, format, { theme, scale, transparent, ports });
      const name = documentTitle();
      const saved = await fileService().saveExport(r.bytes, r.mime, r.extension, name);
      if (saved) onDone();
    } catch (e) {
      console.error(e);
      setError(true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <form
      className="nl-export"
      onSubmit={(e) => {
        e.preventDefault();
        void run();
      }}
    >
      <fieldset className="nl-export__group">
        <legend className="nl-field__label">{t("export.format")}</legend>
        {EXPORT_FORMATS.map((f) => (
          <label key={f} className="nl-export__choice">
            <input
              type="radio"
              name="export-format"
              value={f}
              checked={format === f}
              data-testid={`export-format-${f}`}
              data-autofocus={format === f ? true : undefined}
              onChange={() => setFormat(f)}
            />
            <span>
              <strong>{f.toUpperCase()}</strong>{" "}
              <span className="nl-inspector__muted">{t(`export.formats.${f}`)}</span>
            </span>
          </label>
        ))}
      </fieldset>
      <label className="nl-field">
        <span className="nl-field__label">{t("export.theme")}</span>
        <select
          className="nl-select"
          value={theme}
          onChange={(e) => setTheme(e.target.value as ThemeName)}
        >
          <option value="light">{t("topbar.themeLight")}</option>
          <option value="dark">{t("topbar.themeDark")}</option>
        </select>
      </label>
      {format !== "svg" && (
        <label className="nl-field">
          <span className="nl-field__label">{t("export.scale")}</span>
          <select
            className="nl-select"
            value={scale}
            onChange={(e) => setScale(Number(e.target.value))}
          >
            {SCALES.map((s) => (
              <option key={s} value={s}>
                {`${s}×`}
              </option>
            ))}
          </select>
        </label>
      )}
      <label className="nl-export__choice">
        <input type="checkbox" checked={ports} onChange={(e) => setPorts(e.target.checked)} />
        <span>{t("export.ports")}</span>
      </label>
      {format !== "pdf" && (
        <label className="nl-export__choice">
          <input
            type="checkbox"
            checked={transparent}
            onChange={(e) => setTransparent(e.target.checked)}
          />
          <span>{t("export.transparent")}</span>
        </label>
      )}
      {empty && <p className="nl-inspector__muted">{t("export.empty")}</p>}
      {error && (
        <p className="nl-export__error" role="alert">
          {t("export.error")}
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
          disabled={busy}
          data-testid="export-run"
        >
          {busy ? t("export.working") : t("export.run")}
        </button>
      </div>
    </form>
  );
}
