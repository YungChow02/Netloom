/**
 * Atajos globales. Los de archivo funcionan siempre; deshacer/rehacer se ceden a los
 * campos de texto (que tienen su propio deshacer).
 */
import { useDocument } from "../store/document.ts";
import { useEditor } from "../store/editor.ts";
import { newDocument, openDocument, saveDocument } from "./documentActions.ts";

function isTextField(el: EventTarget | null): boolean {
  if (!(el instanceof HTMLElement)) return false;
  return (
    el.isContentEditable ||
    el.tagName === "INPUT" ||
    el.tagName === "TEXTAREA" ||
    el.tagName === "SELECT"
  );
}

export function handleShortcut(e: KeyboardEvent): boolean {
  if (e.key === "F1" && !e.ctrlKey && !e.altKey) {
    useEditor.getState().setOverlay("shortcuts");
    return true;
  }
  if (!(e.ctrlKey || e.metaKey) || e.altKey) return false;
  const k = e.key.toLowerCase();
  if (k === "s") {
    void saveDocument(e.shiftKey);
    return true;
  }
  if (k === "o") {
    void openDocument();
    return true;
  }
  if (k === "n") {
    void newDocument();
    return true;
  }
  if (k === "k") {
    const ed = useEditor.getState();
    ed.setOverlay(ed.overlay === "palette" ? null : "palette");
    return true;
  }
  if (k === "e") {
    useEditor.getState().setOverlay("export");
    return true;
  }
  if (isTextField(e.target)) return false;
  if (k === "z" && !e.shiftKey) {
    useDocument.getState().undo();
    return true;
  }
  if ((k === "z" && e.shiftKey) || k === "y") {
    useDocument.getState().redo();
    return true;
  }
  return false;
}

export function installShortcuts(): () => void {
  const onKey = (e: KeyboardEvent) => {
    if (handleShortcut(e)) e.preventDefault();
  };
  window.addEventListener("keydown", onKey);
  return () => window.removeEventListener("keydown", onKey);
}
