import { AlertIcon, CloseIcon, motion as tokens } from "@netloom/design-system";
import { AnimatePresence, motion } from "motion/react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { TOAST_TIMEOUT_MS, type Toast, useToasts } from "../lib/errors.ts";

function ToastItem({ toast }: { toast: Toast }) {
  const { t } = useTranslation();
  const dismiss = useToasts((s) => s.dismiss);

  useEffect(() => {
    const timer = setTimeout(() => dismiss(toast.id), TOAST_TIMEOUT_MS);
    return () => clearTimeout(timer);
  }, [dismiss, toast.id]);

  return (
    <motion.li
      layout
      className="nl-toast nl-glass"
      initial={{ opacity: 0, y: 12, scale: 0.98 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, scale: 0.98, transition: { duration: tokens.duration.fast / 1000 } }}
      transition={tokens.spring.snappy}
    >
      <span className="nl-toast__icon">
        <AlertIcon size={18} />
      </span>
      <div className="nl-toast__text">
        <strong>{toast.title}</strong>
        <span>{toast.body}</span>
        <code className="nl-toast__id">{toast.id}</code>
      </div>
      <button
        type="button"
        className="nl-button"
        data-variant="ghost"
        data-size="icon"
        aria-label={t("errors.dismiss")}
        onClick={() => dismiss(toast.id)}
      >
        <CloseIcon size={16} />
      </button>
    </motion.li>
  );
}

export function Toasts() {
  const toasts = useToasts((s) => s.toasts);
  return (
    <ol className="nl-toasts" aria-live="polite" aria-relevant="additions">
      <AnimatePresence initial={false}>
        {toasts.map((t) => (
          <ToastItem key={t.id} toast={t} />
        ))}
      </AnimatePresence>
    </ol>
  );
}
