import { AlertIcon } from "@netloom/design-system";
import { Component, type ErrorInfo, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { reportError } from "../lib/errors.ts";

export type RegionName = "canvas" | "panel" | "app";

interface Props {
  region: RegionName;
  children: ReactNode;
  /** Se llama al pulsar "Reintentar", antes de volver a montar los hijos. */
  onReset?: () => void;
}

interface State {
  errorId: string | null;
}

/**
 * Aísla una región de la interfaz: si algo dentro falla, solo esa región muestra un
 * aviso y el resto de la aplicación sigue funcionando.
 */
export class ErrorBoundary extends Component<Props, State> {
  override state: State = { errorId: null };

  static getDerivedStateFromError(): Partial<State> {
    return { errorId: "pending" };
  }

  override componentDidCatch(error: unknown, info: ErrorInfo): void {
    const report = reportError(error, `region:${this.props.region}`, { toast: false });
    if (info.componentStack) {
      reportError(`${report.id} componentStack:${info.componentStack}`, "stack", { toast: false });
    }
    this.setState({ errorId: report.id });
  }

  private readonly reset = () => {
    this.props.onReset?.();
    this.setState({ errorId: null });
  };

  override render(): ReactNode {
    if (this.state.errorId === null) return this.props.children;
    return (
      <RegionFallback
        region={this.props.region}
        errorId={this.state.errorId}
        onRetry={this.reset}
      />
    );
  }
}

function RegionFallback(props: { region: RegionName; errorId: string; onRetry: () => void }) {
  const { t } = useTranslation();
  const region = t(`errors.regions.${props.region}`);
  return (
    <div className="nl-fallback" role="alert">
      <div className="nl-fallback__card">
        <span className="nl-fallback__icon">
          <AlertIcon size={22} />
        </span>
        <h2 className="nl-fallback__title">{t("errors.regionTitle", { region })}</h2>
        <p className="nl-fallback__body">
          {t("errors.regionBody", { id: props.errorId === "pending" ? "…" : props.errorId })}
        </p>
        <button type="button" className="nl-button" data-variant="primary" onClick={props.onRetry}>
          {t("errors.retry")}
        </button>
      </div>
    </div>
  );
}
