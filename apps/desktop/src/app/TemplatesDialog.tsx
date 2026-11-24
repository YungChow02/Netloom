import { FlagIcon, ImageIcon } from "@netloom/design-system";
import { useTranslation } from "react-i18next";
import { TEMPLATES } from "../model/templates.ts";
import { useEditor } from "../store/editor.ts";
import { openTemplate } from "./documentActions.ts";
import { Modal } from "./Modal.tsx";

/** Elegir una plantilla: laboratorios con objetivos o ejemplos ya resueltos. */
export function TemplatesDialog() {
  const { t } = useTranslation();
  const open = useEditor((s) => s.overlay === "templates");
  const setOverlay = useEditor((s) => s.setOverlay);
  const close = () => setOverlay(null);
  return (
    <Modal open={open} title={t("templates.title")} onClose={close} wide testId="templates">
      {(["lab", "example"] as const).map((kind) => (
        <section key={kind} className="nl-templates__group" aria-label={t(`templates.${kind}s`)}>
          <h3 className="nl-inspector__h">{t(`templates.${kind}s`)}</h3>
          <ul className="nl-templates">
            {TEMPLATES.filter((x) => x.kind === kind).map((x) => (
              <li key={x.id}>
                <button
                  type="button"
                  className="nl-templates__item"
                  data-testid={`template-${x.id}`}
                  onClick={async () => {
                    close();
                    await openTemplate(x.json);
                  }}
                >
                  <span className="nl-templates__icon">
                    {kind === "lab" ? <FlagIcon size={18} /> : <ImageIcon size={18} />}
                  </span>
                  <span>
                    <strong>
                      {t(`templates.items.${x.id}.title` as "templates.items.lab-lan.title")}
                    </strong>
                    <span className="nl-templates__desc">
                      {t(`templates.items.${x.id}.desc` as "templates.items.lab-lan.desc")}
                    </span>
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      ))}
      <div className="nl-modal__actions">
        <button type="button" className="nl-button" onClick={close}>
          {t("file.cancel")}
        </button>
      </div>
    </Modal>
  );
}
