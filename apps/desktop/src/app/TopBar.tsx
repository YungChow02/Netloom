import {
  BugIcon,
  FileNewIcon,
  FlagIcon,
  FolderIcon,
  GlobeIcon,
  HelpIcon,
  ImageIcon,
  LogoMark,
  MonitorIcon,
  MoonIcon,
  RedoIcon,
  SaveIcon,
  SearchIcon,
  SunIcon,
  UndoIcon,
} from "@netloom/design-system";
import { useTranslation } from "react-i18next";
import type { SimMode } from "../engine/types.ts";
import { type AppLocale, SUPPORTED_LOCALES } from "../i18n/index.ts";
import { baseName } from "../lib/files.ts";
import { useDiagnostics } from "../store/diagnostics.ts";
import { isDirty, useDocument } from "../store/document.ts";
import { useEditor } from "../store/editor.ts";
import { isLocale, type ThemePreference, usePrefs } from "../store/prefs.ts";
import { useSim } from "../store/sim.ts";
import { newDocument, openDocument, saveDocument } from "./documentActions.ts";
import { control } from "./SimulationPanel.tsx";
import { startTutorial } from "./tutorial.ts";

const THEME_OPTIONS: {
  value: ThemePreference;
  key: "themeSystem" | "themeLight" | "themeDark";
  Icon: typeof SunIcon;
}[] = [
  { value: "system", key: "themeSystem", Icon: MonitorIcon },
  { value: "light", key: "themeLight", Icon: SunIcon },
  { value: "dark", key: "themeDark", Icon: MoonIcon },
];

const LOCALE_NAMES: Record<AppLocale, string> = { es: "Español", en: "English" };
const MODES: SimMode[] = ["realtime", "simulation"];

export function setMode(mode: SimMode): void {
  control({ t: "set-mode", mode });
  if (mode === "simulation") useEditor.getState().openBottom("simulation");
}

export function TopBar() {
  const { t } = useTranslation();
  const theme = usePrefs((s) => s.theme);
  const setTheme = usePrefs((s) => s.setTheme);
  const locale = usePrefs((s) => s.locale);
  const setLocale = usePrefs((s) => s.setLocale);
  const crash = useDiagnostics((s) => s.triggerCanvasCrash);
  const canUndo = useDocument((s) => s.past.length > 0);
  const canRedo = useDocument((s) => s.future.length > 0);
  const undoLabel = useDocument((s) => s.past.at(-1)?.label);
  const redoLabel = useDocument((s) => s.future[0]?.label);
  const dirty = useDocument(isDirty);
  const filePath = useDocument((s) => s.filePath);
  const docTitle = useDocument((s) => s.doc.meta.title);
  const mode = useSim((s) => s.clock.mode);
  const setOverlay = useEditor((s) => s.setOverlay);
  // Calculado con valores reactivos (React Compiler memoriza lo que no depende de ellos).
  const title = baseName(filePath) || docTitle || t("file.untitled");

  return (
    <header className="nl-topbar">
      <div className="nl-topbar__brand">
        <span className="nl-topbar__logo">
          <LogoMark size={20} />
        </span>
        <span className="nl-topbar__name">{t("app.name")}</span>
        <span className="nl-topbar__doc" data-testid="doc-title">
          {title}
          {dirty ? (
            <span
              className="nl-topbar__dirty"
              role="img"
              title={t("file.unsaved")}
              aria-label={t("file.unsaved")}
            >
              ●
            </span>
          ) : null}
        </span>
      </div>

      <div className="nl-topbar__group" role="toolbar" aria-label={t("topbar.file")}>
        <button
          type="button"
          className="nl-button"
          data-variant="ghost"
          data-size="icon"
          title={`${t("file.new")} (Ctrl+N)`}
          aria-label={t("file.new")}
          onClick={() => void newDocument()}
        >
          <FileNewIcon size={18} />
        </button>
        <button
          type="button"
          className="nl-button"
          data-variant="ghost"
          data-size="icon"
          title={`${t("file.open")} (Ctrl+O)`}
          aria-label={t("file.open")}
          onClick={() => void openDocument()}
          data-testid="file-open"
        >
          <FolderIcon size={18} />
        </button>
        <button
          type="button"
          className="nl-button"
          data-variant="ghost"
          data-size="icon"
          title={`${t("file.save")} (Ctrl+S)`}
          aria-label={t("file.save")}
          onClick={() => void saveDocument()}
          data-testid="file-save"
        >
          <SaveIcon size={18} />
        </button>
        <button
          type="button"
          className="nl-button"
          data-variant="ghost"
          data-size="icon"
          title={t("templates.open")}
          aria-label={t("templates.open")}
          onClick={() => setOverlay("templates")}
          data-testid="open-templates"
        >
          <FlagIcon size={18} />
        </button>
        <button
          type="button"
          className="nl-button"
          data-variant="ghost"
          data-size="icon"
          title={`${t("export.title")} (Ctrl+E)`}
          aria-label={t("export.title")}
          onClick={() => setOverlay("export")}
          data-testid="open-export"
        >
          <ImageIcon size={18} />
        </button>
        <span className="nl-topbar__sep" aria-hidden="true" />
        <button
          type="button"
          className="nl-button"
          data-variant="ghost"
          data-size="icon"
          disabled={!canUndo}
          title={`${t("edit.undo")}${undoLabel ? `: ${t(undoLabel as "history.add")}` : ""} (Ctrl+Z)`}
          aria-label={t("edit.undo")}
          onClick={() => useDocument.getState().undo()}
          data-testid="undo"
        >
          <UndoIcon size={18} />
        </button>
        <button
          type="button"
          className="nl-button"
          data-variant="ghost"
          data-size="icon"
          disabled={!canRedo}
          title={`${t("edit.redo")}${redoLabel ? `: ${t(redoLabel as "history.add")}` : ""} (Ctrl+Y)`}
          aria-label={t("edit.redo")}
          onClick={() => useDocument.getState().redo()}
          data-testid="redo"
        >
          <RedoIcon size={18} />
        </button>
      </div>

      <fieldset className="nl-segmented nl-topbar__mode">
        <legend className="nl-sr-only">{t("topbar.mode")}</legend>
        {MODES.map((m) => (
          <label key={m} className="nl-button nl-segmented__option nl-segmented__text">
            <input
              type="radio"
              name="nl-mode"
              value={m}
              checked={mode === m}
              onChange={() => setMode(m)}
              data-testid={`mode-${m}`}
            />
            {t(`topbar.modes.${m}`)}
          </label>
        ))}
      </fieldset>

      <div className="nl-topbar__actions">
        <button
          type="button"
          className="nl-button nl-topbar__search"
          onClick={() => setOverlay("palette")}
          aria-keyshortcuts="Control+K"
          data-testid="open-palette"
        >
          <SearchIcon size={16} />
          <span>{t("commands.open")}</span>
          <kbd>Ctrl K</kbd>
        </button>
        <button
          type="button"
          className="nl-button"
          data-variant="ghost"
          data-size="icon"
          aria-label={t("tutorial.start")}
          title={t("tutorial.start")}
          onClick={() => startTutorial()}
          data-testid="open-tutorial"
        >
          <HelpIcon size={18} />
        </button>
        <fieldset className="nl-segmented">
          <legend className="nl-sr-only">{t("topbar.theme")}</legend>
          {THEME_OPTIONS.map(({ value, key, Icon }) => (
            <label
              key={value}
              className="nl-button nl-segmented__option"
              data-size="icon"
              title={t(`topbar.${key}`)}
            >
              <input
                type="radio"
                name="nl-theme"
                value={value}
                checked={theme === value}
                aria-label={t(`topbar.${key}`)}
                onChange={() => setTheme(value)}
              />
              <Icon size={16} />
            </label>
          ))}
        </fieldset>

        <label className="nl-topbar__lang">
          <GlobeIcon size={16} />
          <span className="nl-sr-only">{t("topbar.language")}</span>
          <select
            className="nl-select"
            value={locale}
            data-testid="language"
            onChange={(e) => {
              if (isLocale(e.target.value)) setLocale(e.target.value);
            }}
          >
            {SUPPORTED_LOCALES.map((l) => (
              <option key={l} value={l} lang={l}>
                {LOCALE_NAMES[l]}
              </option>
            ))}
          </select>
        </label>

        <button
          type="button"
          className="nl-button"
          data-variant="ghost"
          data-size="icon"
          aria-label={t("topbar.diagnostics")}
          title={t("topbar.diagnostics")}
          onClick={crash}
        >
          <BugIcon size={18} />
        </button>
      </div>
    </header>
  );
}
