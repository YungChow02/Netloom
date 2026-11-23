import { fileURLToPath } from "node:url";
import { expect, type Page, test } from "@playwright/test";
import { buildLan, clickDevice, devices, links, ready, run } from "./helpers.ts";

test.use({ locale: "es-ES" });

const CAMPUS = fileURLToPath(new URL("../../../examples/fase2-campus.nlt", import.meta.url));

async function openCampus(page: Page): Promise<void> {
  const chooser = page.waitForEvent("filechooser");
  await page.getByTestId("file-open").click();
  await (await chooser).setFiles(CAMPUS);
  await expect.poll(async () => (await devices(page)).length).toBe(5);
  expect(await links(page)).toHaveLength(4);
}

async function browse(page: Page, device: string, url: string): Promise<void> {
  const tab = page.getByTestId("tab-browser");
  // Pulsar la pestaña ya abierta pliega el panel.
  if ((await tab.getAttribute("aria-selected")) !== "true") await tab.click();
  await page.getByTestId("browser-device").selectOption({ label: device });
  await page.getByTestId("browser-url").fill(url);
  await page.getByTestId("browser-go").click();
}

test.describe("Fase 2: servicios, VLAN y navegador", () => {
  test("criterio de terminado: DHCP, DNS y web entre dos VLAN enrutadas", async ({ page }) => {
    test.setTimeout(90_000);
    await ready(page);
    await openCampus(page);

    // PC1 obtiene su dirección por DHCP a través del relay del switch L3.
    await clickDevice(page, "PC1");
    await expect(page.getByTestId("ip-mode-dhcp")).toBeChecked();
    await expect(page.getByTestId("dhcp-status")).toContainText(/192\.168\.10\.1[01]\//, {
      timeout: 20_000,
    });
    await expect(page.getByTestId("dhcp-status")).toContainText("192.168.20.10");

    // Abre la web por nombre desde la otra VLAN.
    await browse(page, "PC1", "http://web.lab");
    await expect(page.getByTestId("browser-page")).toContainText("Bienvenido a web.lab", {
      timeout: 15_000,
    });

    // Un nombre que no existe da un error claro, y una ruta que no existe, un 404.
    await browse(page, "PC1", "http://nada.lab");
    await expect(page.getByTestId("browser-page")).toContainText(
      "El servidor DNS no conoce ese nombre.",
      { timeout: 15_000 },
    );
    await browse(page, "Laptop1", "http://web.lab/no-existe");
    await expect(page.getByTestId("browser-page")).toContainText("HTTP 404", { timeout: 15_000 });

    // El servidor muestra las dos concesiones y la consola resuelve nombres.
    await page.getByTestId("tab-browser").click(); // pliega el panel para ver todo el lienzo
    await clickDevice(page, "Server1");
    await expect(page.getByTestId("lease-table").locator("tbody tr")).toHaveCount(2);
    await run(page, "PC1", "nslookup web.lab");
    await expect(page.getByTestId("terminal-output")).toContainText("192.168.20.10", {
      timeout: 10_000,
    });
  });

  test("las VLAN se configuran desde el inspector y aíslan los equipos", async ({ page }) => {
    await ready(page);
    await buildLan(page);
    await clickDevice(page, "SW1");
    await page.getByTestId("vlan-id").fill("10");
    await page.getByTestId("vlan-name").fill("AULA");
    await page.getByTestId("vlan-add").click();
    await expect(page.getByTestId("vlans")).toContainText("10 · AULA");
    // buildLan conecta PC1 al primer puerto libre del switch.
    await page.getByTestId("port-vlan-f0/1").selectOption("10");

    // PC1 y PC2 quedan en VLAN distintas: el ping ya no llega.
    await run(page, "PC1", "ping -n 1 192.168.1.20");
    await expect(page.getByTestId("terminal-output")).toContainText("1 enviados, 0 recibidos", {
      timeout: 15_000,
    });

    // Deshacer devuelve el puerto a la VLAN 1 y el ping vuelve a funcionar.
    await page.getByTestId("undo").click();
    // El primer eco puede perderse si aún sigue en curso el ARP fallido anterior (3 s).
    await run(page, "PC1", "ping -n 2 192.168.1.20");
    await expect(page.getByTestId("terminal-output")).toContainText(/2 enviados, [12] recibidos/, {
      timeout: 15_000,
    });
  });

  test("servidor: registros DNS y páginas desde el inspector", async ({ page }) => {
    await ready(page);
    await page.getByTestId("palette-server").click();
    await page.getByTestId("palette-pc").click();
    await expect.poll(async () => (await devices(page)).length).toBe(2);
    await clickDevice(page, "Server1");
    await expect(page.getByTestId("http-pages")).toContainText("/");
    await page.getByTestId("dns-name").fill("intranet.lab");
    await page.getByTestId("dns-addr").fill("10.0.0.5");
    await page.getByTestId("dns-add").click();
    await expect(page.getByTestId("dns-records")).toContainText("intranet.lab → 10.0.0.5");
    const cfg = await page.evaluate(
      () =>
        Object.values(window.__netloom?.doc().devices ?? {}).find((d) => d.kind === "server")
          ?.config,
    );
    expect(cfg?.dnsRecords).toEqual([{ name: "intranet.lab", address: "10.0.0.5" }]);
  });
});
