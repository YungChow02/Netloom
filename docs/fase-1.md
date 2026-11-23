# Fase 1 (MVP): entrega

## Criterios de "terminado"

| Criterio (docs/00-arquitectura.md, sección 6)                           | Estado                                                 | Cómo se comprobó                                                                                                                               |
| ----------------------------------------------------------------------- | ------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| Montar PC1 – SW1 – R1 – SW2 – PC2 solo con ratón o solo con teclado     | Ratón: sí. Teclado: parcial (ver limitaciones)         | E2E `topology.spec.ts` (LAN con ratón); prueba manual en el panel del navegador                                                                |
| El ping funciona y el primer intento muestra ARP en la línea de tiempo  | Sí                                                     | E2E "monta una LAN…" y "modo simulación…"; pruebas del motor `ping_inside_a_lan`, `ping_across_a_router_decrements_ttl`                        |
| Los sobres recorren los cables correctos                                | Sí                                                     | Verificación visual (captura con el sobre ARP entre SW1 y PC2)                                                                                 |
| Sin ruta o con la interfaz apagada, el ping falla con un motivo legible | Sí                                                     | `missing_route_returns_unreachable`, `router_interfaces_start_shut_down`, decisiones traducidas en el inspector                                |
| Panel gráfico y CLI reflejan lo mismo                                   | Sí                                                     | La CLI emite `config-changed` y el documento se actualiza (E2E "la CLI del router cambia el nombre…"); el panel envía `upsert-device` al motor |
| Guardar, cerrar y abrir reproduce la misma traza                        | Sí                                                     | E2E "guardar y abrir…"; `simulation_is_deterministic`; `seeking_back_and_forward_reproduces_the_timeline`                                      |
| Matar el proceso y recuperar el trabajo                                 | Sí (navegador) / implementado (escritorio)             | E2E "recupera el trabajo sin guardar tras recargar"; pruebas Rust de `files.rs` (escritura atómica y autoguardado)                             |
| Cobertura del motor ≥ 80 %                                              | 89,3 % de líneas                                       | `cargo llvm-cov -p netsim-core -p netsim-schema`                                                                                               |
| Pruebas basadas en propiedades sobre ARP y conmutación                  | Sí                                                     | `switch_chains_always_deliver` (cadenas de 1 a 5 switches) y las de direcciones, planificador y formato                                        |
| 500 dispositivos y 1000 cables a 60 FPS                                 | Sí: p95 16,7 ms, peor frame 16,8 ms (GPU, este equipo) | E2E `perf.spec.ts` con `PW_GPU=1`                                                                                                              |

## Qué incluye

**Motor (Rust, `crates/netsim-core`)**

- Direcciones MAC/IPv4, prefijos y máscaras; tramas Ethernet, ARP, IPv4 e ICMP (eco, destino inaccesible, TTL agotado) con desglose por capas OSI.
- Enlaces con estados activo, caído (con motivo) y negociando; reglas de cable directo y cruzado (MDI/MDI-X).
- Switch: aprendizaje de MAC con caducidad, reenvío, inundación y filtrado.
- Host: pila IP con puerta de enlace; caché ARP con reintentos (3) y cola de paquetes pendientes.
- Router: coincidencia más larga, distancia administrativa, rutas estáticas por siguiente salto o por interfaz (con resolución recursiva), TTL y errores ICMP.
- Ping de escritorio (4 ecos, 1 s, 2 s de espera) y de equipo de red (5 ecos, `!` `.` `U` `T`).
- Consola de router y switch dirigida por una tabla de comandos (abreviaturas, ayuda, autocompletado, modos) y símbolo del sistema en los PC. Mensajes en español e inglés.
- Línea de tiempo con retroceso exacto: punto de control al entrar en simulación y re-simulación determinista.

**Interfaz**

- Lienzo PixiJS con dibujo bajo demanda: dispositivos, cables (los cruzados con trazo discontinuo), puntos de estado en cada extremo, nombres de puerto a partir del 115 % de zoom, selección, marco de selección, guías magnéticas al mover, minimapa navegable.
- Paleta con arrastrar y soltar o clic; herramienta Cable con elección automática de puertos y cable.
- Inspector: nombre, encendido, IP/máscara/puerta de enlace validadas en vivo, interfaces de router, rutas estáticas, tablas MAC/ARP/rutas en vivo, tipo de cable con el recomendado marcado.
- Consola con historial, Tab, `?` inmediato, Ctrl+C.
- Simulación: reproducir, pausar, paso adelante y atrás, velocidad, filtro por protocolo, lista de eventos virtualizada, inspector por capas.
- Archivo: nuevo, abrir (validado por el motor), guardar, guardar como, autoguardado cada 10 s o 20 cambios, recuperación al arrancar.
- Deshacer y rehacer ilimitados con tope de memoria de 64 MB; un arrastre cuenta como un paso.

## Decisiones que conviene conocer

1. **Bucles de capa 2.** Sin STP (Fase 3), un segundo camino entre switches provocaría una tormenta de difusión infinita. El editor lo impide y lo explica. Al llegar STP se quitará la restricción.
2. **Puertos de router apagados por defecto**, como en el hardware real. El panel y `no shutdown` los encienden. Es un tropiezo habitual de principiantes y forma parte de lo que se aprende.
3. **El cable incorrecto deja el enlace caído** (no hay auto-MDIX). La herramienta Cable elige el correcto; cambiarlo a mano sirve para practicar.
4. **Tiempo de simulación**: cada cable tarda 1 ms virtual. En simulación, 1 ms virtual dura 0,7 s reales a velocidad 1×, y el tiempo sin tráfico se salta.
5. **La CLI usa las palabras clave habituales del sector** (para que lo aprendido sirva fuera), pero los textos de ayuda, mensajes y formatos de salida son propios.

## Limitaciones conocidas

- **Edición solo con teclado incompleta:** se puede añadir (Tab hasta la paleta e Intro), seleccionar todo, borrar, deshacer, hacer zoom y desplazar, pero aún no hay forma de elegir un dispositivo concreto ni de crear un cable sin ratón. Queda para la paleta de comandos (Ctrl+K, Fase 4).
- **Recuperación en escritorio:** la escritura atómica y el autoguardado están probados en Rust, pero el flujo completo "matar el proceso → reabrir → recuperar" solo se ha probado en el navegador (E2E), no con la app de escritorio.
- **Archivos de una versión futura** se rechazan con un mensaje claro; todavía no se abren en solo lectura.
- **Retroceder** solo llega hasta el momento en que se entró en modo simulación.
- **Nombres de puerto** solo en el lienzo a partir del 115 % de zoom; con miles de cables se crean bajo demanda.
- **Elección de puerto:** la herramienta Cable usa el primer puerto libre; elegir uno concreto llegará con un menú de puertos.
- **Benchmark:** la escena de 500/1000 es una rejilla de switches con bucles (solo mide dibujo; no se debe generar tráfico en ella).
- **Rendimiento en CI:** sin GPU solo se vigilan bloqueos; los 60 FPS se miden con `PW_GPU=1` en el equipo de referencia.
- **macOS y Linux** no se han probado a mano; la CI los compila y prueba cuando el repositorio tenga remoto.
