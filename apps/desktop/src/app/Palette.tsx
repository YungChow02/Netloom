import {
  ApGlyph,
  CableIcon,
  type IconProps,
  LaptopGlyph,
  MlSwitchGlyph,
  PcGlyph,
  PointerIcon,
  RouterGlyph,
  ServerGlyph,
  SwitchGlyph,
} from "@netloom/design-system";
import type { ComponentType } from "react";
import { useTranslation } from "react-i18next";
import { DEVICE_DRAG_TYPE } from "../canvas/CanvasView.tsx";
import { addDevice } from "../model/actions.ts";
import type { PlaceableKind } from "../model/catalog.ts";
import { useCanvas } from "../store/canvas.ts";
import { useDocument } from "../store/document.ts";
import { type Tool, useEditor } from "../store/editor.ts";

const DEVICES: { kind: PlaceableKind; Icon: ComponentType<IconProps> }[] = [
  { kind: "pc", Icon: PcGlyph },
  { kind: "laptop", Icon: LaptopGlyph },
  { kind: "server", Icon: ServerGlyph },
  { kind: "switch-l2", Icon: SwitchGlyph },
  { kind: "switch-l3", Icon: MlSwitchGlyph },
  { kind: "router", Icon: RouterGlyph },
  { kind: "ap", Icon: ApGlyph },
];

const TOOLS: { tool: Tool; Icon: ComponentType<IconProps>; key: string }[] = [
  { tool: "select", Icon: PointerIcon, key: "V" },
  { tool: "connect", Icon: CableIcon, key: "C" },
];

/** Coloca el dispositivo en el centro de la vista, desplazado si ya hay otro allí. */
export function addAtCenter(kind: PlaceableKind): void {
  const center = useCanvas.getState().commands?.viewCenter() ?? { x: 0, y: 0 };
  const taken = Object.values(useDocument.getState().doc.devices).map((d) => d.position);
  const pos = { ...center };
  for (let i = 0; i < 50; i++) {
    if (!taken.some((p) => Math.abs(p.x - pos.x) < 40 && Math.abs(p.y - pos.y) < 40)) break;
    pos.x += 72;
    if (i % 6 === 5) {
      pos.x = center.x;
      pos.y += 88;
    }
  }
  const id = addDevice(kind, pos);
  useEditor.getState().select([id]);
}

export function Palette() {
  const { t } = useTranslation();
  const tool = useEditor((s) => s.tool);
  const setTool = useEditor((s) => s.setTool);

  return (
    <nav className="nl-palette" aria-label={t("palette.label")}>
      <div className="nl-palette__group" role="toolbar" aria-label={t("palette.tools")}>
        {TOOLS.map(({ tool: id, Icon, key }) => (
          <button
            key={id}
            type="button"
            aria-pressed={tool === id}
            className="nl-palette__item"
            data-active={tool === id}
            title={`${t(`palette.tool.${id}`)} (${key})`}
            onClick={() => setTool(id)}
          >
            <Icon size={20} />
            <span className="nl-palette__label">{t(`palette.tool.${id}`)}</span>
          </button>
        ))}
      </div>
      <hr className="nl-palette__sep" />
      <ul className="nl-palette__group" aria-label={t("palette.devices")}>
        {DEVICES.map(({ kind, Icon }) => (
          <li key={kind}>
            <button
              type="button"
              className="nl-palette__item"
              draggable
              data-testid={`palette-${kind}`}
              title={t("palette.addHint", { device: t(`device.kind.${kind}`) })}
              onDragStart={(e) => {
                e.dataTransfer.setData(DEVICE_DRAG_TYPE, kind);
                e.dataTransfer.effectAllowed = "copy";
              }}
              onClick={() => addAtCenter(kind)}
            >
              <Icon size={22} />
              <span className="nl-palette__label">{t(`device.kind.${kind}`)}</span>
            </button>
          </li>
        ))}
      </ul>
    </nav>
  );
}
