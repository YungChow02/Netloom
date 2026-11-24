import {
  ChevronDownIcon,
  FlagIcon,
  GlobeIcon,
  PulseIcon,
  TerminalIcon,
} from "@netloom/design-system";
import { useTranslation } from "react-i18next";
import { type BottomTab, useEditor } from "../store/editor.ts";
import { BrowserPanel } from "./BrowserPanel.tsx";
import { ConsolePanel } from "./ConsolePanel.tsx";
import { LabPanel } from "./LabPanel.tsx";
import { SimulationPanel } from "./SimulationPanel.tsx";

const TABS: { id: BottomTab; Icon: typeof TerminalIcon }[] = [
  { id: "simulation", Icon: PulseIcon },
  { id: "console", Icon: TerminalIcon },
  { id: "browser", Icon: GlobeIcon },
  { id: "lab", Icon: FlagIcon },
];

export function BottomPanel() {
  const { t } = useTranslation();
  const tab = useEditor((s) => s.bottomTab);
  const open = useEditor((s) => s.bottomOpen);
  const openBottom = useEditor((s) => s.openBottom);
  const toggle = useEditor((s) => s.toggleBottom);

  return (
    <section className="nl-bottom" data-open={open} aria-label={t("bottom.label")}>
      <div className="nl-bottom__tabs">
        <div className="nl-bottom__tablist" role="tablist" aria-label={t("bottom.label")}>
          {TABS.map(({ id, Icon }) => (
            <button
              key={id}
              type="button"
              role="tab"
              id={`tab-${id}`}
              aria-selected={open && tab === id}
              aria-controls={`panel-${id}`}
              className="nl-bottom__tab"
              data-testid={`tab-${id}`}
              onClick={() => (open && tab === id ? toggle() : openBottom(id))}
            >
              <Icon size={15} />
              {t(`bottom.${id}`)}
            </button>
          ))}
        </div>
        <button
          type="button"
          className="nl-button nl-bottom__collapse"
          data-variant="ghost"
          data-size="icon"
          aria-label={open ? t("bottom.collapse") : t("bottom.expand")}
          aria-expanded={open}
          onClick={toggle}
        >
          <ChevronDownIcon size={16} style={{ transform: open ? undefined : "rotate(180deg)" }} />
        </button>
      </div>
      {open ? (
        <div
          className="nl-bottom__body"
          role="tabpanel"
          id={`panel-${tab}`}
          aria-labelledby={`tab-${tab}`}
        >
          {tab === "console" ? (
            <ConsolePanel />
          ) : tab === "browser" ? (
            <BrowserPanel />
          ) : tab === "lab" ? (
            <LabPanel />
          ) : (
            <SimulationPanel />
          )}
        </div>
      ) : null}
    </section>
  );
}
