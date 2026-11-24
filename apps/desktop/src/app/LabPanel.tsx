/**
 * Pestaña "Actividad": enunciado, objetivos con su estado y puntuación. En modo edición,
 * el mismo panel sirve de editor de actividades.
 */
import {
  AlertIcon,
  ArrowUpIcon,
  CheckIcon,
  ChevronDownIcon,
  CircleIcon,
  PlusIcon,
  TrashIcon,
} from "@netloom/design-system";
import type { DeviceKind, LabCheck, LabDefinition, LabObjective } from "@netloom/schema-ts";
import { useId } from "react";
import { useTranslation } from "react-i18next";
import { newId } from "../model/catalog.ts";
import { useDocument } from "../store/document.ts";
import { useEditor } from "../store/editor.ts";
import { useLab } from "../store/lab.ts";

type CheckType = LabCheck["type"];

export const CHECK_TYPES: CheckType[] = [
  "ping",
  "blocked",
  "web",
  "web-blocked",
  "linked",
  "interface-ip",
  "route",
  "ospf-neighbors",
  "stp-root",
  "device-count",
  "interface-ipv6",
  "ether-channel",
  "wireless-associated",
];

const KINDS: DeviceKind[] = ["pc", "laptop", "server", "switch-l2", "switch-l3", "router", "ap"];

/** Comprobación por defecto al elegir un tipo en el editor. */
export function defaultCheck(type: CheckType): LabCheck {
  switch (type) {
    case "ping":
    case "blocked":
      return { type, from: "PC1", to: "PC2" };
    case "web":
      return { type, from: "PC1", url: "http://web.lab" };
    case "web-blocked":
      return { type, from: "PC1", url: "http://web.lab" };
    case "linked":
      return { type, a: "PC1", b: "SW1" };
    case "interface-ip":
      return { type, device: "PC1", port: "eth0", address: "192.168.1.10/24" };
    case "route":
      return { type, device: "R1", prefix: "192.168.1.0/24" };
    case "ospf-neighbors":
      return { type, device: "R1", min: 1 };
    case "stp-root":
      return { type, device: "SW1" };
    case "device-count":
      return { type, kind: "pc", min: 2 };
    case "interface-ipv6":
      return { type, device: "PC1", port: "eth0", prefix: "2001:db8:1::/64" };
    case "ether-channel":
      return { type, device: "SW1", group: 1, min: 2 };
    case "wireless-associated":
      return { type, device: "Laptop1" };
  }
}

/** Campos editables de cada tipo, en orden. */
type FieldKind = "device" | "text" | "number" | "kind" | "code";
const FIELDS: Record<CheckType, [string, FieldKind][]> = {
  ping: [
    ["from", "device"],
    ["to", "device"],
  ],
  blocked: [
    ["from", "device"],
    ["to", "device"],
  ],
  web: [
    ["from", "device"],
    ["url", "text"],
    ["contains", "text"],
  ],
  "web-blocked": [
    ["from", "device"],
    ["url", "text"],
  ],
  linked: [
    ["a", "device"],
    ["b", "device"],
  ],
  "interface-ip": [
    ["device", "device"],
    ["port", "text"],
    ["address", "text"],
  ],
  route: [
    ["device", "device"],
    ["prefix", "text"],
    ["code", "code"],
  ],
  "ospf-neighbors": [
    ["device", "device"],
    ["min", "number"],
  ],
  "stp-root": [["device", "device"]],
  "device-count": [
    ["kind", "kind"],
    ["min", "number"],
  ],
  "interface-ipv6": [
    ["device", "device"],
    ["port", "text"],
    ["prefix", "text"],
  ],
  "ether-channel": [
    ["device", "device"],
    ["group", "number"],
    ["min", "number"],
  ],
  "wireless-associated": [
    ["device", "device"],
    ["ap", "device"],
  ],
};

function editLab(recipe: (lab: LabDefinition) => void, coalesce?: string) {
  useDocument.getState().apply(
    "history.lab",
    (d) => {
      if (d.lab) recipe(d.lab);
    },
    coalesce ? { coalesceKey: coalesce } : undefined,
  );
}

export function createLab(title: string): void {
  useDocument.getState().apply("history.lab", (d) => {
    d.lab = { title, instructions: "", objectives: [] };
  });
  useLab.getState().setEditing(true);
}

function Score({ score, total }: { score: number; total: number }) {
  const { t } = useTranslation();
  const pct = total === 0 ? 0 : Math.round((score / total) * 100);
  return (
    <div className="nl-lab__score" data-testid="lab-score">
      <span className="nl-lab__score-num">{t("lab.score", { score, total, pct })}</span>
      {/* La barra es decorativa: el texto de arriba ya dice la puntuación. */}
      <div className="nl-lab__meter" aria-hidden="true">
        <span style={{ width: `${pct}%` }} data-complete={total > 0 && score === total} />
      </div>
    </div>
  );
}

function LabView({ lab }: { lab: LabDefinition }) {
  const { t } = useTranslation();
  const docId = useDocument((s) => s.doc.meta.id);
  const report = useLab((s) => (s.reportFor === docId ? s.report : null));
  const checking = useLab((s) => s.checking);
  const check = useLab((s) => s.check);
  const setEditing = useLab((s) => s.setEditing);
  const byId = new Map(report?.results.map((r) => [r.id, r]));
  const total = lab.objectives.reduce((a, o) => a + o.points, 0);
  return (
    <div className="nl-lab">
      <div className="nl-lab__head">
        <h2 className="nl-lab__title">{lab.title || t("lab.untitled")}</h2>
        <div className="nl-lab__actions">
          <button
            type="button"
            className="nl-button"
            data-variant="primary"
            onClick={() => void check()}
            disabled={checking || lab.objectives.length === 0}
            data-testid="lab-check"
          >
            <CheckIcon size={16} />
            {checking ? t("lab.checking") : t("lab.check")}
          </button>
          <button
            type="button"
            className="nl-button"
            onClick={() => setEditing(true)}
            data-testid="lab-edit"
          >
            {t("lab.edit")}
          </button>
        </div>
      </div>
      <div className="nl-lab__body">
        <div className="nl-lab__text">
          {lab.instructions
            .split(/\n\s*\n/)
            .filter((p) => p.trim())
            .map((p, i) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: párrafos de un texto estático.
              <p key={i}>{p}</p>
            ))}
        </div>
        <div className="nl-lab__goals">
          <Score score={report?.score ?? 0} total={report?.total ?? total} />
          <ol className="nl-lab__list" aria-live="polite">
            {lab.objectives.map((o) => {
              const r = byId.get(o.id);
              const state = r ? (r.passed ? "pass" : "fail") : "pending";
              return (
                <li
                  key={o.id}
                  className="nl-lab__goal"
                  data-state={state}
                  data-testid={`goal-${o.id}`}
                >
                  <span className="nl-lab__icon">
                    {state === "pass" ? (
                      <CheckIcon size={16} title={t("lab.passed")} />
                    ) : state === "fail" ? (
                      <AlertIcon size={16} title={t("lab.failed")} />
                    ) : (
                      <CircleIcon size={16} title={t("lab.pending")} />
                    )}
                  </span>
                  <span className="nl-lab__desc">
                    {o.description || t(`lab.type.${o.check.type}`)}
                    {r && !r.passed && r.detail ? (
                      <span className="nl-lab__detail">
                        {t(`lab.detail.${r.detail.code}` as "lab.detail.count", {
                          ...Object.fromEntries(r.detail.args.map((a, i) => [String(i), a])),
                          defaultValue: r.detail.code,
                        })}
                      </span>
                    ) : null}
                  </span>
                  <span className="nl-lab__pts">{t("lab.points", { count: o.points })}</span>
                </li>
              );
            })}
          </ol>
          {lab.objectives.length === 0 ? (
            <p className="nl-inspector__muted">{t("lab.noObjectives")}</p>
          ) : null}
        </div>
      </div>
    </div>
  );
}

function CheckFields({ o, devices }: { o: LabObjective; devices: string }) {
  const { t } = useTranslation();
  const check = o.check as Record<string, unknown> & { type: CheckType };
  const set = (key: string, value: unknown) =>
    editLab((lab) => {
      const x = lab.objectives.find((y) => y.id === o.id);
      if (!x) return;
      const c = x.check as Record<string, unknown>;
      if (value === "" && (key === "contains" || key === "code" || key === "ap")) delete c[key];
      else c[key] = value;
    }, `lab-${o.id}-${key}`);
  return (
    <>
      {FIELDS[check.type].map(([key, kind]) => {
        const label = t(`lab.field.${key}` as "lab.field.from");
        const value = check[key] ?? "";
        if (kind === "kind")
          return (
            <select
              key={key}
              className="nl-select"
              aria-label={label}
              value={String(value)}
              onChange={(e) => set(key, e.target.value)}
            >
              {KINDS.map((k) => (
                <option key={k} value={k}>
                  {t(`device.kind.${k}` as "device.kind.pc")}
                </option>
              ))}
            </select>
          );
        if (kind === "code")
          return (
            <select
              key={key}
              className="nl-select"
              aria-label={label}
              value={String(value)}
              onChange={(e) => set(key, e.target.value)}
            >
              <option value="">{t("lab.anyCode")}</option>
              {["C", "S", "R", "O", "O IA"].map((c) => (
                <option key={c} value={c}>
                  {c}
                </option>
              ))}
            </select>
          );
        return (
          <input
            key={key}
            className="nl-input"
            data-mono
            aria-label={label}
            placeholder={label}
            type={kind === "number" ? "number" : "text"}
            min={kind === "number" ? 0 : undefined}
            list={kind === "device" ? devices : undefined}
            value={String(value)}
            spellCheck={false}
            data-testid={`goal-field-${o.id}-${key}`}
            onChange={(e) =>
              set(
                key,
                kind === "number" ? Math.max(0, Number(e.target.value) || 0) : e.target.value,
              )
            }
          />
        );
      })}
    </>
  );
}

function LabEditor({ lab }: { lab: LabDefinition }) {
  const { t } = useTranslation();
  const devices = useDocument((s) => s.doc.devices);
  const setEditing = useLab((s) => s.setEditing);
  const listId = useId();
  const titleId = useId();
  const textId = useId();
  const move = (i: number, d: -1 | 1) =>
    editLab((l) => {
      const j = i + d;
      if (j < 0 || j >= l.objectives.length) return;
      const [x] = l.objectives.splice(i, 1);
      if (x) l.objectives.splice(j, 0, x);
    });
  return (
    <div className="nl-lab nl-lab--edit" data-testid="lab-editor">
      <datalist id={listId}>
        {Object.values(devices).map((d) => (
          <option key={d.id} value={d.name} />
        ))}
      </datalist>
      <div className="nl-lab__head">
        <h2 className="nl-lab__title">{t("lab.editing")}</h2>
        <div className="nl-lab__actions">
          <button
            type="button"
            className="nl-button"
            onClick={() =>
              useDocument.getState().apply("history.lab", (d) => {
                delete d.lab;
              })
            }
          >
            <TrashIcon size={16} />
            {t("lab.remove")}
          </button>
          <button
            type="button"
            className="nl-button"
            data-variant="primary"
            onClick={() => setEditing(false)}
            data-testid="lab-done"
          >
            {t("lab.done")}
          </button>
        </div>
      </div>
      <div className="nl-lab__body">
        <div className="nl-lab__text">
          <label className="nl-field" htmlFor={titleId}>
            <span className="nl-field__label">{t("lab.titleLabel")}</span>
            <input
              id={titleId}
              className="nl-input"
              value={lab.title}
              data-testid="lab-title"
              onChange={(e) =>
                editLab((l) => {
                  l.title = e.target.value;
                }, "lab-title")
              }
            />
          </label>
          <label className="nl-field" htmlFor={textId}>
            <span className="nl-field__label">{t("lab.instructions")}</span>
            <textarea
              id={textId}
              className="nl-input nl-lab__textarea"
              value={lab.instructions}
              data-testid="lab-instructions"
              onChange={(e) =>
                editLab((l) => {
                  l.instructions = e.target.value;
                }, "lab-instructions")
              }
            />
          </label>
        </div>
        <div className="nl-lab__goals">
          <ol className="nl-lab__list">
            {lab.objectives.map((o, i) => (
              <li key={o.id} className="nl-lab__goal-edit" data-testid={`goal-edit-${i}`}>
                <div className="nl-lab__row">
                  <input
                    className="nl-input"
                    aria-label={t("lab.description")}
                    placeholder={t(`lab.type.${o.check.type}`)}
                    value={o.description}
                    data-testid={`goal-desc-${i}`}
                    onChange={(e) =>
                      editLab((l) => {
                        const x = l.objectives[i];
                        if (x) x.description = e.target.value;
                      }, `lab-${o.id}-desc`)
                    }
                  />
                  <input
                    className="nl-input nl-lab__points"
                    type="number"
                    min={0}
                    aria-label={t("lab.pointsLabel")}
                    value={o.points}
                    onChange={(e) =>
                      editLab((l) => {
                        const x = l.objectives[i];
                        if (x) x.points = Math.max(0, Math.round(Number(e.target.value) || 0));
                      }, `lab-${o.id}-pts`)
                    }
                  />
                  <button
                    type="button"
                    className="nl-button"
                    data-variant="ghost"
                    data-size="icon"
                    aria-label={t("lab.moveUp")}
                    disabled={i === 0}
                    onClick={() => move(i, -1)}
                  >
                    <ArrowUpIcon size={14} />
                  </button>
                  <button
                    type="button"
                    className="nl-button"
                    data-variant="ghost"
                    data-size="icon"
                    aria-label={t("lab.moveDown")}
                    disabled={i === lab.objectives.length - 1}
                    onClick={() => move(i, 1)}
                  >
                    <ChevronDownIcon size={14} />
                  </button>
                  <button
                    type="button"
                    className="nl-button"
                    data-variant="ghost"
                    data-size="icon"
                    aria-label={t("lab.removeGoal")}
                    onClick={() => editLab((l) => void l.objectives.splice(i, 1))}
                  >
                    <TrashIcon size={14} />
                  </button>
                </div>
                <div className="nl-lab__row">
                  <select
                    className="nl-select"
                    aria-label={t("lab.checkType")}
                    value={o.check.type}
                    data-testid={`goal-type-${i}`}
                    onChange={(e) =>
                      editLab((l) => {
                        const x = l.objectives[i];
                        if (x) x.check = defaultCheck(e.target.value as CheckType);
                      })
                    }
                  >
                    {CHECK_TYPES.map((c) => (
                      <option key={c} value={c}>
                        {t(`lab.type.${c}`)}
                      </option>
                    ))}
                  </select>
                  <CheckFields o={o} devices={listId} />
                </div>
              </li>
            ))}
          </ol>
          <button
            type="button"
            className="nl-button"
            data-testid="lab-add-goal"
            onClick={() =>
              editLab(
                (l) =>
                  void l.objectives.push({
                    id: newId("o"),
                    description: "",
                    points: 10,
                    check: defaultCheck("ping"),
                  }),
              )
            }
          >
            <PlusIcon size={16} />
            {t("lab.addGoal")}
          </button>
        </div>
      </div>
    </div>
  );
}

export function LabPanel() {
  const { t } = useTranslation();
  const lab = useDocument((s) => s.doc.lab);
  const title = useDocument((s) => s.doc.meta.title);
  const editing = useLab((s) => s.editing);
  const setOverlay = useEditor((s) => s.setOverlay);
  if (!lab)
    return (
      <div className="nl-lab nl-lab--empty">
        <p>{t("lab.none")}</p>
        <div className="nl-lab__actions">
          <button
            type="button"
            className="nl-button"
            data-variant="primary"
            onClick={() => setOverlay("templates")}
            data-testid="lab-templates"
          >
            {t("templates.open")}
          </button>
          <button
            type="button"
            className="nl-button"
            onClick={() => createLab(title)}
            data-testid="lab-create"
          >
            {t("lab.create")}
          </button>
        </div>
      </div>
    );
  return editing ? <LabEditor lab={lab} /> : <LabView lab={lab} />;
}
