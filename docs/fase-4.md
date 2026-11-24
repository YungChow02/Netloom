# Fase 4: aprendizaje, exportación y accesibilidad

## Criterios de "terminado"

| Criterio (docs/00-arquitectura.md, sección 6)                       | Estado                   | Cómo se comprobó                                                                                                                                                                                                                                      |
| ------------------------------------------------------------------- | ------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Un principiante completa el tutorial sin ayuda externa (3 personas) | Pendiente de las pruebas | El tutorial está listo y probado de punta a punta (E2E "se ofrece en el primer arranque…" y recorrido completo a mano). Las tres sesiones con personas se hacen con el [protocolo de abajo](#protocolo-de-prueba-con-3-personas)                      |
| Auditoría axe sin errores AA                                        | Sí                       | E2E "axe: sin errores WCAG A/AA…": reglas `wcag2a`, `wcag2aa`, `wcag21a` y `wcag21aa` en 11 estados (vacío, actividad comprobada y en edición, inspector, consola, paleta, exportar, atajos, conectar, plantillas y tutorial), en tema claro y oscuro |
| Todo se puede hacer con teclado                                     | Sí                       | E2E "laboratorio: empieza en 0 y llega a 100 resolviéndolo solo con teclado" (plantilla, cables, IP y comprobación sin ratón), "lienzo con teclado…" y "paleta de comandos…"                                                                          |
| Laboratorios con objetivos verificables y puntuación                | Sí                       | `tests_phase4.rs`: los objetivos aprueban y suspenden como se espera, siguen la convergencia, dan el mismo informe dos veces y no tocan la red del alumno; las plantillas empiezan sin puntos y sus soluciones sacan 100                              |
| Editor de actividades                                               | Sí                       | E2E "editor de actividades: crear un objetivo y comprobarlo"                                                                                                                                                                                          |
| Plantillas                                                          | Sí                       | 3 laboratorios y 4 ejemplos resueltos; E2E de laboratorio y de exportación                                                                                                                                                                            |
| Exportar a PNG, SVG y PDF                                           | Sí                       | `export.test.ts` (contenido del SVG, escapado, márgenes y estructura del PDF con su tabla xref) y E2E "exportar SVG, PNG y PDF" (cabecera de cada archivo descargado)                                                                                 |
| Paleta de comandos completa                                         | Sí                       | `search.test.ts` y E2E de la paleta                                                                                                                                                                                                                   |
| Abrir archivos de las fases anteriores                              | Sí                       | Migración v3 → v4 con prueba (`netsim-schema`)                                                                                                                                                                                                        |
| Cobertura del motor ≥ 80 %                                          | 88,9 % de líneas         | `pnpm coverage:rust` (netsim-core y netsim-schema; `lab.rs` 92 %)                                                                                                                                                                                     |

## Qué incluye

**Actividades (laboratorios)**

- Un proyecto puede llevar una **actividad**: título, enunciado y objetivos con puntos. Se guarda en el propio `.nlt` (formato v4).
- Tipos de objetivo: hay suficientes equipos de un tipo, dos equipos están conectados, una interfaz tiene una IP, un ping llega o no debe llegar, una página web se abre (opcionalmente con un texto) o no debe abrirse, existe una ruta (opcionalmente de un origen: C, S, R u O), un router tiene N vecinos OSPF en FULL y un switch es la raíz STP.
- Los equipos se nombran por su nombre visible, sin distinguir mayúsculas. En ping y web el destino puede ser una IP o el nombre de un equipo.
- **Comprobar** evalúa todo en el motor. Los objetivos de tráfico se prueban en una **copia** del simulador durante como mucho 20 s simulados: la red del alumno no ve ni un paquete de más, y comprobar dos veces da el mismo resultado.
- Cada objetivo dice por qué no se cumple ("PC1 no recibe respuesta de PC2", "La página se abre, pero no contiene «PAT»"…).
- **Editor**: título, enunciado, objetivos (descripción, puntos, tipo y campos, con la lista de equipos para elegir), reordenar y quitar. Cada cambio entra en el historial de deshacer.
- La pestaña **Actividad** del panel inferior muestra el enunciado, la puntuación y el estado de cada objetivo.

**Plantillas** (botón de la barra superior o paleta de comandos)

- Laboratorios: [LAN básica](../examples/lab-lan.nlt), [OSPF de área única](../examples/lab-ospf.nlt) y [ACL extendida](../examples/lab-acl.nlt). Cada uno vale 100 puntos y su solución es el ejemplo de la Fase 3 del que sale.
- Ejemplos resueltos: el campus de la Fase 2 y los tres de la Fase 3.
- Abrir una plantilla crea un proyecto nuevo (pregunta antes si hay cambios sin guardar).

**Exportar** (`Ctrl+E`)

- **SVG**: se dibuja desde el documento, no desde el lienzo, así que sale nítido a cualquier tamaño y no depende del zoom. Incluye equipos, nombres, cables con su estilo (directo, cruzado, fibra, serie) y, si se quiere, el nombre de las interfaces.
- **PNG**: el SVG rasterizado a 1×, 2× o 3×, con fondo o transparente.
- **PDF**: una página del tamaño del dibujo con la imagen incrustada. Lo escribe Netloom sin dependencias.
- Tema claro u oscuro, independiente del de la aplicación.
- En escritorio se guarda con el diálogo nativo (el proceso nativo solo acepta `.png`, `.svg` y `.pdf`). En el navegador, como descarga.

**Teclado y paleta de comandos**

- `Ctrl+K` abre la **paleta de comandos**: archivo, deshacer y rehacer, añadir cada tipo de equipo, seleccionar un equipo o abrir su consola por nombre, conectar, borrar, modo de simulación, pestañas, comprobar la actividad, zoom, tema, idioma, tutorial y atajos. La búsqueda ignora tildes y mayúsculas ("simulacion" encuentra "Modo simulación").
- Con el lienzo enfocado:
  - punto (`.`) y coma (`,`) recorren los equipos de arriba abajo y de izquierda a derecha, y la vista los sigue;
  - las flechas mueven la selección 8 unidades (40 con `Mayús`); sin selección, mueven la vista;
  - `Intro` abre la consola del equipo seleccionado;
  - `L` abre **Conectar dos equipos**, donde se eligen equipo e interfaz de cada extremo (solo las libres y del mismo medio). El cable se elige solo.
- `F1` o `?` muestran todos los **atajos**.
- Las pulsaciones seguidas de flecha se deshacen de una vez.

**Tutorial**

- Se ofrece en el primer arranque si el proyecto está vacío. También se abre con el botón **Tutorial** o desde la paleta.
- Son 9 pasos en una tarjeta flotante que no bloquea la aplicación: bienvenida, añadir un PC, un switch y otro PC, conectarlos, darles IP, hacer ping, cambiar a simulación y fin.
- Cada paso **comprueba el proyecto real** y avanza solo cuando se cumple, con un ✓. Cada uno dice también cómo hacerlo con teclado.
- Al terminar invita a seguir con un laboratorio. Cerrarlo lo marca como visto y no vuelve a salir solo.

**Accesibilidad**

- Ventanas modales con foco atrapado, `Esc` para cerrar y vuelta del foco a donde estaba.
- Paleta de comandos como combobox ARIA con `aria-activedescendant`.
- El tutorial anuncia cada paso en una región viva y lleva el foco a su título al abrirse.
- Correcciones que encontró axe en la interfaz de fases anteriores:
  - el botón de plegar el panel inferior estaba dentro de la lista de pestañas;
  - la lista de eventos vacía tenía un párrafo dentro de un `listbox`.

## Protocolo de prueba con 3 personas

**Objetivo:** que alguien que nunca ha usado un simulador de redes complete el tutorial sin ayuda.

**Participantes:** 3 personas sin experiencia previa con simuladores de redes (pueden saber qué es una IP o no). Al menos una debería usar la aplicación principalmente con teclado o con lector de pantalla, si es posible.

**Preparación**

1. Instala la última versión (MSI o NSIS de `pnpm build`) en un equipo limpio, o borra en el actual la clave `netloom.tutorialSeen` del almacenamiento local para que el tutorial vuelva a ofrecerse.
2. Ten preparado un cronómetro y esta hoja para tomar notas. No hace falta grabar, pero puedes hacerlo con permiso.

**Instrucciones para el participante** (léelas tal cual): «Vas a probar una aplicación. Al abrirla te propondrá un tutorial. Síguelo hasta el final como si estuvieras solo. Piensa en voz alta: di lo que buscas y lo que esperas que pase. Yo no puedo ayudarte; si te atascas del todo, dímelo».

**Durante la sesión**

- No ayudes ni señales nada. Si la persona dice que se rinde en un paso, anota el paso, dale la pista mínima y márcalo como "con ayuda".
- Anota en cada paso: tiempo, si lo completó solo, dudas en voz alta y errores (por ejemplo, conectar el PC al otro PC o poner las IP en redes distintas).

| Paso                | P1: tiempo / solo | P2: tiempo / solo | P3: tiempo / solo | Notas |
| ------------------- | ----------------- | ----------------- | ----------------- | ----- |
| 1. Bienvenida       |                   |                   |                   |       |
| 2. Añadir un PC     |                   |                   |                   |       |
| 3. Añadir un switch |                   |                   |                   |       |
| 4. Segundo PC       |                   |                   |                   |       |
| 5. Cables           |                   |                   |                   |       |
| 6. Direcciones IP   |                   |                   |                   |       |
| 7. Ping             |                   |                   |                   |       |
| 8. Simulación       |                   |                   |                   |       |
| 9. Fin              |                   |                   |                   |       |

**Al terminar**, pregunta: "¿Qué paso te costó más?", "¿Hubo algo que no entendiste?" y "Del 1 al 5, ¿qué tan fácil fue?".

**Criterio:** se cumple si las 3 personas llegan al paso 9 sin pistas. Si alguien necesita ayuda en un paso, se cambia el texto o la interacción de ese paso y se repite la prueba con otra persona.

## Probar a mano

1. Pulsa **Plantillas** y abre **LAN básica**. En **Actividad**, pulsa **Comprobar**: 0 de 100 y el motivo de cada objetivo.
2. Conecta los PC al switch, ponles 192.168.1.10 y 192.168.1.20 y comprueba otra vez: 100 de 100.
3. `Ctrl+E` y exporta en PNG, SVG y PDF. Abre los tres archivos.
4. Desenchufa el ratón: `Ctrl+K`, escribe "añadir router" e `Intro`; punto (`.`) para seleccionar; flechas para moverlo; `Intro` para su consola; `F1` para los atajos.

## Decisiones que conviene conocer

1. **Los objetivos se comprueban sobre una copia.** Así se pueden probar ping y web sin ensuciar la línea de tiempo ni las tablas del alumno. El coste es clonar el simulador por objetivo de tráfico, que en las topologías de clase tarda milisegundos.
2. **Un ping cuenta como "llega" si vuelve al menos una de 3 respuestas.** La primera puede perderse mientras se resuelve ARP, igual que en un equipo real.
3. **La copia avanza hasta 20 s simulados.** Basta para que un protocolo que está convergiendo termine (OSPF suele hacerlo en ese tiempo). Por eso "un ping llega" puede cumplirse justo al cargar un proyecto, aunque la tabla de rutas aún no tenga las rutas OSPF.
4. **Los equipos se identifican por nombre, no por id interno.** Así quien prepara la actividad no necesita ver el archivo. Si el alumno renombra un equipo, el objetivo lo dice ("No existe ningún equipo llamado PC1").
5. **La exportación sale del documento, no del lienzo WebGL.** No depende del zoom ni de la GPU, y el SVG es editable. La pega es que no refleja el estado en vivo (puntos verdes, sobres): es un diagrama de la topología.
6. **PDF sin dependencias.** Es un PDF 1.4 mínimo con una imagen JPEG. El texto no se puede seleccionar; para eso está el SVG.
7. **Atajos `.` y `,` para recorrer equipos.** `[` y `]` necesitan AltGr en el teclado español (que el navegador ve como Ctrl+Alt) y `Tab` no se puede quitar al foco sin crear una trampa de teclado.
8. **El tutorial no es modal.** Hay que poder usar la aplicación mientras se sigue. Se muestra arriba en el centro y no tapa la paleta ni el inspector.

## Limitaciones conocidas

- La prueba con 3 personas está pendiente: la tiene que hacer el equipo con el protocolo de arriba.
- axe no mide todo lo de WCAG: el lienzo es un `role="application"`, y su contenido se ofrece por teclado, por la paleta y por el inspector, no como árbol accesible. Un lector de pantalla no recibe una descripción del dibujo: los datos de cada equipo están en el inspector. Falta probarlo con un lector de pantalla real.
- El editor de actividades no tiene vista previa como alumno. Se puede alternar con **Listo** y **Editar**.
- La exportación no incluye las anotaciones ni los grupos (el editor aún no los crea).
