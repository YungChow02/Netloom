//! Escenarios de red completos sobre el motor.

use std::collections::BTreeMap;

use netsim_schema::{
    CableKind, Device, DeviceConfig, DeviceKind, Endpoint, InterfaceConfig, Ipv4Config, Link,
    Locale, NewProject, Point, Port, PortMedia, ProjectFile, StaticRoute,
};
use proptest::prelude::*;

use crate::api::{Command, LinkStatus, Out};
use crate::{Engine, SimTime};

pub(crate) fn mac(dev: &str, i: usize) -> String {
    let h = dev
        .bytes()
        .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(u32::from(b)));
    let b = h.to_be_bytes();
    format!(
        "02:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        b[0], b[1], b[2], b[3], i
    )
}

pub(crate) fn ports(dev: &str, names: &[String]) -> Vec<Port> {
    names
        .iter()
        .enumerate()
        .map(|(i, n)| Port {
            id: n.clone(),
            name: n.clone(),
            media: PortMedia::Copper,
            mac: mac(dev, i),
            speed_mbps: 1000,
        })
        .collect()
}

pub(crate) fn device(id: &str, kind: DeviceKind, names: &[String], config: DeviceConfig) -> Device {
    Device {
        id: id.into(),
        kind,
        model: "test".into(),
        name: id.into(),
        position: Point { x: 0.0, y: 0.0 },
        ports: ports(id, names),
        config,
        powered: true,
    }
}

pub(crate) fn ipcfg(ip: &str, len: u8) -> Ipv4Config {
    Ipv4Config::Static {
        address: ip.into(),
        prefix_length: len,
    }
}

pub(crate) fn pc(id: &str, ip: &str, len: u8, gw: Option<&str>) -> Device {
    let mut c = DeviceConfig {
        hostname: id.into(),
        ..DeviceConfig::default()
    };
    c.interfaces.insert(
        "eth0".into(),
        InterfaceConfig {
            ipv4: Some(ipcfg(ip, len)),
            ..Default::default()
        },
    );
    c.default_gateway = gw.map(Into::into);
    device(id, DeviceKind::Pc, &["eth0".into()], c)
}

pub(crate) fn switch(id: &str) -> Device {
    let names: Vec<String> = (1..=8).map(|i| format!("f0/{i}")).collect();
    device(
        id,
        DeviceKind::SwitchL2,
        &names,
        DeviceConfig {
            hostname: id.into(),
            ..Default::default()
        },
    )
}

/// Router con g0/0..g0/2; las interfaces listadas quedan encendidas con su IP.
pub(crate) fn router(id: &str, ifaces: &[(&str, &str, u8)], routes: &[(&str, &str)]) -> Device {
    let names: Vec<String> = (0..3).map(|i| format!("g0/{i}")).collect();
    let mut c = DeviceConfig {
        hostname: id.into(),
        ..DeviceConfig::default()
    };
    for n in &names {
        c.interfaces.insert(
            n.clone(),
            InterfaceConfig {
                shutdown: true,
                ..Default::default()
            },
        );
    }
    for (p, ip, len) in ifaces {
        c.interfaces.insert(
            (*p).into(),
            InterfaceConfig {
                shutdown: false,
                ipv4: Some(ipcfg(ip, *len)),
                ..Default::default()
            },
        );
    }
    c.static_routes = routes
        .iter()
        .map(|(prefix, nh)| StaticRoute {
            prefix: (*prefix).into(),
            next_hop: Some((*nh).into()),
            exit_port: None,
            distance: None,
        })
        .collect();
    device(id, DeviceKind::Router, &names, c)
}

pub(crate) fn link(id: &str, a: (&str, &str), b: (&str, &str), cable: CableKind) -> Link {
    Link {
        id: id.into(),
        a: Endpoint {
            device: a.0.into(),
            port: a.1.into(),
        },
        b: Endpoint {
            device: b.0.into(),
            port: b.1.into(),
        },
        cable,
    }
}

use CableKind::{CopperCross as X, CopperStraight as S};

pub(crate) fn project(devices: Vec<Device>, links: Vec<Link>) -> ProjectFile {
    let mut p = ProjectFile::new_empty(&NewProject {
        id: "p".into(),
        title: "t".into(),
        now_iso: "2026-11-23T00:00:00Z".into(),
        locale: Locale::Es,
        seed: "seed".into(),
        app_version: "test".into(),
    });
    p.devices = devices
        .into_iter()
        .map(|d| (d.id.clone(), d))
        .collect::<BTreeMap<_, _>>();
    p.links = links.into_iter().map(|l| (l.id.clone(), l)).collect();
    p
}

pub(crate) fn engine(p: &ProjectFile) -> Engine {
    let mut e = Engine::new("seed");
    e.load_project(p);
    e
}

pub(crate) fn input(e: &mut Engine, dev: &str, line: &str) {
    e.apply(Command::TerminalInput {
        device: dev.into(),
        line: line.into(),
    });
}

pub(crate) fn terminal(outs: &[Out], dev: &str) -> String {
    outs.iter()
        .filter_map(|o| match o {
            Out::Terminal { device, text } if device == dev => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

pub(crate) fn decisions(outs: &[Out]) -> Vec<&'static str> {
    outs.iter()
        .filter_map(|o| match o {
            Out::Trace(t) => Some(t.decision.code),
            _ => None,
        })
        .collect()
}

pub(crate) fn link_state(outs: &[Out], id: &str) -> Option<(LinkStatus, Option<&'static str>)> {
    outs.iter().rev().find_map(|o| match o {
        Out::LinkState(i) if i.link == id => Some((i.state, i.reason)),
        _ => None,
    })
}

/// PC1 — SW1 — PC2 en la misma red.
fn lan() -> ProjectFile {
    project(
        vec![
            pc("pc1", "192.168.1.10", 24, None),
            pc("pc2", "192.168.1.20", 24, None),
            switch("sw1"),
        ],
        vec![
            link("l1", ("pc1", "eth0"), ("sw1", "f0/1"), S),
            link("l2", ("pc2", "eth0"), ("sw1", "f0/2"), S),
        ],
    )
}

/// PC1 — SW1 — R1 — SW2 — PC2, dos redes.
fn routed() -> ProjectFile {
    project(
        vec![
            pc("pc1", "192.168.1.10", 24, Some("192.168.1.1")),
            pc("pc2", "10.0.0.20", 24, Some("10.0.0.1")),
            switch("sw1"),
            switch("sw2"),
            router(
                "r1",
                &[("g0/0", "192.168.1.1", 24), ("g0/1", "10.0.0.1", 24)],
                &[],
            ),
        ],
        vec![
            link("l1", ("pc1", "eth0"), ("sw1", "f0/1"), S),
            link("l2", ("sw1", "f0/2"), ("r1", "g0/0"), S),
            link("l3", ("r1", "g0/1"), ("sw2", "f0/1"), S),
            link("l4", ("sw2", "f0/2"), ("pc2", "eth0"), S),
        ],
    )
}

#[test]
fn ping_inside_a_lan() {
    let mut e = engine(&lan());
    let initial = e.drain();
    assert_eq!(link_state(&initial, "l1"), Some((LinkStatus::Up, None)));
    input(&mut e, "pc1", "ping 192.168.1.20");
    e.advance(SimTime::from_secs(10));
    let outs = e.drain();
    let text = terminal(&outs, "pc1");
    assert_eq!(
        text.matches("Respuesta de 192.168.1.20: bytes=32").count(),
        4,
        "{text}"
    );
    assert!(
        text.contains("4 enviados, 4 recibidos, 0 perdidos (0 % de pérdida)"),
        "{text}"
    );
    let d = decisions(&outs);
    for code in [
        "arp-request-sent",
        "sw-flood-broadcast",
        "arp-reply-sent",
        "sw-forward",
        "arp-learned",
        "echo-request-received",
        "echo-reply-received",
    ] {
        assert!(d.contains(&code), "falta {code}: {d:?}");
    }
    let sw = e.tables("sw1").expect("sw1");
    assert_eq!(sw.mac_table.len(), 2);
    let pc1 = e.tables("pc1").expect("pc1");
    assert_eq!(pc1.arp.len(), 1);
    assert_eq!(pc1.arp[0].ip, "192.168.1.20");
    // El prompt vuelve a estar libre al terminar.
    assert!(
        outs.iter().any(
            |o| matches!(o, Out::TerminalState { device, busy: false, .. } if device == "pc1")
        )
    );
}

#[test]
fn ping_across_a_router_decrements_ttl() {
    let mut e = engine(&routed());
    input(&mut e, "pc1", "ping -n 2 10.0.0.20");
    e.advance(SimTime::from_secs(10));
    let outs = e.drain();
    let text = terminal(&outs, "pc1");
    assert_eq!(text.matches("TTL=127").count(), 2, "{text}");
    assert!(decisions(&outs).contains(&"ip-forward-direct"));
    let r = e.tables("r1").expect("r1");
    assert_eq!(r.routes.len(), 2);
    assert_eq!(r.arp.len(), 2);
}

#[test]
fn ping_times_and_summary_with_english_locale() {
    let mut e = engine(&lan());
    e.apply(Command::SetLocale { locale: Locale::En });
    input(&mut e, "pc1", "ping -n 2 192.168.1.20");
    e.advance(SimTime::from_secs(5));
    let text = terminal(&e.drain(), "pc1");
    // PC → SW → PC: 2 ms ida y 2 ms vuelta. El primer eco espera además la resolución
    // ARP (otros 4 ms); el segundo ya encuentra la MAC en caché.
    assert!(
        text.contains("Reply from 192.168.1.20: bytes=32 time=8 ms TTL=128"),
        "{text}"
    );
    assert!(
        text.contains("Reply from 192.168.1.20: bytes=32 time=4 ms TTL=128"),
        "{text}"
    );
    assert!(
        text.contains("Round trip min / max / avg: 4 / 8 / 6 ms"),
        "{text}"
    );
}

#[test]
fn router_interfaces_start_shut_down() {
    let mut p = routed();
    let r = p.devices.get_mut("r1").expect("r1");
    r.config.interfaces.clear();
    let mut e = engine(&p);
    let outs = e.drain();
    assert_eq!(
        link_state(&outs, "l2"),
        Some((LinkStatus::Down, Some("admin-down")))
    );
    // Encenderla por CLI: pasa por "negociando" y queda activa.
    for l in ["enable", "conf t", "int g0/0", "no shut", "end"] {
        input(&mut e, "r1", l);
    }
    let outs = e.drain();
    assert_eq!(
        link_state(&outs, "l2"),
        Some((LinkStatus::Negotiating, None))
    );
    assert!(
        outs.iter()
            .any(|o| matches!(o, Out::ConfigChanged { device, .. } if device == "r1"))
    );
    e.advance(SimTime::from_millis(150));
    assert_eq!(link_state(&e.drain(), "l2"), Some((LinkStatus::Up, None)));
}

#[test]
fn cable_type_matters() {
    let p = project(
        vec![
            pc("a", "10.0.0.1", 24, None),
            pc("b", "10.0.0.2", 24, None),
            switch("s"),
        ],
        vec![link("straight-pc-pc", ("a", "eth0"), ("b", "eth0"), S)],
    );
    let mut e = engine(&p);
    assert_eq!(
        link_state(&e.drain(), "straight-pc-pc"),
        Some((LinkStatus::Down, Some("wrong-cable")))
    );
    e.apply(Command::UpsertLink {
        link: link("straight-pc-pc", ("a", "eth0"), ("b", "eth0"), X),
    });
    assert_eq!(
        link_state(&e.drain(), "straight-pc-pc"),
        Some((LinkStatus::Negotiating, None))
    );
    e.apply(Command::UpsertLink {
        link: link("cross-pc-sw", ("s", "f0/1"), ("b", "eth0"), X),
    });
    // b/eth0 ya está ocupado por otro enlace en el documento real; aquí basta con el tipo.
    assert_eq!(
        link_state(&e.drain(), "cross-pc-sw"),
        Some((LinkStatus::Down, Some("wrong-cable")))
    );
}

#[test]
fn missing_route_returns_unreachable() {
    let mut e = engine(&routed());
    input(&mut e, "pc1", "ping -n 1 172.16.0.1");
    e.advance(SimTime::from_secs(5));
    let outs = e.drain();
    let text = terminal(&outs, "pc1");
    assert!(
        text.contains("Respuesta de 192.168.1.1: destino inaccesible."),
        "{text}"
    );
    assert!(decisions(&outs).contains(&"no-route"));
}

#[test]
fn host_without_gateway_cannot_leave_its_network() {
    let mut p = routed();
    p.devices
        .get_mut("pc1")
        .expect("pc1")
        .config
        .default_gateway = None;
    let mut e = engine(&p);
    input(&mut e, "pc1", "ping -n 1 10.0.0.20");
    e.advance(SimTime::from_secs(5));
    let text = terminal(&e.drain(), "pc1");
    assert!(
        text.contains("no hay ruta ni puerta de enlace hacia 10.0.0.20"),
        "{text}"
    );
}

#[test]
fn arp_failure_times_out() {
    let mut e = engine(&lan());
    input(&mut e, "pc1", "ping -n 2 192.168.1.99");
    e.advance(SimTime::from_secs(10));
    let outs = e.drain();
    let text = terminal(&outs, "pc1");
    assert_eq!(
        text.matches("Sin respuesta (tiempo agotado).").count(),
        2,
        "{text}"
    );
    assert!(
        text.contains("2 enviados, 0 recibidos, 2 perdidos (100 % de pérdida)"),
        "{text}"
    );
    assert!(decisions(&outs).contains(&"arp-failed"));
}

/// R1 y R2 se apuntan mutuamente con rutas por defecto: el paquete da vueltas hasta
/// agotar el TTL.
#[test]
fn routing_loop_expires_ttl() {
    let p = project(
        vec![
            pc("pc1", "192.168.1.10", 24, Some("192.168.1.1")),
            router(
                "r1",
                &[("g0/0", "192.168.1.1", 24), ("g0/1", "10.0.12.1", 30)],
                &[("0.0.0.0/0", "10.0.12.2")],
            ),
            router(
                "r2",
                &[("g0/1", "10.0.12.2", 30)],
                &[("0.0.0.0/0", "10.0.12.1")],
            ),
        ],
        vec![
            link("l1", ("pc1", "eth0"), ("r1", "g0/0"), X),
            link("l2", ("r1", "g0/1"), ("r2", "g0/1"), X),
        ],
    );
    let mut e = engine(&p);
    input(&mut e, "pc1", "ping -n 1 8.8.8.8");
    e.advance(SimTime::from_secs(5));
    let outs = e.drain();
    let text = terminal(&outs, "pc1");
    assert!(text.contains("TTL agotado en tránsito."), "{text}");
    assert!(decisions(&outs).contains(&"ttl-expired"));
}

/// Tres routers en cadena con rutas estáticas en ambos sentidos.
#[test]
fn static_routes_across_three_routers() {
    let p = project(
        vec![
            pc("a", "192.168.1.10", 24, Some("192.168.1.1")),
            pc("b", "192.168.3.10", 24, Some("192.168.3.1")),
            router(
                "r1",
                &[("g0/0", "192.168.1.1", 24), ("g0/1", "10.0.12.1", 30)],
                &[("192.168.3.0/24", "10.0.12.2")],
            ),
            router(
                "r2",
                &[("g0/0", "10.0.12.2", 30), ("g0/1", "10.0.23.1", 30)],
                &[
                    ("192.168.1.0/24", "10.0.12.1"),
                    ("192.168.3.0/24", "10.0.23.2"),
                ],
            ),
            router(
                "r3",
                &[("g0/0", "10.0.23.2", 30), ("g0/1", "192.168.3.1", 24)],
                &[("192.168.1.0/24", "10.0.23.1")],
            ),
        ],
        vec![
            link("l1", ("a", "eth0"), ("r1", "g0/0"), X),
            link("l2", ("r1", "g0/1"), ("r2", "g0/0"), X),
            link("l3", ("r2", "g0/1"), ("r3", "g0/0"), X),
            link("l4", ("r3", "g0/1"), ("b", "eth0"), X),
        ],
    );
    let mut e = engine(&p);
    input(&mut e, "a", "ping -n 2 192.168.3.10");
    e.advance(SimTime::from_secs(10));
    let text = terminal(&e.drain(), "a");
    assert_eq!(text.matches("TTL=125").count(), 2, "{text}");

    // Sin la ruta de vuelta en R3, la respuesta no puede regresar.
    for l in [
        "en",
        "conf t",
        "no ip route 192.168.1.0 255.255.255.0 10.0.23.1",
        "end",
    ] {
        input(&mut e, "r3", l);
    }
    e.drain();
    input(&mut e, "a", "ping -n 1 192.168.3.10");
    e.advance(SimTime::from_secs(5));
    let outs = e.drain();
    assert!(terminal(&outs, "a").contains("Sin respuesta"));
    // La respuesta de B muere en R3, que ya no sabe volver a 192.168.1.0/24.
    assert!(decisions(&outs).contains(&"no-route"));
}

#[test]
fn router_cli_ping_and_shows() {
    let mut e = engine(&routed());
    input(&mut e, "r1", "ping 10.0.0.20");
    e.advance(SimTime::from_secs(20));
    let text = terminal(&e.drain(), "r1");
    // El primer eco espera a ARP pero llega dentro del tiempo: 5 de 5.
    assert!(text.contains("!!!!!"), "{text}");
    assert!(text.contains("Tasa de éxito: 100 % (5/5)"), "{text}");

    input(&mut e, "r1", "show ip route");
    input(&mut e, "r1", "sh ip int br");
    input(&mut e, "r1", "show arp");
    let text = terminal(&e.drain(), "r1");
    assert!(text.contains("C  192.168.1.0/24"), "{text}");
    assert!(
        text.contains("GigabitEthernet0/0      192.168.1.1"),
        "{text}"
    );
    assert!(
        text.contains("GigabitEthernet0/2      sin asignar       apagada"),
        "{text}"
    );
    assert!(text.contains("10.0.0.20"), "{text}");
}

#[test]
fn cli_modes_errors_help_and_completion() {
    let mut e = engine(&routed());
    let prompt = |outs: &[Out]| {
        outs.iter().rev().find_map(|o| match o {
            Out::TerminalState { device, prompt, .. } if device == "r1" => Some(prompt.clone()),
            _ => None,
        })
    };
    input(&mut e, "r1", "show running-config");
    let outs = e.drain();
    assert!(terminal(&outs, "r1").contains("Entrada no válida en «running-config»"));
    assert_eq!(prompt(&outs).as_deref(), Some("r1>"));

    input(&mut e, "r1", "en");
    input(&mut e, "r1", "conf t");
    assert_eq!(prompt(&e.drain()).as_deref(), Some("r1(config)#"));

    input(&mut e, "r1", "i");
    assert!(terminal(&e.drain(), "r1").contains("Comando ambiguo «i»: interface, ip"));
    input(&mut e, "r1", "ip route 10.0.0.0");
    assert!(terminal(&e.drain(), "r1").contains("Comando incompleto"));
    input(&mut e, "r1", "ip route 10.0.0.1 255.0.0.0 10.0.0.2");
    assert!(terminal(&e.drain(), "r1").contains("no es una dirección de red"));

    input(&mut e, "r1", "?");
    let help = terminal(&e.drain(), "r1");
    for kw in ["hostname", "interface", "ip", "no", "end", "exit", "do"] {
        assert!(help.contains(kw), "falta {kw} en {help}");
    }
    input(&mut e, "r1", "ip route ?");
    assert!(terminal(&e.drain(), "r1").contains("A.B.C.D"));

    input(&mut e, "r1", "hostname Core-1");
    let outs = e.drain();
    assert_eq!(prompt(&outs).as_deref(), Some("Core-1(config)#"));
    assert!(
        outs.iter()
            .any(|o| matches!(o, Out::ConfigChanged { config, .. } if config.hostname == "Core-1"))
    );
    input(&mut e, "r1", "hostname 9bad");
    assert!(terminal(&e.drain(), "r1").contains("Nombre no válido"));

    input(&mut e, "r1", "int gi0/2");
    input(&mut e, "r1", "ip address 192.168.1.5 255.255.255.0");
    assert!(terminal(&e.drain(), "r1").contains("se solapa con g0/0"));
    input(&mut e, "r1", "ip address 172.16.0.1 255.255.0.0");
    input(&mut e, "r1", "description enlace al ISP");
    input(&mut e, "r1", "do show running-config");
    let run = terminal(&e.drain(), "r1");
    assert!(run.contains("hostname Core-1"), "{run}");
    assert!(run.contains("interface g0/2\n description enlace al ISP\n ip address 172.16.0.1 255.255.0.0\n shutdown"), "{run}");
    input(&mut e, "r1", "exit");
    input(&mut e, "r1", "exit");
    assert_eq!(prompt(&e.drain()).as_deref(), Some("Core-1#"));

    let c = e.complete("r1", "sh");
    assert_eq!(c.line, "show ");
    let c = e.complete("r1", "show ip r");
    assert_eq!(c.line, "show ip route ");
    let c = e.complete("r1", "show ip ");
    assert_eq!(c.options, [] as [std::string::String; 0]);
    let c = e.complete("r1", "conf");
    assert_eq!(c.line, "configure ");
    input(&mut e, "r1", "conf t");
    let c = e.complete("r1", "interface g0/");
    assert_eq!(c.options, vec!["g0/0", "g0/1", "g0/2"]);
    let c = e.complete("pc1", "ipc");
    assert_eq!(c.line, "ipconfig ");
}

#[test]
fn switch_cli_shows_mac_table() {
    let mut e = engine(&lan());
    input(&mut e, "pc1", "ping -n 1 192.168.1.20");
    e.advance(SimTime::from_secs(3));
    e.drain();
    input(&mut e, "sw1", "show mac address-table");
    input(&mut e, "sw1", "show ip route");
    let text = terminal(&e.drain(), "sw1");
    assert!(text.contains("f0/1"), "{text}");
    assert!(text.contains("f0/2"), "{text}");
    // El switch conoce «show ip interface brief», pero no tiene tabla de rutas.
    assert!(text.contains("Entrada no válida en «route»"), "{text}");
}

#[test]
fn pc_shell_commands() {
    let mut e = engine(&routed());
    for l in ["ipconfig", "arp -a", "help", "foo", "ping", "arp -x"] {
        input(&mut e, "pc1", l);
    }
    let text = terminal(&e.drain(), "pc1");
    assert!(text.contains("192.168.1.10"));
    assert!(text.contains("255.255.255.0"));
    assert!(text.contains("192.168.1.1"));
    assert!(text.contains("No hay entradas ARP."));
    assert!(text.contains("ipconfig"));
    assert!(text.contains("«foo» no es un comando reconocido"));
    assert!(text.contains("Uso: ping <IP|nombre>"));
    assert!(text.contains("Uso: arp -a | arp -d"));
}

#[test]
fn interrupting_a_ping_prints_summary() {
    let mut e = engine(&lan());
    input(&mut e, "pc1", "ping -n 100 192.168.1.20");
    e.advance(SimTime::from_millis(1500));
    e.apply(Command::TerminalInterrupt {
        device: "pc1".into(),
    });
    let outs = e.drain();
    let text = terminal(&outs, "pc1");
    assert!(text.contains("^C"), "{text}");
    assert!(text.contains("2 enviados, 2 recibidos"), "{text}");
    // Los eventos de ping que quedaban en cola se ignoran.
    e.advance(SimTime::from_secs(5));
    assert_eq!(terminal(&e.drain(), "pc1"), "");
}

#[test]
fn terminal_sessions_for_every_role() {
    let mut p = routed();
    p.devices.insert(
        "cloud".into(),
        device(
            "cloud",
            DeviceKind::Cloud,
            &["e0".into()],
            DeviceConfig {
                hostname: "cloud".into(),
                ..Default::default()
            },
        ),
    );
    let mut e = engine(&p);
    e.drain();
    for d in ["pc1", "r1", "sw1", "cloud"] {
        e.apply(Command::TerminalOpen { device: d.into() });
    }
    input(&mut e, "cloud", "hola");
    e.apply(Command::TerminalInterrupt {
        device: "r1".into(),
    });
    input(&mut e, "r1", "");
    let outs = e.drain();
    assert!(terminal(&outs, "pc1").contains("símbolo del sistema"));
    assert!(terminal(&outs, "r1").contains("consola del dispositivo"));
    assert!(terminal(&outs, "r1").contains("^C"));
    assert!(terminal(&outs, "cloud").contains("aún no tiene consola"));
    let prompts: Vec<_> = outs
        .iter()
        .filter_map(|o| match o {
            Out::TerminalState { device, prompt, .. } => Some((device.as_str(), prompt.as_str())),
            _ => None,
        })
        .collect();
    assert!(prompts.contains(&("pc1", "C:\\>")));
    assert!(prompts.contains(&("sw1", "sw1>")));
    assert_eq!(e.complete("cloud", "x").line, "x");
    assert!(e.tables("nobody").is_none());

    // Entradas mientras un ping está en curso se ignoran.
    input(&mut e, "r1", "ping 10.0.0.20");
    input(&mut e, "r1", "show arp");
    input(&mut e, "pc1", "ping -n 3 10.0.0.20");
    input(&mut e, "pc1", "ipconfig");
    let outs = e.drain();
    assert!(!terminal(&outs, "r1").contains("Dirección MAC"));
    assert!(!terminal(&outs, "pc1").contains("Máscara"));
    // Un JSON inválido no altera el estado.
    assert!(e.load_json("{}").is_err());
    assert!(e.rng_mut().next_u64() > 0);
}

#[test]
fn removing_a_device_removes_its_links() {
    let mut e = engine(&lan());
    e.apply(Command::RemoveDevice { id: "sw1".into() });
    input(&mut e, "pc1", "ping -n 1 192.168.1.20");
    e.advance(SimTime::from_secs(5));
    let outs = e.drain();
    assert!(decisions(&outs).contains(&"link-down"));
}

#[test]
fn upserting_a_device_keeps_dynamic_tables() {
    let mut e = engine(&lan());
    input(&mut e, "pc1", "ping -n 1 192.168.1.20");
    e.advance(SimTime::from_secs(3));
    let mut d = pc("pc1", "192.168.1.10", 24, Some("192.168.1.254"));
    d.position = Point { x: 50.0, y: 50.0 };
    e.apply(Command::UpsertDevice {
        device: Box::new(d),
    });
    assert_eq!(e.tables("pc1").expect("pc1").arp.len(), 1);
}

fn run_routed_scenario() -> String {
    let mut e = engine(&routed());
    input(&mut e, "pc1", "ping 10.0.0.20");
    input(&mut e, "pc2", "ping 192.168.1.10");
    e.advance(SimTime::from_secs(10));
    serde_json::to_string(&e.drain()).expect("json")
}

#[test]
fn simulation_is_deterministic() {
    assert_eq!(run_routed_scenario(), run_routed_scenario());
}

#[test]
fn seeking_back_and_forward_reproduces_the_timeline() {
    let mut e = engine(&routed());
    e.drain();
    e.begin_recording();
    input(&mut e, "pc1", "ping -n 2 10.0.0.20");
    let mut steps = 0;
    // Los saludos del árbol no acaban nunca: se avanza un tiempo acotado.
    while e.now() < SimTime::from_secs(6) && e.step() {
        steps += 1;
        if steps == 30 {
            // Un comando a mitad de la grabación también debe re-aplicarse.
            input(&mut e, "pc2", "ping -n 1 192.168.1.10");
        }
    }
    let original: Vec<_> = e
        .drain()
        .into_iter()
        .filter_map(|o| match o {
            Out::Trace(t) if t.step > 10 => Some(t),
            _ => None,
        })
        .collect();
    assert!(original.len() > 20);
    let end = e.processed();

    assert_eq!(e.seek(10), 10);
    let outs = e.drain();
    assert!(matches!(outs.last(), Some(Out::Sync { processed: 10, .. })));
    while e.processed() < end && e.step() {}
    let replayed: Vec<_> = e
        .drain()
        .into_iter()
        .filter_map(|o| match o {
            Out::Trace(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(original, replayed);

    // No se puede retroceder más allá del punto de control.
    assert_eq!(e.seek(0), e.recording_start().expect("grabando"));
    e.end_recording();
    assert!(!e.is_recording());
}

#[test]
fn simulation_step_shows_packets_in_flight() {
    let mut e = engine(&lan());
    // Deja pasar el arranque del árbol de expansión.
    e.advance(SimTime::from_millis(10));
    e.drain();
    input(&mut e, "pc1", "ping -n 1 192.168.1.20");
    assert!(!e.has_inflight());
    assert!(e.step()); // envía el eco: primero ARP en el cable
    assert!(e.has_inflight());
    let hop = &e.inflight()[0];
    assert_eq!(hop.from, "pc1");
    assert_eq!(hop.end_ns - hop.start_ns, crate::LINK_DELAY.as_nanos());
    assert_eq!(e.next_event_time(), Some(SimTime::from_nanos(hop.end_ns)));
}

proptest! {
    /// Con N switches en cadena entre dos PC de la misma red, el ping siempre llega.
    #[test]
    fn switch_chains_always_deliver(n in 1usize..6) {
        let mut devices = vec![pc("a", "10.1.0.1", 16, None), pc("b", "10.1.0.2", 16, None)];
        let mut links = Vec::new();
        for i in 0..n {
            devices.push(switch(&format!("s{i}")));
            if i > 0 {
                links.push(link(&format!("t{i}"), (&format!("s{}", i - 1), "f0/2"), (&format!("s{i}"), "f0/1"), X));
            }
        }
        links.push(link("ea", ("a", "eth0"), ("s0", "f0/3"), S));
        links.push(link("eb", ("b", "eth0"), (&format!("s{}", n - 1), "f0/4"), S));
        let mut e = engine(&project(devices, links));
        input(&mut e, "a", "ping -n 2 10.1.0.2");
        e.advance(SimTime::from_secs(10));
        let text = terminal(&e.drain(), "a");
        prop_assert!(text.contains("2 enviados, 2 recibidos"), "{}", text);
    }
}
