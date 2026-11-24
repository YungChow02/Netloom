//! Escenarios de la Fase 5: OSPF multiárea, EtherChannel (LACP), IPv6 (SLAAC, estático,
//! OSPFv3) e inalámbrico (SSID, WPA2-PSK, asociación).

use netsim_schema::{
    CableKind, ChannelGroup, ChannelMode, Device, DeviceKind, InterfaceConfig, Ipv6Address,
    Ipv6Config, LabCheck, OspfConfig, OspfNetwork, Ospfv3Config, PortMedia, StpMode,
    WirelessConfig, WirelessSecurity,
};

use crate::api::{ChannelRow, Command, LinkStatus, RouteRow};
use crate::tests::{
    decisions, device, engine, input, ipcfg, link, mac, pc, project, router, switch, terminal,
};
use crate::{Engine, SimTime};

use CableKind::{CopperCross as X, CopperStraight as S};

fn route(e: &Engine, dev: &str, prefix: &str) -> Option<RouteRow> {
    e.tables(dev)?
        .routes
        .into_iter()
        .find(|r| r.prefix == prefix)
}

fn route6(e: &Engine, dev: &str, prefix: &str) -> Option<RouteRow> {
    e.tables(dev)?
        .routes6
        .into_iter()
        .find(|r| r.prefix == prefix)
}

fn ping(e: &mut Engine, from: &str, to: &str) -> String {
    e.drain();
    input(e, from, &format!("ping -n 2 {to}"));
    e.advance(SimTime::from_secs(6));
    terminal(&e.drain(), from)
}

fn ok(out: &str) -> bool {
    out.contains("2 enviados, 2 recibidos")
}

// ------------------------------------------------------------------ OSPF multiárea

fn ospf(r: &mut Device, nets: &[(&str, &str, u32)]) {
    r.config.ospf = Some(OspfConfig {
        process_id: 1,
        router_id: None,
        networks: nets
            .iter()
            .map(|(a, w, area)| OspfNetwork {
                address: (*a).into(),
                wildcard: (*w).into(),
                area: *area,
            })
            .collect(),
        passive_interfaces: vec![],
    });
}

/// a — r1 (área 1) — r2 (ABR) — r3 (área 0) — b.
fn multi_area(r1_link_area: u32) -> Engine {
    let mut r1 = router(
        "r1",
        &[("g0/0", "10.0.12.1", 30), ("g0/2", "192.168.1.1", 24)],
        &[],
    );
    let mut r2 = router(
        "r2",
        &[("g0/0", "10.0.12.2", 30), ("g0/1", "10.0.23.1", 30)],
        &[],
    );
    let mut r3 = router(
        "r3",
        &[("g0/0", "10.0.23.2", 30), ("g0/2", "192.168.3.1", 24)],
        &[],
    );
    ospf(
        &mut r1,
        &[
            ("10.0.12.0", "0.0.0.3", r1_link_area),
            ("192.168.1.0", "0.0.0.255", 1),
        ],
    );
    ospf(
        &mut r2,
        &[("10.0.12.0", "0.0.0.3", 1), ("10.0.23.0", "0.0.0.3", 0)],
    );
    ospf(&mut r3, &[("0.0.0.0", "255.255.255.255", 0)]);
    let devices = vec![
        r1,
        r2,
        r3,
        pc("a", "192.168.1.10", 24, Some("192.168.1.1")),
        pc("b", "192.168.3.10", 24, Some("192.168.3.1")),
    ];
    let links = vec![
        link("r12", ("r1", "g0/0"), ("r2", "g0/0"), X),
        link("r23", ("r2", "g0/1"), ("r3", "g0/0"), X),
        link("la", ("a", "eth0"), ("r1", "g0/2"), X),
        link("lb", ("b", "eth0"), ("r3", "g0/2"), X),
    ];
    engine(&project(devices, links))
}

#[test]
fn multi_area_ospf_installs_inter_area_routes_through_the_abr() {
    let mut e = multi_area(1);
    e.advance(SimTime::from_secs(2));
    let t2 = e.tables("r2").and_then(|t| t.ospf).expect("ospf r2");
    assert!(t2.abr);
    assert_eq!(
        t2.areas.iter().map(|a| a.area).collect::<Vec<_>>(),
        vec![0, 1]
    );
    assert!(!e.tables("r1").and_then(|t| t.ospf).expect("ospf r1").abr);

    let r = route(&e, "r3", "192.168.1.0/24").expect("ruta entre áreas");
    assert_eq!((r.code, r.distance), ("O IA", Some(110)));
    assert_eq!(r.metric, Some(3));
    assert_eq!(
        route(&e, "r3", "10.0.12.0/30").map(|r| r.code),
        Some("O IA")
    );
    assert_eq!(
        route(&e, "r1", "192.168.3.0/24").map(|r| r.code),
        Some("O IA")
    );
    // Dentro del área, la ruta es intraárea.
    assert_eq!(route(&e, "r2", "192.168.1.0/24").map(|r| r.code), Some("O"));
    assert!(ok(&ping(&mut e, "a", "192.168.3.10")));

    // La consola lo muestra.
    input(&mut e, "r3", "enable");
    input(&mut e, "r3", "show ip route");
    let out = terminal(&e.drain(), "r3");
    assert!(out.contains("O IA  192.168.1.0/24"), "{out}");
}

#[test]
fn ospf_area_mismatch_blocks_the_adjacency() {
    let mut e = multi_area(2);
    e.advance(SimTime::from_secs(2));
    let codes = decisions(&e.drain());
    assert!(codes.contains(&"ospf-area-mismatch"), "{codes:?}");
    let t1 = e.tables("r1").and_then(|t| t.ospf).expect("ospf r1");
    assert_eq!(t1.neighbors, Vec::new());
    assert_eq!(route(&e, "r3", "192.168.1.0/24"), None);
}

#[test]
fn ospf_areas_from_the_cli() {
    let mut e = multi_area(1);
    e.advance(SimTime::from_secs(1));
    for l in [
        "enable",
        "conf t",
        "router ospf 1",
        "network 192.168.3.0 0.0.0.255 area 0.0.0.3",
        "end",
        "show running-config",
    ] {
        input(&mut e, "r3", l);
    }
    let out = terminal(&e.drain(), "r3");
    assert!(
        out.contains("network 192.168.3.0 0.0.0.255 area 3"),
        "{out}"
    );
    input(&mut e, "r3", "show ip protocols");
    assert!(terminal(&e.drain(), "r3").contains("area 3"));
}

// ------------------------------------------------------------------ EtherChannel

fn channel(sw: &mut Device, ports: &[&str], group: u16, mode: ChannelMode) {
    for p in ports {
        sw.config.interfaces.insert(
            (*p).into(),
            InterfaceConfig {
                channel_group: Some(ChannelGroup { group, mode }),
                ..Default::default()
            },
        );
    }
}

/// a — s1 ═(f0/1, f0/2)═ s2 — b.
fn bundle(m1: ChannelMode, m2: ChannelMode) -> Engine {
    let mut s1 = switch("s1");
    let mut s2 = switch("s2");
    s1.config.stp.priority = 4096;
    for s in [&mut s1, &mut s2] {
        s.config.stp.mode = StpMode::Rstp;
    }
    channel(&mut s1, &["f0/1", "f0/2"], 1, m1);
    channel(&mut s2, &["f0/1", "f0/2"], 1, m2);
    let devices = vec![
        s1,
        s2,
        pc("a", "10.0.0.1", 24, None),
        pc("b", "10.0.0.2", 24, None),
    ];
    let links = vec![
        link("e1", ("s1", "f0/1"), ("s2", "f0/1"), X),
        link("e2", ("s1", "f0/2"), ("s2", "f0/2"), X),
        link("la", ("a", "eth0"), ("s1", "f0/5"), S),
        link("lb", ("b", "eth0"), ("s2", "f0/5"), S),
    ];
    engine(&project(devices, links))
}

fn group(e: &Engine, dev: &str) -> ChannelRow {
    e.tables(dev)
        .expect("tablas")
        .channels
        .into_iter()
        .find(|c| c.group == 1)
        .expect("grupo 1")
}

fn flags(c: &ChannelRow) -> Vec<&'static str> {
    c.ports.iter().map(|p| p.flag).collect()
}

#[test]
fn lacp_bundles_both_links_and_stp_sees_one_port() {
    let mut e = bundle(ChannelMode::Active, ChannelMode::Passive);
    e.advance(SimTime::from_secs(2));
    for s in ["s1", "s2"] {
        let c = group(&e, s);
        assert!(c.lacp && c.up);
        assert_eq!(flags(&c), vec!["P", "P"], "{s}");
    }
    let codes = decisions(&e.drain());
    assert!(codes.contains(&"lacp-bundled"), "{codes:?}");
    // STP ve un único puerto lógico: no bloquea nada.
    let stp = e.tables("s2").and_then(|t| t.stp).expect("stp");
    assert!(stp.ports.iter().all(|p| p.state == "forwarding"), "{stp:?}");
    assert!(stp.ports.iter().any(|p| p.port == "Po1"), "{stp:?}");
    assert!(ok(&ping(&mut e, "a", "10.0.0.2")));
    let mac_rows = e.tables("s1").expect("tablas").mac_table;
    assert!(mac_rows.iter().any(|m| m.port == "Po1"), "{mac_rows:?}");

    input(&mut e, "s1", "enable");
    input(&mut e, "s1", "show etherchannel summary");
    let out = terminal(&e.drain(), "s1");
    assert!(out.contains("Po1(SU)"), "{out}");
    assert!(out.contains("f0/1(P) f0/2(P)"), "{out}");
}

#[test]
fn losing_a_member_keeps_the_channel_without_stp_reconvergence() {
    let mut e = bundle(ChannelMode::Active, ChannelMode::Active);
    e.advance(SimTime::from_secs(2));
    let before = e
        .tables("s2")
        .and_then(|t| t.stp)
        .expect("stp")
        .topology_changes;
    e.apply(Command::RemoveLink { id: "e1".into() });
    e.advance(SimTime::from_millis(100));
    let c = group(&e, "s1");
    assert!(c.up);
    assert_eq!(flags(&c), vec!["D", "P"]);
    let after = e
        .tables("s2")
        .and_then(|t| t.stp)
        .expect("stp")
        .topology_changes;
    assert_eq!(before, after);
    assert!(ok(&ping(&mut e, "a", "10.0.0.2")));
}

#[test]
fn two_passive_ends_never_bundle_and_stp_blocks_the_loop() {
    let mut e = bundle(ChannelMode::Passive, ChannelMode::Passive);
    e.advance(SimTime::from_secs(2));
    let c = group(&e, "s2");
    assert_eq!(flags(&c), vec!["I", "I"]);
    let stp = e.tables("s2").and_then(|t| t.stp).expect("stp");
    assert!(stp.ports.iter().any(|p| p.state != "forwarding"), "{stp:?}");
    assert!(ok(&ping(&mut e, "a", "10.0.0.2")));
}

#[test]
fn static_channel_and_mismatched_member_is_suspended() {
    let mut e = bundle(ChannelMode::On, ChannelMode::On);
    e.advance(SimTime::from_secs(1));
    assert_eq!(flags(&group(&e, "s1")), vec!["P", "P"]);
    assert!(!group(&e, "s1").lacp);
    // Un miembro con otra VLAN de acceso queda suspendido.
    for l in [
        "enable",
        "conf t",
        "vlan 10",
        "exit",
        "interface f0/2",
        "switchport access vlan 10",
        "end",
    ] {
        input(&mut e, "s1", l);
    }
    e.advance(SimTime::from_millis(100));
    assert_eq!(flags(&group(&e, "s1")), vec!["P", "s"]);
    assert!(ok(&ping(&mut e, "a", "10.0.0.2")));
}

#[test]
fn channel_group_from_the_cli() {
    let mut e = bundle(ChannelMode::Active, ChannelMode::Active);
    for l in [
        "enable",
        "conf t",
        "interface f0/3",
        "channel-group 2 mode passive",
        "channel-group 99 mode active",
        "channel-group 2 mode sometimes",
        "end",
        "show running-config",
    ] {
        input(&mut e, "s1", l);
    }
    let out = terminal(&e.drain(), "s1");
    assert!(out.contains("Port-channel2"), "{out}");
    assert!(out.contains("1-64"), "{out}");
    assert!(out.contains("active, passive"), "{out}");
    assert!(out.contains(" channel-group 2 mode passive"), "{out}");
    assert!(out.contains(" channel-group 1 mode active"), "{out}");
    input(&mut e, "s1", "conf t");
    input(&mut e, "s1", "interface f0/3");
    input(&mut e, "s1", "no channel-group");
    input(&mut e, "s1", "end");
    input(&mut e, "s1", "show running-config");
    assert!(!terminal(&e.drain(), "s1").contains("channel-group 2"));
}

// ------------------------------------------------------------------ IPv6

fn v6(addresses: &[(&str, u8, bool)], autoconfig: bool, area: Option<u32>) -> Ipv6Config {
    Ipv6Config {
        addresses: addresses
            .iter()
            .map(|(a, l, eui64)| Ipv6Address {
                address: (*a).into(),
                prefix_length: *l,
                eui64: *eui64,
            })
            .collect(),
        autoconfig,
        ospf_area: area,
    }
}

fn set_v6(d: &mut Device, port: &str, c: Ipv6Config) {
    let i = d.config.interfaces.entry(port.into()).or_default();
    i.ipv6 = Some(c);
}

/// a (SLAAC) — r1 — b (estática), con IPv4 también.
fn dual_stack() -> Engine {
    let mut r1 = router(
        "r1",
        &[("g0/0", "192.168.1.1", 24), ("g0/1", "192.168.2.1", 24)],
        &[],
    );
    r1.config.ipv6_routing = true;
    set_v6(
        &mut r1,
        "g0/0",
        v6(&[("2001:db8:1::1", 64, false)], false, None),
    );
    set_v6(
        &mut r1,
        "g0/1",
        v6(
            &[("2001:db8:2::1", 64, false), ("2001:db8:2::", 64, true)],
            false,
            None,
        ),
    );
    let mut a = pc("a", "192.168.1.10", 24, Some("192.168.1.1"));
    set_v6(&mut a, "eth0", v6(&[], true, None));
    let mut b = pc("b", "192.168.2.10", 24, Some("192.168.2.1"));
    set_v6(
        &mut b,
        "eth0",
        v6(&[("2001:db8:2::10", 64, false)], false, None),
    );
    b.config.ipv6_gateway = Some("2001:db8:2::1".into());
    let links = vec![
        link("la", ("a", "eth0"), ("r1", "g0/0"), X),
        link("lb", ("b", "eth0"), ("r1", "g0/1"), X),
    ];
    engine(&project(vec![r1, a, b], links))
}

#[test]
fn slaac_gives_the_host_an_address_and_a_gateway() {
    let mut e = dual_stack();
    e.advance(SimTime::from_secs(1));
    let t = e.tables("a").expect("tablas");
    let eth0 = t.ipv6.iter().find(|i| i.name == "eth0").expect("eth0");
    assert!(eth0.slaac);
    let slaac = eth0
        .addresses
        .iter()
        .find(|x| x.origin == "slaac")
        .expect("dirección SLAAC");
    assert!(slaac.address.starts_with("2001:db8:1::"), "{slaac:?}");
    assert_eq!(slaac.prefix_len, 64);
    assert!(
        eth0.addresses
            .iter()
            .any(|x| x.origin == "link-local" && x.address.starts_with("fe80::"))
    );
    let gw = t.gateway6.expect("puerta de enlace por RA");
    assert!(gw.starts_with("fe80::"), "{gw}");

    // El router usa EUI-64 en g0/1 y tiene las conectadas.
    let r = e.tables("r1").expect("tablas");
    let g01 = r.ipv6.iter().find(|i| i.name == "g0/1").expect("g0/1");
    assert!(
        g01.addresses
            .iter()
            .any(|x| x.origin == "eui-64" && x.address.starts_with("2001:db8:2::")),
        "{g01:?}"
    );
    assert_eq!(
        route6(&e, "r1", "2001:db8:1::/64").map(|r| r.code),
        Some("C")
    );

    input(&mut e, "a", "ipconfig");
    let out = terminal(&e.drain(), "a");
    assert!(out.contains("slaac"), "{out}");
    assert!(out.contains("fe80::"), "{out}");
}

#[test]
fn ping6_across_the_router_and_neighbor_discovery() {
    let mut e = dual_stack();
    e.advance(SimTime::from_secs(1));
    let out = ping(&mut e, "a", "2001:db8:2::10");
    assert!(ok(&out), "{out}");
    let n = e.tables("r1").expect("tablas").neighbors6;
    assert!(n.iter().any(|x| x.ip == "2001:db8:2::10"), "{n:?}");
    // IPv4 sigue funcionando a la vez.
    assert!(ok(&ping(&mut e, "a", "192.168.2.10")));

    input(&mut e, "r1", "enable");
    for l in [
        "show ipv6 interface brief",
        "show ipv6 route",
        "show ipv6 neighbors",
    ] {
        input(&mut e, "r1", l);
    }
    let out = terminal(&e.drain(), "r1");
    assert!(out.contains("2001:db8:1::1/64 (manual)"), "{out}");
    assert!(out.contains("2001:db8:2::/64"), "{out}");
    assert!(out.contains("2001:db8:2::10"), "{out}");
}

#[test]
fn without_unicast_routing_the_router_does_not_forward_ipv6() {
    let mut e = dual_stack();
    for l in ["enable", "conf t", "no ipv6 unicast-routing", "end"] {
        input(&mut e, "r1", l);
    }
    e.advance(SimTime::from_secs(1));
    let out = ping(&mut e, "b", "2001:db8:1::1");
    // El router responde a lo que va a él mismo…
    assert!(ok(&out), "{out}");
    // …pero no reenvía.
    let out = ping(&mut e, "b", "2001:db8:1::99");
    assert!(!ok(&out), "{out}");
}

#[test]
fn ipv6_cli_commands_and_running_config() {
    let mut e = dual_stack();
    for l in [
        "enable",
        "conf t",
        "interface g0/2",
        "ipv6 address fe80::1/64",
        "ipv6 address 2001:db8:9::/48 eui-64",
        "ipv6 address 2001:db8:9::1/64",
        "ipv6 address autoconfig",
        "no shutdown",
        "exit",
        "ipv6 route 2001:db8:77::/64 2001:db8:2::10",
        "ipv6 router ospf 5",
        "router-id 9.9.9.9",
        "passive-interface g0/2",
        "exit",
        "interface g0/2",
        "ipv6 ospf 5 area 0",
        "ipv6 ospf 6 area 0",
        "end",
        "show running-config",
    ] {
        input(&mut e, "r1", l);
    }
    let out = terminal(&e.drain(), "r1");
    assert!(out.contains("se genera sola"), "{out}");
    assert!(out.contains("/64"), "{out}");
    assert!(out.contains("Crea antes el proceso"), "{out}");
    for want in [
        "ipv6 unicast-routing",
        " ipv6 address 2001:db8:9::1/64",
        " ipv6 address autoconfig",
        " ipv6 address 2001:db8:2::/64 eui-64",
        " ipv6 ospf 5 area 0",
        "ipv6 route 2001:db8:77::/64 2001:db8:2::10",
        "ipv6 router ospf 5",
        " router-id 9.9.9.9",
        " passive-interface g0/2",
    ] {
        assert!(out.contains(want), "falta «{want}»:\n{out}");
    }
    assert_eq!(
        route6(&e, "r1", "2001:db8:77::/64").map(|r| r.code),
        Some("S")
    );
    input(&mut e, "r1", "conf t");
    input(&mut e, "r1", "interface g0/2");
    input(&mut e, "r1", "no ipv6 enable");
    input(&mut e, "r1", "end");
    input(&mut e, "r1", "show running-config");
    assert!(!terminal(&e.drain(), "r1").contains("2001:db8:9::1"));
}

/// a — r1 — r2 — b con OSPFv3 en el área 0 sobre direcciones de enlace local, y una LAN en cada
/// extremo (la de r2 en el área 1).
fn ospf6_pair(r1_ipv4: bool) -> Engine {
    let mut r1 = router("r1", &[("g0/0", "10.0.12.1", 30)], &[]);
    let mut r2 = router("r2", &[("g0/0", "10.0.12.2", 30)], &[]);
    for r in [&mut r1, &mut r2] {
        r.config.ipv6_routing = true;
        r.config.ospfv3 = Some(Ospfv3Config {
            process_id: 1,
            router_id: None,
            passive_interfaces: vec![],
        });
        set_v6(r, "g0/0", v6(&[], false, Some(0)));
        r.config.interfaces.get_mut("g0/2").expect("g0/2").shutdown = false;
    }
    set_v6(
        &mut r1,
        "g0/2",
        v6(&[("2001:db8:1::1", 64, false)], false, Some(0)),
    );
    set_v6(
        &mut r2,
        "g0/2",
        v6(&[("2001:db8:3::1", 64, false)], false, Some(1)),
    );
    if !r1_ipv4 {
        for i in r1.config.interfaces.values_mut() {
            i.ipv4 = None;
        }
    }
    let mut b = pc("b", "192.168.3.10", 24, None);
    set_v6(&mut b, "eth0", v6(&[], true, None));
    let links = vec![
        link("r12", ("r1", "g0/0"), ("r2", "g0/0"), X),
        link("lb", ("b", "eth0"), ("r2", "g0/2"), X),
        link("la", ("a", "eth0"), ("r1", "g0/2"), X),
    ];
    let a = pc("a", "192.168.1.10", 24, None);
    engine(&project(vec![r1, r2, a, b], links))
}

#[test]
fn ospfv3_learns_routes_over_link_local_next_hops() {
    let mut e = ospf6_pair(true);
    e.advance(SimTime::from_secs(2));
    let t = e.tables("r1").and_then(|t| t.ospf3).expect("ospfv3");
    assert_eq!(t.router_id, "10.0.12.1");
    assert_eq!(t.neighbors.len(), 1);
    assert_eq!(t.neighbors[0].state, "full");
    assert!(t.neighbors[0].address.starts_with("fe80::"));
    let r = route6(&e, "r1", "2001:db8:3::/64").expect("ruta OSPFv3");
    assert_eq!(r.code, "O IA");
    assert!(
        r.next_hop
            .as_deref()
            .is_some_and(|n| n.starts_with("fe80::"))
    );
    assert!(!t.abr);
    assert!(e.tables("r2").and_then(|t| t.ospf3).expect("ospfv3 r2").abr);

    // El host de la LAN remota obtiene su dirección por SLAAC y se alcanza desde r1.
    let b = e.tables("b").expect("tablas");
    let addr = b.ipv6[0]
        .addresses
        .iter()
        .find(|a| a.origin == "slaac")
        .expect("SLAAC")
        .address
        .clone();
    input(&mut e, "r1", "enable");
    e.drain();
    input(&mut e, "r1", &format!("ping {addr}"));
    e.advance(SimTime::from_secs(12));
    let out = terminal(&e.drain(), "r1");
    assert!(out.contains("!!!!"), "{out}");

    input(&mut e, "r1", "show ipv6 ospf neighbor");
    input(&mut e, "r1", "show ipv6 route");
    let out = terminal(&e.drain(), "r1");
    assert!(out.contains("FULL"), "{out}");
    assert!(out.contains("OI  2001:db8:3::/64"), "{out}");
}

#[test]
fn ospfv3_needs_a_router_id_without_ipv4() {
    let mut e = ospf6_pair(false);
    e.advance(SimTime::from_secs(2));
    assert!(
        e.tables("r1")
            .and_then(|t| t.ospf3)
            .is_none_or(|t| t.neighbors.is_empty())
    );
    // Con un router-id manual vuelve a formar la adyacencia.
    for l in [
        "enable",
        "conf t",
        "ipv6 router ospf 1",
        "router-id 1.1.1.1",
        "end",
    ] {
        input(&mut e, "r1", l);
    }
    e.advance(SimTime::from_secs(2));
    let t = e.tables("r1").and_then(|t| t.ospf3).expect("ospfv3");
    assert_eq!(t.router_id, "1.1.1.1");
    assert_eq!(t.neighbors.len(), 1);
}

// ------------------------------------------------------------------ inalámbrico

fn radio_device(
    id: &str,
    kind: DeviceKind,
    copper: &[&str],
    at: (f64, f64),
    w: WirelessConfig,
) -> Device {
    let mut names: Vec<String> = copper.iter().map(|s| (*s).to_owned()).collect();
    names.push("wlan0".into());
    let mut d = device(
        id,
        kind,
        &names,
        netsim_schema::DeviceConfig {
            hostname: id.into(),
            ..Default::default()
        },
    );
    if let Some(p) = d.ports.last_mut() {
        p.media = PortMedia::Wireless;
        p.mac = mac(id, 9);
    }
    d.position = netsim_schema::Point { x: at.0, y: at.1 };
    d.config.wireless = Some(w);
    d
}

fn wpa2(key: &str) -> WirelessConfig {
    WirelessConfig {
        ssid: "aula".into(),
        security: WirelessSecurity::Wpa2Psk,
        passphrase: Some(key.into()),
    }
}

/// portátil ))) ap — s1 — b.
fn wifi_net(laptop: WirelessConfig, at: (f64, f64)) -> Engine {
    let ap = radio_device(
        "ap",
        DeviceKind::Ap,
        &["eth0"],
        (0.0, 0.0),
        wpa2("clave-secreta"),
    );
    let mut lap = radio_device("lap", DeviceKind::Laptop, &[], at, laptop);
    lap.config.interfaces.insert(
        "wlan0".into(),
        InterfaceConfig {
            ipv4: Some(ipcfg("10.0.0.20", 24)),
            ..Default::default()
        },
    );
    let links = vec![
        link("l1", ("ap", "eth0"), ("s1", "f0/1"), S),
        link("l2", ("b", "eth0"), ("s1", "f0/2"), S),
    ];
    engine(&project(
        vec![ap, lap, switch("s1"), pc("b", "10.0.0.2", 24, None)],
        links,
    ))
}

fn wifi_state(e: &Engine) -> (Option<LinkStatus>, Option<&'static str>) {
    let w = e
        .tables("lap")
        .and_then(|t| t.wireless)
        .expect("vista wifi");
    (w.state, w.reason)
}

#[test]
fn laptop_associates_with_wpa2_and_reaches_the_wired_lan() {
    let mut e = wifi_net(wpa2("clave-secreta"), (120.0, 80.0));
    assert_eq!(wifi_state(&e), (Some(LinkStatus::Up), None));
    let w = e.tables("lap").and_then(|t| t.wireless).expect("vista");
    assert_eq!(w.ap.as_deref(), Some("ap"));
    let ap = e.tables("ap").and_then(|t| t.wireless).expect("vista ap");
    assert_eq!(ap.clients.len(), 1);
    assert_eq!(ap.security, "wpa2-psk");
    let out = ping(&mut e, "lap", "10.0.0.2");
    assert!(ok(&out), "{out}");

    // Fuera de alcance pierde la asociación; al volver repite el saludo de cuatro vías.
    let mut lap = e.device("lap").expect("lap");
    lap.position = netsim_schema::Point { x: 900.0, y: 0.0 };
    e.apply(Command::UpsertDevice {
        device: Box::new(lap.clone()),
    });
    assert_eq!(wifi_state(&e), (Some(LinkStatus::Down), Some("wifi-no-ap")));
    lap.position = netsim_schema::Point { x: 200.0, y: 0.0 };
    e.drain();
    e.apply(Command::UpsertDevice {
        device: Box::new(lap),
    });
    assert_eq!(wifi_state(&e).0, Some(LinkStatus::Negotiating));
    e.advance(SimTime::from_secs(1));
    let codes = decisions(&e.drain());
    assert!(codes.contains(&"wifi-associated"), "{codes:?}");
    assert_eq!(wifi_state(&e), (Some(LinkStatus::Up), None));
    assert!(ok(&ping(&mut e, "lap", "10.0.0.2")));
}

#[test]
fn wrong_key_is_rejected_after_the_handshake() {
    let mut e = wifi_net(wpa2("clave-secreta"), (100.0, 0.0));
    let mut lap = e.device("lap").expect("lap");
    lap.config.wireless = Some(wpa2("otra-clave"));
    e.drain();
    e.apply(Command::UpsertDevice {
        device: Box::new(lap),
    });
    e.advance(SimTime::from_secs(1));
    let outs = e.drain();
    let codes = decisions(&outs);
    for c in [
        "wifi-assoc-request",
        "wifi-assoc-accepted",
        "wifi-eapol-sent",
        "wifi-mic-failed",
        "wifi-deauth-sent",
    ] {
        assert!(codes.contains(&c), "falta {c}: {codes:?}");
    }
    assert_eq!(
        wifi_state(&e),
        (Some(LinkStatus::Down), Some("wifi-auth-failed"))
    );
    assert!(!ok(&ping(&mut e, "lap", "10.0.0.2")));

    // Con la clave buena se completa el saludo y queda asociado.
    let mut lap = e.device("lap").expect("lap");
    lap.config.wireless = Some(wpa2("clave-secreta"));
    e.apply(Command::UpsertDevice {
        device: Box::new(lap),
    });
    e.advance(SimTime::from_secs(1));
    let codes = decisions(&e.drain());
    assert!(codes.contains(&"wifi-associated"), "{codes:?}");
    assert_eq!(wifi_state(&e), (Some(LinkStatus::Up), None));
}

#[test]
fn open_laptop_cannot_join_a_wpa2_network() {
    let open = WirelessConfig {
        ssid: "aula".into(),
        security: WirelessSecurity::Open,
        passphrase: None,
    };
    let e = wifi_net(open, (50.0, 50.0));
    assert_eq!(
        wifi_state(&e),
        (Some(LinkStatus::Down), Some("wifi-security-mismatch"))
    );
}

#[test]
fn out_of_range_or_other_ssid_finds_no_access_point() {
    let mut e = wifi_net(wpa2("clave-secreta"), (1000.0, 0.0));
    assert_eq!(wifi_state(&e), (Some(LinkStatus::Down), Some("wifi-no-ap")));
    input(&mut e, "lap", "ipconfig");
    let out = terminal(&e.drain(), "lap");
    assert!(out.contains("aula"), "{out}");
    assert!(out.contains("al alcance"), "{out}");

    let mut lap = e.device("lap").expect("lap");
    lap.position = netsim_schema::Point { x: 10.0, y: 0.0 };
    if let Some(w) = lap.config.wireless.as_mut() {
        w.ssid = "otra".into();
    }
    e.apply(Command::UpsertDevice {
        device: Box::new(lap),
    });
    e.advance(SimTime::from_secs(1));
    assert_eq!(wifi_state(&e).1, Some("wifi-no-ap"));
}

// ------------------------------------------------------------------ actividades

#[test]
fn phase5_lab_checks() {
    let lab = |check: LabCheck| netsim_schema::LabDefinition {
        title: "t".into(),
        instructions: String::new(),
        objectives: vec![netsim_schema::LabObjective {
            id: "o".into(),
            description: String::new(),
            points: 1,
            check,
        }],
    };
    let passed = |e: &Engine, c: LabCheck| e.check_lab(&lab(c)).results[0].passed;

    let mut e = dual_stack();
    e.advance(SimTime::from_secs(1));
    let v6 = |device: &str, port: &str, prefix: &str| LabCheck::InterfaceIpv6 {
        device: device.into(),
        port: port.into(),
        prefix: prefix.into(),
    };
    assert!(passed(&e, v6("a", "eth0", "2001:db8:1::/64")));
    assert!(!passed(&e, v6("a", "eth0", "2001:db8:2::/64")));
    assert!(passed(
        &e,
        LabCheck::Ping {
            from: "a".into(),
            to: "2001:db8:2::10".into()
        }
    ));

    let mut e = bundle(ChannelMode::Active, ChannelMode::Active);
    e.advance(SimTime::from_secs(2));
    let ch = |min: u32| LabCheck::EtherChannel {
        device: "s1".into(),
        group: 1,
        min,
    };
    assert!(passed(&e, ch(2)));
    assert!(!passed(&e, ch(3)));

    let e = wifi_net(wpa2("clave-secreta"), (10.0, 10.0));
    let assoc = |ap: Option<&str>| LabCheck::WirelessAssociated {
        device: "lap".into(),
        ap: ap.map(Into::into),
    };
    assert!(passed(&e, assoc(None)));
    assert!(passed(&e, assoc(Some("AP"))));
    assert!(!passed(&e, assoc(Some("otro"))));
    let e = wifi_net(wpa2("mala-clave"), (10.0, 10.0));
    assert!(!passed(&e, assoc(None)));
}

// ------------------------------------------------------------------ ejemplos incluidos

fn shipped(json: &str) -> Engine {
    let p = netsim_schema::parse_project(json).expect("el ejemplo se carga");
    engine(&p)
}

#[test]
fn shipped_ipv6_example_routes_both_families_across_areas() {
    let mut e = shipped(include_str!("../../../examples/fase5-ipv6.nlt"));
    e.advance(SimTime::from_secs(40));
    assert_eq!(
        route(&e, "r3", "192.168.1.0/24").map(|r| r.code),
        Some("O IA")
    );
    assert_eq!(
        route6(&e, "r3", "2001:db8:1::/64").map(|r| r.code),
        Some("O IA")
    );
    let pc1 = e.tables("pc1").expect("pc1");
    assert!(
        pc1.ipv6
            .iter()
            .flat_map(|i| &i.addresses)
            .any(|a| a.address.starts_with("2001:db8:1:")),
        "{:?}",
        pc1.ipv6
    );
    assert!(ok(&ping(&mut e, "pc1", "2001:db8:3::10")));
    assert!(ok(&ping(&mut e, "pc1", "192.168.3.10")));
}

#[test]
fn shipped_etherchannel_example_bundles_and_forwards() {
    let mut e = shipped(include_str!("../../../examples/fase5-etherchannel.nlt"));
    e.advance(SimTime::from_secs(5));
    for sw in ["sw1", "sw2"] {
        assert_eq!(flags(&group(&e, sw)), vec!["P", "P"], "{sw}");
    }
    assert!(ok(&ping(&mut e, "pc1", "10.0.0.12")));
}

#[test]
fn shipped_wifi_example_admits_the_right_key_only() {
    let mut e = shipped(include_str!("../../../examples/fase5-wifi.nlt"));
    e.advance(SimTime::from_secs(10));
    let state = |e: &Engine, d: &str| {
        let w = e.tables(d).and_then(|t| t.wireless).expect("vista wifi");
        (w.state, w.reason)
    };
    assert_eq!(state(&e, "nb1"), (Some(LinkStatus::Up), None));
    assert_eq!(state(&e, "nb2").0, Some(LinkStatus::Down));
    assert!(ok(&ping(&mut e, "nb1", "192.168.10.5")));
}

#[test]
fn shipped_ipv6_lab_starts_at_zero_and_its_solution_scores_full() {
    let json = include_str!("../../../examples/lab-ipv6.nlt");
    let lab = netsim_schema::parse_project(json)
        .expect("parsea")
        .lab
        .expect("actividad");
    let mut e = shipped(json);
    e.advance(SimTime::from_secs(10));
    assert_eq!(e.check_lab(&lab).score, 0);
    for l in [
        "enable",
        "conf t",
        "ipv6 unicast-routing",
        "ipv6 router ospf 1",
        "exit",
        "interface g0/0",
        "ipv6 enable",
        "ipv6 ospf 1 area 0",
        "exit",
        "interface g0/2",
        "ipv6 address 2001:db8:1::1/64",
        "ipv6 ospf 1 area 0",
        "end",
    ] {
        input(&mut e, "r1", l);
    }
    e.advance(SimTime::from_secs(40));
    let r = e.check_lab(&lab);
    assert_eq!((r.score, r.total), (100, 100), "{r:?}");
}
