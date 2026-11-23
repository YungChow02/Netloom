import { motion as tokens } from "@netloom/design-system";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef } from "react";
import { useDialog } from "../store/dialog.ts";

/** Diálogo modal de confirmación. Esc o pulsar fuera cancelan; el foco queda atrapado. */
export function ConfirmDialog() {
  const current = useDialog((s) => s.current);
  const answer = useDialog((s) => s.answer);
  const confirmRef = useRef<HTMLButtonElement>(null);
  const cardRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!current) return;
    const previous = document.activeElement as HTMLElement | null;
    confirmRef.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        answer(false);
      } else if (e.key === "Tab") {
        const items = cardRef.current?.querySelectorAll<HTMLElement>("button");
        if (!items?.length) return;
        const first = items[0];
        const last = items[items.length - 1];
        if (e.shiftKey && document.activeElement === first) {
          e.preventDefault();
          last?.focus();
        } else if (!e.shiftKey && document.activeElement === last) {
          e.preventDefault();
          first?.focus();
        }
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      previous?.focus?.();
    };
  }, [current, answer]);

  return (
    <AnimatePresence>
      {current ? (
        <motion.div
          className="nl-modal"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: tokens.duration.fast / 1000 }}
          onPointerDown={(e) => {
            if (e.target === e.currentTarget) answer(false);
          }}
        >
          <motion.div
            ref={cardRef}
            className="nl-modal__card nl-glass"
            role="alertdialog"
            aria-modal="true"
            aria-labelledby="nl-modal-title"
            aria-describedby="nl-modal-body"
            initial={{ opacity: 0, y: 8, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, scale: 0.98 }}
            transition={tokens.spring.snappy}
          >
            <h2 id="nl-modal-title" className="nl-modal__title">
              {current.title}
            </h2>
            <p id="nl-modal-body" className="nl-modal__body">
              {current.body}
            </p>
            <div className="nl-modal__actions">
              <button type="button" className="nl-button" onClick={() => answer(false)}>
                {current.cancel}
              </button>
              <button
                ref={confirmRef}
                type="button"
                className="nl-button"
                data-variant={current.danger ? "danger" : "primary"}
                onClick={() => answer(true)}
                data-testid="dialog-confirm"
              >
                {current.confirm}
              </button>
            </div>
          </motion.div>
        </motion.div>
      ) : null}
    </AnimatePresence>
  );
}
