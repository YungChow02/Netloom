# Fase 3: enrutamiento dinámico y seguridad básica

## Criterios de "terminado"

| Criterio (docs/00-arquitectura.md, sección 6)                     | Estado           | Cómo se comprobó                                                                                                                                                                                                                                         |
| ----------------------------------------------------------------- | ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Las topologías de referencia convergen igual en cada ejecución    | Sí               | `stp_is_deterministic`, `routing_is_deterministic`, `acl_and_nat_are_deterministic` (dos ejecuciones dan la misma traza byte a byte) y los ejemplos `shipped_*` sobre `examples/fase3-*.nlt`                                                             |
| Al cortar un enlace se ve la reconvergencia en la línea de tiempo | Sí               | Motor: `cutting_the_root_link_reconverges_and_shows_it`, `rip_reconverges_after_a_link_cut`, `ospf_reconverges_after_a_link_cut`, `ospf_dead_timer_drops_a_silent_neighbor`. E2E: "STP: el triángulo bloquea un puerto y reconverge…" en modo simulación |
| Las ACL filtran como se espera según una tabla de casos           | Sí               | `acl_case_table` (13 casos: estándar y extendida, entrada y salida, ping y web, tráfico al propio router y originado por él) y `acl_counters_and_denial_trace`; E2E "ACL y NAT…"                                                                         |
| STP 802.1D y Rapid STP                                            | Sí               | `rstp_triangle_converges_with_one_blocked_port`, `classic_stp_waits_for_listening_and_learning`, `bridge_priority_change_moves_the_root`, `hellos_keep_flowing_and_link_ends_report_state`                                                               |
| RIPv2                                                             | Sí               | `rip_learns_remote_networks_with_hop_counts`, `rip_routes_expire_when_a_neighbor_goes_silent`, `passive_rip_interface_listens_but_does_not_send`                                                                                                         |
| OSPF de área única                                                | Sí               | `ospf_forms_adjacencies_and_computes_costs`, `ospf_cost_override_changes_the_path`, `ospf_beats_rip_by_administrative_distance`                                                                                                                          |
| NAT estático, dinámico y PAT                                      | Sí               | `static_nat_and_port_forwarding_reach_inside_hosts`, `dynamic_pool_runs_out_of_addresses`, `pat_shares_the_outside_address`                                                                                                                              |
| Configuración por consola                                         | Sí               | `cli_configures_stp_and_shows_the_tree`, `cli_configures_rip_and_ospf`, `cli_configures_acls_and_nat`                                                                                                                                                    |
| Configuración desde el inspector                                  | Sí               | E2E "el inspector configura OSPF y una ACL en un router" y `phase3.test.ts`                                                                                                                                                                              |
| Cobertura del motor ≥ 80 %                                        | 88,3 % de líneas | `pnpm coverage:rust` (netsim-core y netsim-schema)                                                                                                                                                                                                       |
| Abrir archivos de las fases anteriores                            | Sí               | Migración v2 → v3 con prueba (`netsim-schema`)                                                                                                                                                                                                           |

## Qué incluye

**Motor**

- **Árbol de expansión** en todos los switches, en modo RSTP (por defecto) o STP clásico.
  - Elección de raíz por prioridad y MAC. Costes 802.1D cortos (1 Gb/s = 4, 100 Mb/s = 19).
  - RSTP: roles raíz, designado, alternativo y respaldo; propuesta y acuerdo para pasar a reenvío sin esperas; puertos frontera automáticos hacia equipos que no son switches (o con `spanning-tree portfast`).
  - STP clásico: escucha y aprendizaje de 15 s cada uno; caducidad de 20 s.
  - Un cambio de topología vacía las tablas MAC afectadas.
- **RIPv2**: multidifusión a 224.0.0.9, actualización completa cada 30 s y actualizaciones inmediatas ante cambios, horizonte dividido, métrica 16 = inalcanzable, rutas inválidas a los 180 s y borradas 60 s después, interfaces pasivas.
- **OSPF de área 0**: hellos cada 10 s y vecino caído a los 40 s exactos; adyacencias INIT → FULL; LSA de router inundados por toda el área; SPF (Dijkstra) con comprobación en los dos sentidos; coste 100 / velocidad en Mb/s (mínimo 1, serie = 64) o `ip ospf cost`; router-id configurado o la IP más alta.
- Las rutas dinámicas conviven con las conectadas y estáticas por distancia administrativa (C 0, S 1, O 110, R 120).
- **ACL** estándar (1-99 o con nombre) y extendidas (100-199 o con nombre) con `ip`, `icmp` (con tipo), `tcp` y `udp` (con `eq`, `neq`, `gt`, `lt` y `range`), contadores por entrada y denegación implícita al final. Un paquete denegado provoca un ICMP "prohibido administrativamente".
- **NAT** estático (también con puertos), dinámico con pool y PAT (`overload`) sobre un pool o la IP de la interfaz exterior. El router responde a ARP por las direcciones globales y traduce también los errores ICMP.
- Orden en el router: ACL de entrada → NAT exterior→interior → enrutamiento → NAT interior→exterior → ACL de salida.
- Formato de archivo v3. Los archivos v1 y v2 se migran al abrirlos.

**Interfaz**

- El editor ya no impide los bucles entre switches: el árbol de expansión los resuelve. En el lienzo, un extremo de cable que STP no deja reenviar se ve en ámbar.
- Inspector:
  - **Switch:** modo y prioridad del árbol de expansión, raíz actual y papel y estado de cada puerto.
  - **Router y switch L3:** RIP (redes), OSPF (router-id, redes y vecinos) y listas de acceso con contadores, un formulario para añadir entradas y la ACL de entrada y salida de cada interfaz.
  - **Router:** NAT (lado de cada interfaz, estáticas, pools, NAT dinámica y PAT) y tabla de traducciones.
  - La tabla de rutas muestra `[distancia/métrica]` en las rutas dinámicas.
- Simulación: filtros y colores para STP, RIP y OSPF; cada decisión (BPDU recibida, puerto que pasa a reenvío, vecino FULL, ACL que deniega, NAT que traduce…) se explica en la línea de tiempo. El inspector por capas muestra los campos de BPDU, RIP y OSPF.
- El navegador explica cuando una ACL prohíbe la conexión.
- Ejemplos listos para abrir, generados con `node scripts/gen-examples.mjs`:
  - [`examples/fase3-stp.nlt`](../examples/fase3-stp.nlt): triángulo de switches con SW1 como raíz.
  - [`examples/fase3-ospf.nlt`](../examples/fase3-ospf.nlt): triángulo de routers OSPF.
  - [`examples/fase3-acl-nat.nlt`](../examples/fase3-acl-nat.nlt): oficina que sale a Internet con PAT y una ACL que impide navegar a PC2.

## Probar el criterio a mano

1. Abre `examples/fase3-stp.nlt` y selecciona SW2 o SW3: uno de ellos tiene un puerto alternativo en descarte (punto ámbar en el lienzo).
2. Cambia a **Simulación**, selecciona el cable SW1–SW2 y pulsa **Borrar cable**. Pulsa **Reproducir** en la pestaña **Simulación**: la línea de tiempo muestra cómo el puerto bloqueado pasa a raíz y a reenvío.
3. Abre `examples/fase3-ospf.nlt`, espera a ver FULL en los vecinos de R2 y haz `ping 192.168.2.10` desde PC1. Borra el cable R2–R3 y repite: el tráfico va por R1.
4. Abre `examples/fase3-acl-nat.nlt` y navega a `http://203.0.113.10` desde PC1 (funciona) y desde PC2 (la ACL lo prohíbe). En R1, `show access-lists` y `show ip nat translations`.

## Decisiones que conviene conocer

1. **Una sola instancia de árbol para todas las VLAN.** Es lo que hace 802.1D/802.1w; la consola acepta `spanning-tree mode rapid-pvst` y `pvst` como sinónimos de RSTP y STP.
2. **Los puertos hacia equipos que no son switches son frontera** sin configurar nada. Así un PC tiene red al instante y no se ven 30 s de espera en cada práctica.
3. **El DR y el BDR de OSPF solo se muestran.** Todas las redes se tratan como punto a punto para el cálculo, lo que da las mismas rutas en topologías de laboratorio.
4. **Las ACL no filtran difusiones ni el tráfico de los protocolos de enrutamiento**, y la ACL de salida no filtra lo que origina el propio router, igual que en el hardware habitual.
5. **Un paquete que entra por la interfaz exterior sin traducción se enruta igualmente** si hay ruta, como en un router real. Para impedirlo, usa una ACL.
6. **Una ACL aplicada que no existe permite todo.** Así se comportan los equipos reales y evita cortar la red mientras se escribe.

## Limitaciones conocidas

- **STP:** sin PVST por VLAN, BPDU guard, root guard ni EtherChannel.
- **RIP:** solo versión 2, siempre como `no auto-summary`; sin autenticación ni `default-information originate`.
- **OSPF:** una sola área (la 0), sin redistribución, rutas por defecto, autenticación ni LSA de red; los temporizadores no se configuran.
- **NAT:** sin ALG (FTP, etc.), sin `ip nat outside source` ni NAT para multidifusión. Un error ICMP sobre una conexión TCP traducida con PAT solo se reconoce si cita el puerto global.
- **ACL:** sin números de secuencia editables, `established`, ACL de tiempo ni ACL de VTY; las entradas solo se añaden al final o se borran.
- **El editor de ACL del inspector** cubre origen, destino y puerto destino con `eq`; el resto (rangos, tipos ICMP, puertos de origen) se configura por consola.
