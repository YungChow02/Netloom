import { readFile } from "node:fs/promises";
import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";
import { devices, links, ready } from "./helpers.ts";

test.use({ locale: "es-ES" });

/** Ejecuta una acción de la paleta de comandos solo con teclado. */
async function command(page: Page, query: string): Promise<void> {
  await page.keyboard.press("Control+K");
  const input = page.getByTestId("palette-input");
  await expect(input).toBeFocused();
  await input.fill(query);
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("palette")).toBeHidden();
}

/** Nombre del único dispositivo seleccionado (o null). */
function selectedName(page: Page): Promise<string | null> {
  return page.evaluate(() => {
    const h = window.__netloom;
    const sel = h?.selection() ?? [];
    return sel.length === 1 ? (h?.doc().devices[sel[0] ?? ""]?.name ?? null) : null;
  });
}

async function openLab(page: Page, id: string): Promise<void> {
  await page.getByTestId("open-templates").click();
  await page.getByTestId(`template-${id}`).click();
  await expect(page.getByTestId("lab-check")).toBeVisible();
}

/** Auditoría axe (WCAG 2.1 A y AA) del estado actual. */
async function audit(page: Page, label: string): Promise<void> {
  // Con las ventanas aún entrando (opacidad < 1) el contraste medido sería falso.
  await page.waitForTimeout(450);
  const r = await new AxeBuilder({ page })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"])
    .analyze();
  const summary = r.violations.map(
    (v) => `${v.id} (${v.impact}): ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`,
  );
  expect(summary, `${label}\n${summary.join("\n")}`).toEqual([]);
}

test.describe("Fase 4: actividades, exportación, teclado y accesibilidad", () => {
  test("laboratorio: empieza en 0 y llega a 100 resolviéndolo solo con teclado", async ({
    page,
  }) => {
    test.setTimeout(90_000);
    await ready(page);
    await command(page, "plantillas");
    // El foco empieza en el primer laboratorio (LAN básica).
    await expect(page.getByTestId("template-lab-lan")).toBeFocused();
    await page.keyboard.press("Enter");
    await expect.poll(async () => (await devices(page)).length).toBe(3);
    await expect(page.getByTestId("lab-check")).toBeVisible();

    await page.getByTestId("lab-check").focus();
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("lab-score")).toContainText("0 de 100 puntos");
    await expect(page.getByTestId("goal-ping")).toHaveAttribute("data-state", "fail");

    // Cables: L abre el diálogo de conexión desde el lienzo.
    await command(page, "ir al lienzo");
    await expect(page.getByTestId("canvas")).toBeFocused();
    for (const pc of ["PC1", "PC2"]) {
      await page.keyboard.press("l");
      await expect(page.getByTestId("connect-a")).toBeFocused();
      await page.getByTestId("connect-a").selectOption({ label: pc });
      await page.getByTestId("connect-b").selectOption({ label: "SW1" });
      await page.getByTestId("connect-run").focus();
      await page.keyboard.press("Enter");
      await expect(page.getByTestId("connect")).toBeHidden();
      await page.getByTestId("canvas").focus();
    }
    await expect.poll(async () => (await links(page)).length).toBe(2);

    // Direcciones: «.» recorre los equipos y el inspector muestra el seleccionado.
    for (const [pc, ip] of [
      ["PC1", "192.168.1.10"],
      ["PC2", "192.168.1.20"],
    ] as const) {
      await page.getByTestId("canvas").focus();
      for (let i = 0; i < 4 && (await selectedName(page)) !== pc; i++) {
        await page.keyboard.press(".");
      }
      await expect(page.getByTestId("device-name")).toHaveValue(pc);
      await page.getByTestId("ip").focus();
      await page.keyboard.type(ip);
      await page.keyboard.press("Enter");
    }

    await command(page, "comprobar la actividad");
    await expect(page.getByTestId("lab-score")).toContainText("100 de 100 puntos", {
      timeout: 15_000,
    });
  });

  test("editor de actividades: crear un objetivo y comprobarlo", async ({ page }) => {
    await ready(page);
    await page.getByTestId("palette-pc").click();
    await page.getByTestId("palette-pc").click();
    await command(page, "mostrar actividad");
    await page.getByTestId("lab-create").click();
    await page.getByTestId("lab-title").fill("Mi práctica");
    await page.getByTestId("lab-add-goal").click();
    await page.getByTestId("lab-done").click();
    await expect(page.getByText("Mi práctica")).toBeVisible();
    await page.getByTestId("lab-check").click();
    await expect(page.getByTestId("lab-score")).toContainText("de 10 puntos");
    // El documento guarda la actividad y deshacer la quita.
    expect(await page.evaluate(() => window.__netloom?.doc().lab?.title)).toBe("Mi práctica");
  });

  test("exportar SVG, PNG y PDF", async ({ page }) => {
    await ready(page);
    await openLab(page, "lab-acl");
    for (const [format, head] of [
      ["svg", "<svg"],
      ["png", "\u0089PNG"],
      ["pdf", "%PDF-1.4"],
    ] as const) {
      await page.keyboard.press("Control+E");
      await page.getByTestId(`export-format-${format}`).check();
      const download = page.waitForEvent("download");
      await page.getByTestId("export-run").click();
      const d = await download;
      expect(d.suggestedFilename()).toMatch(new RegExp(`\\.${format}$`));
      const bytes = await readFile((await d.path()) ?? "");
      expect(bytes.subarray(0, head.length).toString("latin1")).toBe(head);
      if (format === "svg") expect(bytes.toString("utf8")).toContain(">Server1</text>");
      await expect(page.getByTestId("export")).toBeHidden();
    }
  });

  test("paleta de comandos: buscar sin tildes, flechas e Intro", async ({ page }) => {
    await ready(page);
    await page.keyboard.press("Control+K");
    await page.getByTestId("palette-input").fill("anadir router");
    await expect(page.getByTestId("palette").getByRole("option", { selected: true })).toHaveText(
      "Añadir Router",
    );
    await page.keyboard.press("Enter");
    await expect.poll(async () => (await devices(page)).map((d) => d.kind)).toEqual(["router"]);
    await page.keyboard.press("Control+K");
    await page.getByTestId("palette-input").fill("zzzz");
    await expect(page.getByText("Ninguna acción coincide")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("palette")).toBeHidden();
    await page.keyboard.press("F1");
    await expect(page.getByTestId("shortcuts")).toContainText("Atajos de teclado");
  });

  test("lienzo con teclado: recorrer, mover y deshacer", async ({ page }) => {
    await ready(page);
    await command(page, "añadir pc");
    await command(page, "añadir switch");
    await command(page, "ir al lienzo");
    // Tras añadir SW1 queda seleccionado: «,» va al anterior (PC1) y «.» vuelve a SW1.
    await page.keyboard.press(",");
    await expect.poll(() => selectedName(page)).toBe("PC1");
    await page.keyboard.press(".");
    await expect.poll(() => selectedName(page)).toBe("SW1");
    const pos = async () => (await devices(page)).find((d) => d.name === "SW1")?.position;
    const start = await pos();
    await page.keyboard.press("Shift+ArrowDown");
    await page.keyboard.press("ArrowDown");
    expect(await pos()).toEqual({ x: start?.x, y: (start?.y ?? 0) + 48 });
    await page.keyboard.press("Control+Z");
    expect(await pos()).toEqual(start);
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("terminal-input")).toBeVisible();
  });

  test("axe: sin errores WCAG A/AA en los estados principales (claro y oscuro)", async ({
    page,
  }) => {
    test.setTimeout(120_000);
    for (const scheme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme: scheme });
      await ready(page);
      await audit(page, `${scheme}: vacío`);
      await openLab(page, "lab-lan");
      await page.getByTestId("lab-check").click();
      await expect(page.getByTestId("lab-score")).toContainText("de 100 puntos");
      await audit(page, `${scheme}: actividad comprobada`);
      await page.getByTestId("lab-edit").click();
      await audit(page, `${scheme}: editor de actividad`);
      await page.getByTestId("lab-done").click();
      await page.getByTestId("canvas").focus();
      await page.keyboard.press(".");
      await audit(page, `${scheme}: inspector`);
      await page.keyboard.press("Enter");
      await audit(page, `${scheme}: consola`);
      for (const [open, id] of [
        ["Control+K", "palette"],
        ["Control+E", "export"],
        ["F1", "shortcuts"],
      ] as const) {
        await page.keyboard.press(open);
        await expect(page.getByTestId(id)).toBeVisible();
        await audit(page, `${scheme}: ${id}`);
        await page.keyboard.press("Escape");
        await expect(page.getByTestId(id)).toBeHidden();
      }
      await page.getByTestId("canvas").focus();
      await page.keyboard.press("l");
      await audit(page, `${scheme}: conectar`);
      await page.keyboard.press("Escape");
      await page.getByTestId("open-templates").click();
      await audit(page, `${scheme}: plantillas`);
      await page.keyboard.press("Escape");
      await page.getByTestId("open-tutorial").click();
      await audit(page, `${scheme}: tutorial`);
      await page.getByTestId("tutorial-close").click();
    }
  });
});

test.describe("Fase 4: tutorial", () => {
  test.use({ storageState: { cookies: [], origins: [] } });

  test("se ofrece en el primer arranque, avanza solo y no vuelve tras cerrarlo", async ({
    page,
  }) => {
    await ready(page);
    const card = page.getByTestId("tutorial");
    await expect(card).toHaveAttribute("data-step", "welcome");
    await expect(page.getByRole("heading", { name: /bienvenida/ })).toBeFocused();
    await page.getByTestId("tutorial-next").click();
    await expect(card).toHaveAttribute("data-step", "pc");
    await command(page, "añadir pc");
    await expect(card).toHaveAttribute("data-step", "switch");
    await command(page, "añadir switch");
    await expect(card).toHaveAttribute("data-step", "pc2");
    await page.getByTestId("tutorial-close").click();
    await expect(card).toBeHidden();
    await page.reload();
    await expect(page.getByTestId("engine")).toHaveAttribute("data-state", "ready");
    await expect(card).toBeHidden();
  });
});
