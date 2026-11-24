/**
 * Ciclo de vida del documento: nuevo, abrir, guardar, autoguardado y recuperación.
 */
import type { ProjectFile } from "@netloom/schema-ts";
import { EngineRequestError, engineClient } from "../engine/client.ts";
import { i18next } from "../i18n/index.ts";
import { reportError, useToasts } from "../lib/errors.ts";
import { baseName, fileService } from "../lib/files.ts";
import { newId, newProject } from "../model/catalog.ts";
import { useDialog } from "../store/dialog.ts";
import { APP_VERSION, isDirty, useDocument } from "../store/document.ts";
import { useEditor } from "../store/editor.ts";
import { useLab } from "../store/lab.ts";
import { usePrefs } from "../store/prefs.ts";

export const AUTOSAVE_INTERVAL_MS = 10_000;
export const AUTOSAVE_EVERY_CHANGES = 20;

// Claves dinámicas: se evita el tipado estricto de i18next en este módulo.
const t = (k: string, o?: Record<string, unknown>): string =>
  (i18next.t as unknown as (k: string, o?: Record<string, unknown>) => string)(k, o);

export function documentTitle(): string {
  const s = useDocument.getState();
  return baseName(s.filePath) || s.doc.meta.title || t("file.untitled");
}

function serialize(doc: ProjectFile): string {
  const out: ProjectFile = {
    ...doc,
    appVersion: APP_VERSION,
    meta: { ...doc.meta, updatedAt: new Date().toISOString() },
  };
  return `${JSON.stringify(out, null, 2)}\n`;
}

/** Si hay cambios sin guardar, pregunta antes de descartarlos. */
async function confirmDiscard(): Promise<boolean> {
  if (!isDirty(useDocument.getState())) return true;
  return useDialog.getState().ask({
    title: t("file.discardTitle"),
    body: t("file.discardBody", { name: documentTitle() }),
    confirm: t("file.discard"),
    cancel: t("file.cancel"),
    danger: true,
  });
}

function resetEditor(): void {
  useEditor.setState({ selection: [], selectedLink: null, consoleDevice: null, tool: "select" });
}

export async function newDocument(): Promise<void> {
  if (!(await confirmDiscard())) return;
  useDocument.getState().replace(newProject(usePrefs.getState().locale, "", APP_VERSION), null);
  resetEditor();
  await fileService().clearAutosave();
}

/**
 * Valida el texto con el motor (mismas reglas que Rust: formato, versión, migraciones,
 * referencias) y lo convierte en documento. Lanza un error legible si no es válido.
 */
export async function parseValidated(contents: string): Promise<ProjectFile> {
  const client = engineClient();
  if (client) {
    try {
      // El motor devuelve el documento migrado a la versión actual: así un archivo de la
      // Fase 1 llega a la interfaz con todos los campos de la v2.
      const r = await client.request({ t: "validate", json: contents });
      return JSON.parse(r.normalized) as ProjectFile;
    } catch (err) {
      if (err instanceof EngineRequestError) {
        const detail = err.failure.issues.length
          ? `${err.failure.message}: ${err.failure.issues.map((i) => `${i.code} (${i.subject})`).join(", ")}`
          : err.failure.message;
        throw new Error(t("file.invalid", { detail }));
      }
      throw err;
    }
  }
  return JSON.parse(contents) as ProjectFile;
}

export async function openDocument(): Promise<void> {
  if (!(await confirmDiscard())) return;
  try {
    const file = await fileService().open();
    if (!file) return;
    const doc = await parseValidated(file.contents);
    useDocument.getState().replace(doc, file.path);
    resetEditor();
    await fileService().clearAutosave();
  } catch (err) {
    reportError(err, "file:open", { toastTitle: t("file.openFailed") });
  }
}

/**
 * Empieza un proyecto nuevo a partir de una plantilla. Es una copia: no queda ligada a
 * ningún archivo y tiene su propio identificador.
 */
export async function openTemplate(json: string): Promise<boolean> {
  if (!(await confirmDiscard())) return false;
  try {
    const doc = await parseValidated(json);
    const now = new Date().toISOString();
    doc.meta = { ...doc.meta, id: newId("p"), createdAt: now, updatedAt: now };
    useDocument.getState().replace(doc, null);
    resetEditor();
    useLab.setState({ report: null, reportFor: null, editing: false });
    if (doc.lab) useEditor.getState().openBottom("lab");
    await fileService().clearAutosave();
    return true;
  } catch (err) {
    reportError(err, "file:template", { toastTitle: t("file.openFailed") });
    return false;
  }
}

export async function saveDocument(saveAs = false): Promise<boolean> {
  const s = useDocument.getState();
  try {
    const path = await fileService().save(
      serialize(s.doc),
      saveAs ? null : s.filePath,
      documentTitle(),
    );
    if (!path) return false;
    useDocument.getState().markSaved(path);
    await fileService().clearAutosave();
    useToasts.getState().push({
      id: `saved-${Date.now()}`,
      title: t("file.saved"),
      body: baseName(path) ?? path,
      kind: "success",
    });
    return true;
  } catch (err) {
    reportError(err, "file:save", { toastTitle: t("file.saveFailed") });
    return false;
  }
}

/** Ofrece recuperar el autoguardado al arrancar. */
export async function offerRecovery(): Promise<void> {
  const files = fileService();
  const auto = await files.readAutosave().catch(() => null);
  if (!auto) return;
  const when = auto.savedAt
    ? new Date(auto.savedAt).toLocaleString(usePrefs.getState().locale)
    : t("file.unknownTime");
  const ok = await useDialog.getState().ask({
    title: t("file.recoverTitle"),
    body: t("file.recoverBody", { when }),
    confirm: t("file.recover"),
    cancel: t("file.discardRecovery"),
  });
  if (!ok) {
    await files.clearAutosave();
    return;
  }
  try {
    const doc = await parseValidated(auto.contents);
    useDocument.getState().replace(doc, auto.source, { dirty: true });
    resetEditor();
  } catch (err) {
    reportError(err, "file:recover", { toastTitle: t("file.openFailed") });
    await files.clearAutosave();
  }
}

/** Autoguardado cada 10 s o cada 20 cambios, solo si hay cambios sin guardar. */
export function startAutosave(): () => void {
  let lastSavedRevision = useDocument.getState().revision;
  let changes = 0;
  let writing = false;
  const flush = async () => {
    const s = useDocument.getState();
    if (writing || !isDirty(s) || s.revision === lastSavedRevision) return;
    writing = true;
    const revision = s.revision;
    try {
      await fileService().writeAutosave(serialize(s.doc), s.filePath);
      lastSavedRevision = revision;
      changes = 0;
    } catch (err) {
      reportError(err, "file:autosave", { toast: false });
    } finally {
      writing = false;
    }
  };
  const timer = setInterval(() => void flush(), AUTOSAVE_INTERVAL_MS);
  const unsub = useDocument.subscribe((s, prev) => {
    if (s.revision !== prev.revision && ++changes >= AUTOSAVE_EVERY_CHANGES) void flush();
  });
  return () => {
    clearInterval(timer);
    unsub();
  };
}
