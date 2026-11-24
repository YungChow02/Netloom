import { defineConfig, devices } from "@playwright/test";

const CI = !!process.env["CI"];

/**
 * Las pruebas E2E corren contra el build web de producción (`vite preview`).
 * Es el mismo frontend que carga Tauri, sin el proceso nativo.
 */
export default defineConfig({
  testDir: "./e2e",
  fullyParallel: true,
  forbidOnly: CI,
  retries: CI ? 1 : 0,
  // En CI, un solo worker: la prueba de rendimiento no compite por CPU con las demás.
  ...(CI ? { workers: 1 } : {}),
  reporter: CI ? [["github"], ["html", { open: "never" }]] : "list",
  use: {
    baseURL: "http://localhost:4173",
    // El tutorial se ofrece en el primer arranque; las pruebas lo dan por visto (la de la
    // Fase 4 lo prueba aparte con un almacenamiento vacío).
    storageState: {
      cookies: [],
      origins: [
        {
          origin: "http://localhost:4173",
          localStorage: [{ name: "netloom.tutorialSeen", value: "1" }],
        },
      ],
    },
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
  },
  projects: [
    {
      name: "chromium",
      use: {
        ...devices["Desktop Chrome"],
        // PW_GPU=1 usa la GPU real incluso en modo headless (para medir rendimiento en el
        // equipo de referencia). Sin ella, Chromium headless renderiza por software.
        ...(process.env["PW_GPU"]
          ? {
              launchOptions: {
                args: ["--enable-gpu", "--ignore-gpu-blocklist", "--enable-unsafe-webgpu"],
              },
            }
          : {}),
      },
    },
  ],
  webServer: {
    command: "pnpm preview",
    url: "http://localhost:4173",
    reuseExistingServer: !CI,
    timeout: 60_000,
  },
});
