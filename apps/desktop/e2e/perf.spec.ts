import { expect, type Page, type TestInfo, test } from "@playwright/test";

/**
 * Fluidez del lienzo: fuerza a pintar en cada frame mientras se desplaza y se hace zoom
 * durante 3 s, y mide los tiempos entre frames.
 *
 * Dos modos:
 * - Con GPU (`PW_GPU=1`, en el equipo de referencia): meta real, p95 ≤ 20 ms (60 FPS con
 *   margen para la cuantización de vsync).
 * - Sin GPU (CI y headless por defecto): Chromium emula la GPU en la CPU (SwiftShader), así
 *   que los FPS miden la emulación, no la app. Aquí solo se vigila que no haya bloqueos.
 */
const GPU = !!process.env["PW_GPU"];

interface Budget {
  p95: number;
  max: number;
  minFrames: number;
}

async function measure(page: Page, info: TestInfo, label: string, budget: Budget) {
  await page.evaluate(() => window.__netloomPerf?.setContinuous(true));
  const box = await page.getByTestId("canvas").boundingBox();
  if (!box) throw new Error("sin lienzo");
  const cx = box.x + box.width / 2;
  const cy = box.y + box.height / 2;

  // Descarta los primeros frames (calentamiento).
  await page.waitForTimeout(300);
  const before = await page.evaluate(() => window.__netloomPerf?.frameTimes().length ?? 0);

  const start = Date.now();
  let i = 0;
  while (Date.now() - start < 3_000) {
    await page.mouse.move(cx, cy);
    await page.mouse.down({ button: "middle" });
    await page.mouse.move(cx + 120 * Math.sin(i), cy + 80 * Math.cos(i), { steps: 6 });
    await page.mouse.up({ button: "middle" });
    await page.mouse.wheel(0, i % 2 === 0 ? -120 : 120);
    i++;
  }

  const frames = await page.evaluate(
    (skip) => window.__netloomPerf?.frameTimes().slice(skip) ?? [],
    before,
  );
  const sorted = [...frames].sort((a, b) => a - b);
  const p95 = sorted[Math.floor(sorted.length * 0.95)] ?? Number.POSITIVE_INFINITY;
  const max = sorted.at(-1) ?? Number.POSITIVE_INFINITY;
  const renderer = await page.evaluate(() => window.__netloomPerf?.rendererName);
  const summary = `${label} mode=${GPU ? "gpu" : "software"} renderer=${renderer} frames=${frames.length} p95=${p95.toFixed(1)}ms max=${max.toFixed(1)}ms`;
  console.log(summary);
  info.annotations.push({ type: "perf", description: summary });

  expect(frames.length).toBeGreaterThanOrEqual(budget.minFrames);
  expect(p95).toBeLessThanOrEqual(budget.p95);
  expect(max).toBeLessThanOrEqual(budget.max);
}

test.use({ locale: "es-ES" });

test.beforeEach(async ({ page }) => {
  await page.goto("/");
  await expect(page.locator(".nl-canvas__host canvas")).toHaveCount(1);
  await page.waitForFunction(() => !!window.__netloomPerf && !!window.__netloom);
});

test("el lienzo vacío mantiene la fluidez al desplazarse y hacer zoom", async ({ page }, info) => {
  await measure(
    page,
    info,
    "vacío",
    GPU ? { p95: 20, max: 50, minFrames: 150 } : { p95: 100, max: 250, minFrames: 30 },
  );
});

test("500 dispositivos y 1000 cables mantienen la fluidez", async ({ page }, info) => {
  // Sin GPU esta escena solo mide el emulador de GPU por software, no la app: en el runner
  // de GitHub supera 1 s por frame. Se mide con PW_GPU=1 en el equipo de referencia.
  test.skip(!GPU, "Requiere GPU (PW_GPU=1): sin ella solo mide la emulación por software.");
  const size = await page.evaluate(() => window.__netloom?.loadBenchmark());
  expect(size).toEqual({ devices: 500, links: 1000 });
  await expect
    .poll(() => page.evaluate(() => Object.keys(window.__netloom?.doc().devices ?? {}).length))
    .toBe(500);
  // Ajusta la vista para que todo esté en pantalla (el peor caso para el dibujo).
  await page.getByRole("button", { name: "Ajustar a la vista" }).click();
  await measure(page, info, "500/1000", { p95: 20, max: 60, minFrames: 150 });
});
