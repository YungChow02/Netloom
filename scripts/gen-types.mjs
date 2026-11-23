// Genera los tipos TypeScript del formato de archivo desde netsim-schema (ts-rs)
// y reescribe packages/schema-ts/src/index.ts con una exportación por tipo.
// Uso: node scripts/gen-types.mjs
import { spawnSync } from "node:child_process";
import { readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const generated = join(root, "packages", "schema-ts", "src", "generated");

// Borra los tipos anteriores para que un tipo eliminado en Rust desaparezca también aquí.
rmSync(generated, { recursive: true, force: true });

const r = spawnSync("cargo", ["test", "-p", "netsim-schema", "--features", "ts", "--quiet"], {
  cwd: root,
  stdio: "inherit",
});
if (r.error || r.status !== 0) {
  console.error(r.error?.message ?? "cargo test falló");
  process.exit(r.status ?? 1);
}

const names = readdirSync(generated)
  .filter((f) => f.endsWith(".ts"))
  .map((f) => f.slice(0, -3))
  .sort();

const body = names.map((n) => `export type { ${n} } from "./generated/${n}";`).join("\n");
writeFileSync(
  join(root, "packages", "schema-ts", "src", "index.ts"),
  `// Generado por scripts/gen-types.mjs a partir de crates/netsim-schema. No editar a mano.\n${body}\n`,
);
console.log(`${names.length} tipos generados.`);
