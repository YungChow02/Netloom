//! Escenarios de la Fase 2: VLAN, trunks, router-on-a-stick, switch L3, DHCP (con relay),
//! DNS, HTTP, enlaces serie y fibra.

use netsim_schema::{
    AddressRange, CableKind, Device, DeviceConfig, DeviceKind, DhcpPool, DnsRecord, HttpPage,
    InterfaceConfig, Ipv4Config, Point, Port, PortMedia, SubinterfaceConfig, SviConfig,
    SwitchportConfig, SwitchportMode, VlanConfig,
};

use crate::api::{Command, LinkStatus, Out};
use crate::tests::{decisions, engine, input, ipcfg, link, pc, project, router, switch, terminal};
use crate::{Engine, SimTime};

use CableKind::{CopperCross as X, CopperStraight as S};

fn set_access(d: &mut Device, port: &str, vlan: u16) {
    d.config
        .interfaces
        .entry(port.into())
        .or_default()
        .switchport = Some(SwitchportConfig {
        mode: SwitchportMode::Access,
        access_vlan: vlan,
        ..SwitchportConfig::default()
    });
}

fn set_trunk(d: &mut Device, port: &str, allowed: &[u16]) {
    d.config
        .interfaces
        .entry(port.into())
        .or_default()
        .switchport = Some(SwitchportConfig {
        mode: SwitchportMode::Trunk,
        allowed_vlans: allowed.to_vec(),
        ..SwitchportConfig::default()
    });
}

fn add_vlans(d: &mut Device, ids: &[u16]) {
    for id in ids {
        d.config.vlans.push(VlanConfig {
            id: *id,
            name: format!("V{id}"),
        });
    }
}

fn dhcp_pc(id: &str) -> Device {
    let mut d = pc(id, "0.0.0.0", 0, None);
    d.config.interfaces.insert(
        "eth0".into(),
        InterfaceConfig {
            ipv4: Some(Ipv4Config::Dhcp),
            ..Default::default()
        },
    );
    d
}

fn subif(r: &mut Device, parent: &str, vlan: u16, ip: &str, len: u8, helper: Option<&str>) {
    r.config.interfaces.insert(
        parent.into(),
        InterfaceConfig {
            shutdown: false,
            ..Default::default()
        },
    );
    r.config.subinterfaces.push(SubinterfaceConfig {
        id: format!("{parent}.{vlan}"),
        parent: parent.into(),
        vlan,
        shutdown: false,
        ipv4: Some(ipcfg(ip, len)),
        helper_address: helper.map(Into::into),
        ..Default::default()
    });
}

/// (url, estado HTTP, cuerpo, código de error) de cada resultado del navegador.
type BrowserRow = (String, Option<u16>, Option<String>, Option<&'static str>);

fn browser(outs: &[Out]) -> Vec<BrowserRow> {
    outs.iter()
        .filter_map(|o| match o {
            Out::Browser {
                url,
                status,
                body,
                error,
                ..
            } => Some((url.clone(), *status, body.clone(), *error)),
            _ => None,
        })
        .collect()
}

fn addr_of(e: &Engine, dev: &str) -> Option<String> {
    e.tables(dev)?.interfaces.into_iter().find_map(|i| i.ip)
}

/// PC1 (DHCP, VLAN 10) — SW1 — trunk — R1 (g0/0.10 y g0/0.20) ; SRV (VLAN 20): DHCP, DNS, web.
fn campus() -> crate::Engine {
    let mut sw = switch("sw1");
    add_vlans(&mut sw, &[10, 20]);
    set_access(&mut sw, "f0/1", 10);
    set_access(&mut sw, "f0/2", 20);
    set_trunk(&mut sw, "f0/8", &[10, 20]);

    let mut r1 = router("r1", &[], &[]);
    subif(
        &mut r1,
        "g0/0",
        10,
        "192.168.10.1",
        24,
        Some("192.168.20.10"),
    );
    subif(&mut r1, "g0/0", 20, "192.168.20.1", 24, None);

    let mut srv = pc("srv", "192.168.20.10", 24, Some("192.168.20.1"));
    srv.kind = DeviceKind::Server;
    srv.config.dhcp_pools.push(DhcpPool {
        name: "LAN10".into(),
        network: Some("192.168.10.0/24".into()),
        default_router: Some("192.168.10.1".into()),
        dns_server: Some("192.168.20.10".into()),
    });
    srv.config.dhcp_excluded.push(AddressRange {
        start: "192.168.10.1".into(),
        end: "192.168.10.9".into(),
    });
    srv.config.dns_records.push(DnsRecord {
        name: "web.lab".into(),
        address: "192.168.20.10".into(),
    });
    srv.config.http_pages.push(HttpPage {
        path: "/".into(),
        content: "Bienvenido\nHola desde web.lab".into(),
    });

    let p = project(
        vec![dhcp_pc("pc1"), sw, r1, srv],
        vec![
            link("l1", ("pc1", "eth0"), ("sw1", "f0/1"), S),
            link("l2", ("srv", "eth0"), ("sw1", "f0/2"), S),
            link("l3", ("sw1", "f0/8"), ("r1", "g0/0"), S),
        ],
    );
    engine(&p)
}

/// Criterio de terminado de la Fase 2: el PC obtiene IP por DHCP (con relay a otra VLAN)
/// y abre <http://web.lab> resuelto por DNS, atravesando dos VLAN enrutadas.
#[test]
fn dhcp_dns_and_web_across_two_routed_vlans() {
    let mut e = campus();
    e.advance(SimTime::from_secs(10));
    let outs = e.drain();
    let d = decisions(&outs);
    for code in [
        "dhcp-discover-sent",
        "dhcp-relayed",
        "dhcp-offer-sent",
        "dhcp-relayed-back",
        "dhcp-offer-received",
        "dhcp-ack-received",
    ] {
        assert!(d.contains(&code), "falta {code}: {d:?}");
    }
    // Primera dirección libre tras las excluidas.
    assert_eq!(addr_of(&e, "pc1").as_deref(), Some("192.168.10.10"));
    let t = e.tables("pc1").expect("pc1");
    assert_eq!(t.gateway.as_deref(), Some("192.168.10.1"));
    assert_eq!(t.dns.as_deref(), Some("192.168.20.10"));
    assert_eq!(e.tables("srv").expect("srv").leases.len(), 1);

    e.apply(Command::Browse {
        device: "pc1".into(),
        url: "http://web.lab".into(),
    });
    e.advance(SimTime::from_secs(5));
    let outs = e.drain();
    let b = browser(&outs);
    assert_eq!(b.len(), 1, "{b:?}");
    assert_eq!(b[0].1, Some(200));
    assert!(
        b[0].2
            .as_deref()
            .is_some_and(|x| x.contains("Hola desde web.lab"))
    );
    let d = decisions(&outs);
    for code in [
        "dns-query-sent",
        "dns-query-answered",
        "dns-answer-received",
        "tcp-syn-sent",
        "tcp-established",
        "http-get-served",
        "http-response-received",
    ] {
        assert!(d.contains(&code), "falta {code}: {d:?}");
    }
    // Las tramas por el trunk van etiquetadas.
    let tagged = outs.iter().any(|o| match o {
        Out::Trace(t) => t.layers[0]
            .fields
            .iter()
            .any(|(k, v)| *k == "vlanTag" && v.contains("VLAN 10")),
        _ => false,
    });
    assert!(tagged);
}

#[test]
fn names_errors_and_404() {
    let mut e = campus();
    e.advance(SimTime::from_secs(10));
    e.drain();
    for url in [
        "http://nada.lab",
        "http://web.lab/no-existe",
        "https://web.lab",
        "http://192.168.10.1",
    ] {
        e.apply(Command::Browse {
            device: "pc1".into(),
            url: url.into(),
        });
    }
    e.advance(SimTime::from_secs(8));
    let b = browser(&e.drain());
    let find = |u: &str| b.iter().find(|x| x.0 == u).cloned().expect(u);
    assert_eq!(find("http://nada.lab").3, Some("dns-nx"));
    assert_eq!(find("http://web.lab/no-existe").1, Some(404));
    assert_eq!(find("https://web.lab").3, Some("bad-url"));
    // El router no sirve web: rechaza la conexión.
    assert_eq!(find("http://192.168.10.1").3, Some("refused"));

    input(&mut e, "pc1", "nslookup web.lab");
    e.advance(SimTime::from_secs(2));
    input(&mut e, "pc1", "ping -n 1 web.lab");
    e.advance(SimTime::from_secs(4));
    let text = terminal(&e.drain(), "pc1");
    assert!(text.contains("Dirección: 192.168.20.10"), "{text}");
    assert!(text.contains("Respuesta de 192.168.20.10"), "{text}");
    assert!(text.contains("TTL=127"), "{text}");
}

#[test]
fn vlans_isolate_hosts_on_the_same_switch() {
    let mut sw = switch("sw");
    add_vlans(&mut sw, &[10, 20]);
    set_access(&mut sw, "f0/1", 10);
    set_access(&mut sw, "f0/2", 10);
    set_access(&mut sw, "f0/3", 20);
    let p = project(
        vec![
            pc("a", "10.0.0.1", 24, None),
            pc("b", "10.0.0.2", 24, None),
            pc("c", "10.0.0.3", 24, None),
            sw,
        ],
        vec![
            link("la", ("a", "eth0"), ("sw", "f0/1"), S),
            link("lb", ("b", "eth0"), ("sw", "f0/2"), S),
            link("lc", ("c", "eth0"), ("sw", "f0/3"), S),
        ],
    );
    let mut e = engine(&p);
    input(&mut e, "a", "ping -n 1 10.0.0.2");
    e.advance(SimTime::from_secs(3));
    assert!(terminal(&e.drain(), "a").contains("1 recibidos"));
    input(&mut e, "a", "ping -n 1 10.0.0.3");
    e.advance(SimTime::from_secs(6));
    let outs = e.drain();
    assert!(terminal(&outs, "a").contains("0 recibidos"));
    assert!(decisions(&outs).contains(&"arp-failed"));
    let macs = e.tables("sw").expect("sw").mac_table;
    assert!(macs.iter().all(|m| m.vlan == 10));
}

#[test]
fn trunk_carries_only_allowed_vlans_and_native_untagged() {
    let mk = |id: &str| {
        let mut s = switch(id);
        add_vlans(&mut s, &[10, 20]);
        set_access(&mut s, "f0/1", 10);
        set_access(&mut s, "f0/2", 20);
        set_trunk(&mut s, "f0/8", &[10]);
        s
    };
    let p = project(
        vec![
            pc("a10", "10.10.0.1", 24, None),
            pc("b10", "10.10.0.2", 24, None),
            pc("a20", "10.20.0.1", 24, None),
            pc("b20", "10.20.0.2", 24, None),
            mk("s1"),
            mk("s2"),
        ],
        vec![
            link("t", ("s1", "f0/8"), ("s2", "f0/8"), X),
            link("1", ("a10", "eth0"), ("s1", "f0/1"), S),
            link("2", ("b10", "eth0"), ("s2", "f0/1"), S),
            link("3", ("a20", "eth0"), ("s1", "f0/2"), S),
            link("4", ("b20", "eth0"), ("s2", "f0/2"), S),
        ],
    );
    let mut e = engine(&p);
    input(&mut e, "a10", "ping -n 1 10.10.0.2");
    input(&mut e, "a20", "ping -n 1 10.20.0.2");
    e.advance(SimTime::from_secs(8));
    let outs = e.drain();
    assert!(terminal(&outs, "a10").contains("1 recibidos"));
    // La VLAN 20 no está permitida en el trunk.
    assert!(terminal(&outs, "a20").contains("0 recibidos"));

    input(&mut e, "s1", "show interfaces trunk");
    input(&mut e, "s1", "show vlan brief");
    let text = terminal(&e.drain(), "s1");
    assert!(text.contains("f0/8"), "{text}");
    assert!(text.contains("10"), "{text}");
    assert!(text.contains("V20"), "{text}");
}

#[test]
fn router_on_a_stick_routes_between_vlans() {
    let mut sw = switch("sw");
    add_vlans(&mut sw, &[10, 20]);
    set_access(&mut sw, "f0/1", 10);
    set_access(&mut sw, "f0/2", 20);
    set_trunk(&mut sw, "f0/8", &[]);
    let mut r = router("r", &[], &[]);
    subif(&mut r, "g0/0", 10, "10.10.0.1", 24, None);
    subif(&mut r, "g0/0", 20, "10.20.0.1", 24, None);
    let p = project(
        vec![
            pc("a", "10.10.0.5", 24, Some("10.10.0.1")),
            pc("b", "10.20.0.5", 24, Some("10.20.0.1")),
            sw,
            r,
        ],
        vec![
            link("1", ("a", "eth0"), ("sw", "f0/1"), S),
            link("2", ("b", "eth0"), ("sw", "f0/2"), S),
            link("t", ("sw", "f0/8"), ("r", "g0/0"), S),
        ],
    );
    let mut e = engine(&p);
    input(&mut e, "a", "ping -n 2 10.20.0.5");
    e.advance(SimTime::from_secs(6));
    let text = terminal(&e.drain(), "a");
    assert_eq!(text.matches("TTL=127").count(), 2, "{text}");
    let routes = e.tables("r").expect("r").routes;
    assert!(routes.iter().any(|r| r.port.as_deref() == Some("g0/0.10")));
    input(&mut e, "r", "show ip interface brief");
    let text = terminal(&e.drain(), "r");
    assert!(text.contains("GigabitEthernet0/0.20"), "{text}");
}

#[test]
fn layer3_switch_needs_ip_routing() {
    let mut l3 = switch("l3");
    l3.kind = DeviceKind::SwitchL3;
    add_vlans(&mut l3, &[10, 20]);
    set_access(&mut l3, "f0/1", 10);
    set_access(&mut l3, "f0/2", 20);
    for (v, ip) in [(10, "10.10.0.1"), (20, "10.20.0.1")] {
        l3.config.vlan_interfaces.push(SviConfig {
            vlan: v,
            shutdown: false,
            ipv4: Some(ipcfg(ip, 24)),
            helper_address: None,
            ..Default::default()
        });
    }
    let p = project(
        vec![
            pc("a", "10.10.0.5", 24, Some("10.10.0.1")),
            pc("b", "10.20.0.5", 24, Some("10.20.0.1")),
            l3,
        ],
        vec![
            link("1", ("a", "eth0"), ("l3", "f0/1"), S),
            link("2", ("b", "eth0"), ("l3", "f0/2"), S),
        ],
    );
    let mut e = engine(&p);
    // Sin «ip routing», el switch solo responde en su propia red.
    input(&mut e, "a", "ping -n 1 10.10.0.1");
    input(&mut e, "b", "ping -n 1 10.10.0.5");
    e.advance(SimTime::from_secs(4));
    let outs = e.drain();
    assert!(terminal(&outs, "a").contains("1 recibidos"));
    assert!(terminal(&outs, "b").contains("0 recibidos"));

    for l in ["en", "conf t", "ip routing", "end"] {
        input(&mut e, "l3", l);
    }
    e.drain();
    input(&mut e, "b", "ping -n 1 10.10.0.5");
    e.advance(SimTime::from_secs(4));
    assert!(terminal(&e.drain(), "b").contains("1 recibidos"));
    input(&mut e, "l3", "show ip route");
    assert!(terminal(&e.drain(), "l3").contains("C  10.20.0.0/24"));
}

#[test]
#[allow(clippy::many_single_char_names)]
fn router_dhcp_pool_on_the_same_segment_and_renew() {
    let mut r = router("r", &[("g0/0", "10.0.0.1", 24)], &[]);
    r.config.dhcp_pools.push(DhcpPool {
        name: "LAN".into(),
        network: Some("10.0.0.0/24".into()),
        default_router: Some("10.0.0.1".into()),
        dns_server: None,
    });
    let p = project(
        vec![dhcp_pc("a"), dhcp_pc("b"), switch("sw"), r],
        vec![
            link("1", ("a", "eth0"), ("sw", "f0/1"), S),
            link("2", ("b", "eth0"), ("sw", "f0/2"), S),
            link("3", ("sw", "f0/8"), ("r", "g0/0"), S),
        ],
    );
    let mut e = engine(&p);
    e.advance(SimTime::from_secs(5));
    e.drain();
    let (a, b) = (addr_of(&e, "a"), addr_of(&e, "b"));
    assert!(a.is_some() && b.is_some() && a != b, "{a:?} {b:?}");
    assert_ne!(a.as_deref(), Some("10.0.0.1"));
    input(&mut e, "r", "show ip dhcp binding");
    let text = terminal(&e.drain(), "r");
    assert!(text.contains(a.as_deref().unwrap_or("x")), "{text}");

    input(&mut e, "a", "ipconfig /release");
    assert!(terminal(&e.drain(), "a").contains("Dirección DHCP liberada."));
    assert_eq!(addr_of(&e, "a"), None);
    input(&mut e, "a", "ipconfig /renew");
    e.advance(SimTime::from_secs(2));
    let outs = e.drain();
    // Misma MAC, misma dirección.
    assert!(terminal(&outs, "a").contains(&format!(
        "dirección obtenida {}/24",
        a.as_deref().unwrap_or("x")
    )));
    input(&mut e, "a", "ipconfig");
    let text = terminal(&e.drain(), "a");
    assert!(
        text.contains("(DHCP)") && text.contains("10.0.0.1"),
        "{text}"
    );
}

#[test]
fn dhcp_without_server_gives_up_and_reports() {
    let p = project(
        vec![dhcp_pc("a"), switch("sw")],
        vec![link("1", ("a", "eth0"), ("sw", "f0/1"), S)],
    );
    let mut e = engine(&p);
    input(&mut e, "a", "ipconfig /renew");
    e.advance(SimTime::from_secs(15));
    let outs = e.drain();
    assert!(terminal(&outs, "a").contains("ningún servidor DHCP respondió"));
    assert_eq!(
        decisions(&outs)
            .iter()
            .filter(|c| **c == "dhcp-discover-sent")
            .count(),
        3
    );
    input(&mut e, "a", "ping 1.2.3.4");
    assert!(terminal(&e.drain(), "a").contains("no tiene dirección IP"));
    input(&mut e, "a", "nslookup x");
    e.advance(SimTime::from_secs(1));
    assert!(terminal(&e.drain(), "a").contains("no tiene servidor DNS"));
}

#[test]
fn serial_link_between_routers_skips_arp() {
    let serial = |id: &str, ip: &str, lan: &str| {
        let mut r = router(id, &[("g0/0", lan, 24)], &[]);
        r.ports.push(Port {
            id: "s0/0/0".into(),
            name: "s0/0/0".into(),
            media: PortMedia::Serial,
            mac: format!("02:aa:00:00:00:{:02x}", id.len()),
            speed_mbps: 2,
        });
        r.config.interfaces.insert(
            "s0/0/0".into(),
            InterfaceConfig {
                shutdown: false,
                ipv4: Some(ipcfg(ip, 30)),
                ..Default::default()
            },
        );
        r
    };
    let mut r1 = serial("r1", "10.0.12.1", "192.168.1.1");
    let mut r2 = serial("r22", "10.0.12.2", "192.168.2.1");
    r1.config.static_routes.push(netsim_schema::StaticRoute {
        prefix: "192.168.2.0/24".into(),
        next_hop: Some("10.0.12.2".into()),
        exit_port: None,
        distance: None,
    });
    r2.config.static_routes.push(netsim_schema::StaticRoute {
        prefix: "192.168.1.0/24".into(),
        next_hop: Some("10.0.12.1".into()),
        exit_port: None,
        distance: None,
    });
    let p = project(
        vec![
            pc("a", "192.168.1.10", 24, Some("192.168.1.1")),
            pc("b", "192.168.2.10", 24, Some("192.168.2.1")),
            r1,
            r2,
        ],
        vec![
            link("1", ("a", "eth0"), ("r1", "g0/0"), X),
            link(
                "s",
                ("r1", "s0/0/0"),
                ("r22", "s0/0/0"),
                CableKind::SerialDceDte,
            ),
            link("2", ("b", "eth0"), ("r22", "g0/0"), X),
        ],
    );
    let mut e = engine(&p);
    input(&mut e, "a", "ping -n 1 192.168.2.10");
    e.advance(SimTime::from_secs(4));
    let outs = e.drain();
    assert!(terminal(&outs, "a").contains("TTL=126"));
    // Ningún ARP sobre el enlace serie.
    let arp_on_serial = outs.iter().any(|o| matches!(o, Out::Trace(t) if t.port.as_deref() == Some("s0/0/0") && t.decision.code.starts_with("arp")));
    assert!(!arp_on_serial);
}

#[test]
fn fiber_needs_fiber_ports() {
    let mut s1 = switch("s1");
    let mut s2 = switch("s2");
    for s in [&mut s1, &mut s2] {
        s.ports.push(Port {
            id: "g0/1".into(),
            name: "g0/1".into(),
            media: PortMedia::Fiber,
            mac: "02:ff:00:00:00:01".into(),
            speed_mbps: 1000,
        });
    }
    let p = project(
        vec![s1, s2],
        vec![
            link("f", ("s1", "g0/1"), ("s2", "g0/1"), CableKind::Fiber),
            link("bad", ("s1", "f0/1"), ("s2", "f0/1"), CableKind::Fiber),
        ],
    );
    let mut e = engine(&p);
    let outs = e.drain();
    let state = |id: &str| {
        outs.iter().rev().find_map(|o| match o {
            Out::LinkState(i) if i.link == id => Some((i.state, i.reason)),
            _ => None,
        })
    };
    assert_eq!(state("f"), Some((LinkStatus::Up, None)));
    assert_eq!(
        state("bad"),
        Some((LinkStatus::Down, Some("media-mismatch")))
    );
}

#[test]
fn switch_and_router_cli_for_phase2() {
    let mut e = engine(&project(vec![switch("sw"), router("r", &[], &[])], vec![]));
    for l in [
        "en",
        "conf t",
        "vlan 30",
        "name Ventas",
        "exit",
        "interface f0/3",
        "switchport mode access",
        "switchport access vlan 40",
        "interface f0/8",
        "switchport mode trunk",
        "switchport trunk native vlan 99",
        "switchport trunk allowed vlan 30,40-41",
        "ip address 1.1.1.1 255.0.0.0",
        "interface vlan 30",
        "ip address 10.30.0.2 255.255.255.0",
        "exit",
        "ip default-gateway 10.30.0.1",
        "no vlan 1",
        "do show running-config",
    ] {
        input(&mut e, "sw", l);
    }
    let text = terminal(&e.drain(), "sw");
    for needle in [
        "La VLAN 40 no existía: se ha creado.",
        "la dirección IP va en una interfaz VLAN",
        "La VLAN 1 no se puede borrar.",
        "vlan 30\n name Ventas",
        " switchport access vlan 40",
        " switchport trunk native vlan 99",
        " switchport trunk allowed vlan 30,40-41",
        "interface vlan 30\n ip address 10.30.0.2 255.255.255.0",
        "ip default-gateway 10.30.0.1",
    ] {
        assert!(text.contains(needle), "falta «{needle}» en:\n{text}");
    }
    for l in [
        "en",
        "conf t",
        "interface g0/0.10",
        "ip address 10.10.0.1 255.255.255.0",
        "encapsulation dot1q 10",
        "ip address 10.10.0.1 255.255.255.0",
        "ip helper-address 10.20.0.5",
        "exit",
        "interface g0/1",
        "encapsulation dot1q 5",
        "exit",
        "ip dhcp excluded-address 10.10.0.1 10.10.0.10",
        "ip dhcp pool LAN10",
        "network 10.10.0.0 255.255.255.0",
        "default-router 10.10.0.1",
        "dns-server 10.20.0.5",
        "end",
        "show ip dhcp binding",
        "show running-config",
    ] {
        input(&mut e, "r", l);
    }
    let text = terminal(&e.drain(), "r");
    for needle in [
        "Configura antes «encapsulation dot1q N».",
        "La encapsulación se configura en una subinterfaz",
        "No hay concesiones DHCP.",
        "ip dhcp excluded-address 10.10.0.1 10.10.0.10",
        "ip dhcp pool LAN10\n network 10.10.0.0 255.255.255.0\n default-router 10.10.0.1\n dns-server 10.20.0.5",
        "interface g0/0.10\n encapsulation dot1q 10\n ip address 10.10.0.1 255.255.255.0\n ip helper-address 10.20.0.5",
    ] {
        assert!(text.contains(needle), "falta «{needle}» en:\n{text}");
    }
    let prompts: Vec<String> = e
        .drain()
        .into_iter()
        .filter_map(|o| match o {
            Out::TerminalState { prompt, .. } => Some(prompt),
            _ => None,
        })
        .collect();
    assert_eq!(prompts, [] as [std::string::String; 0]);
}

#[test]
fn cli_prompts_for_new_modes() {
    let mut e = engine(&project(vec![switch("sw"), router("r", &[], &[])], vec![]));
    let last_prompt = |e: &mut Engine| {
        e.drain().into_iter().rev().find_map(|o| match o {
            Out::TerminalState { prompt, .. } => Some(prompt),
            _ => None,
        })
    };
    for l in ["en", "conf t", "vlan 5"] {
        input(&mut e, "sw", l);
    }
    assert_eq!(last_prompt(&mut e).as_deref(), Some("sw(config-vlan)#"));
    for l in ["en", "conf t", "int g0/0.7"] {
        input(&mut e, "r", l);
    }
    assert_eq!(last_prompt(&mut e).as_deref(), Some("r(config-subif)#"));
    input(&mut e, "r", "ip dhcp pool X");
    assert_eq!(last_prompt(&mut e).as_deref(), Some("r(dhcp-config)#"));
    input(&mut e, "r", "exit");
    assert_eq!(last_prompt(&mut e).as_deref(), Some("r(config)#"));
}

#[test]
fn campus_is_deterministic() {
    let run = || {
        let mut e = campus();
        e.advance(SimTime::from_secs(10));
        e.apply(Command::Browse {
            device: "pc1".into(),
            url: "web.lab".into(),
        });
        e.advance(SimTime::from_secs(5));
        serde_json::to_string(&e.drain()).expect("json")
    };
    assert_eq!(run(), run());
}

#[test]
fn unused_helpers_compile() {
    // `DeviceConfig` se usa en los escenarios; esta prueba evita avisos si cambian.
    let _ = DeviceConfig::default();
    let _ = Point { x: 0.0, y: 0.0 };
}

/// El proyecto de ejemplo que se distribuye (`examples/fase2-campus.nlt`, generado con el
/// catálogo de la app) cumple el criterio de terminado: dos clientes DHCP a través del relay
/// del switch L3 y la web abierta por nombre desde la otra VLAN, con un trunk de fibra.
#[test]
fn shipped_campus_example_meets_the_done_criterion() {
    let json = include_str!("../../../examples/fase2-campus.nlt");
    let p = netsim_schema::parse_project(json).expect("el ejemplo se carga");
    assert_eq!(netsim_schema::validate(&p), Vec::new());
    let mut e = engine(&p);
    e.advance(SimTime::from_secs(12));
    e.drain();
    let mut got = [addr_of(&e, "pc1"), addr_of(&e, "nb1")];
    got.sort();
    assert_eq!(
        got,
        [Some("192.168.10.10".into()), Some("192.168.10.11".into())]
    );
    assert_eq!(e.tables("srv1").expect("srv1").leases.len(), 2);
    for (dev, url, needle) in [
        ("pc1", "http://web.lab", "Bienvenido a web.lab"),
        ("nb1", "http://web.lab/estado", "Todo funciona."),
    ] {
        e.apply(Command::Browse {
            device: dev.into(),
            url: url.into(),
        });
        e.advance(SimTime::from_secs(5));
        let b = browser(&e.drain());
        assert_eq!(b.len(), 1, "{b:?}");
        assert_eq!(b[0].1, Some(200), "{b:?}");
        assert!(
            b[0].2.as_deref().is_some_and(|x| x.contains(needle)),
            "{b:?}"
        );
    }
}

/// Cambiar la VLAN de un puerto en caliente (y deshacerlo) se refleja en el tráfico.
#[test]
fn changing_and_restoring_a_port_vlan_live() {
    let sw = switch("sw");
    let mut a = pc("a", "10.0.0.1", 24, None);
    let b = pc("b", "10.0.0.2", 24, None);
    let p = project(
        vec![a.clone(), b, sw.clone()],
        vec![
            link("la", ("a", "eth0"), ("sw", "f0/1"), S),
            link("lb", ("b", "eth0"), ("sw", "f0/2"), S),
        ],
    );
    let mut e = engine(&p);
    e.advance(SimTime::from_secs(3));
    e.drain();
    let mut moved = sw.clone();
    add_vlans(&mut moved, &[10]);
    set_access(&mut moved, "f0/1", 10);
    e.apply(Command::UpsertDevice {
        device: Box::new(moved),
    });
    input(&mut e, "a", "ping -n 1 10.0.0.2");
    e.advance(SimTime::from_secs(6));
    assert!(terminal(&e.drain(), "a").contains("0 recibidos"));
    let mut back = sw;
    add_vlans(&mut back, &[10]);
    e.apply(Command::UpsertDevice {
        device: Box::new(back),
    });
    a.name = "a".into();
    input(&mut e, "a", "ping -n 1 10.0.0.2");
    e.advance(SimTime::from_secs(6));
    let outs = e.drain();
    let text = terminal(&outs, "a");
    assert!(
        text.contains("1 recibidos"),
        "{text}\n{:?}",
        decisions(&outs)
    );
}
