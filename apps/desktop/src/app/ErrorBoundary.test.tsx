// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

vi.mock("../lib/logger.ts", () => ({ log: vi.fn(async () => {}) }));

const { initI18n } = await import("../i18n/index.ts");
const { ErrorBoundary } = await import("./ErrorBoundary.tsx");
const { log } = await import("../lib/logger.ts");

function Bomb({ explode }: { explode: boolean }) {
  if (explode) throw new Error("explosión controlada");
  return <p>contenido sano</p>;
}

function Harness() {
  const [explode, setExplode] = useState(false);
  return (
    <>
      <button type="button" onClick={() => setExplode(true)}>
        romper
      </button>
      <ErrorBoundary region="canvas" onReset={() => setExplode(false)}>
        <Bomb explode={explode} />
      </ErrorBoundary>
      <p>fuera de la región</p>
    </>
  );
}

beforeAll(async () => {
  await initI18n("es");
});

afterEach(cleanup);

describe("ErrorBoundary", () => {
  it("aísla el fallo, lo registra y permite reintentar", async () => {
    // React escribe el error capturado en la consola; se silencia para la prueba.
    const spy = vi.spyOn(console, "error").mockImplementation(() => {});
    render(<Harness />);
    expect(screen.getByText("contenido sano")).toBeTruthy();

    await act(async () => {
      fireEvent.click(screen.getByText("romper"));
    });

    const alert = screen.getByRole("alert");
    expect(alert.textContent).toContain("Algo falló en el lienzo");
    expect(alert.textContent).toMatch(/código E-[0-9A-Z]+/);
    expect(screen.getByText("fuera de la región")).toBeTruthy();
    expect(log).toHaveBeenCalledWith("error", expect.stringContaining("explosión controlada"));

    await act(async () => {
      fireEvent.click(screen.getByText("Reintentar"));
    });
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByText("contenido sano")).toBeTruthy();
    spy.mockRestore();
  });
});
