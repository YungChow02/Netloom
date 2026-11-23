import { expect, test } from "@playwright/test";

test.describe("arranque", () => {
  test.use({ locale: "es-ES" });

  test("muestra la interfaz en español con motor y lienzo listos", async ({ page }) => {
    await page.goto("/");
    await expect(page.getByTestId("doc-title")).toHaveText("Sin título");
    await expect(page.getByTestId("engine")).toHaveAttribute("data-state", "ready");
    await expect(page.getByTestId("engine")).toContainText("Motor v0.1.0");
    await expect(page.getByTestId("renderer")).toHaveText(/Render: (WebGPU|WebGL)/);
    await expect(page.locator(".nl-canvas__host canvas")).toHaveCount(1);
    await expect(page.locator("html")).toHaveAttribute("lang", "es");
  });
});

test.describe("inglés por defecto del sistema", () => {
  test.use({ locale: "en-US" });

  test("detecta el idioma del sistema", async ({ page }) => {
    await page.goto("/");
    await expect(page.getByTestId("doc-title")).toHaveText("Untitled");
    await expect(page.locator("html")).toHaveAttribute("lang", "en");
  });
});

test.describe("preferencias en vivo", () => {
  test.use({ locale: "es-ES", colorScheme: "light" });

  test("cambia el idioma sin recargar y lo recuerda", async ({ page }) => {
    await page.goto("/");
    await page.getByTestId("language").selectOption("en");
    await expect(page.getByTestId("doc-title")).toHaveText("Untitled");
    await expect(page.locator("html")).toHaveAttribute("lang", "en");
    await page.reload();
    await expect(page.getByTestId("doc-title")).toHaveText("Untitled");
  });

  test("cambia el tema sin recargar", async ({ page }) => {
    await page.goto("/");
    const bg = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
    const light = await bg();
    await page.getByRole("radio", { name: "Oscuro" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    await expect.poll(bg).not.toBe(light);
    await page.getByRole("radio", { name: "Sistema" }).click();
    await expect(page.locator("html")).not.toHaveAttribute("data-theme", /.+/);
    await expect.poll(bg).toBe(light);
  });
});

test.describe("recuperación ante errores", () => {
  test.use({ locale: "es-ES" });

  test("un fallo en el lienzo no cierra la app y se puede reintentar", async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.goto("/");
    await expect(page.locator(".nl-canvas__host canvas")).toHaveCount(1);

    await page.getByRole("button", { name: "Probar la recuperación ante errores" }).click();
    const alert = page.getByRole("alert");
    await expect(alert).toContainText("Algo falló en el lienzo");
    await expect(alert).toContainText(/código E-[0-9A-Z]+/);
    await expect(page.locator(".nl-canvas__host canvas")).toHaveCount(0);

    // El resto de la interfaz sigue respondiendo.
    await page.getByRole("radio", { name: "Oscuro" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");

    await alert.getByRole("button", { name: "Reintentar" }).click();
    await expect(page.getByRole("alert")).toHaveCount(0);
    await expect(page.locator(".nl-canvas__host canvas")).toHaveCount(1);
    expect(errors, "no debe haber errores sin capturar").toEqual([]);
  });
});

test.describe("lienzo", () => {
  test.use({ locale: "es-ES" });

  test("zoom con teclado y botones, ajustar a la vista", async ({ page }) => {
    await page.goto("/");
    const zoom = page.getByTestId("zoom");
    await expect(zoom).toHaveText("100%");
    await page.getByTestId("canvas").focus();
    await page.keyboard.press("+");
    await expect(zoom).toHaveText("120%");
    await page.getByRole("button", { name: "Alejar" }).click();
    await expect(zoom).toHaveText("100%");
    await page.getByRole("button", { name: "Alejar" }).click();
    await expect(zoom).toHaveText("83%");
    await page.getByRole("button", { name: "Ajustar a la vista" }).click();
    await expect(zoom).toHaveText("100%");
  });

  test("zoom con la rueda hacia el cursor", async ({ page }) => {
    await page.goto("/");
    await expect(page.locator(".nl-canvas__host canvas")).toHaveCount(1);
    const box = await page.getByTestId("canvas").boundingBox();
    if (!box) throw new Error("sin lienzo");
    await page.mouse.move(box.x + box.width / 3, box.y + box.height / 3);
    await page.mouse.wheel(0, -200);
    await expect
      .poll(async () => Number.parseInt((await page.getByTestId("zoom").textContent()) ?? "0", 10))
      .toBeGreaterThan(120);
  });
});
