import { expect, test } from "@playwright/test";

/**
 * Fluidez del lienzo: fuerza a pintar en cada frame mientras se desplaza y se hace zoom
 * durante 3 s, y mide los tiempos entre frames.
 *
 * Dos modos:
 * - Con GPU (`PW_GPU=1`, en el equipo de referencia): meta real, p95 ≤ 20 ms (60 FPS con
 *   margen para la cuantización de vsync).
 * - Sin GPU (CI y headless por defecto): Chromium emula la GPU en la CPU (SwiftShader), así
 *   que los FPS miden la emulación, no la app. Aquí solo se vigila que no haya bloqueos:
 *   ningún frame > 250 ms y p95 ≤ 100 ms.
 */
const GPU = !!process.env["PW_GPU"];
const P95_BUDGET_MS = GPU ? 20 : 100;
const MAX_FRAME_MS = 250;
const MIN_FRAMES = GPU ? 150 : 30;

test("el lienzo vacío mantiene la fluidez al desplazarse y hacer zoom", async ({ page }, info) => {
  await page.goto("/");
  await expect(page.locator("canvas")).toHaveCount(1);
  await page.waitForFunction(() => !!window.__netloomPerf);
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
    await page.mouse.down();
    await page.mouse.move(cx + 120 * Math.sin(i), cy + 80 * Math.cos(i), { steps: 6 });
    await page.mouse.up();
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
  const summary = `mode=${GPU ? "gpu" : "software"} renderer=${renderer} frames=${frames.length} p95=${p95.toFixed(1)}ms max=${max.toFixed(1)}ms`;
  console.log(summary);
  info.annotations.push({ type: "perf", description: summary });

  expect(frames.length).toBeGreaterThanOrEqual(MIN_FRAMES);
  expect(p95).toBeLessThanOrEqual(P95_BUDGET_MS);
  expect(max).toBeLessThanOrEqual(MAX_FRAME_MS);
});
