# Fase 5: ampliación de protocolos

El plan (docs/00-arquitectura.md, sección 6) no fija un criterio de "terminado" para esta fase. Este es el que propongo y cómo se ha comprobado:

## Criterios de "terminado" (propuestos)

| Criterio                                                                                       | Estado | Cómo se comprobó                                                                                                                                                   |
| ---------------------------------------------------------------------------------------------- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Un PC se autoconfigura con SLAAC y hace ping por IPv6 a otro a través de routers               | Sí     | `tests_phase5.rs` (SLAAC, ping6 y descubrimiento de vecinos) y E2E "IPv6 multiárea: SLAAC, rutas entre áreas y ping6"                                              |
| OSPFv3 aprende rutas sobre direcciones de enlace local                                         | Sí     | `ospfv3_learns_routes_over_link_local_next_hops` y el ejemplo `fase5-ipv6.nlt`                                                                                     |
| OSPF multiárea: el ABR anuncia rutas entre áreas (`O IA`) y un área distinta no forma vecindad | Sí     | `multi_area_ospf_installs_inter_area_routes_through_the_abr`, `ospf_area_mismatch_blocks_the_adjacency`                                                            |
| EtherChannel con LACP: STP ve un solo puerto y la caída de un cable no reconverge el árbol     | Sí     | `lacp_bundles_both_links_and_stp_sees_one_port`, `losing_a_member_keeps_the_channel_without_stp_reconvergence`, E2E "EtherChannel: Po1 agrega los dos cables"      |
| Wifi: con la clave buena se asocia y navega; con la mala, no; fuera de alcance se desasocia    | Sí     | Pruebas de asociación WPA2, clave incorrecta, red abierta contra WPA2, alcance y SSID; E2E "wifi: la clave mala no asocia; corregirla en el inspector sí"          |
| Todo se configura desde la CLI y desde el inspector                                            | Sí     | `ipv6_cli_commands_and_running_config`, `channel_group_from_the_cli`, `ospf_areas_from_the_cli` y las secciones IPv6, EtherChannel y Red inalámbrica del inspector |
| Laboratorios pueden pedir IPv6, EtherChannel y asociación inalámbrica                          | Sí     | `phase5_lab_checks` y el laboratorio `lab-ipv6.nlt` (empieza en 0 y su solución saca 100)                                                                          |
| Los archivos de fases anteriores se abren                                                      | Sí     | Migración v4 → v5 con prueba (`netsim-schema`)                                                                                                                     |
| Cobertura del motor ≥ 80 %                                                                     | Sí     | `pnpm coverage:rust`: 88,5 % de líneas                                                                                                                             |

## Qué incluye

**IPv6**

- Direcciones fijas, EUI-64 (`/64`) y SLAAC. La de enlace local (`fe80::`) se genera sola a partir de la MAC.
- Descubrimiento de vecinos (NS/NA) y de routers (RS/RA). El router anuncia los prefijos de sus interfaces si tiene `ipv6 unicast-routing`; los hosts toman de ahí su dirección y su puerta de enlace.
- Rutas estáticas (`ipv6 route`), ping por IPv6 desde routers y hosts, y OSPFv3 (`ipv6 router ospf`, `ipv6 ospf <proceso> area <n>`) con vecinos por enlace local.
- CLI: `ipv6 unicast-routing` · `ipv6 address <dir>/<len> [eui-64]` · `ipv6 address autoconfig` · `ipv6 enable` · `ipv6 route <prefijo> <siguiente-salto>` · `ipv6 router ospf <n>` · `ipv6 ospf <n> area <a>` · `show ipv6 interface brief` · `show ipv6 route` · `show ipv6 neighbors` · `show ipv6 ospf neighbor`.

**OSPF multiárea**

- `network … area <n>` acepta cualquier área (número o formato con puntos). Un router con interfaces en el área 0 y en otra es ABR y resume cada área hacia las demás: las rutas aparecen como `O IA`.
- Dos vecinos con áreas distintas en el mismo enlace no forman adyacencia, y la traza lo explica.

**EtherChannel (LACP)**

- `channel-group <1-64> mode active|passive|on`. Con LACP, los extremos negocian y los puertos se agregan (P); `passive` con `passive` se queda en individual (I); un puerto con otra configuración (por ejemplo, otra VLAN) queda suspendido (s).
- STP trata el grupo como un solo puerto (`Po1`). Si cae un cable, el tráfico sigue por los demás sin cambio de topología.
- `show etherchannel summary`.

**Red inalámbrica simplificada**

- Nuevo equipo: **punto de acceso** (AP-1), con un puerto Ethernet y la radio. El portátil tiene ahora `wlan0` además de `eth0`.
- SSID, seguridad abierta o WPA2-PSK y clave (8 a 63 caracteres). El cliente se asocia al AP con el mismo SSID que esté a menos de 400 unidades. Con WPA2 se ve el saludo de cuatro vías (EAPOL 1-4); con la clave mala, el AP lo corta.
- En el lienzo, la asociación se dibuja con una línea de puntos: verde si está asociada, roja si no.
- `ipconfig` muestra el estado inalámbrico y el motivo si no hay asociación.

**Plantillas nuevas**

- Ejemplos: [IPv6 y OSPF multiárea](../examples/fase5-ipv6.nlt), [EtherChannel con LACP](../examples/fase5-etherchannel.nlt) y [Red inalámbrica WPA2](../examples/fase5-wifi.nlt).
- Laboratorio: [IPv6 con SLAAC](../examples/lab-ipv6.nlt).
- Nuevos tipos de objetivo: la interfaz tiene IPv6 en un prefijo, el switch tiene un EtherChannel con N puertos y el cliente está asociado (opcionalmente a un AP concreto). El ping acepta destinos IPv6.

## Limitaciones conocidas

1. Sin detección de direcciones duplicadas (DAD) ni DHCPv6.
2. IPv6 solo en interfaces físicas de routers y hosts: no en subinterfaces ni SVI, y los switches L3 no enrutan IPv6.
3. EtherChannel solo en switches. El coste STP del grupo es el del puerto lógico, no la suma de anchos de banda.
4. OSPF multiárea sin `area range`, áreas stub ni enlaces virtuales: el ABR anuncia cada red por separado.
5. OSPFv3 necesita un router-id explícito si el router no tiene ninguna dirección IPv4.
6. Wifi con alcance fijo de 400 unidades, sin canales, interferencias ni itinerancia entre AP.
7. La clave WPA2 se guarda en claro en el `.nlt` (es una simulación).
8. Las trazas de un EtherChannel nombran el puerto físico (`f0/1`), no `Po1`.

## Probar a mano

1. **Plantillas → Red inalámbrica WPA2.** Selecciona Laptop2: "Sin asociar: clave incorrecta". Escribe `netloom-aula` en la clave y aplica; en **Simulación** se ve el saludo EAPOL.
2. **Plantillas → EtherChannel con LACP.** En la consola de SW1, `show etherchannel summary`. Borra uno de los dos cables: el ping entre PC sigue.
3. **Plantillas → IPv6 y OSPF multiárea.** En R3, `show ip route` y `show ipv6 route` muestran las rutas `O IA`/`OI` del área 1. En PC1, `ipconfig` enseña la dirección SLAAC y `ping 2001:db8:3::10` responde.
