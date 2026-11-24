/**
 * Acceso a archivos. En la app de escritorio usa diálogos nativos y comandos de Tauri
 * (escritura atómica). En el navegador (desarrollo y pruebas E2E) usa un selector de
 * archivos, descargas y `localStorage` para el autoguardado.
 */
import { invoke, isTauri } from "@tauri-apps/api/core";

export interface OpenedFile {
  /** Ruta en disco (escritorio) o nombre del archivo (navegador). */
  path: string;
  contents: string;
}

export interface Autosave {
  contents: string;
  source: string | null;
  savedAt: number;
}

export interface FileService {
  open(): Promise<OpenedFile | null>;
  /** Guarda y devuelve la ruta usada, o null si el usuario canceló. */
  save(contents: string, path: string | null, suggestedName: string): Promise<string | null>;
  writeAutosave(contents: string, source: string | null): Promise<void>;
  readAutosave(): Promise<Autosave | null>;
  clearAutosave(): Promise<void>;
  /** Guarda una imagen o PDF exportado; devuelve la ruta o null si se canceló. */
  saveExport(
    bytes: Uint8Array,
    mime: string,
    extension: string,
    suggestedName: string,
  ): Promise<string | null>;
}

export const FILE_EXTENSION = "nlt";

function withExtension(name: string, ext: string): string {
  return name.toLowerCase().endsWith(`.${ext}`) ? name : `${name}.${ext}`;
}

function ensureExtension(name: string): string {
  return withExtension(name, FILE_EXTENSION);
}

/** Descarga en el navegador. */
function download(blob: Blob, name: string): void {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

const tauriFiles: FileService = {
  async open() {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const path = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "Netloom", extensions: [FILE_EXTENSION] }],
    });
    if (typeof path !== "string") return null;
    const contents = await invoke<string>("read_project", { path });
    return { path, contents };
  },
  async save(contents, path, suggestedName) {
    let target = path;
    if (!target) {
      const { save } = await import("@tauri-apps/plugin-dialog");
      const chosen = await save({
        defaultPath: ensureExtension(suggestedName),
        filters: [{ name: "Netloom", extensions: [FILE_EXTENSION] }],
      });
      if (!chosen) return null;
      target = ensureExtension(chosen);
    }
    await invoke("write_project", { path: target, contents });
    return target;
  },
  async writeAutosave(contents, source) {
    await invoke("autosave_write", { contents, source });
  },
  async readAutosave() {
    return (await invoke<Autosave | null>("autosave_read")) ?? null;
  },
  async clearAutosave() {
    await invoke("autosave_clear");
  },
  async saveExport(bytes, _mime, extension, suggestedName) {
    const { save } = await import("@tauri-apps/plugin-dialog");
    const chosen = await save({
      defaultPath: withExtension(suggestedName, extension),
      filters: [{ name: extension.toUpperCase(), extensions: [extension] }],
    });
    if (!chosen) return null;
    const path = withExtension(chosen, extension);
    await invoke("write_export", { path, contents: Array.from(bytes) });
    return path;
  },
};

const AUTOSAVE_KEY = "netloom.autosave";

/** Input de archivo oculto, reutilizable (las pruebas E2E lo rellenan directamente). */
function fileInput(): HTMLInputElement {
  let el = document.getElementById("nl-file-input") as HTMLInputElement | null;
  if (!el) {
    el = document.createElement("input");
    el.type = "file";
    el.id = "nl-file-input";
    el.accept = `.${FILE_EXTENSION},application/json`;
    el.hidden = true;
    el.dataset["testid"] = "file-input";
    document.body.appendChild(el);
  }
  return el;
}

const webFiles: FileService = {
  open() {
    const input = fileInput();
    input.value = "";
    return new Promise((resolve) => {
      input.onchange = async () => {
        const f = input.files?.[0];
        if (!f) return resolve(null);
        resolve({ path: f.name, contents: await f.text() });
      };
      input.oncancel = () => resolve(null);
      input.click();
    });
  },
  async save(contents, path, suggestedName) {
    const name = ensureExtension(path ?? suggestedName);
    download(new Blob([contents], { type: "application/json" }), name);
    return name;
  },
  async saveExport(bytes, mime, extension, suggestedName) {
    const name = withExtension(suggestedName, extension);
    download(new Blob([bytes as BlobPart], { type: mime }), name);
    return name;
  },
  async writeAutosave(contents, source) {
    try {
      localStorage.setItem(AUTOSAVE_KEY, JSON.stringify({ contents, source, savedAt: Date.now() }));
    } catch {
      // Sin almacenamiento: el autoguardado no está disponible en este navegador.
    }
  },
  async readAutosave() {
    try {
      const raw = localStorage.getItem(AUTOSAVE_KEY);
      if (!raw) return null;
      const v = JSON.parse(raw) as Partial<Autosave>;
      return typeof v.contents === "string"
        ? { contents: v.contents, source: v.source ?? null, savedAt: v.savedAt ?? 0 }
        : null;
    } catch {
      return null;
    }
  },
  async clearAutosave() {
    try {
      localStorage.removeItem(AUTOSAVE_KEY);
    } catch {
      // Igual que arriba.
    }
  },
};

export function fileService(): FileService {
  return isTauri() ? tauriFiles : webFiles;
}

/** Nombre visible a partir de una ruta. */
export function baseName(path: string | null): string | null {
  if (!path) return null;
  const name = path.split(/[\\/]/).pop() ?? path;
  return name.replace(new RegExp(`\\.${FILE_EXTENSION}$`, "i"), "");
}
