// Compila netsim-wasm a WebAssembly y genera los bindings JS con wasm-bindgen.
// Uso: node scripts/build-wasm.mjs [--dev]
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const dev = process.argv.includes("--dev");
const profile = dev ? "debug" : "release";
const outDir = join(root, "apps", "desktop", "src", "engine", "wasm-pkg");
const REQUIRED_BINDGEN = "0.2.130";

function run(cmd, args) {
  const result = spawnSync(cmd, args, { cwd: root, stdio: "inherit", shell: false });
  if (result.error) {
    console.error(`\nNo se pudo ejecutar "${cmd}": ${result.error.message}`);
    process.exit(1);
  }
  if (result.status !== 0) process.exit(result.status ?? 1);
}

const probe = spawnSync("wasm-bindgen", ["--version"], { encoding: "utf8" });
if (probe.error || !probe.stdout.includes(REQUIRED_BINDGEN)) {
  console.error(
    `\nSe necesita wasm-bindgen-cli ${REQUIRED_BINDGEN} (debe coincidir con el crate wasm-bindgen).\n` +
      `Instálalo con:  cargo install wasm-bindgen-cli --version ${REQUIRED_BINDGEN} --locked\n`,
  );
  process.exit(1);
}

const cargoArgs = ["build", "-p", "netsim-wasm", "--target", "wasm32-unknown-unknown"];
if (!dev) cargoArgs.push("--release");
run("cargo", cargoArgs);

const wasm = join(root, "target", "wasm32-unknown-unknown", profile, "netsim_wasm.wasm");
if (!existsSync(wasm)) {
  console.error(`\nNo se encontró ${wasm}`);
  process.exit(1);
}
mkdirSync(outDir, { recursive: true });
run("wasm-bindgen", [wasm, "--target", "web", "--out-dir", outDir, "--out-name", "netsim_wasm"]);
console.log(`\nWASM listo en ${outDir}`);
