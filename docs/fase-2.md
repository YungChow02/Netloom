# Fase 2: servicios y VLAN

## Criterios de "terminado"

| Criterio (docs/00-arquitectura.md, sección 6)                                                 | Estado           | Cómo se comprobó                                                                                                                                                     |
| --------------------------------------------------------------------------------------------- | ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Un PC obtiene IP por DHCP y abre `http://web.lab`, resuelto por DNS, entre dos VLAN enrutadas | Sí               | Motor: `dhcp_dns_and_web_across_two_routed_vlans` (router-on-a-stick) y `shipped_campus_example_meets_the_done_criterion` (switch L3). E2E: "criterio de terminado…" |
| DHCP en router y en servidor dedicado, cliente en PC y portátil                               | Sí               | `router_dhcp_pool_on_the_same_segment_and_renew`, `dhcp_without_server_gives_up_and_reports`, relay en las dos pruebas anteriores                                    |
| DNS y HTTP con navegador simulado                                                             | Sí               | `names_errors_and_404` (nombre inexistente, 404, `https`, puerto cerrado, `nslookup`, ping por nombre); E2E del navegador                                            |
| VLAN y trunk 802.1Q                                                                           | Sí               | `vlans_isolate_hosts_on_the_same_switch`, `trunk_carries_only_allowed_vlans_and_native_untagged`, `changing_and_restoring_a_port_vlan_live`; E2E de VLAN             |
| Router-on-a-stick y switch L3 con SVI                                                         | Sí               | `router_on_a_stick_routes_between_vlans`, `layer3_switch_needs_ip_routing`                                                                                           |
| Fibra y serie                                                                                 | Sí               | `serial_link_between_routers_skips_arp` (TTL 126, sin ARP), `fiber_needs_fiber_ports`                                                                                |
| Portátil y servidor                                                                           | Sí               | Paleta, catálogo (`catalog.test.ts`) y E2E "servidor: registros DNS y páginas…"                                                                                      |
| Determinismo                                                                                  | Sí               | `campus_is_deterministic`                                                                                                                                            |
| Cobertura del motor ≥ 80 %                                                                    | 89,2 % de líneas | `pnpm coverage:rust` (netsim-core y netsim-schema)                                                                                                                   |
| Abrir archivos de la Fase 1                                                                   | Sí               | Migración v1 → v2 con prueba sobre un archivo real (`netsim-schema`)                                                                                                 |

## Qué incluye

**Motor**

- Tramas con etiqueta 802.1Q. Puertos de switch en modo acceso o trunk, con VLAN nativa y lista de VLAN permitidas; tabla MAC por VLAN.
- Subinterfaces de router (`g0/0.10` con `encapsulation dot1q 10`) e interfaces VLAN (SVI) en switches. El switch L3 enruta entre ellas con `ip routing`.
- UDP y un TCP simplificado (SYN, SYN-ACK, ACK con la petición, respuesta, FIN; RST si no hay servicio).
- DHCP completo (DISCOVER, OFFER, REQUEST, ACK y NAK) con pools, rangos excluidos, concesiones por MAC, 3 reintentos cada 4 s y relay con `ip helper-address`.
- DNS con registros A; los equipos resuelven nombres para `ping`, `nslookup` y el navegador.
- HTTP: el servidor sirve páginas de texto por ruta y responde 404 si no existe.
- Enlaces serie punto a punto (sin ARP) y fibra (solo entre puertos de fibra).
- Formato de archivo v2. Los archivos v1 se migran al abrirlos.

**Interfaz**

- Paleta con PC, portátil, servidor, switch, switch L3 y router (3 puertos GbE y 2 serie). El switch tiene 24 puertos de cobre y 2 de fibra.
- Pestaña **Navegador** en el panel inferior: equipo de origen, dirección y página (texto plano; la primera línea es el título). Los errores se explican: nombre desconocido, DNS sin respuesta, sin DNS, conexión rechazada, sin ruta, dirección no válida.
- Inspector:
  - **Host:** IP estática o DHCP (con la dirección, puerta de enlace y DNS obtenidos) y servidor DNS.
  - **Servidor:** pools DHCP, registros DNS y páginas web.
  - **Switch:** lista de VLAN, modo y VLAN de cada puerto, e interfaces VLAN (con relay DHCP). El switch L3 tiene además el interruptor de enrutamiento IP y rutas estáticas.
  - **Router:** subinterfaces (con relay DHCP) y pools DHCP.
  - **Tablas:** MAC con columna VLAN y concesiones DHCP.
  - **Cables:** según el medio del puerto.
- Simulación: filtros y colores para DHCP, DNS, TCP y HTTP. El inspector por capas muestra la etiqueta 802.1Q, los puertos y flags de UDP/TCP y los campos de cada aplicación.
- Ejemplo listo para abrir: [`examples/fase2-campus.nlt`](../examples/fase2-campus.nlt). Se genera con `node scripts/gen-examples.mjs` a partir del catálogo real.

## Probar el criterio a mano

1. Abre `examples/fase2-campus.nlt`.
2. Selecciona **PC1**. En unos segundos el inspector muestra `192.168.10.10/24` o `.11`, obtenida por DHCP.
3. Abre la pestaña **Navegador**, elige PC1, escribe `http://web.lab` y pulsa **Ir**.
4. Para ver el proceso paso a paso, cambia a **Simulación** y en la consola de PC1 escribe `ipconfig /renew`, o navega de nuevo.

## Decisiones que conviene conocer

1. **El relay DHCP es el camino normal entre VLAN.** El servidor elige el pool por la `giaddr` del relay. Sin relay, solo se usa la red de la interfaz que recibe la petición.
2. **La VLAN 1 existe siempre** y no se puede borrar, como en el hardware habitual.
3. **Puerto de acceso que recibe una trama etiquetada: se descarta.** Ocurre en la práctica cuando un trunk se conecta a un puerto de acceso, y el motivo aparece en la línea de tiempo.
4. **Las páginas web son texto plano.** El navegador nunca interpreta HTML, así que un archivo compartido no puede ejecutar nada.
5. **Un ARP fallido retiene 3 s los paquetes en cola.** Un ping lanzado justo después de otro fallido puede perder su primer eco aunque la red ya esté arreglada.

## Limitaciones conocidas

- **TCP simplificado:** no hay retransmisiones, ventana ni conexiones simultáneas al mismo servidor desde el mismo equipo. Basta para ver el saludo de tres vías y el cierre.
- **El navegador solo usa el puerto 80.** Un `:puerto` en la URL se ignora y `https://` se rechaza con un mensaje.
- **DNS:** solo registros A, sin caché en el cliente ni reenvío a otros servidores.
- **DHCP:** las concesiones no caducan (se liberan con `ipconfig /release`). No hay opciones aparte de máscara, puerta de enlace y DNS.
- **Trunks:**
  - Se configuran a mano (sin negociación automática).
  - Una VLAN nativa distinta en los dos extremos no se avisa.
- **Sin STP** en esta fase. Llegó en la [Fase 3](fase-3.md), que también quitó el bloqueo de bucles del editor.
- **Serie:**
  - Las interfaces serie no tienen `clock rate` ni encapsulación configurable.
  - El cable DCE-DTE funciona en ambos sentidos.
- **El inspector muestra los 26 puertos del switch** en la tabla de modos. Un filtro de "solo conectados" queda pendiente.
