# Netloom

Simulador visual de redes de escritorio: arrastra dispositivos, conéctalos, configúralos y observa cómo viajan los paquetes.

> **Estado: Fase 1 (MVP).** PC, switch y router; cables con autoselección; Ethernet, ARP, IPv4, ICMP y rutas estáticas; consola CLI y símbolo del sistema; modo simulación con sobres animados, línea de tiempo e inspector por capas; guardar, abrir, autoguardado y deshacer/rehacer. Detalle y limitaciones en [docs/fase-1.md](docs/fase-1.md); plan completo en [docs/00-arquitectura.md](docs/00-arquitectura.md).

## Primeros pasos en la app

1. Arrastra un **PC**, un **switch** y otro **PC** desde la izquierda (o haz clic para añadirlos en el centro).
2. Elige la herramienta **Cable** (`C`) y haz clic en dos dispositivos: se eligen los puertos libres y el cable correcto.
3. Selecciona cada PC y pon su **dirección IPv4** en el panel derecho.
4. Haz doble clic en un PC para abrir su **consola** y escribe `ping 192.168.1.20`.
5. Cambia a **Simulación** (arriba), repite el ping y pulsa ▶ para ver los paquetes viajar. Haz clic en un evento para ver el paquete por capas.

### Atajos

| Atajo                                 | Acción                              |
| ------------------------------------- | ----------------------------------- |
| `V` / `C`                             | Herramienta Seleccionar / Cable     |
| `Supr`                                | Borrar la selección                 |
| `Ctrl+A`                              | Seleccionar todo                    |
| `Ctrl+Z`, `Ctrl+Y`                    | Deshacer, rehacer                   |
| `Ctrl+S`, `Ctrl+Mayús+S`              | Guardar, guardar como               |
| `Ctrl+O`, `Ctrl+N`                    | Abrir, nuevo                        |
| Rueda, `+` `-` `0`                    | Zoom, ajustar a la vista            |
| Botón central o `Espacio` + arrastrar | Desplazar la vista                  |
| Arrastrar en vacío                    | Selección por marco (`Mayús` añade) |

### Consola de routers y switches

Modos usuario (`R1>`), privilegiado (`R1#`), configuración (`R1(config)#`) e interfaz (`R1(config-if)#`). Se aceptan abreviaturas (`conf t`, `sh ip int br`, `int g0/0`), `?` muestra la ayuda al instante y `Tab` completa.

`enable` · `disable` · `configure terminal` · `hostname <nombre>` · `interface <iface>` · `ip address <ip> <máscara>` · `[no] shutdown` · `description <texto>` · `ip route <red> <máscara> <siguiente-salto|iface>` · `no ip route …` · `ping <ip>` · `show ip interface brief` · `show ip route` · `show arp` · `show mac address-table` · `show running-config` · `do <comando>` · `end` · `exit`

En los PC: `ipconfig` · `ping <ip> [-n N]` · `arp -a` · `arp -d` · `help` · `cls`.

## Requisitos

| Herramienta      | Versión                                                                                                 |
| ---------------- | ------------------------------------------------------------------------------------------------------- |
| Node.js          | 26.13.1 LTS o superior                                                                                  |
| pnpm             | 12.23.0                                                                                                 |
| Rust             | 1.100.0 (se instala solo con `rust-toolchain.toml`)                                                     |
| wasm-bindgen-cli | 0.2.130                                                                                                 |
| Windows          | Visual Studio Build Tools con la carga de trabajo C++ y WebView2                                        |
| Linux            | `libwebkit2gtk-4.1-dev build-essential libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev` |

Instalación de las herramientas en Windows:

```powershell
winget install Git.Git OpenJS.NodeJS.LTS Rustlang.Rustup
winget install Microsoft.VisualStudio.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
npm install -g pnpm@12.23.0
cargo install wasm-bindgen-cli --version 0.2.130 --locked
```

## Ejecutar

```powershell
pnpm install
pnpm dev          # app de escritorio (Tauri) con recarga en caliente
pnpm dev:web      # solo el frontend en el navegador: http://localhost:1420
pnpm build        # binario de release e instaladores
```

`pnpm dev` compila primero el motor a WebAssembly (`pnpm build:wasm`).

## Comprobar

```powershell
pnpm lint             # Biome + rustfmt + Clippy (pedantic, -D warnings)
pnpm typecheck        # TypeScript 7 en modo estricto
pnpm test             # Rust (cargo test) + Vitest
pnpm coverage:rust    # cobertura del motor; falla por debajo del 80 %
pnpm test:e2e         # Playwright sobre el build de producción (requiere pnpm build:web)
pnpm gen:types        # regenera los tipos TS del formato desde Rust
```

Para medir rendimiento con la GPU real en modo headless:

```powershell
$env:PW_GPU = "1"; pnpm --filter @netloom/desktop exec playwright test perf --workers=1
```

## Estructura

```
apps/desktop/          Frontend React + proceso nativo Tauri (src-tauri/)
crates/netsim-core/    Motor determinista: reloj virtual, planificador de eventos, PRNG
crates/netsim-schema/  Formato de archivo .nlt: tipos, migraciones, validación
crates/netsim-wasm/    Bindings WebAssembly del motor para el Web Worker
packages/design-system Tokens (claro/oscuro), estilos base, iconos propios
packages/schema-ts/    Tipos TS generados desde netsim-schema (no editar a mano)
docs/                  Arquitectura, plan por fases, versiones verificadas
```

## Uso del lienzo

| Acción            | Ratón / trackpad                                     | Teclado (con el lienzo enfocado) |
| ----------------- | ---------------------------------------------------- | -------------------------------- |
| Desplazar         | Arrastrar (botón izquierdo o central), Mayús + rueda | Flechas (Mayús = ×4)             |
| Zoom              | Rueda o pellizco, hacia el cursor                    | `+` / `-`                        |
| Restablecer vista | Botón ⛶ de la barra de estado                        | `0`                              |

El botón con el icono de insecto, en la barra superior, provoca un error de prueba en el lienzo para comprobar que la aplicación se recupera sin cerrarse.

## Registros

En la app de escritorio, los errores se escriben en `netloom.log`, que rota a 5 MB y conserva 5 archivos, dentro de la carpeta de logs de la app:

- Windows: `%LOCALAPPDATA%\app.netloom.desktop\logs`
- macOS: `~/Library/Logs/app.netloom.desktop`
- Linux: `~/.local/share/app.netloom.desktop/logs`

Cada error mostrado al usuario lleva un código (`E-XXXXXXX`) que también aparece en el log.
