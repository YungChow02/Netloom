import { expect, type Page, test } from "@playwright/test";
import { clickDevice, devices, ready, run } from "./helpers.ts";

test.use({ locale: "es-ES" });

async function openTemplate(page: Page, id: string, count: number): Promise<void> {
  await page.getByTestId("open-templates").click();
  await page.getByTestId(`template-${id}`).click();
  await expect.poll(async () => (await devices(page)).length).toBe(count);
}

const output = (page: Page) => page.getByTestId("terminal-output");

test.describe("Fase 5: IPv6, EtherChannel, inalámbrico y OSPF multiárea", () => {
  test("wifi: la clave mala no asocia; corregirla en el inspector sí", async ({ page }) => {
    await ready(page);
    await openTemplate(page, "wifi", 6);
    await clickDevice(page, "Laptop2");
    const status = page.getByTestId("wireless-status");
    await expect(status).toContainText("clave incorrecta", { timeout: 10_000 });
    await clickDevice(page, "Laptop1");
    await expect(status).toContainText("Asociado a AP1");

    await clickDevice(page, "Laptop2");
    await page.getByTestId("wireless-key").fill("netloom-aula");
    await page.getByTestId("wireless-apply").click();
    await expect(status).toContainText("Asociado a AP1", { timeout: 10_000 });
    await clickDevice(page, "AP1");
    await expect(page.getByTestId("wireless-clients").locator("tr")).toHaveCount(2);

    await run(page, "Laptop2", "ipconfig /renew");
    await expect(output(page)).toContainText("192.168.10.", { timeout: 10_000 });
    await run(page, "Laptop2", "ping -n 2 192.168.10.5");
    await expect(output(page)).toContainText("2 enviados, 2 recibidos", { timeout: 15_000 });
  });

  test("EtherChannel: Po1 agrega los dos cables", async ({ page }) => {
    await ready(page);
    await openTemplate(page, "etherchannel", 4);
    await run(page, "SW1", "show etherchannel summary");
    await expect(output(page)).toContainText("Po1(SU)", { timeout: 10_000 });
    await expect(output(page)).toContainText("f0/23(P)");
    await run(page, "PC1", "ping -n 2 10.0.0.12");
    await expect(output(page)).toContainText("2 enviados, 2 recibidos", { timeout: 15_000 });
  });

  test("IPv6 multiárea: SLAAC, rutas entre áreas y ping6", async ({ page }) => {
    test.setTimeout(90_000);
    await ready(page);
    await openTemplate(page, "ipv6", 5);
    await run(page, "R3", "show ipv6 route");
    await expect(output(page)).toContainText("2001:db8:1::/64", { timeout: 30_000 });
    await run(page, "R3", "show ip route");
    await expect(output(page)).toContainText("O IA  192.168.1.0/24", { timeout: 30_000 });
    await run(page, "PC1", "ipconfig");
    await expect(output(page)).toContainText("2001:db8:1:");
    await run(page, "PC1", "ping -n 2 2001:db8:3::10");
    await expect(output(page)).toContainText("2 enviados, 2 recibidos", { timeout: 15_000 });
  });

  test("laboratorio IPv6: empieza en 0 puntos", async ({ page }) => {
    await ready(page);
    await openTemplate(page, "lab-ipv6", 4);
    await page.getByTestId("lab-check").click();
    await expect(page.getByTestId("lab-score")).toContainText("0 de 100 puntos");
    await clickDevice(page, "R1");
    await expect(page.getByTestId("ipv6-routing")).not.toBeChecked();
  });
});
