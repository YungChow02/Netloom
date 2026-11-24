import { fileURLToPath } from "node:url";
import { expect, type Page, test } from "@playwright/test";
import { at, clickDevice, devices, links, ready, run } from "./helpers.ts";

test.use({ locale: "es-ES" });

const example = (name: string) =>
  fileURLToPath(new URL(`../../../examples/${name}`, import.meta.url));

async function open(page: Page, file: string, count: number): Promise<void> {
  const chooser = page.waitForEvent("filechooser");
  await page.getByTestId("file-open").click();
  await (await chooser).setFiles(example(file));
  await expect.poll(async () => (await devices(page)).length).toBe(count);
}

/** Selecciona el cable entre dos dispositivos y lo borra desde el inspector. */
async function cut(page: Page, a: string, b: string): Promise<void> {
  const [pa, pb] = [await at(page, a), await at(page, b)];
  await page.mouse.click((pa.x + pb.x) / 2, (pa.y + pb.y) / 2);
  await expect(page.getByTestId("link-state")).toBeVisible();
  const before = (await links(page)).length;
  await page.getByRole("button", { name: "Borrar cable" }).click();
  await expect.poll(async () => (await links(page)).length).toBe(before - 1);
}

async function stpText(page: Page, sw: string): Promise<string> {
  await clickDevice(page, sw);
  return (await page.getByTestId("stp-table").textContent()) ?? "";
}

async function browse(page: Page, device: string, url: string): Promise<void> {
  const tab = page.getByTestId("tab-browser");
  if ((await tab.getAttribute("aria-selected")) !== "true") await tab.click();
  await page.getByTestId("browser-device").selectOption({ label: device });
  await page.getByTestId("browser-url").fill(url);
  await page.getByTestId("browser-go").click();
}

test.describe("Fase 3: STP, enrutamiento dinámico, ACL y NAT", () => {
  test("STP: el triángulo bloquea un puerto y reconverge al cortar un cable", async ({ page }) => {
    test.setTimeout(90_000);
    await ready(page);
    await open(page, "fase3-stp.nlt", 5);
    await clickDevice(page, "SW1");
    await expect(page.getByTestId("stp-root")).toContainText("Este switch es la raíz", {
      timeout: 10_000,
    });
    await expect
      .poll(async () => (await stpText(page, "SW2")) + (await stpText(page, "SW3")), {
        timeout: 15_000,
      })
      .toContain("descarte");

    // En modo simulación, cortar el cable de la raíz a SW2 muestra la reconvergencia.
    await page.getByTestId("mode-simulation").click();
    await cut(page, "SW1", "SW2");
    // Pasar a simulación puede abrir ya esa pestaña; pulsarla otra vez la plegaría.
    const simTab = page.getByTestId("tab-simulation");
    if ((await simTab.getAttribute("aria-selected")) !== "true") await simTab.click();
    await page.locator(".nl-sim__speed select").selectOption("4");
    await page.getByTestId("sim-play").click();
    await expect(
      page.locator(".nl-events__row", { hasText: /pasa a ser puerto|pasa a reenvío/ }).first(),
    ).toBeVisible({ timeout: 20_000 });
    await page.getByTestId("sim-pause").click();
    await page.getByTestId("mode-realtime").click();
    await expect
      .poll(async () => (await stpText(page, "SW2")) + (await stpText(page, "SW3")), {
        timeout: 15_000,
      })
      .not.toContain("descarte");
    await run(page, "PC1", "ping -n 2 10.0.0.12");
    await expect(page.getByTestId("terminal-output")).toContainText(/2 enviados, [12] recibidos/, {
      timeout: 15_000,
    });
  });

  test("OSPF: forma adyacencias, enruta y busca otro camino al cortar un cable", async ({
    page,
  }) => {
    test.setTimeout(120_000);
    await ready(page);
    await open(page, "fase3-ospf.nlt", 5);
    await clickDevice(page, "R2");
    await expect(page.getByTestId("ospf-neighbors")).toContainText("FULL", { timeout: 45_000 });
    await expect(page.getByTestId("route-table")).toContainText("O", { timeout: 15_000 });
    await expect(page.getByTestId("route-table")).toContainText("[110/");
    await run(page, "PC1", "ping -n 2 192.168.2.10");
    await expect(page.getByTestId("terminal-output")).toContainText(/2 enviados, [12] recibidos/, {
      timeout: 15_000,
    });
    await cut(page, "R2", "R3");
    await run(page, "PC1", "ping -n 3 192.168.2.10");
    await expect(page.getByTestId("terminal-output")).toContainText(/3 enviados, [123] recibidos/, {
      timeout: 20_000,
    });
  });

  test("ACL y NAT: PC1 navega con PAT y la ACL rechaza a PC2", async ({ page }) => {
    test.setTimeout(90_000);
    await ready(page);
    await open(page, "fase3-acl-nat.nlt", 5);
    await browse(page, "PC1", "http://203.0.113.10");
    await expect(page.getByTestId("browser-page")).toContainText("Has salido a Internet con PAT", {
      timeout: 15_000,
    });
    await browse(page, "PC2", "http://203.0.113.10");
    await expect(page.getByTestId("browser-page")).toContainText(
      "Una lista de acceso del camino prohíbe esta conexión.",
      { timeout: 15_000 },
    );
    await page.getByTestId("tab-browser").click();
    await clickDevice(page, "R1");
    await expect(page.getByTestId("acl-110")).toContainText(
      /deny tcp host 192\.168\.1\.11 any eq 80 \(\d+ coincidencias?\)/,
    );
    await expect(page.getByTestId("nat-table")).toContainText("192.168.1.10");
    await run(page, "R1", "show ip nat translations");
    await expect(page.getByTestId("terminal-output")).toContainText("203.0.113.1");
  });

  test("el inspector configura OSPF y una ACL en un router", async ({ page }) => {
    await ready(page);
    await page.getByTestId("palette-router").click();
    await expect.poll(async () => (await devices(page)).length).toBe(1);
    await clickDevice(page, "R1");
    await page.getByTestId("ospf-enabled").check();
    await page.getByTestId("ospf-network").fill("10.0.0.0");
    await page.getByTestId("ospf-add").click();
    await page.getByTestId("acl-name").fill("10");
    await page.getByTestId("acl-action").selectOption("deny");
    await page.getByTestId("acl-src").fill("10.0.0.5");
    await page.getByTestId("acl-add").click();
    await page.getByTestId("acl-aclIn-g0/0").selectOption("10");
    const cfg = await page.evaluate(
      () => Object.values(window.__netloom?.doc().devices ?? {})[0]?.config,
    );
    expect(cfg?.ospf?.networks).toEqual([{ address: "10.0.0.0", wildcard: "0.0.0.255", area: 0 }]);
    expect(cfg?.acls).toEqual([
      {
        name: "10",
        kind: "standard",
        entries: [
          {
            action: "deny",
            protocol: "ip",
            source: { address: "10.0.0.5", wildcard: "0.0.0.0" },
          },
        ],
      },
    ]);
    expect(cfg?.interfaces["g0/0"]?.aclIn).toBe("10");
    await run(page, "R1", "show access-lists");
    await expect(page.getByTestId("terminal-output")).toContainText("deny host 10.0.0.5");
  });
});
