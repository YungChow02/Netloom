import { expect, type Page } from "@playwright/test";

/** Espera a que el lienzo y el motor estén listos. */
export async function ready(page: Page): Promise<void> {
  await page.goto("/");
  await expect(page.getByTestId("engine")).toHaveAttribute("data-state", "ready");
  await page.waitForFunction(() => !!window.__netloom?.worldToClient);
}

export async function devices(page: Page) {
  return page.evaluate(() =>
    Object.values(window.__netloom?.doc().devices ?? {}).map((d) => ({
      id: d.id,
      name: d.name,
      kind: d.kind,
      position: d.position,
    })),
  );
}

export async function links(page: Page) {
  return page.evaluate(() => Object.values(window.__netloom?.doc().links ?? {}));
}

/** Coordenadas de pantalla del centro de un dispositivo por nombre. */
export async function at(page: Page, name: string): Promise<{ x: number; y: number }> {
  return page.evaluate((n) => {
    const d = Object.values(window.__netloom?.doc().devices ?? {}).find((x) => x.name === n);
    if (!d || !window.__netloom?.worldToClient) throw new Error(`no existe ${n}`);
    return window.__netloom.worldToClient(d.position.x, d.position.y);
  }, name);
}

export async function clickDevice(page: Page, name: string): Promise<void> {
  const p = await at(page, name);
  await page.mouse.click(p.x, p.y);
}

/** Arrastra un dispositivo `dx`,`dy` píxeles de pantalla. */
export async function dragDevice(page: Page, name: string, dx: number, dy: number): Promise<void> {
  const p = await at(page, name);
  await page.mouse.move(p.x, p.y);
  await page.mouse.down();
  await page.mouse.move(p.x + dx, p.y + dy, { steps: 8 });
  await page.mouse.up();
}

export async function connect(page: Page, a: string, b: string): Promise<void> {
  await page.getByRole("button", { name: /^Cable/ }).click();
  await clickDevice(page, a);
  await clickDevice(page, b);
  await page.getByRole("button", { name: /^Seleccionar/ }).click();
}

export async function setHostIp(page: Page, name: string, ip: string, gw = ""): Promise<void> {
  await clickDevice(page, name);
  await expect(page.getByTestId("device-name")).toHaveValue(name);
  await page.getByTestId("ip").fill(ip);
  await page.getByTestId("gateway").fill(gw);
  await page.getByRole("button", { name: "Aplicar" }).first().click();
}

/** Abre la consola del dispositivo y ejecuta una línea. */
export async function run(page: Page, name: string, line: string): Promise<void> {
  const p = await at(page, name);
  await page.mouse.dblclick(p.x, p.y);
  // Si el doble clic no llegó a abrir la consola (el lienzo aún repintaba), usa el botón.
  if (!(await page.getByTestId("console-device").isVisible())) {
    await clickDevice(page, name);
    await page.getByTestId("open-console").click();
  }
  const input = page.getByTestId("terminal-input");
  await expect(page.getByTestId("console-device")).toHaveValue(
    await page.evaluate(
      (n) =>
        Object.values(window.__netloom?.doc().devices ?? {}).find((x) => x.name === n)?.id ?? "",
      name,
    ),
  );
  await input.fill(line);
  await input.press("Enter");
}

/** PC1 — SW1 — PC2 en 192.168.1.0/24, separados para que se vean bien. */
export async function buildLan(page: Page): Promise<void> {
  await page.getByTestId("palette-pc").click();
  await page.getByTestId("palette-switch-l2").click();
  await page.getByTestId("palette-pc").click();
  await expect.poll(async () => (await devices(page)).length).toBe(3);
  await dragDevice(page, "PC1", -160, 0);
  await dragDevice(page, "PC2", 160, 0);
  await connect(page, "PC1", "SW1");
  await connect(page, "SW1", "PC2");
  await expect.poll(async () => (await links(page)).length).toBe(2);
  await setHostIp(page, "PC1", "192.168.1.10");
  await setHostIp(page, "PC2", "192.168.1.20");
}
