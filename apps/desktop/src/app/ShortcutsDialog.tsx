import { useTranslation } from "react-i18next";
import { useEditor } from "../store/editor.ts";
import { Modal } from "./Modal.tsx";

/** [teclas, clave de la descripción en `shortcuts.items`]. */
const SECTIONS: { id: string; items: [string, string][] }[] = [
  {
    id: "general",
    items: [
      ["Ctrl+K", "palette"],
      ["Ctrl+N", "new"],
      ["Ctrl+O", "open"],
      ["Ctrl+S", "save"],
      ["Ctrl+E", "export"],
      ["Ctrl+Z", "undo"],
      ["Ctrl+Y", "redo"],
      ["F1", "help"],
    ],
  },
  {
    id: "canvas",
    items: [
      [". / ,", "cycle"],
      ["↑ ↓ ← →", "move"],
      ["{shift} + ↑ ↓ ← →", "moveFar"],
      ["{enter}", "console"],
      ["L", "connect"],
      ["{del}", "delete"],
      ["Ctrl+A", "selectAll"],
      ["Esc", "deselect"],
      ["V / C", "tools"],
      ["+ / − / 0", "zoom"],
      ["{space}", "pan"],
      ["?", "shortcuts"],
    ],
  },
  {
    id: "console",
    items: [
      ["Tab", "complete"],
      ["?", "inlineHelp"],
      ["↑ ↓", "history"],
      ["Ctrl+C", "interrupt"],
    ],
  },
];

/** Lista de atajos de teclado («?» con el lienzo enfocado o F1). */
export function ShortcutsDialog() {
  const open = useEditor((s) => s.overlay === "shortcuts");
  const setOverlay = useEditor((s) => s.setOverlay);
  const { t } = useTranslation();
  const tr = t as unknown as (k: string) => string;
  const close = () => setOverlay(null);
  return (
    <Modal open={open} title={t("shortcuts.title")} onClose={close} wide testId="shortcuts">
      <div className="nl-shortcuts">
        {SECTIONS.map((s) => (
          <section key={s.id} aria-labelledby={`sc-${s.id}`}>
            <h3 className="nl-inspector__h" id={`sc-${s.id}`}>
              {tr(`shortcuts.section.${s.id}`)}
            </h3>
            <dl className="nl-shortcuts__list">
              {s.items.map(([keys, id]) => (
                <div key={id} className="nl-shortcuts__row">
                  <dt>
                    <kbd className="nl-kbd">
                      {keys.replace(/\{(\w+)\}/g, (_, k: string) => tr(`shortcuts.key.${k}`))}
                    </kbd>
                  </dt>
                  <dd>{tr(`shortcuts.items.${id}`)}</dd>
                </div>
              ))}
            </dl>
          </section>
        ))}
      </div>
      <div className="nl-modal__actions">
        <button type="button" className="nl-button" onClick={close} data-autofocus>
          {t("shortcuts.close")}
        </button>
      </div>
    </Modal>
  );
}
