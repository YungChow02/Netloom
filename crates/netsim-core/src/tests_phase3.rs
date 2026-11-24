//! Escenarios de la Fase 3: árbol de expansión (STP y RSTP), `RIPv2`, OSPF, ACL y NAT.

use netsim_schema::{CableKind, Device, StpMode};

use crate::api::{Command, Out, StpTable};
use crate::tests::{decisions, engine, input, link, pc, project, switch, terminal};
use crate::{Engine, SimTime};

use CableKind::{CopperCross as X, CopperStraight as S};

fn stp(e: &Engine, dev: &str) -> StpTable {
    e.tables(dev).and_then(|t| t.stp).expect("tabla STP")
}

/// (puerto, papel, estado) de cada puerto activo.
fn roles(e: &Engine, dev: &str) -> Vec<(String, &'static str, &'static str)> {
    stp(e, dev)
        .ports
        .into_iter()
        .map(|p| (p.port, p.role, p.state))
        .collect()
}

fn blocked(e: &Engine, devs: &[&str]) -> Vec<(String, String)> {
    devs.iter()
        .flat_map(|d| {
            roles(e, d)
                .into_iter()
                .filter(|(_, _, s)| *s != "forwarding")
                .map(move |(p, _, _)| ((*d).to_owned(), p))
        })
        .collect()
}

/// Tres switches en triángulo (s1 raíz por prioridad) con un PC en s2 y otro en s3.
fn triangle_engine(mode: StpMode) -> Engine {
    let mut sws: Vec<Device> = ["s1", "s2", "s3"].iter().map(|s| switch(s)).collect();
    for s in &mut sws {
        s.config.stp.mode = mode;
    }
    sws[0].config.stp.priority = 4096;
    let mut devices = sws;
    devices.push(pc("a", "10.0.0.1", 24, None));
    devices.push(pc("b", "10.0.0.2", 24, None));
    let links = vec![
        link("l12", ("s1", "f0/1"), ("s2", "f0/1"), X),
        link("l23", ("s2", "f0/2"), ("s3", "f0/2"), X),
        link("l31", ("s3", "f0/1"), ("s1", "f0/2"), X),
        link("la", ("a", "eth0"), ("s2", "f0/5"), S),
        link("lb", ("b", "eth0"), ("s3", "f0/5"), S),
    ];
    engine(&project(devices, links))
}

#[test]
fn rstp_triangle_converges_with_one_blocked_port() {
    let mut e = triangle_engine(StpMode::Rstp);
    e.advance(SimTime::from_millis(500));
    let t1 = stp(&e, "s1");
    assert!(t1.is_root);
    assert_eq!(t1.mode, "rstp");
    for s in ["s2", "s3"] {
        let t = stp(&e, s);
        assert!(!t.is_root);
        assert_eq!(t.root, t1.bridge);
        assert_eq!(t.root_cost, 4);
        assert_eq!(t.root_port.as_deref(), Some("f0/1"));
    }
    // Un único puerto bloqueado en todo el triángulo, en el enlace s2–s3.
    let b = blocked(&e, &["s1", "s2", "s3"]);
    assert_eq!(b.len(), 1, "{b:?}");
    assert_eq!(b[0].1, "f0/2");
    // Los puertos hacia los PC son frontera y reenvían.
    assert!(
        stp(&e, "s2")
            .ports
            .iter()
            .any(|p| p.port == "f0/5" && p.edge)
    );

    // Sin tormenta de difusión: el ping llega y el número de eventos es acotado.
    e.drain();
    let before = e.processed();
    input(&mut e, "a", "ping -n 2 10.0.0.2");
    e.advance(SimTime::from_secs(3));
    let outs = e.drain();
    assert!(terminal(&outs, "a").contains("2 enviados, 2 recibidos"));
    assert!(e.processed() - before < 400, "{}", e.processed() - before);
}

#[test]
fn cutting_the_root_link_reconverges_and_shows_it() {
    let mut e = triangle_engine(StpMode::Rstp);
    e.advance(SimTime::from_secs(1));
    let b = blocked(&e, &["s1", "s2", "s3"]);
    let (sw, _) = b[0].clone();
    // Se corta el enlace del switch que bloquea hacia la raíz.
    let cut = if sw == "s2" { "l12" } else { "l31" };
    e.drain();
    e.apply(Command::RemoveLink { id: cut.into() });
    e.advance(SimTime::from_millis(200));
    let outs = e.drain();
    let codes = decisions(&outs);
    assert!(codes.contains(&"stp-port-role"), "{codes:?}");
    assert!(codes.contains(&"stp-forwarding"), "{codes:?}");
    assert_eq!(blocked(&e, &["s1", "s2", "s3"]), Vec::new());
    let t = stp(&e, &sw);
    assert_eq!(t.root_cost, 8);
    assert_eq!(t.root_port.as_deref(), Some("f0/2"));
    assert!(t.topology_changes > 0);

    input(&mut e, "a", "ping -n 2 10.0.0.2");
    e.advance(SimTime::from_secs(3));
    assert!(terminal(&e.drain(), "a").contains("2 enviados, 2 recibidos"));
}

#[test]
fn classic_stp_waits_for_listening_and_learning() {
    let mut e = triangle_engine(StpMode::Stp);
    e.advance(SimTime::from_secs(1));
    let r = roles(&e, "s2");
    assert!(
        r.iter().any(|(p, _, s)| p == "f0/1" && *s == "listening"),
        "{r:?}"
    );
    e.advance(SimTime::from_secs(15));
    let r = roles(&e, "s2");
    assert!(
        r.iter().any(|(p, _, s)| p == "f0/1" && *s == "learning"),
        "{r:?}"
    );
    e.advance(SimTime::from_secs(16));
    let b = blocked(&e, &["s1", "s2", "s3"]);
    assert_eq!(b.len(), 1, "{b:?}");
    let t = stp(&e, "s2");
    assert_eq!(t.mode, "stp");
    assert!(
        t.ports.iter().any(|p| p.state == "blocking")
            || stp(&e, "s3").ports.iter().any(|p| p.state == "blocking")
    );
    input(&mut e, "a", "ping -n 2 10.0.0.2");
    e.advance(SimTime::from_secs(3));
    assert!(terminal(&e.drain(), "a").contains("2 enviados, 2 recibidos"));
}

#[test]
fn bridge_priority_change_moves_the_root() {
    let mut e = triangle_engine(StpMode::Rstp);
    e.advance(SimTime::from_secs(1));
    let mut s3 = switch("s3");
    s3.config.stp.priority = 0;
    e.apply(Command::UpsertDevice {
        device: Box::new(s3),
    });
    e.advance(SimTime::from_secs(1));
    let t3 = stp(&e, "s3");
    assert!(t3.is_root);
    for s in ["s1", "s2"] {
        assert_eq!(stp(&e, s).root, t3.bridge, "{s}");
    }
    assert_eq!(blocked(&e, &["s1", "s2", "s3"]).len(), 1);
}

#[test]
fn hellos_keep_flowing_and_link_ends_report_state() {
    let mut e = triangle_engine(StpMode::Rstp);
    e.advance(SimTime::from_secs(1));
    e.drain();
    e.advance(SimTime::from_secs(4));
    let outs = e.drain();
    let bpdus = outs
        .iter()
        .filter(|o| matches!(o, Out::Trace(t) if t.decision.code == "stp-bpdu-received"))
        .count();
    // Dos saludos por cada puerto designado entre switches (s1 tiene 2, s2 o s3 uno).
    assert!(bpdus >= 6, "{bpdus}");
    let infos = e.link_infos();
    let l23 = infos.iter().find(|l| l.link == "l23").expect("l23");
    let ends = [l23.stp_a, l23.stp_b];
    assert!(ends.contains(&Some("discarding")), "{ends:?}");
    assert!(ends.contains(&Some("forwarding")), "{ends:?}");
    let la = infos.iter().find(|l| l.link == "la").expect("la");
    assert_eq!((la.stp_a, la.stp_b), (None, Some("forwarding")));
}

fn stp_run() -> String {
    let mut e = triangle_engine(StpMode::Rstp);
    e.advance(SimTime::from_secs(1));
    e.apply(Command::RemoveLink { id: "l12".into() });
    input(&mut e, "a", "ping -n 2 10.0.0.2");
    e.advance(SimTime::from_secs(5));
    serde_json::to_string(&e.drain()).expect("json")
}

#[test]
fn stp_is_deterministic() {
    assert_eq!(stp_run(), stp_run());
}

// ------------------------------------------------------------------ RIP y OSPF

use netsim_schema::{OspfConfig, OspfNetwork, RipConfig};

use crate::api::RouteRow;
use crate::tests::router;

/// Triángulo de routers con una LAN en r1 (192.168.1.0/24) y otra en r3 (192.168.3.0/24).
fn routers_triangle(setup: impl Fn(&mut Device)) -> Engine {
    let mut r1 = router(
        "r1",
        &[
            ("g0/0", "10.0.12.1", 30),
            ("g0/1", "10.0.13.1", 30),
            ("g0/2", "192.168.1.1", 24),
        ],
        &[],
    );
    let mut r2 = router(
        "r2",
        &[("g0/0", "10.0.12.2", 30), ("g0/1", "10.0.23.1", 30)],
        &[],
    );
    let mut r3 = router(
        "r3",
        &[
            ("g0/0", "10.0.13.2", 30),
            ("g0/1", "10.0.23.2", 30),
            ("g0/2", "192.168.3.1", 24),
        ],
        &[],
    );
    for r in [&mut r1, &mut r2, &mut r3] {
        setup(r);
    }
    let devices = vec![
        r1,
        r2,
        r3,
        pc("a", "192.168.1.10", 24, Some("192.168.1.1")),
        pc("b", "192.168.3.10", 24, Some("192.168.3.1")),
    ];
    let links = vec![
        link("r12", ("r1", "g0/0"), ("r2", "g0/0"), X),
        link("r13", ("r1", "g0/1"), ("r3", "g0/0"), X),
        link("r23", ("r2", "g0/1"), ("r3", "g0/1"), X),
        link("la", ("a", "eth0"), ("r1", "g0/2"), X),
        link("lb", ("b", "eth0"), ("r3", "g0/2"), X),
    ];
    engine(&project(devices, links))
}

fn rip_on(r: &mut Device) {
    r.config.rip = Some(RipConfig {
        networks: vec![
            "10.0.0.0".into(),
            "192.168.1.0".into(),
            "192.168.3.0".into(),
        ],
        passive_interfaces: vec![],
    });
}

fn ospf_on(r: &mut Device) {
    r.config.ospf = Some(OspfConfig {
        process_id: 1,
        router_id: None,
        networks: vec![OspfNetwork {
            address: "0.0.0.0".into(),
            wildcard: "255.255.255.255".into(),
            area: 0,
        }],
        passive_interfaces: vec![],
    });
}

fn route(e: &Engine, dev: &str, prefix: &str) -> Option<RouteRow> {
    e.tables(dev)?
        .routes
        .into_iter()
        .find(|r| r.prefix == prefix)
}

fn ping_ok(e: &mut Engine) -> bool {
    e.drain();
    input(e, "a", "ping -n 2 192.168.3.10");
    e.advance(SimTime::from_secs(4));
    terminal(&e.drain(), "a").contains("2 enviados, 2 recibidos")
}

#[test]
fn rip_learns_remote_networks_with_hop_counts() {
    let mut e = routers_triangle(rip_on);
    e.advance(SimTime::from_secs(1));
    let r = route(&e, "r1", "192.168.3.0/24").expect("ruta RIP");
    assert_eq!((r.code, r.distance, r.metric), ("R", Some(120), Some(1)));
    assert_eq!(r.next_hop.as_deref(), Some("10.0.13.2"));
    assert_eq!(
        route(&e, "r2", "192.168.1.0/24").and_then(|r| r.metric),
        Some(1)
    );
    // 10.0.23.0/30 está a un salto por r2 y por r3: se queda la primera que llegó.
    assert_eq!(
        route(&e, "r1", "10.0.23.0/30").and_then(|r| r.metric),
        Some(1)
    );
    assert!(ping_ok(&mut e));
}

#[test]
fn rip_reconverges_after_a_link_cut() {
    let mut e = routers_triangle(rip_on);
    e.advance(SimTime::from_secs(1));
    e.drain();
    e.apply(Command::RemoveLink { id: "r13".into() });
    e.advance(SimTime::from_secs(1));
    let codes = decisions(&e.drain());
    assert!(codes.contains(&"rip-iface-down"), "{codes:?}");
    assert!(codes.contains(&"rip-update-received"), "{codes:?}");
    let r = route(&e, "r1", "192.168.3.0/24").expect("ruta alternativa");
    assert_eq!(r.metric, Some(2));
    assert_eq!(r.next_hop.as_deref(), Some("10.0.12.2"));
    assert!(ping_ok(&mut e));
}

#[test]
fn rip_routes_expire_when_a_neighbor_goes_silent() {
    let mut e = routers_triangle(rip_on);
    e.advance(SimTime::from_secs(1));
    // r3 deja de hablar RIP, pero los enlaces siguen arriba.
    let r3 = router(
        "r3",
        &[
            ("g0/0", "10.0.13.2", 30),
            ("g0/1", "10.0.23.2", 30),
            ("g0/2", "192.168.3.1", 24),
        ],
        &[],
    );
    e.apply(Command::UpsertDevice {
        device: Box::new(r3),
    });
    e.advance(SimTime::from_secs(150));
    assert_eq!(route(&e, "r1", "192.168.3.0/24").map(|r| r.code), Some("R"));
    e.advance(SimTime::from_secs(60));
    assert_eq!(route(&e, "r1", "192.168.3.0/24"), None);
}

#[test]
fn passive_rip_interface_listens_but_does_not_send() {
    let mut e = routers_triangle(|r| {
        rip_on(r);
        if r.id == "r1"
            && let Some(c) = r.config.rip.as_mut()
        {
            c.passive_interfaces = vec!["g0/2".into()];
        }
    });
    e.advance(SimTime::from_secs(31));
    let outs = e.drain();
    let sent_on_lan = outs.iter().any(|o| {
        matches!(o, Out::Trace(t) if t.device == "r1" && t.port.as_deref() == Some("g0/2")
            && t.decision.code == "rip-update-sent")
    });
    assert!(!sent_on_lan);
    // La red de la LAN se sigue anunciando.
    assert!(route(&e, "r3", "192.168.1.0/24").is_some());
}

#[test]
fn ospf_forms_adjacencies_and_computes_costs() {
    let mut e = routers_triangle(ospf_on);
    e.advance(SimTime::from_secs(1));
    let t = e.tables("r1").and_then(|t| t.ospf).expect("ospf");
    assert_eq!(t.router_id, "192.168.1.1");
    assert_eq!(t.neighbors.len(), 2);
    assert!(
        t.neighbors.iter().all(|n| n.state == "full"),
        "{:?}",
        t.neighbors
    );
    assert_eq!(t.lsas, 3);
    let r = route(&e, "r1", "192.168.3.0/24").expect("ruta OSPF");
    assert_eq!((r.code, r.distance, r.metric), ("O", Some(110), Some(2)));
    assert_eq!(r.next_hop.as_deref(), Some("10.0.13.2"));
    assert!(ping_ok(&mut e));
}

#[test]
fn ospf_reconverges_after_a_link_cut() {
    let mut e = routers_triangle(ospf_on);
    e.advance(SimTime::from_secs(1));
    e.drain();
    e.apply(Command::RemoveLink { id: "r13".into() });
    e.advance(SimTime::from_millis(100));
    let codes = decisions(&e.drain());
    assert!(codes.contains(&"ospf-neighbor-down"), "{codes:?}");
    assert!(codes.contains(&"ospf-spf"), "{codes:?}");
    let r = route(&e, "r1", "192.168.3.0/24").expect("ruta alternativa");
    assert_eq!(r.metric, Some(3));
    assert_eq!(r.next_hop.as_deref(), Some("10.0.12.2"));
    assert!(ping_ok(&mut e));
}

#[test]
fn ospf_dead_timer_drops_a_silent_neighbor() {
    let mut e = routers_triangle(ospf_on);
    e.advance(SimTime::from_secs(1));
    let mut r3 = router(
        "r3",
        &[
            ("g0/0", "10.0.13.2", 30),
            ("g0/1", "10.0.23.2", 30),
            ("g0/2", "192.168.3.1", 24),
        ],
        &[],
    );
    r3.config.ospf = None;
    e.apply(Command::UpsertDevice {
        device: Box::new(r3),
    });
    e.drain();
    e.advance(SimTime::from_secs(45));
    let codes = decisions(&e.drain());
    assert!(codes.contains(&"ospf-dead-timer"), "{codes:?}");
    let t = e.tables("r1").and_then(|t| t.ospf).expect("ospf");
    assert_eq!(t.neighbors.len(), 1);
    assert_eq!(route(&e, "r1", "192.168.3.0/24"), None);
}

#[test]
fn ospf_beats_rip_by_administrative_distance() {
    let mut e = routers_triangle(|r| {
        rip_on(r);
        ospf_on(r);
    });
    e.advance(SimTime::from_secs(1));
    let rows: Vec<RouteRow> = e
        .tables("r1")
        .expect("r1")
        .routes
        .into_iter()
        .filter(|r| r.prefix == "192.168.3.0/24")
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].code, "O");
}

#[test]
fn ospf_cost_override_changes_the_path() {
    let mut e = routers_triangle(|r| {
        ospf_on(r);
        if r.id == "r1" {
            r.config
                .interfaces
                .entry("g0/1".into())
                .or_default()
                .ospf_cost = Some(10);
        }
    });
    e.advance(SimTime::from_secs(1));
    let r = route(&e, "r1", "192.168.3.0/24").expect("ruta");
    assert_eq!(r.next_hop.as_deref(), Some("10.0.12.2"));
    assert_eq!(r.metric, Some(3));
}

fn routing_run() -> String {
    let mut e = routers_triangle(|r| {
        rip_on(r);
        ospf_on(r);
    });
    e.advance(SimTime::from_secs(1));
    e.apply(Command::RemoveLink { id: "r13".into() });
    input(&mut e, "a", "ping -n 2 192.168.3.10");
    e.advance(SimTime::from_secs(40));
    serde_json::to_string(&e.drain()).expect("json")
}

#[test]
fn routing_is_deterministic() {
    assert_eq!(routing_run(), routing_run());
}

// ------------------------------------------------------------------ ACL y NAT

use netsim_schema::{
    Acl, AclAction, AclAddress, AclEntry, AclKind, AclProtocol, DeviceKind, HttpPage, NatDynamic,
    NatPool, NatSide, NatStatic, PortMatch, PortOp,
};

fn any() -> AclAddress {
    AclAddress {
        address: "0.0.0.0".into(),
        wildcard: "255.255.255.255".into(),
    }
}

fn host(ip: &str) -> AclAddress {
    AclAddress {
        address: ip.into(),
        wildcard: "0.0.0.0".into(),
    }
}

fn entry(
    action: AclAction,
    protocol: AclProtocol,
    src: AclAddress,
    dst: Option<AclAddress>,
) -> AclEntry {
    AclEntry {
        action,
        protocol,
        source: src,
        source_port: None,
        destination: dst,
        destination_port: None,
        icmp_type: None,
    }
}

fn web_server(id: &str, ip: &str, len: u8, gw: &str) -> Device {
    let mut s = pc(id, ip, len, Some(gw));
    s.kind = DeviceKind::Server;
    s.config.http_pages.push(HttpPage {
        path: "/".into(),
        content: "Intranet\nHola".into(),
    });
    s
}

/// a (.10) y c (.11) en 192.168.1.0/24 tras s1 → r1 g0/0; srv 192.168.2.10 en r1 g0/1.
fn acl_lab(setup: impl Fn(&mut Device)) -> Engine {
    let mut r1 = router(
        "r1",
        &[("g0/0", "192.168.1.1", 24), ("g0/1", "192.168.2.1", 24)],
        &[],
    );
    setup(&mut r1);
    let devices = vec![
        r1,
        switch("s1"),
        pc("a", "192.168.1.10", 24, Some("192.168.1.1")),
        pc("c", "192.168.1.11", 24, Some("192.168.1.1")),
        web_server("srv", "192.168.2.10", 24, "192.168.2.1"),
    ];
    let links = vec![
        link("l1", ("a", "eth0"), ("s1", "f0/1"), S),
        link("l2", ("c", "eth0"), ("s1", "f0/2"), S),
        link("l3", ("s1", "f0/8"), ("r1", "g0/0"), S),
        link("l4", ("srv", "eth0"), ("r1", "g0/1"), X),
    ];
    let mut e = engine(&project(devices, links));
    e.advance(SimTime::from_millis(50));
    e
}

#[derive(Debug, PartialEq, Eq)]
enum Seen {
    Ok,
    /// Rechazado con "prohibido por una ACL".
    Prohibited,
    Failed,
}

fn try_ping(e: &mut Engine, from: &str, to: &str) -> Seen {
    e.drain();
    // Los routers usan la orden del IOS (cinco ecos); los PC, la de Windows.
    let router = from.starts_with('r');
    let line = if router {
        format!("ping {to}")
    } else {
        format!("ping -n 1 {to}")
    };
    input(e, from, &line);
    e.advance(SimTime::from_secs(if router { 12 } else { 3 }));
    let t = terminal(&e.drain(), from);
    if t.contains("1 recibidos") || t.contains("!!!!!") {
        Seen::Ok
    } else if t.contains("prohibido por una ACL") {
        Seen::Prohibited
    } else {
        Seen::Failed
    }
}

fn try_web(e: &mut Engine, from: &str, url: &str) -> Seen {
    e.drain();
    e.apply(Command::Browse {
        device: from.into(),
        url: url.into(),
    });
    e.advance(SimTime::from_secs(8));
    let outs = e.drain();
    let ok = outs.iter().any(|o| {
        matches!(
            o,
            Out::Browser {
                status: Some(200),
                ..
            }
        )
    });
    let prohibited = outs.iter().any(|o| {
        matches!(
            o,
            Out::Browser {
                error: Some("prohibited"),
                ..
            }
        )
    });
    if ok {
        Seen::Ok
    } else if prohibited {
        Seen::Prohibited
    } else {
        Seen::Failed
    }
}

fn set_acl(r: &mut Device, acl: Acl, iface: &str, inbound: bool) {
    r.config.acls.push(acl.clone());
    let c = r.config.interfaces.entry(iface.into()).or_default();
    if inbound {
        c.acl_in = Some(acl.name);
    } else {
        c.acl_out = Some(acl.name);
    }
}

/// ACL 100 en la entrada de g0/0: sin web para c, sin ping para a, el resto pasa.
fn extended_100(r: &mut Device) {
    let mut deny_web = entry(
        AclAction::Deny,
        AclProtocol::Tcp,
        host("192.168.1.11"),
        Some(host("192.168.2.10")),
    );
    deny_web.destination_port = Some(PortMatch {
        op: PortOp::Eq,
        port: 80,
        port_end: None,
    });
    let mut deny_echo = entry(
        AclAction::Deny,
        AclProtocol::Icmp,
        host("192.168.1.10"),
        Some(any()),
    );
    deny_echo.icmp_type = Some("echo".into());
    let acl = Acl {
        name: "100".into(),
        kind: AclKind::Extended,
        entries: vec![
            deny_web,
            deny_echo,
            entry(AclAction::Permit, AclProtocol::Ip, any(), Some(any())),
        ],
    };
    set_acl(r, acl, "g0/0", true);
}

/// ACL 10 en la salida de g0/1: solo deja pasar a a.
fn standard_10(r: &mut Device) {
    let acl = Acl {
        name: "10".into(),
        kind: AclKind::Standard,
        entries: vec![entry(
            AclAction::Permit,
            AclProtocol::Ip,
            host("192.168.1.10"),
            None,
        )],
    };
    set_acl(r, acl, "g0/1", false);
}

#[test]
fn acl_case_table() {
    type Setup = fn(&mut Device);
    let none: Setup = |_| {};
    let missing: Setup = |r| {
        r.config.interfaces.entry("g0/0".into()).or_default().acl_in = Some("NO-EXISTE".into());
    };
    // (configuración, origen, acción, destino, resultado esperado)
    let cases: Vec<(&str, Setup, &str, &str, &str, Seen)> = vec![
        ("sin ACL", none, "a", "ping", "192.168.2.10", Seen::Ok),
        ("sin ACL", none, "c", "web", "http://192.168.2.10", Seen::Ok),
        (
            "ACL inexistente",
            missing,
            "a",
            "ping",
            "192.168.2.10",
            Seen::Ok,
        ),
        (
            "100 in",
            extended_100,
            "a",
            "ping",
            "192.168.2.10",
            Seen::Prohibited,
        ),
        (
            "100 in",
            extended_100,
            "c",
            "ping",
            "192.168.2.10",
            Seen::Ok,
        ),
        (
            "100 in",
            extended_100,
            "a",
            "web",
            "http://192.168.2.10",
            Seen::Ok,
        ),
        (
            "100 in",
            extended_100,
            "c",
            "web",
            "http://192.168.2.10",
            Seen::Prohibited,
        ),
        // La ACL de entrada también protege al propio router.
        (
            "100 in",
            extended_100,
            "a",
            "ping",
            "192.168.1.1",
            Seen::Prohibited,
        ),
        ("10 out", standard_10, "a", "ping", "192.168.2.10", Seen::Ok),
        (
            "10 out",
            standard_10,
            "c",
            "ping",
            "192.168.2.10",
            Seen::Prohibited,
        ),
        (
            "10 out",
            standard_10,
            "c",
            "web",
            "http://192.168.2.10",
            Seen::Prohibited,
        ),
        // La salida no filtra lo que va al router ni lo que origina.
        ("10 out", standard_10, "c", "ping", "192.168.2.1", Seen::Ok),
        (
            "10 out",
            standard_10,
            "r1",
            "ping",
            "192.168.2.10",
            Seen::Ok,
        ),
    ];
    for (name, setup, from, action, to, want) in cases {
        let mut e = acl_lab(setup);
        let got = match action {
            "ping" => try_ping(&mut e, from, to),
            _ => try_web(&mut e, from, to),
        };
        assert_eq!(got, want, "{name}: {from} {action} {to}");
    }
}

#[test]
fn acl_counters_and_denial_trace() {
    let mut e = acl_lab(standard_10);
    assert_eq!(try_ping(&mut e, "a", "192.168.2.10"), Seen::Ok);
    e.drain();
    input(&mut e, "c", "ping -n 2 192.168.2.10");
    e.advance(SimTime::from_secs(4));
    let outs = e.drain();
    let denied = outs.iter().find_map(|o| match o {
        Out::Trace(t) if t.decision.code == "acl-denied" => Some(t.decision.args.clone()),
        _ => None,
    });
    let args = denied.expect("traza de denegación");
    assert_eq!(args[0], "10");
    assert_eq!(args[1], "out");
    assert_eq!(args[2], "g0/1");
    let acls = e.tables("r1").expect("r1").acls;
    assert_eq!(acls.len(), 1);
    assert_eq!(acls[0].entries[0].text, "permit host 192.168.1.10");
    assert_eq!(acls[0].entries[0].matches, 1);
    assert_eq!(acls[0].implicit_matches, 2);
}

/// Dentro: a, c (192.168.1.0/24) y un servidor web en .20. Fuera: r1 g0/1 203.0.113.1 y
/// el servidor público pub 203.0.113.10.
fn nat_lab(setup: impl Fn(&mut Device)) -> Engine {
    let mut r1 = router(
        "r1",
        &[("g0/0", "192.168.1.1", 24), ("g0/1", "203.0.113.1", 24)],
        &[],
    );
    r1.config.interfaces.entry("g0/0".into()).or_default().nat = Some(NatSide::Inside);
    r1.config.interfaces.entry("g0/1".into()).or_default().nat = Some(NatSide::Outside);
    r1.config.acls.push(Acl {
        name: "1".into(),
        kind: AclKind::Standard,
        entries: vec![entry(
            AclAction::Permit,
            AclProtocol::Ip,
            AclAddress {
                address: "192.168.1.0".into(),
                wildcard: "0.0.0.255".into(),
            },
            None,
        )],
    });
    setup(&mut r1);
    let devices = vec![
        r1,
        switch("s1"),
        pc("a", "192.168.1.10", 24, Some("192.168.1.1")),
        pc("c", "192.168.1.11", 24, Some("192.168.1.1")),
        web_server("web", "192.168.1.20", 24, "192.168.1.1"),
        web_server("pub", "203.0.113.10", 24, "203.0.113.1"),
    ];
    let links = vec![
        link("l1", ("a", "eth0"), ("s1", "f0/1"), S),
        link("l2", ("c", "eth0"), ("s1", "f0/2"), S),
        link("l3", ("web", "eth0"), ("s1", "f0/3"), S),
        link("l4", ("s1", "f0/8"), ("r1", "g0/0"), S),
        link("l5", ("pub", "eth0"), ("r1", "g0/1"), X),
    ];
    let mut e = engine(&project(devices, links));
    e.advance(SimTime::from_millis(50));
    e
}

fn pat_on_interface(r: &mut Device) {
    r.config.nat.dynamics.push(NatDynamic {
        acl: "1".into(),
        pool: None,
        interface: Some("g0/1".into()),
        overload: true,
    });
}

#[test]
fn pat_shares_the_outside_address() {
    let mut e = nat_lab(pat_on_interface);
    assert_eq!(try_ping(&mut e, "a", "203.0.113.10"), Seen::Ok);
    assert_eq!(try_ping(&mut e, "c", "203.0.113.10"), Seen::Ok);
    let rows = e.tables("r1").expect("r1").nat;
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(
        rows.iter()
            .all(|r| r.protocol == Some("icmp") && r.inside_global.starts_with("203.0.113.1:"))
    );
    // Mismo identificador de eco en a y c: el segundo recibe otro puerto global.
    assert_ne!(rows[0].inside_global, rows[1].inside_global);
    // El servidor público solo conoce la dirección exterior del router.
    let arp = e.tables("pub").expect("pub").arp;
    assert!(arp.iter().all(|r| r.ip == "203.0.113.1"), "{arp:?}");
}

#[test]
fn dynamic_pool_runs_out_of_addresses() {
    let mut e = nat_lab(|r| {
        r.config.nat.pools.push(NatPool {
            name: "P".into(),
            start: "203.0.113.100".into(),
            end: "203.0.113.100".into(),
            prefix_length: 24,
        });
        r.config.nat.dynamics.push(NatDynamic {
            acl: "1".into(),
            pool: Some("P".into()),
            interface: None,
            overload: false,
        });
    });
    // El router responde a ARP por la dirección del pool.
    assert_eq!(try_ping(&mut e, "a", "203.0.113.10"), Seen::Ok);
    assert_eq!(try_ping(&mut e, "c", "203.0.113.10"), Seen::Failed);
    let rows = e.tables("r1").expect("r1").nat;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (
            rows[0].inside_local.as_str(),
            rows[0].inside_global.as_str()
        ),
        ("192.168.1.10", "203.0.113.100")
    );
}

#[test]
fn static_nat_and_port_forwarding_reach_inside_hosts() {
    let mut e = nat_lab(|r| {
        r.config.nat.statics.push(NatStatic {
            protocol: None,
            local: "192.168.1.10".into(),
            local_port: None,
            global: "203.0.113.50".into(),
            global_port: None,
        });
        r.config.nat.statics.push(NatStatic {
            protocol: Some(netsim_schema::NatProtocol::Tcp),
            local: "192.168.1.20".into(),
            local_port: Some(80),
            global: "203.0.113.80".into(),
            global_port: Some(80),
        });
    });
    assert_eq!(try_ping(&mut e, "pub", "203.0.113.50"), Seen::Ok);
    assert_eq!(try_web(&mut e, "pub", "http://203.0.113.80"), Seen::Ok);
    let codes = {
        e.drain();
        input(&mut e, "pub", "ping -n 1 203.0.113.50");
        e.advance(SimTime::from_secs(2));
        decisions(&e.drain())
    };
    assert!(codes.contains(&"nat-translate-in"), "{codes:?}");
    assert!(codes.contains(&"nat-translate-out"), "{codes:?}");
    let rows = e.tables("r1").expect("r1").nat;
    assert!(
        rows.iter()
            .any(|r| r.fixed && r.protocol == Some("tcp") && r.inside_global == "203.0.113.80:80")
    );
}

fn nat_run() -> String {
    let mut e = nat_lab(|r| {
        pat_on_interface(r);
        extended_100(r);
    });
    input(&mut e, "a", "ping -n 2 203.0.113.10");
    input(&mut e, "c", "ping -n 2 203.0.113.10");
    e.advance(SimTime::from_secs(5));
    serde_json::to_string(&e.drain()).expect("json")
}

#[test]
fn acl_and_nat_are_deterministic() {
    assert_eq!(nat_run(), nat_run());
}

// ------------------------------------------------------------------ consola

fn cli(e: &mut Engine, dev: &str, lines: &[&str]) -> String {
    e.drain();
    for l in lines {
        input(e, dev, l);
    }
    e.advance(SimTime::from_millis(10));
    terminal(&e.drain(), dev)
}

#[test]
fn cli_configures_stp_and_shows_the_tree() {
    let mut e = triangle_engine(StpMode::Rstp);
    e.advance(SimTime::from_secs(1));
    let out = cli(
        &mut e,
        "s3",
        &[
            "enable",
            "conf t",
            "spanning-tree priority 4097",
            "spanning-tree vlan 1 priority 0",
            "interface f0/5",
            "spanning-tree portfast",
            "end",
        ],
    );
    assert!(out.contains("múltiplos de 4096"), "{out}");
    assert!(out.contains("portfast solo hacia equipos finales"), "{out}");
    e.advance(SimTime::from_secs(1));
    let out = cli(&mut e, "s3", &["show spanning-tree"]);
    assert!(out.contains("Este switch es la raíz"), "{out}");
    assert!(out.contains("rstp (802.1w)"), "{out}");
    let run = cli(&mut e, "s3", &["show running-config"]);
    assert!(run.contains("spanning-tree mode rapid-pvst"), "{run}");
    assert!(run.contains("spanning-tree priority 0"), "{run}");
    assert!(run.contains(" spanning-tree portfast"), "{run}");
    let out = cli(
        &mut e,
        "s3",
        &[
            "conf t",
            "spanning-tree mode stp",
            "end",
            "show spanning-tree",
        ],
    );
    assert!(out.contains("stp (802.1D)"), "{out}");
}

#[test]
fn cli_configures_rip_and_ospf() {
    let mut e = routers_triangle(|_| {});
    for r in ["r1", "r2", "r3"] {
        let out = cli(
            &mut e,
            r,
            &[
                "enable",
                "conf t",
                "router ospf 1",
                "network 10.0.0.0 0.255.255.255 area 0",
                "network 192.168.0.0 0.0.255.255 area 0",
                "end",
            ],
        );
        assert!(!out.contains('%'), "{r}: {out}");
    }
    e.advance(SimTime::from_secs(1));
    let out = cli(&mut e, "r1", &["show ip ospf neighbor"]);
    assert_eq!(out.matches("FULL/").count(), 2, "{out}");
    let out = cli(&mut e, "r1", &["show ip route"]);
    assert!(out.contains("O  192.168.3.0/24"), "{out}");
    assert!(out.contains("[110/2]"), "{out}");
    let out = cli(
        &mut e,
        "r1",
        &[
            "conf t",
            "router ospf 1",
            "network 10.0.0.0 0.255.255.255 area x",
            "end",
        ],
    );
    // Las áreas distintas de 0 se admiten desde la Fase 5; un valor que no es área, no.
    assert!(out.contains("Área no válida"), "{out}");

    let out = cli(
        &mut e,
        "r2",
        &[
            "conf t",
            "router rip",
            "version 1",
            "version 2",
            "network 10.1.2.3",
            "no auto-summary",
            "passive-interface g0/0",
            "end",
            "show ip protocols",
        ],
    );
    assert!(out.contains("Solo se admite RIP versión 2"), "{out}");
    assert!(out.contains("Redes: 10.0.0.0"), "{out}");
    assert!(out.contains("Pasivas: g0/0"), "{out}");
    let run = cli(&mut e, "r2", &["show running-config"]);
    assert!(
        run.contains("router rip\n version 2\n network 10.0.0.0\n passive-interface g0/0"),
        "{run}"
    );
    assert!(
        run.contains("router ospf 1\n network 10.0.0.0 0.255.255.255 area 0"),
        "{run}"
    );
}

#[test]
fn cli_configures_acls_and_nat() {
    let mut e = nat_lab(|_| {});
    let out = cli(
        &mut e,
        "r1",
        &[
            "enable",
            "conf t",
            "access-list 300 permit any",
            "access-list 110 deny icmp host 192.168.1.11 any echo",
            "access-list 110 permit ip any any",
            "access-list 110 permit tcp any eq 80 host",
            "ip access-list extended WEB",
            "permit tcp any host 192.168.1.20 eq www",
            "deny udp any range 100 50 any",
            "exit",
            "interface g0/0",
            "ip access-group 110 in",
            "exit",
            "ip nat inside source list 1 interface g0/1 overload",
            "ip nat pool P 203.0.113.100 203.0.113.110 netmask 255.255.255.0",
            "ip nat inside source static tcp 192.168.1.20 80 203.0.113.80 80",
            "end",
        ],
    );
    assert!(out.contains("1-99 estándar"), "{out}");
    assert_eq!(out.matches("Entrada no válida").count(), 2, "{out}");
    assert_eq!(try_ping(&mut e, "c", "203.0.113.10"), Seen::Prohibited);
    assert_eq!(try_ping(&mut e, "a", "203.0.113.10"), Seen::Ok);
    let out = cli(&mut e, "r1", &["show access-lists"]);
    assert!(out.contains("Lista de acceso extendida 110"), "{out}");
    assert!(
        out.contains("deny icmp host 192.168.1.11 any echo (1 coincidencias)"),
        "{out}"
    );
    assert!(
        out.contains("permit tcp any host 192.168.1.20 eq 80"),
        "{out}"
    );
    let out = cli(&mut e, "r1", &["show ip nat translations"]);
    assert!(out.contains("icmp  203.0.113.1:1"), "{out}");
    assert!(out.contains("tcp   203.0.113.80:80"), "{out}");
    let run = cli(&mut e, "r1", &["show running-config"]);
    for want in [
        " ip access-group 110 in",
        " ip nat inside",
        " ip nat outside",
        "ip nat pool P 203.0.113.100 203.0.113.110 netmask 255.255.255.0",
        "ip nat inside source list 1 interface g0/1 overload",
        "ip nat inside source static tcp 192.168.1.20 80 203.0.113.80 80",
        "access-list 110 deny icmp host 192.168.1.11 any echo",
        "ip access-list extended WEB\n permit tcp any host 192.168.1.20 eq 80",
    ] {
        assert!(run.contains(want), "{want}\n{run}");
    }
    // Quitar la lista de la interfaz vuelve a dejar pasar el ping.
    cli(
        &mut e,
        "r1",
        &[
            "conf t",
            "interface g0/0",
            "no ip access-group 110 in",
            "end",
        ],
    );
    assert_eq!(try_ping(&mut e, "c", "203.0.113.10"), Seen::Ok);
}

// ---------------------------------------------------------------------------------------
// Proyectos de ejemplo que se distribuyen (`examples/fase3-*.nlt`, generados con el catálogo
// de la app): cada uno cumple su parte del criterio de terminado.

fn shipped(json: &str) -> Engine {
    let p = netsim_schema::parse_project(json).expect("el ejemplo se carga");
    assert_eq!(netsim_schema::validate(&p), Vec::new());
    crate::tests::engine(&p)
}

#[test]
fn shipped_stp_example_blocks_one_port_and_pings() {
    let mut e = shipped(include_str!("../../../examples/fase3-stp.nlt"));
    e.advance(SimTime::from_secs(5));
    assert!(stp(&e, "sw1").is_root);
    assert_eq!(blocked(&e, &["sw1", "sw2", "sw3"]).len(), 1);
    assert_eq!(try_ping(&mut e, "pc1", "10.0.0.12"), Seen::Ok);
    e.apply(Command::RemoveLink { id: "l1".into() });
    e.advance(SimTime::from_secs(5));
    assert_eq!(blocked(&e, &["sw1", "sw2", "sw3"]), Vec::new());
    assert_eq!(try_ping(&mut e, "pc1", "10.0.0.12"), Seen::Ok);
}

#[test]
fn shipped_ospf_example_converges_and_reroutes() {
    let mut e = shipped(include_str!("../../../examples/fase3-ospf.nlt"));
    e.advance(SimTime::from_secs(30));
    assert_eq!(try_ping(&mut e, "pc1", "192.168.2.10"), Seen::Ok);
    e.apply(Command::RemoveLink { id: "l3".into() });
    e.advance(SimTime::from_secs(5));
    assert_eq!(try_ping(&mut e, "pc1", "192.168.2.10"), Seen::Ok);
}

#[test]
fn shipped_acl_nat_example_lets_only_pc1_browse() {
    let mut e = shipped(include_str!("../../../examples/fase3-acl-nat.nlt"));
    e.advance(SimTime::from_secs(3));
    assert_eq!(try_web(&mut e, "pc1", "http://203.0.113.10"), Seen::Ok);
    assert_eq!(
        try_web(&mut e, "pc2", "http://203.0.113.10"),
        Seen::Prohibited
    );
    assert_eq!(try_ping(&mut e, "pc2", "203.0.113.10"), Seen::Ok);
    let nat = e.tables("r1").expect("r1").nat;
    assert!(
        nat.iter()
            .any(|r| r.inside_local.starts_with("192.168.1.10")),
        "{nat:?}"
    );
}
