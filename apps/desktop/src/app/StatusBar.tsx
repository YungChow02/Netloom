import { FitIcon, ZoomInIcon, ZoomOutIcon } from "@netloom/design-system";
import { useTranslation } from "react-i18next";
import { useEngineStatus } from "../engine/client.ts";
import { useCanvas } from "../store/canvas.ts";

const RENDERER_LABEL: Record<string, string> = { webgpu: "WebGPU", webgl: "WebGL" };

export function StatusBar() {
  const { t } = useTranslation();
  const renderer = useCanvas((s) => s.renderer);
  const fps = useCanvas((s) => s.fps);
  const zoom = useCanvas((s) => s.zoom);
  const commands = useCanvas((s) => s.commands);
  const engine = useEngineStatus((s) => s.status);
  const percent = Math.round(zoom * 100);

  let engineText: string;
  if (engine.state === "ready") {
    engineText = t("status.engineReady", {
      version: engine.engineVersion,
      schema: engine.schemaVersion,
    });
  } else if (engine.state === "failed") {
    engineText = t("status.engineFailed");
  } else {
    engineText = t("status.engineStarting");
  }

  return (
    <footer className="nl-statusbar">
      <div className="nl-statusbar__group">
        <span data-testid="renderer">
          {renderer
            ? t("status.renderer", { name: RENDERER_LABEL[renderer] ?? renderer })
            : t("status.rendererPending")}
        </span>
        <span aria-hidden="true">·</span>
        <span data-testid="fps" className="nl-statusbar__mono">
          {t("status.fps", { fps: fps ?? "—" })}
        </span>
        <span aria-hidden="true">·</span>
        <span data-testid="engine" data-state={engine.state} role="status">
          {engineText}
        </span>
      </div>
      <div className="nl-statusbar__group">
        <button
          type="button"
          className="nl-button"
          data-variant="ghost"
          data-size="icon"
          aria-label={t("canvas.zoomOut")}
          title={t("canvas.zoomOut")}
          disabled={!commands}
          onClick={() => commands?.zoomOut()}
        >
          <ZoomOutIcon size={15} />
        </button>
        <output
          className="nl-statusbar__zoom nl-statusbar__mono"
          data-testid="zoom"
          aria-label={t("canvas.zoomLevel", { percent })}
        >
          {percent}%
        </output>
        <button
          type="button"
          className="nl-button"
          data-variant="ghost"
          data-size="icon"
          aria-label={t("canvas.zoomIn")}
          title={t("canvas.zoomIn")}
          disabled={!commands}
          onClick={() => commands?.zoomIn()}
        >
          <ZoomInIcon size={15} />
        </button>
        <button
          type="button"
          className="nl-button"
          data-variant="ghost"
          data-size="icon"
          aria-label={t("canvas.resetView")}
          title={t("canvas.resetView")}
          disabled={!commands}
          onClick={() => commands?.resetView()}
        >
          <FitIcon size={15} />
        </button>
      </div>
    </footer>
  );
}
