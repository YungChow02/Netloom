# Versiones verificadas (punto 7.6)

Todas comprobadas el **2026-11-23** contra la fuente oficial indicada. Las versiones están fijadas de forma exacta en `package.json`, `Cargo.toml` y `rust-toolchain.toml`.

## Herramientas

| Herramienta               | Versión                              | Mínimo pedido | Fuente                                     |
| ------------------------- | ------------------------------------ | ------------- | ------------------------------------------ |
| Rust (toolchain)          | 1.100.0 (2026-11-09), edición 2024   | 1.100         | static.rust-lang.org, canal stable         |
| rustup                    | 1.29.3                               | —             | winget `Rustlang.Rustup`                   |
| Node.js                   | 26.13.1 LTS "Lithium" (2026-11-10)   | 26 LTS        | nodejs.org/dist/index.json                 |
| pnpm                      | 12.23.0                              | —             | registro npm                               |
| Git                       | 2.56.1                               | —             | winget `Git.Git`                           |
| Visual Studio Build Tools | 2026 (18.12.1), carga de trabajo C++ | —             | winget `Microsoft.VisualStudio.BuildTools` |
| wasm-bindgen-cli          | 0.2.130                              | —             | crates.io (debe coincidir con el crate)    |
| cargo-llvm-cov            | 0.9.2                                | —             | crates.io                                  |
| Playwright Chromium       | build 1255                           | —             | `playwright install chromium`              |

## Dependencias JavaScript

| Paquete                             | Versión    | Mínimo pedido | Nota                                       |
| ----------------------------------- | ---------- | ------------- | ------------------------------------------ |
| react / react-dom                   | 19.3.1     | 19.3          |                                            |
| babel-plugin-react-compiler         | 1.0.0      | —             | React Compiler, vía su preset estable      |
| @vitejs/plugin-react                | 6.3.0      | —             |                                            |
| @rolldown/plugin-babel              | 0.3.1      | —             | ejecuta React Compiler dentro de Rolldown  |
| @babel/core                         | 8.1.3      | —             |                                            |
| typescript                          | 7.0.2      | 7             | compilador nativo, modo estricto           |
| vite                                | 8.3.8      | 8             | con Rolldown                               |
| pixi.js                             | 8.23.0     | última 8.x    | WebGPU con respaldo a WebGL                |
| motion                              | 14.14.0    | —             | importado desde `motion/react`             |
| zustand                             | 5.1.0      | —             |                                            |
| i18next                             | **27.2.4** | —             | ver nota 1                                 |
| immer                               | 11.2.10    | —             | deshacer/rehacer con parches (Fase 1)      |
| @tauri-apps/plugin-dialog           | 2.8.4      | —             | diálogos nativos de abrir/guardar (Fase 1) |
| react-i18next                       | 18.0.3     | —             |                                            |
| @tauri-apps/api                     | 2.12.5     | 2.12          |                                            |
| @tauri-apps/cli                     | 2.12.6     | 2.12          |                                            |
| @tauri-apps/plugin-log              | 2.10.2     | —             |                                            |
| vitest / @vitest/coverage-v8        | 5.1.1      | última        |                                            |
| @playwright/test                    | 1.65.1     | última        |                                            |
| jsdom                               | 31.0.1     | —             | entorno de pruebas de componentes          |
| @testing-library/react              | 16.3.3     | —             |                                            |
| @testing-library/dom                | 10.4.2     | —             |                                            |
| @biomejs/biome                      | 2.6.8      | —             | lint y formato (ver nota 2)                |
| @fontsource-variable/inter          | 5.3.0      | —             | fuentes embebidas, sin red                 |
| @fontsource-variable/jetbrains-mono | 5.3.0      | —             |                                            |
| @types/react / @types/react-dom     | 19.3.0     | —             |                                            |
| @types/node                         | 26.6.6     | —             |                                            |

## Dependencias Rust

| Crate               | Versión           | Mínimo pedido |
| ------------------- | ----------------- | ------------- |
| tauri               | 2.12.7            | 2.12          |
| tauri-build         | 2.7.6             | —             |
| tauri-plugin-log    | 2.10.2            | —             |
| tauri-plugin-dialog | 2.8.4             | —             |
| wasm-bindgen        | 0.2.130           | —             |
| serde / serde_json  | 1.0.229 / 1.0.154 | —             |
| thiserror           | 2.0.21            | —             |
| log                 | 0.4.35            | —             |
| ts-rs               | 12.0.1            | —             |
| proptest            | 1.12.0            | —             |

## GitHub Actions (CI)

| Acción                  | Versión     |
| ----------------------- | ----------- |
| actions/checkout        | v7 (7.0.1)  |
| actions/setup-node      | v7 (7.1.0)  |
| pnpm/action-setup       | v6 (6.1.1)  |
| Swatinem/rust-cache     | v2 (2.9.3)  |
| taiki-e/install-action  | v2 (2.90.8) |
| actions/upload-artifact | v7 (7.0.2)  |

## Notas

1. **i18next 27.2.4 en lugar de 27.2.5.** La 27.2.5 se publicó a las 10:23 UTC del mismo día y la protección de pnpm (antigüedad mínima de publicación) la bloqueó; en ese tiempo salió además la 27.2.6. Fijé la 27.2.4, publicada el día anterior, para no aceptar código con horas de vida. Se puede subir en la próxima revisión de dependencias.
2. **Linter.** El enunciado pide "linters y formateo automáticos" sin nombrar herramientas. Elegí Biome porque no depende de la API de JavaScript de TypeScript, que cambió con el compilador nativo de TypeScript 7. Para Rust: rustfmt y Clippy en nivel `pedantic`.
3. **React Compiler.** `@vitejs/plugin-react` 6 ofrece una opción `compiler` integrada, pero está marcada como experimental. Uso el plugin estable de Babel (`babel-plugin-react-compiler` 1.0) a través de `@rolldown/plugin-babel`.
4. **Generador aleatorio propio.** El motor no usa el crate `rand`. Implementa SplitMix64 para que una actualización de dependencias nunca cambie el resultado de una simulación guardada.
