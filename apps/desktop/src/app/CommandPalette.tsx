import { useId, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useEditor } from "../store/editor.ts";
import { buildCommands, type Command, type CommandGroup, filterCommands } from "./commands.ts";
import { Modal } from "./Modal.tsx";

const GROUPS: CommandGroup[] = ["file", "edit", "add", "devices", "sim", "view", "help"];

/** Paleta de comandos (Ctrl+K): busca cualquier acción y la ejecuta con Intro. */
export function CommandPalette() {
  const open = useEditor((s) => s.overlay === "palette");
  const setOverlay = useEditor((s) => s.setOverlay);
  const { t } = useTranslation();
  return (
    <Modal
      open={open}
      title={t("commands.title")}
      onClose={() => setOverlay(null)}
      wide
      hideTitle
      testId="palette"
    >
      {open && <PaletteBody />}
    </Modal>
  );
}

function PaletteBody() {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const all = useMemo(() => buildCommands(t), [t]);
  const results = useMemo(() => filterCommands(all, query), [all, query]);
  const listId = useId();
  const optId = (i: number) => `${listId}-${i}`;
  const current = Math.min(active, results.length - 1);

  const run = (c: Command | undefined) => {
    if (!c) return;
    useEditor.getState().setOverlay(null);
    c.run();
  };

  const onKey = (e: React.KeyboardEvent) => {
    const n = results.length;
    if (n === 0) return;
    let next: number | null = null;
    if (e.key === "ArrowDown") next = (current + 1) % n;
    else if (e.key === "ArrowUp") next = (current - 1 + n) % n;
    else if (e.key === "PageDown") next = Math.min(n - 1, current + 8);
    else if (e.key === "PageUp") next = Math.max(0, current - 8);
    else if (e.key === "Enter") {
      e.preventDefault();
      run(results[current]);
      return;
    }
    if (next === null) return;
    e.preventDefault();
    setActive(next);
    document.getElementById(optId(next))?.scrollIntoView({ block: "nearest" });
  };

  // Sin búsqueda se agrupan por tipo; con búsqueda, por relevancia.
  const sections: { group: CommandGroup | null; items: [number, Command][] }[] = query.trim()
    ? [{ group: null, items: results.map((c, i) => [i, c]) }]
    : GROUPS.map((g) => ({
        group: g,
        items: results.flatMap((c, i): [number, Command][] => (c.group === g ? [[i, c]] : [])),
      })).filter((s) => s.items.length > 0);

  return (
    <div className="nl-cmd">
      <input
        className="nl-input nl-cmd__input"
        role="combobox"
        aria-expanded="true"
        aria-controls={listId}
        aria-autocomplete="list"
        aria-activedescendant={results.length ? optId(current) : undefined}
        aria-label={t("commands.title")}
        placeholder={t("commands.placeholder")}
        value={query}
        data-autofocus
        data-testid="palette-input"
        onChange={(e) => {
          setQuery(e.target.value);
          setActive(0);
        }}
        onKeyDown={onKey}
      />
      <div id={listId} role="listbox" aria-label={t("commands.results")} className="nl-cmd__list">
        {sections.map((s) => (
          // biome-ignore lint/a11y/useSemanticElements: grupo de opciones dentro de un listbox ARIA (un fieldset no es válido ahí).
          <div
            key={s.group ?? "all"}
            role="group"
            aria-label={s.group ? t(`commands.group.${s.group}`) : t("commands.results")}
          >
            {s.group && (
              <div className="nl-cmd__group" aria-hidden="true">
                {t(`commands.group.${s.group}`)}
              </div>
            )}
            {s.items.map(([i, c]) => (
              // biome-ignore lint/a11y/useKeyWithClickEvents: el teclado se maneja en el combobox (aria-activedescendant).
              <div
                key={c.id}
                id={optId(i)}
                role="option"
                tabIndex={-1}
                aria-selected={i === current}
                className="nl-cmd__item"
                data-testid={`cmd-${c.id}`}
                onMouseMove={() => i !== current && setActive(i)}
                onClick={() => run(c)}
              >
                <span>{c.label}</span>
                {c.shortcut && <kbd className="nl-kbd">{c.shortcut}</kbd>}
              </div>
            ))}
          </div>
        ))}
        {results.length === 0 && (
          <p className="nl-cmd__empty" role="status">
            {t("commands.none")}
          </p>
        )}
      </div>
      <p className="nl-cmd__help nl-inspector__muted">{t("commands.help")}</p>
    </div>
  );
}
