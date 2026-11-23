import {
  BugIcon,
  GlobeIcon,
  LogoMark,
  MonitorIcon,
  MoonIcon,
  SunIcon,
} from "@netloom/design-system";
import { useTranslation } from "react-i18next";
import { type AppLocale, SUPPORTED_LOCALES } from "../i18n/index.ts";
import { useDiagnostics } from "../store/diagnostics.ts";
import { isLocale, type ThemePreference, usePrefs } from "../store/prefs.ts";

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

export function TopBar() {
  const { t } = useTranslation();
  const theme = usePrefs((s) => s.theme);
  const setTheme = usePrefs((s) => s.setTheme);
  const locale = usePrefs((s) => s.locale);
  const setLocale = usePrefs((s) => s.setLocale);
  const crash = useDiagnostics((s) => s.triggerCanvasCrash);

  return (
    <header className="nl-topbar">
      <div className="nl-topbar__brand">
        <span className="nl-topbar__logo">
          <LogoMark size={20} />
        </span>
        <span className="nl-topbar__name">{t("app.name")}</span>
        <span className="nl-topbar__tagline">{t("app.tagline")}</span>
      </div>

      <div className="nl-topbar__actions">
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
