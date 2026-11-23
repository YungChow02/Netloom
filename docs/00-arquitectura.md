# Simulador de redes: arquitectura y plan (entrega 7.1)

> Estado: borrador para revisión. Aún no hay código. Las decisiones marcadas con **[SUPUESTO]** dependen de las preguntas de la sección 1.
> Nombre provisional del producto: **Netloom** (es un nombre de trabajo; se puede cambiar en cualquier momento).

---

## 1. Preguntas abiertas

Cada pregunta trae una respuesta por defecto. Si no me dices otra cosa, sigo con esa.

| #   | Pregunta                                                                                                                                | Por defecto                                                                                                                                                                                                             |
| --- | --------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| P1  | ¿En qué sistemas operativos debe funcionar?                                                                                             | Windows 11 primero; macOS y Linux compilan en CI desde la Fase 0, pero solo Windows se prueba a mano.                                                                                                                   |
| P2  | ¿Para quién es? (estudiantes CCNA, docentes, profesionales)                                                                             | Estudiantes y docentes de nivel CCNA. Eso decide cuánto realismo hace falta en temporizadores y en la CLI.                                                                                                              |
| P3  | ¿La CLI debe parecerse a la sintaxis que ya conocen los estudiantes (`enable`, `configure terminal`, `interface g0/0`, `ip address …`)? | Sí, con una sintaxis de estilo industria y de uso común. Los textos de ayuda, los mensajes, los nombres de modelo y los banners serán propios. No se copia nada de la documentación ni de las salidas de un fabricante. |
| P4  | ¿Además de la app de escritorio, quieres una versión web?                                                                               | No como producto, pero la arquitectura la deja casi gratis (ver 2.2). La uso internamente para las pruebas E2E.                                                                                                         |
| P5  | ¿Temporizadores reales o acelerados? (STP tarda unos 30 s en converger, ARP caduca en minutos)                                          | Tiempo virtual con valores reales y un control de velocidad (×1, ×10, "saltar a convergencia").                                                                                                                         |
| P6  | ¿Quién crea los laboratorios? ¿Hace falta un editor de actividades?                                                                     | Fase 4: un formato declarativo (JSON) más un editor sencillo dentro de la app.                                                                                                                                          |
| P7  | ¿Licencia y distribución? (código abierto, tienda, instalador firmado, autoactualización)                                               | Repositorio privado, instalador MSI/NSIS sin firmar al principio y actualizador de Tauri preparado pero apagado.                                                                                                        |
| P8  | ¿Se permite telemetría o informes de fallos?                                                                                            | No. Solo registros locales y un botón para "exportar diagnóstico".                                                                                                                                                      |
| P9  | ¿Qué es exactamente un "portátil de gama media"? Lo necesito para fijar los benchmarks.                                                 | Equipo de referencia: CPU de 4 a 6 núcleos (2022), GPU integrada, 16 GB de RAM, pantalla 1080p.                                                                                                                         |
| P10 | ¿Dónde está el repositorio y la CI?                                                                                                     | GitHub con GitHub Actions.                                                                                                                                                                                              |
| P11 | ¿Cuántas personas programan y con qué ritmo?                                                                                            | Tú más yo, entregas por fases.                                                                                                                                                                                          |

---

## 2. Arquitectura

### 2.1 Diagrama de módulos

```mermaid
flowchart LR
  subgraph Tauri["Proceso nativo (Rust · Tauri 2)"]
    FS[Persistencia<br/>abrir/guardar/autoguardado]
    REC[Recuperación<br/>tras cierre]
    LOG[Registro de errores<br/>tracing + rotación]
    EXP[Exportación PDF/PNG]
  end

  subgraph WebView["WebView (hilo principal · React 19)"]
    UI[Shell UI<br/>paneles · paleta Ctrl+K · i18n]
    DS[Sistema de diseño<br/>tokens · iconos · Motion]
    ST[Store Zustand<br/>documento + historial]
    CV[Lienzo PixiJS v8<br/>WebGPU → WebGL]
    CLI[Terminal CLI / escritorio PC<br/>solo vista]
  end

  subgraph Worker["Web Worker"]
    BR[Puente del motor<br/>mensajes tipados]
    subgraph WASM["netsim-core (Rust → WASM)"]
      SCH[Planificador de eventos<br/>tiempo virtual]
      DEV[Modelos de dispositivo]
      PROTO[Pila de protocolos<br/>L2 · L3 · L4 · L7]
      SH[Intérprete CLI]
      TR[Traza de paquetes<br/>para la línea de tiempo]
    end
  end

  UI --> ST
  ST -- "parches de topología" --> BR
  BR -- "eventos · trazas · estado de enlaces" --> CV
  BR --> CLI
  CLI -- "líneas de comando" --> BR
  BR <--> WASM
  ST <-- "invoke()" --> FS
  FS --> REC
  UI --> LOG
  CV --> EXP
```

### 2.2 Decisión clave: el motor va en WASM dentro de un Worker, no en el proceso de Tauri

El enunciado deja las dos opciones abiertas. Recomiendo **un crate de Rust puro (`netsim-core`) compilado a WebAssembly y ejecutado en un Web Worker**. Motivos:

1. **Latencia.** La línea de tiempo, los sobres animados y la CLI piden muchos mensajes pequeños. Con IPC de Tauri, cada mensaje se serializa y cruza procesos. Un Worker usa `postMessage` con transferencia de buffers y, para las posiciones de paquetes, `SharedArrayBuffer`, que es bastante más barato.
2. **Pruebas.** El mismo crate se prueba en nativo con `cargo test` y `proptest` (rápido, con cobertura `cargo-llvm-cov`), y la misma app web se puede abrir en Playwright con Chromium. Probar E2E dentro de la ventana de Tauri es más frágil.
3. **Determinismo.** El crate no conoce el reloj ni el sistema de archivos. Todo entra por la API, así que la misma entrada siempre da la misma salida.
4. **Portabilidad.** Si algún día quieres una versión web (P4), ya está hecha.

Tauri se queda con lo que de verdad necesita ser nativo: archivos, autoguardado atómico, recuperación, registros, diálogos del sistema y exportación.

**Coste de esta opción:** el código Rust en WASM no puede usar hilos sin activar COOP/COEP. Para la escala objetivo un solo hilo de simulación basta. Si más adelante hace falta paralelismo, el motor está diseñado para dividirse en "islas" (dominios de difusión independientes).

### 2.3 Reglas de determinismo del motor

- El tiempo es virtual: `u64` en nanosegundos. Nunca se lee `Date.now()` ni `Instant`.
- Hay una única cola de eventos ordenada por `(tiempo, prioridad, secuencia)`. La secuencia es un contador monótono que rompe los empates.
- Las colecciones con iteración observable usan `BTreeMap` o `IndexMap`. No se usa `HashMap` con semilla aleatoria.
- El azar (IDs de transacción DHCP, retrasos aleatorios de STP, etc.) sale de un `ChaCha8Rng` con semilla guardada en el documento.
- El modo "tiempo real" es el mismo motor con un reloj que avanza al ritmo de la pared. El modo "simulación" avanza paso a paso. No hay dos motores.
- Retroceder en la línea de tiempo funciona así: se guarda una instantánea cada N eventos y se re-simula desde la última instantánea hasta el instante pedido. Es exacto gracias al determinismo.

### 2.4 Flujo de datos y fuente de verdad

| Dato                                                  | Dueño                     | Notas                                                                                                                                                                          |
| ----------------------------------------------------- | ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Topología, configuración, posiciones, notas           | Store Zustand (documento) | Es lo que se guarda en disco y lo que cubre deshacer/rehacer.                                                                                                                  |
| Estado vivo (tablas MAC y ARP, temporizadores, colas) | Motor                     | No se guarda. Se reconstruye al abrir el archivo.                                                                                                                              |
| Configuración aplicada por CLI                        | Motor → documento         | Cada comando que cambia la configuración emite un parche hacia el store, que entra en el historial como una acción normal. Así la CLI y el panel gráfico nunca se contradicen. |
| Vista (zoom, selección, paneles)                      | Store de UI aparte        | No entra en el historial ni se mezcla con el documento.                                                                                                                        |

### 2.5 Rendimiento: cómo se cumplen las metas

| Meta                                        | Estrategia                                                                                                                                                                                                                                                                                        | Cómo se mide                                                                                                                               |
| ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| 60 FPS con 500 dispositivos y 1.000 enlaces | Un solo `Container` por capa, iconos en un atlas de texturas, enlaces dibujados en lote con `Graphics` reconstruido solo cuando algo cambia, recorte por viewport, etiquetas ocultas por debajo de cierto zoom, sobres de paquete reciclados en un pool y limitados a unos 300 visibles a la vez. | Escena de benchmark generada con semilla y Playwright midiendo `requestAnimationFrame` durante 10 s de pan y zoom. Se exige p95 ≤ 16,7 ms. |
| Clic o tecla < 50 ms                        | Interacciones del lienzo fuera de React (Pixi + refs); React solo pinta paneles; React Compiler para memoización.                                                                                                                                                                                 | Marcas de Event Timing en las pruebas E2E.                                                                                                 |
| Arranque en frío < 2 s                      | Carga diferida del WASM y de los paneles pesados; ventana mostrada en cuanto la shell está lista.                                                                                                                                                                                                 | Tiempo desde el lanzamiento del proceso hasta el primer frame, medido en CI con Windows.                                                   |
| La UI nunca se bloquea                      | Todo el cálculo vive en el Worker. Los mensajes al hilo principal se agrupan por frame.                                                                                                                                                                                                           | Prueba con 10.000 pings simultáneos que comprueba que no hay tareas largas (> 50 ms) en el hilo principal.                                 |
| Sin fugas en 2 h                            | Pools con tamaño máximo, `destroy()` explícito de recursos de Pixi, historial con tope de memoria.                                                                                                                                                                                                | Prueba de resistencia nocturna (no en cada PR): ciclo abrir → editar → simular → cerrar en bucle; el heap debe quedar estable (±10 %).     |

---

## 3. Estructura de carpetas

Monorepo con `pnpm` y un workspace de Cargo.

```
netloom/
├─ apps/
│  └─ desktop/
│     ├─ src/                       # Frontend React
│     │  ├─ app/                    # Arranque, rutas, proveedores, error boundaries
│     │  ├─ canvas/                 # PixiJS: escena, capas, cámara con inercia, guías, minimapa
│     │  │  ├─ layers/              # devices, links, packets, notes, selection
│     │  │  ├─ interaction/         # arrastre, conexión de cables, selección por marco
│     │  │  └─ renderer.ts          # init WebGPU → fallback WebGL
│     │  ├─ features/
│     │  │  ├─ palette/             # Paleta de dispositivos
│     │  │  ├─ inspector/           # Panel de configuración gráfica
│     │  │  ├─ terminal/            # Vista de la CLI (xterm-like propia)
│     │  │  ├─ pc-desktop/          # Símbolo del sistema, navegador, DHCP
│     │  │  ├─ simulation/          # Línea de tiempo, filtros, inspector OSI
│     │  │  ├─ command-palette/     # Ctrl/Cmd+K
│     │  │  ├─ onboarding/
│     │  │  └─ labs/                # (Fase 4)
│     │  ├─ store/                  # Zustand: documento, historial, UI
│     │  ├─ engine/                 # Cliente del Worker (API tipada)
│     │  ├─ worker/                 # Código del Worker que carga el WASM
│     │  ├─ i18n/                   # es.json, en.json
│     │  └─ lib/                    # utilidades sin dependencias de UI
│     ├─ src-tauri/                 # Proceso nativo: comandos, autoguardado, logs
│     ├─ e2e/                       # Playwright
│     └─ vite.config.ts
├─ crates/
│  ├─ netsim-core/                  # Motor determinista, sin I/O
│  │  └─ src/
│  │     ├─ sched/                  # Cola de eventos, reloj virtual
│  │     ├─ model/                  # Device, Port, Link, Frame, Packet
│  │     ├─ l2/                     # ethernet, arp, mac_table, (vlan, stp)
│  │     ├─ l3/                     # ipv4, icmp, routing, (rip, ospf, nat, acl)
│  │     ├─ l4/                     # (udp, tcp simplificado)
│  │     ├─ apps/                   # (dhcp, dns, http)
│  │     ├─ cli/                    # Árbol de comandos, parser, autocompletado, ayuda
│  │     ├─ trace/                  # Registro de eventos para la línea de tiempo
│  │     └─ api.rs                  # Superficie pública (comandos y eventos)
│  ├─ netsim-wasm/                  # Envoltorio wasm-bindgen
│  └─ netsim-schema/                # Tipos del documento + migraciones; genera TS
├─ packages/
│  ├─ design-system/                # Tokens, componentes base, iconos SVG propios
│  └─ schema-ts/                    # Tipos TS generados desde netsim-schema
├─ docs/                            # Este documento, ADRs, guía de contribución
├─ bench/                           # Escenas y scripts de rendimiento
└─ .github/workflows/               # CI
```

Los tipos del formato de archivo se definen **una sola vez en Rust** y se generan para TypeScript (con `ts-rs` o `specta`, lo elijo en la Fase 0). Así el motor y la UI nunca discrepan sobre el formato.

---

## 4. Modelo de datos

### 4.1 Documento guardado (`.nlt`, JSON versionado)

```ts
interface ProjectFile {
  format: "netloom-topology";
  schemaVersion: number; // entero; cada subida tiene su migración
  appVersion: string;
  meta: { id: string; title: string; createdAt: string; updatedAt: string; locale: "es" | "en" };
  sim: { seed: string; speed: number };
  devices: Record<DeviceId, Device>;
  links: Record<LinkId, Link>;
  annotations: Record<string, Annotation>; // notas y etiquetas libres
  groups: Record<string, Group>;
  lab?: LabDefinition; // Fase 4
}

interface Device {
  id: DeviceId; // ULID
  kind:
    | "pc"
    | "laptop"
    | "server"
    | "switch-l2"
    | "switch-l3"
    | "router"
    | "ap"
    | "firewall"
    | "cloud";
  model: string; // modelo propio, p. ej. "R-2P" (router de 2 puertos)
  name: string; // hostname
  position: { x: number; y: number };
  ports: Port[];
  config: DeviceConfig; // ver abajo
  powered: boolean;
}

interface Port {
  id: PortId;
  name: string; // "g0/0", "fa0/1", "eth0"
  media: "copper" | "fiber" | "serial" | "wireless";
  mac: string; // derivada de forma determinista de la semilla
  speedMbps: 10 | 100 | 1000 | 10000;
}

interface Link {
  id: LinkId;
  a: { device: DeviceId; port: PortId };
  b: { device: DeviceId; port: PortId };
  cable: "copper-straight" | "copper-cross" | "fiber" | "serial-dce-dte" | "wireless";
  // El estado (up, down, negotiating) lo calcula el motor; no se guarda.
}

// La configuración es estructurada, no texto de CLI.
// La CLI se traduce a esta estructura y "show running-config" se genera desde ella.
interface DeviceConfig {
  hostname: string;
  interfaces: Record<PortId, InterfaceConfig>;
  staticRoutes: { prefix: string; nextHop?: string; exitPort?: PortId; distance?: number }[];
  defaultGateway?: string; // hosts y switches L2
  secrets?: { enableHash?: string };
  // Fases siguientes: vlans, dhcpPools, dns, nat, acls, ospf, rip, stp…
}

interface InterfaceConfig {
  shutdown: boolean;
  description?: string;
  ipv4?: { address: string; prefixLength: number } | { dhcp: true };
  // Fase 2: mode: "access" | "trunk", accessVlan, allowedVlans, nativeVlan
}
```

**Migraciones:** cada `schemaVersion` tiene una función `migrate_vN_to_vN+1` en Rust con su prueba de "archivo antiguo → archivo nuevo". Si el archivo es más nuevo que la app, se abre en solo lectura con un aviso; nunca se corrompe.

**Autoguardado y recuperación:** cada 10 s o tras 20 cambios, Tauri escribe `<proyecto>.nlt.autosave` con escritura atómica (archivo temporal, `fsync`, renombrado). Al arrancar, si existe un autosave más reciente que el archivo, la app ofrece recuperarlo.

### 4.2 Historial (deshacer y rehacer)

- Cada acción del usuario es un **comando** con sus parches de ida y vuelta (parches de Immer) y una etiqueta legible ("Mover 3 dispositivos").
- Las acciones continuas se **fusionan**: un arrastre completo cuenta como un paso, no 200.
- **Ajuste propuesto a "ilimitado":** el historial no tiene límite de pasos, pero sí un **tope de memoria** (64 MB por defecto). Al superarlo se descartan los pasos más antiguos y se avisa una vez. Un historial sin ningún tope contradice la meta de "sin fugas en 2 horas".

### 4.3 Mensajes entre UI y motor

```ts
// UI → motor
type EngineCommand =
  | { t: "load"; doc: ProjectFile }
  | { t: "patch"; ops: TopologyPatch[] } // cambios del documento
  | { t: "cli"; device: DeviceId; session: string; line: string }
  | { t: "cli-complete"; device: DeviceId; session: string; partial: string }
  | { t: "run"; mode: "realtime" | "step"; speed?: number }
  | { t: "step"; events?: number }
  | { t: "seek"; timeNs: bigint }
  | { t: "set-filter"; protocols: ProtocolTag[] };

// motor → UI (agrupados por frame)
type EngineEvent =
  | { t: "link-state"; link: LinkId; state: "up" | "down" | "negotiating" }
  | {
      t: "packet-hop";
      id: PacketId;
      link: LinkId;
      from: DeviceId;
      startNs: bigint;
      endNs: bigint;
      proto: ProtocolTag;
    }
  | { t: "packet-drop"; id: PacketId; at: DeviceId; reason: DropReason }
  | { t: "cli-output"; session: string; text: string; prompt: string }
  | { t: "config-changed"; device: DeviceId; ops: TopologyPatch[] }
  | { t: "trace-entry"; entry: TraceEntry } // para la línea de tiempo
  | { t: "error"; code: string; detail: string };

interface TraceEntry {
  seq: number;
  timeNs: bigint;
  device: DeviceId;
  port?: PortId;
  direction: "in" | "out" | "local";
  layers: { osi: 1 | 2 | 3 | 4 | 7; name: string; fields: [string, string][] }[]; // inspector OSI
  decision: string; // texto i18n: "Dirección MAC desconocida: se reenvía por todos los puertos"
}
```

---

## 5. Sistema de diseño (resumen; se entrega completo en la Fase 0)

- **Tokens** en tres niveles: primitivos (escala de color OKLCH, espaciado en múltiplos de 4 px, radios 4/8/12/16), semánticos (`surface`, `surface-raised`, `text-muted`, `accent`, `link-up`, `link-down`, `link-negotiating`, y un color por protocolo) y de componente. Todos con valor claro y oscuro.
- **Tipografía:** Inter para la interfaz y JetBrains Mono para la CLI y el inspector, ambas embebidas. La escala respeta el tamaño de texto del sistema.
- **Vidrio con moderación:** solo en paneles flotantes (paleta de comandos, menús contextuales). Los paneles fijos son superficies sólidas, porque el desenfoque sobre un lienzo animado es caro en GPU integradas.
- **Movimiento:** 150 ms para hover y foco, 200 a 250 ms para paneles, resortes cortos al soltar y conectar. Con "reducir movimiento" activado, las transiciones pasan a fundidos de opacidad y los sobres saltan entre nodos sin interpolar.
- **Iconos propios** en SVG con trazo de 1,5 px, rasterizados a un atlas para el lienzo.
- **Colores por protocolo** validados para contraste AA contra ambos fondos y distinguibles con daltonismo; cada protocolo lleva también una forma o etiqueta para no depender solo del color.

---

## 6. Plan por fases

### Fase 0: cimientos

Monorepo, Tauri y React en marcha, sistema de diseño (tokens, tema claro y oscuro, iconos base), i18n es/en, CI (lint, formato, typecheck, pruebas de Rust y TS, build en Windows, macOS y Linux), error boundaries y registro de errores, lienzo vacío con zoom y pan con inercia, y tabla de versiones verificadas.

**Terminado cuando:** `pnpm dev` abre la app; la CI pasa en verde en los tres sistemas; el lienzo vacío va a 60 FPS; el cambio de idioma y de tema funciona sin reiniciar; un error provocado a propósito muestra un mensaje comprensible y queda registrado sin cerrar la app.

### Fase 1: MVP

Lienzo (arrastrar, soltar, seleccionar, multiselección, mover, borrar, guías magnéticas, minimapa), PC, switch L2 y router, cables de cobre directo y cruzado con autoselección, Ethernet, tabla MAC, ARP, IPv4, ICMP y rutas estáticas, CLI básica (modos, `?`, Tab, historial, `show ip interface brief`, `show mac address-table`, `show ip route`, `show arp`), símbolo del sistema en el PC (`ipconfig`, `ping`), modo simulación con sobres, reproducir, pausar, paso adelante y atrás, inspector por capas, guardar, abrir, autoguardado, recuperación, y deshacer y rehacer.

**Terminado cuando:**

- Se monta PC1 – SW1 – R1 – SW2 – PC2 en menos de 2 minutos solo con ratón, o solo con teclado.
- `ping` de PC1 a PC2 funciona, el primer intento muestra ARP en la línea de tiempo y los sobres recorren los cables correctos.
- Al quitar la ruta o apagar una interfaz, el ping falla con un motivo legible en el inspector.
- Lo mismo se puede configurar por panel o por CLI, y cada vía refleja lo que hace la otra.
- Guardar, cerrar y abrir reproduce exactamente la misma traza (prueba de determinismo).
- Matar el proceso a mitad de la edición permite recuperar el trabajo en el siguiente arranque.
- Cobertura del motor ≥ 80 %; pruebas basadas en propiedades sobre ARP y conmutación; E2E de los flujos anteriores; benchmark de 500 dispositivos y 1.000 enlaces a 60 FPS.

### Fase 2: servicios y VLAN

DHCP (servidor en router y servidor dedicado, cliente en PC), DNS, HTTP con navegador simulado, VLAN, trunk 802.1Q, router-on-a-stick, switch L3 con SVI, fibra y serial, y laptop y servidor.
**Terminado cuando:** un PC obtiene IP por DHCP y abre `http://web.lab` resuelto por DNS a través de dos VLAN enrutadas; todos los casos tienen pruebas en el motor y E2E.

### Fase 3: enrutamiento dinámico y seguridad básica

STP (802.1D y Rapid), RIPv2, OSPF de área única, NAT estático, dinámico y PAT, y ACL estándar y extendidas.
**Terminado cuando:** las topologías de referencia convergen con el mismo resultado en cada ejecución; al cortar un enlace se ve la reconvergencia en la línea de tiempo; las ACL filtran como se espera según una tabla de casos.

### Fase 4: producto

Laboratorios con objetivos verificables y puntuación, editor de actividades, plantillas, exportación a PNG, SVG y PDF, onboarding interactivo, paleta de comandos completa y pase de accesibilidad.
**Terminado cuando:** un principiante completa el tutorial sin ayuda externa (prueba con 3 personas); una auditoría con axe no muestra errores AA; todo se puede hacer con teclado.

### Fase 5: ampliación de protocolos

IPv6 (SLAAC, estático, OSPFv3 básico), EtherChannel (LACP), wireless simplificado (SSID, WPA2-PSK, asociación) y OSPF multiárea.

### Fase 6: OT/IoT y observación de seguridad

Dispositivos industriales e IoT con protocolos de estilo Modbus/TCP y Profinet simplificados, y un modo "observador" que marca tráfico sospechoso (barridos, suplantación ARP, ataques DHCP) con escenarios guiados.
**Nota:** esta fase necesita diseño propio antes de empezar; la defino cuando termine la Fase 4.

---

## 7. Ajustes que propongo al enunciado (punto 7.5)

1. **Motor en WASM dentro de un Worker en vez de en el proceso de Tauri.** Justificación en la sección 2.2.
2. **Deshacer "ilimitado" con tope de memoria.** Sin tope choca con la meta de cero fugas (4.2).
3. **Regresión visual sobre WebGL por software en CI, no sobre WebGPU.** WebGPU produce píxeles ligeramente distintos según la GPU y el driver, y eso da falsos positivos. En CI se fuerza WebGL con un renderizador por software y una tolerancia pequeña; WebGPU se prueba por funcionalidad, no por píxel.
4. **La prueba de 2 horas sin fugas va en una ejecución nocturna, no en cada cambio.** En cada PR va una versión de 5 minutos.
5. **Medir FPS en CI es orientativo.** Los runners de GitHub no tienen GPU, así que la meta de 60 FPS se valida en el equipo de referencia (P9) antes de cada entrega. En CI se vigila el tiempo de CPU por frame para detectar empeoramientos.
6. **Sobres animados con tope visible.** Con miles de paquetes por segundo no se pueden animar todos. Se animan hasta unos 300 a la vez y el resto se agrega ("+120 paquetes ICMP"), sin perder nada en la línea de tiempo.
7. **Packet Tracer 9.0 como referencia de funciones.** Lo tomo solo como lista de capacidades a cubrir. No voy a imitar su interfaz, sus iconos, los nombres de sus modelos ni sus textos.
8. **Versiones.** El enunciado fija mínimos (Tauri 2.12, Rust 1.100, React 19.3, TypeScript 7, Vite 8, Node 26 LTS). Las compruebo contra la documentación oficial al iniciar la Fase 0 y entrego la tabla del punto 7.6 con la versión exacta y la fecha. Si alguna aún no es estable (por ejemplo, el compilador nativo de TypeScript 7 o algún plugin que todavía no lo soporte), te lo digo antes de instalar y propongo la alternativa.
