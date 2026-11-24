/**
 * Tutorial interactivo: una tarjeta flotante (no modal) que guía la primera red. Cada paso
 * comprueba el estado real del proyecto y avanza solo cuando se cumple, así el alumno
 * aprende haciendo. Se puede seguir entero con teclado (cada paso dice cómo).
 */

import { CheckIcon, CloseIcon } from "@netloom/design-system";
import type { ProjectFile } from "@netloom/schema-ts";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { useDocument } from "../store/document.ts";
import { useEditor } from "../store/editor.ts";
import { type SimState, useSim } from "../store/sim.ts";
import { finishTutorial, startTutorial, tutorialSeen, useTutorial } from "./tutorial.ts";

interface World {
  doc: ProjectFile;
  terminals: SimState["terminals"];
  mode: string;
}

const pcs = (doc: ProjectFile) => Object.values(doc.devices).filter((d) => d.kind === "pc");
const switches = (doc: ProjectFile) =>
  new Set(
    Object.values(doc.devices)
      .filter((d) => d.kind === "switch-l2" || d.kind === "switch-l3")
      .map((d) => d.id),
  );

/** ¿Este PC tiene un cable hasta algún switch? */
function linkedToSwitch(doc: ProjectFile, pc: string): boolean {
  const sw = switches(doc);
  return Object.values(doc.links).some(
    (l) => (l.a.device === pc && sw.has(l.b.device)) || (l.b.device === pc && sw.has(l.a.device)),
  );
}

function hasIp(d: ProjectFile["devices"][string]): boolean {
  return Object.values(d.config.interfaces).some((i) => i?.ipv4?.mode === "static");
}

/** Pasos: id (clave de traducción) y condición de "hecho" (null = solo con el botón). */
export const STEPS: { id: string; done: ((w: World) => boolean) | null }[] = [
  { id: "welcome", done: null },
  { id: "pc", done: (w) => pcs(w.doc).length >= 1 },
  { id: "switch", done: (w) => switches(w.doc).size >= 1 },
  { id: "pc2", done: (w) => pcs(w.doc).length >= 2 },
  {
    id: "cable",
    done: (w) => pcs(w.doc).filter((p) => linkedToSwitch(w.doc, p.id)).length >= 2,
  },
  { id: "ip", done: (w) => pcs(w.doc).filter(hasIp).length >= 2 },
  {
    id: "ping",
    done: (w) =>
      Object.values(w.terminals).some((t) => /Respuesta de|Reply from/.test(t.text ?? "")),
  },
  { id: "simulation", done: (w) => w.mode === "simulation" },
  { id: "finish", done: null },
];

/** Espera tras cumplir un paso antes de pasar al siguiente (para que se vea el ✓). */
const ADVANCE_MS = 1100;

export function Tutorial() {
  const { t } = useTranslation();
  const tr = t as unknown as (k: string) => string;
  const step = useTutorial((s) => s.step);
  const setStep = useTutorial((s) => s.setStep);
  const doc = useDocument((s) => s.doc);
  const terminals = useSim((s) => s.terminals);
  const mode = useSim((s) => s.clock.mode);
  const heading = useRef<HTMLHeadingElement>(null);

  // Primer arranque con el proyecto vacío: se ofrece el tutorial.
  useEffect(() => {
    if (!tutorialSeen() && Object.keys(useDocument.getState().doc.devices).length === 0) {
      startTutorial();
    }
  }, []);

  const cur = step === null ? null : STEPS[step];
  const done = !!cur?.done?.({ doc, terminals, mode });

  useEffect(() => {
    if (step === null || !done) return;
    const id = setTimeout(() => setStep(Math.min(step + 1, STEPS.length - 1)), ADVANCE_MS);
    return () => clearTimeout(id);
  }, [step, done, setStep]);

  // Al abrirse, el foco va al título para que se lea el primer paso.
  const opened = step !== null;
  useEffect(() => {
    if (opened) heading.current?.focus({ preventScroll: true });
  }, [opened]);

  if (step === null || !cur) return null;
  const last = step === STEPS.length - 1;
  const key = (k: string) => tr(`tutorial.steps.${cur.id}.${k}`);

  return (
    <section
      className="nl-tutorial"
      aria-labelledby="nl-tutorial-title"
      data-testid="tutorial"
      data-step={cur.id}
    >
      <header className="nl-tutorial__head">
        <span className="nl-tutorial__count">
          {t("tutorial.progress", { n: step + 1, total: STEPS.length })}
        </span>
        <button
          type="button"
          className="nl-button"
          data-size="icon"
          aria-label={t("tutorial.close")}
          title={t("tutorial.close")}
          onClick={finishTutorial}
          data-testid="tutorial-close"
        >
          <CloseIcon size={16} />
        </button>
      </header>
      <div aria-live="polite">
        <h2 className="nl-tutorial__title" id="nl-tutorial-title" ref={heading} tabIndex={-1}>
          {done && <CheckIcon size={16} className="nl-tutorial__check" aria-hidden="true" />}
          {key("title")}
        </h2>
        <p className="nl-tutorial__body">{key("body")}</p>
        {done && <p className="nl-tutorial__done">{t("tutorial.wellDone")}</p>}
      </div>
      {cur.done && <p className="nl-tutorial__keys">{key("keys")}</p>}
      <div className="nl-tutorial__progress" aria-hidden="true">
        <span style={{ width: `${((step + 1) / STEPS.length) * 100}%` }} />
      </div>
      <div className="nl-tutorial__actions">
        {step > 0 && !last && (
          <button type="button" className="nl-button" onClick={() => setStep(step - 1)}>
            {t("tutorial.back")}
          </button>
        )}
        {step === 0 && (
          <button type="button" className="nl-button" onClick={finishTutorial}>
            {t("tutorial.notNow")}
          </button>
        )}
        {last ? (
          <>
            <button
              type="button"
              className="nl-button"
              onClick={() => {
                finishTutorial();
                useEditor.getState().setOverlay("templates");
              }}
            >
              {t("tutorial.labs")}
            </button>
            <button
              type="button"
              className="nl-button"
              data-variant="primary"
              onClick={finishTutorial}
              data-testid="tutorial-finish"
            >
              {t("tutorial.finish")}
            </button>
          </>
        ) : (
          <button
            type="button"
            className="nl-button"
            data-variant={cur.done ? undefined : "primary"}
            onClick={() => setStep(step + 1)}
            data-testid="tutorial-next"
          >
            {step === 0 ? t("tutorial.begin") : cur.done ? t("tutorial.skip") : t("tutorial.next")}
          </button>
        )}
      </div>
    </section>
  );
}
