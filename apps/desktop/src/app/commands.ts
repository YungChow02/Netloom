/**
 * Catálogo de acciones de la paleta de comandos (Ctrl+K). Cada acción tiene un texto
 * traducido, palabras clave para la búsqueda y, si lo hay, su atajo de teclado.
 */
import type { TFunction } from "i18next";
import { filterByQuery } from "../lib/search.ts";
import { deleteElements } from "../model/actions.ts";
import { PLACEABLE } from "../model/catalog.ts";
import { useCanvas } from "../store/canvas.ts";
import { useDocument } from "../store/document.ts";
import { type BottomTab, useEditor } from "../store/editor.ts";
import { useLab } from "../store/lab.ts";
import { usePrefs } from "../store/prefs.ts";
import { newDocument, openDocument, saveDocument } from "./documentActions.ts";
import { addAtCenter } from "./Palette.tsx";
import { setMode } from "./TopBar.tsx";
import { startTutorial } from "./tutorial.ts";

export type CommandGroup = "file" | "edit" | "add" | "view" | "sim" | "devices" | "help";

export interface Command {
  id: string;
  group: CommandGroup;
  label: string;
  /** Texto extra que también se busca (no se muestra). */
  keywords?: string;
  shortcut?: string;
  run: () => void;
}

/** Acciones que coinciden con la búsqueda, de más a menos relevantes. */
export const filterCommands = (cmds: Command[], query: string): Command[] =>
  filterByQuery(cmds, query);

const TABS: BottomTab[] = ["console", "simulation", "browser", "lab"];

/** Acciones disponibles ahora mismo (dependen del documento y de la selección). */
export function buildCommands(t: TFunction): Command[] {
  const editor = useEditor.getState();
  const docState = useDocument.getState();
  const doc = docState.doc;
  const canvas = useCanvas.getState().commands;
  const prefs = usePrefs.getState();
  const tr = (k: string, o?: Record<string, unknown>) =>
    (t as unknown as (k: string, o?: Record<string, unknown>) => string)(k, o);
  const cmds: Command[] = [
    {
      id: "file.new",
      group: "file",
      label: t("file.new"),
      shortcut: "Ctrl+N",
      run: () => void newDocument(),
    },
    {
      id: "file.open",
      group: "file",
      label: t("file.open"),
      shortcut: "Ctrl+O",
      run: () => void openDocument(),
    },
    {
      id: "file.save",
      group: "file",
      label: t("file.save"),
      shortcut: "Ctrl+S",
      run: () => void saveDocument(),
    },
    {
      id: "file.saveAs",
      group: "file",
      label: t("commands.saveAs"),
      shortcut: `Ctrl+${t("shortcuts.key.shift")}+S`,
      run: () => void saveDocument(true),
    },
    {
      id: "file.export",
      group: "file",
      label: t("export.title"),
      keywords: "png svg pdf imagen image",
      shortcut: "Ctrl+E",
      run: () => editor.setOverlay("export"),
    },
    {
      id: "file.templates",
      group: "file",
      label: t("templates.open"),
      keywords: "lab laboratorio ejemplo example",
      run: () => editor.setOverlay("templates"),
    },
  ];
  if (docState.past.length > 0) {
    cmds.push({
      id: "edit.undo",
      group: "edit",
      label: t("edit.undo"),
      shortcut: "Ctrl+Z",
      run: () => docState.undo(),
    });
  }
  if (docState.future.length > 0) {
    cmds.push({
      id: "edit.redo",
      group: "edit",
      label: t("edit.redo"),
      shortcut: "Ctrl+Y",
      run: () => docState.redo(),
    });
  }
  const devices = Object.values(doc.devices).sort((a, b) => a.name.localeCompare(b.name));
  if (devices.length >= 2) {
    cmds.push({
      id: "edit.connect",
      group: "edit",
      label: t("connect.title"),
      keywords: "cable link enlace unir",
      shortcut: "L",
      run: () => editor.setOverlay("connect"),
    });
  }
  if (editor.selection.length > 0 || editor.selectedLink) {
    cmds.push({
      id: "edit.delete",
      group: "edit",
      label: t("commands.deleteSelection"),
      keywords: "borrar quitar remove",
      shortcut: t("shortcuts.key.del"),
      run: () => deleteElements(editor.selection, editor.selectedLink ? [editor.selectedLink] : []),
    });
  }
  if (devices.length > 0) {
    cmds.push({
      id: "edit.selectAll",
      group: "edit",
      label: t("commands.selectAll"),
      shortcut: "Ctrl+A",
      run: () => editor.select(devices.map((d) => d.id)),
    });
  }
  for (const kind of PLACEABLE) {
    cmds.push({
      id: `add.${kind}`,
      group: "add",
      label: tr("commands.add", { device: tr(`device.kind.${kind}`) }),
      keywords: kind,
      run: () => addAtCenter(kind),
    });
  }
  for (const d of devices) {
    cmds.push({
      id: `select.${d.id}`,
      group: "devices",
      label: tr("commands.selectDevice", { name: d.name }),
      keywords: tr(`device.kind.${d.kind}`),
      run: () => {
        editor.select([d.id]);
        focusCanvas();
      },
    });
    cmds.push({
      id: `console.${d.id}`,
      group: "devices",
      label: tr("commands.openConsole", { name: d.name }),
      keywords: "cli terminal",
      run: () => editor.openConsole(d.id),
    });
  }
  cmds.push(
    {
      id: "sim.realtime",
      group: "sim",
      label: t("commands.realtime"),
      run: () => setMode("realtime"),
    },
    {
      id: "sim.simulation",
      group: "sim",
      label: t("commands.simulation"),
      keywords: "paso a paso step",
      run: () => setMode("simulation"),
    },
  );
  for (const tab of TABS) {
    cmds.push({
      id: `tab.${tab}`,
      group: "sim",
      label: tr("commands.showTab", { tab: tr(`bottom.${tab}`) }),
      run: () => editor.openBottom(tab),
    });
  }
  if (doc.lab) {
    cmds.push({
      id: "lab.check",
      group: "sim",
      label: t("commands.checkLab"),
      keywords: "comprobar nota score",
      run: () => {
        editor.openBottom("lab");
        void useLab.getState().check();
      },
    });
  }
  if (canvas) {
    cmds.push(
      {
        id: "view.zoomIn",
        group: "view",
        label: t("canvas.zoomIn"),
        shortcut: "+",
        run: canvas.zoomIn,
      },
      {
        id: "view.zoomOut",
        group: "view",
        label: t("canvas.zoomOut"),
        shortcut: "−",
        run: canvas.zoomOut,
      },
      {
        id: "view.fit",
        group: "view",
        label: t("canvas.resetView"),
        shortcut: "0",
        run: canvas.resetView,
      },
    );
  }
  cmds.push(
    { id: "view.focus", group: "view", label: t("commands.focusCanvas"), run: focusCanvas },
    ...(["system", "light", "dark"] as const).map((th) => ({
      id: `theme.${th}`,
      group: "view" as const,
      label: tr("commands.theme", {
        theme: tr(`topbar.theme${th[0]?.toUpperCase()}${th.slice(1)}`),
      }),
      keywords: "tema theme",
      run: () => prefs.setTheme(th),
    })),
    {
      id: "lang.es",
      group: "view",
      label: "Español",
      keywords: "idioma language spanish",
      run: () => prefs.setLocale("es"),
    },
    {
      id: "lang.en",
      group: "view",
      label: "English",
      keywords: "idioma language ingles",
      run: () => prefs.setLocale("en"),
    },
    {
      id: "help.tutorial",
      group: "help",
      label: t("tutorial.start"),
      keywords: "ayuda help guia",
      run: startTutorial,
    },
    {
      id: "help.shortcuts",
      group: "help",
      label: t("shortcuts.title"),
      keywords: "teclado keyboard atajos",
      shortcut: "?",
      run: () => editor.setOverlay("shortcuts"),
    },
  );
  return cmds;
}

/** Devuelve el foco al lienzo (tras cerrar la paleta). */
export function focusCanvas(): void {
  requestAnimationFrame(() =>
    document.querySelector<HTMLElement>('[data-testid="canvas"]')?.focus({ preventScroll: true }),
  );
}
