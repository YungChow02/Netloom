import { expect, test } from "@playwright/test";
import {
  at,
  buildLan,
  clickDevice,
  connect,
  devices,
  dragDevice,
  links,
  ready,
  run,
} from "./helpers.ts";

test.use({ locale: "es-ES" });

test.describe("Fase 1: topología, ping y simulación", () => {
  test("monta una LAN y el ping llega 4 de 4", async ({ page }) => {
    await ready(page);
    await buildLan(page);
    const l = await links(page);
    expect(l.map((x) => x.cable)).toEqual(["copper-straight", "copper-straight"]);
    await run(page, "PC1", "ping 192.168.1.20");
    await expect(page.getByTestId("terminal-output")).toContainText(
      "4 enviados, 4 recibidos, 0 perdidos",
      { timeout: 15_000 },
    );
    // El switch aprendió las dos MAC.
    await clickDevice(page, "SW1");
    await expect(page.getByTestId("mac-table").locator("tbody tr")).toHaveCount(2, {
      timeout: 5_000,
    });
  });

  test("modo simulación: eventos, inspector por capas y retroceso", async ({ page }) => {
    await ready(page);
    await buildLan(page);
    await page.getByTestId("mode-simulation").click();
    await expect(page.getByTestId("mode-simulation")).toBeChecked();
    await run(page, "PC1", "ping -n 1 192.168.1.20");
    await page.getByTestId("tab-simulation").click();
    await page.locator(".nl-sim__speed select").selectOption("4");
    await page.getByTestId("sim-play").click();
    const reply = page.locator(".nl-events__row", {
      hasText: "Llega la respuesta de 192.168.1.20",
    });
    await expect(reply).toHaveCount(1, { timeout: 20_000 });
    await reply.click();
    await expect(page.getByTestId("osi-inspector")).toContainText("0 (echo-reply)");
    await expect(page.getByTestId("osi-inspector")).toContainText("Ethernet II");
    await page.getByTestId("sim-pause").click();
    const status = page.getByTestId("sim-status");
    const before = Number((await status.textContent())?.match(/Paso (\d+)/)?.[1]);
    await page.getByRole("button", { name: "Paso atrás" }).click();
    await expect(status).toContainText(`Paso ${before - 1}`);
    await page.getByTestId("sim-forward").click();
    await expect(status).toContainText(`Paso ${before}`);
  });

  test("deshacer, rehacer y borrar con el teclado", async ({ page }) => {
    await ready(page);
    await page.getByTestId("palette-router").click();
    await expect.poll(async () => (await devices(page)).length).toBe(1);
    await page.getByTestId("undo").click();
    await expect.poll(async () => (await devices(page)).length).toBe(0);
    await page.getByTestId("redo").click();
    await expect.poll(async () => (await devices(page)).length).toBe(1);
    await clickDevice(page, "R1");
    await page.keyboard.press("Delete");
    await expect.poll(async () => (await devices(page)).length).toBe(0);
    await page.keyboard.press("Control+z");
    await expect.poll(async () => (await devices(page)).length).toBe(1);
  });

  test("arrastrar se deshace en un solo paso", async ({ page }) => {
    await ready(page);
    await page.getByTestId("palette-pc").click();
    const start = (await devices(page))[0]?.position;
    await dragDevice(page, "PC1", 120, 60);
    const moved = (await devices(page))[0]?.position;
    expect(moved).not.toEqual(start);
    await page.getByTestId("undo").click();
    expect((await devices(page))[0]?.position).toEqual(start);
  });

  test("un cable incorrecto deja el enlace caído y lo explica", async ({ page }) => {
    await ready(page);
    await page.getByTestId("palette-pc").click();
    await page.getByTestId("palette-pc").click();
    await dragDevice(page, "PC2", 200, 0);
    await connect(page, "PC1", "PC2");
    // Entre dos PC el cable correcto es el cruzado.
    expect((await links(page))[0]?.cable).toBe("copper-cross");
    const [a, b] = [await at(page, "PC1"), await at(page, "PC2")];
    await page.mouse.click((a.x + b.x) / 2, (a.y + b.y) / 2);
    await expect(page.getByTestId("link-state")).toContainText("Activo");
    await page.getByTestId("cable-select").selectOption("copper-straight");
    await expect(page.getByTestId("link-state")).toContainText("Caído — tipo de cable incorrecto");
  });

  test("la CLI del router cambia el nombre en el documento", async ({ page }) => {
    await ready(page);
    await page.getByTestId("palette-router").click();
    await run(page, "R1", "enable");
    const input = page.getByTestId("terminal-input");
    for (const line of ["conf t", "hostname Borde", "end"]) {
      await input.fill(line);
      await input.press("Enter");
    }
    await expect(page.locator(".nl-terminal__prompt")).toHaveText("Borde#");
    await expect.poll(async () => (await devices(page))[0]?.name).toBe("Borde");
    // Tab completa y ? ayuda.
    await input.fill("sh");
    await input.press("Tab");
    await expect(input).toHaveValue("show ");
    await input.press("?");
    await expect(page.getByTestId("terminal-output")).toContainText("running-config");
  });

  test("un bucle entre switches se permite y el árbol de expansión bloquea un puerto", async ({
    page,
  }) => {
    await ready(page);
    for (let i = 0; i < 2; i++) await page.getByTestId("palette-switch-l2").click();
    await dragDevice(page, "SW2", 200, 0);
    await connect(page, "SW1", "SW2");
    await connect(page, "SW1", "SW2");
    expect(await links(page)).toHaveLength(2);
    // Uno de los dos switches es la raíz; el otro deja un puerto alternativo descartando.
    await expect
      .poll(
        async () => {
          let text = "";
          for (const sw of ["SW1", "SW2"]) {
            await clickDevice(page, sw);
            text += (await page.getByTestId("stp-table").textContent()) ?? "";
          }
          return text.match(/alternativo/g)?.length ?? 0;
        },
        { timeout: 15_000 },
      )
      .toBe(1);
  });
});

test.describe("Fase 1: archivos", () => {
  test("guardar y abrir reproduce la topología", async ({ page }) => {
    await ready(page);
    await buildLan(page);
    const downloadPromise = page.waitForEvent("download");
    await page.getByTestId("file-save").click();
    const download = await downloadPromise;
    const path = await download.path();
    expect(download.suggestedFilename()).toBe("Sin título.nlt");
    await expect(page.getByTestId("doc-title")).not.toContainText("●");

    // Documento nuevo y volver a abrir el guardado.
    await page.keyboard.press("Control+n");
    await expect.poll(async () => (await devices(page)).length).toBe(0);
    const chooser = page.waitForEvent("filechooser");
    await page.getByTestId("file-open").click();
    await (await chooser).setFiles(path);
    await expect.poll(async () => (await devices(page)).length).toBe(3);
    expect(await links(page)).toHaveLength(2);
    await run(page, "PC2", "ping -n 1 192.168.1.10");
    await expect(page.getByTestId("terminal-output")).toContainText("1 enviados, 1 recibidos", {
      timeout: 10_000,
    });
  });

  test("abrir un archivo inválido muestra un error y conserva el documento", async ({ page }) => {
    await ready(page);
    await page.getByTestId("palette-pc").click();
    await page.getByTestId("file-save").click(); // evita el diálogo de descartar
    const chooser = page.waitForEvent("filechooser");
    await page.getByTestId("file-open").click();
    await (await chooser).setFiles({
      name: "roto.nlt",
      mimeType: "application/json",
      buffer: Buffer.from('{"format":"netloom-topology","schemaVersion":99}'),
    });
    await expect(page.getByText("No se pudo abrir")).toBeVisible();
    await expect(page.getByText(/versión 99/)).toBeVisible();
    expect(await devices(page)).toHaveLength(1);
  });

  test("recupera el trabajo sin guardar tras recargar", async ({ page }) => {
    await ready(page);
    await page.getByTestId("palette-router").click();
    await page.getByTestId("palette-pc").click();
    // El autoguardado se hace cada 10 s.
    await page.waitForTimeout(11_000);
    await page.reload();
    await expect(page.getByText("Trabajo sin guardar")).toBeVisible();
    await page.getByTestId("dialog-confirm").click();
    await expect.poll(async () => (await devices(page)).length).toBe(2);
    await expect(page.getByTestId("doc-title")).toContainText("●");
  });
});
