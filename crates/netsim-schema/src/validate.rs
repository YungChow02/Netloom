//! Validación de integridad referencial del documento.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::ProjectFile;

/// Problema encontrado en un documento. `code` es estable y sirve como clave de i18n.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationIssue {
    pub code: &'static str,
    pub subject: String,
}

impl ValidationIssue {
    fn new(code: &'static str, subject: impl Into<String>) -> Self {
        Self {
            code,
            subject: subject.into(),
        }
    }
}

/// Devuelve todos los problemas, en orden determinista. Lista vacía = documento válido.
#[allow(clippy::too_many_lines)]
pub fn validate(p: &ProjectFile) -> Vec<ValidationIssue> {
    let mut issues = Vec::new();

    for (key, d) in &p.devices {
        if key != &d.id {
            issues.push(ValidationIssue::new("device-key-mismatch", key.clone()));
        }
        let mut seen = BTreeSet::new();
        for port in &d.ports {
            if !seen.insert(port.id.as_str()) {
                issues.push(ValidationIssue::new(
                    "duplicate-port",
                    format!("{key}/{}", port.id),
                ));
            }
        }
        for iface in d.config.interfaces.keys() {
            if !seen.contains(iface.as_str()) {
                issues.push(ValidationIssue::new(
                    "config-unknown-port",
                    format!("{key}/{iface}"),
                ));
            }
        }
        for s in &d.config.subinterfaces {
            if !seen.contains(s.parent.as_str()) {
                issues.push(ValidationIssue::new(
                    "subif-unknown-parent",
                    format!("{key}/{}", s.id),
                ));
            }
        }
        let mut vlans: Vec<u16> = d.config.vlans.iter().map(|v| v.id).collect();
        vlans.extend(d.config.vlan_interfaces.iter().map(|s| s.vlan));
        vlans.extend(
            d.config
                .subinterfaces
                .iter()
                .map(|s| s.vlan)
                .filter(|v| *v != 0),
        );
        for sp in d
            .config
            .interfaces
            .values()
            .filter_map(|i| i.switchport.as_ref())
        {
            vlans.extend([sp.access_vlan, sp.native_vlan]);
            vlans.extend(sp.allowed_vlans.iter().copied());
        }
        if let Some(bad) = vlans.into_iter().find(|v| !(1..=4094).contains(v)) {
            issues.push(ValidationIssue::new("bad-vlan", format!("{key}:{bad}")));
        }
        validate_phase3(key, &d.config, &mut issues);
    }

    // Un puerto solo puede tener un cable.
    let mut used_ports = BTreeSet::new();
    for (key, l) in &p.links {
        if key != &l.id {
            issues.push(ValidationIssue::new("link-key-mismatch", key.clone()));
        }
        if l.a == l.b {
            issues.push(ValidationIssue::new("link-self-loop", key.clone()));
        }
        for end in [&l.a, &l.b] {
            match p.devices.get(&end.device) {
                None => issues.push(ValidationIssue::new(
                    "link-unknown-device",
                    format!("{key}:{}", end.device),
                )),
                Some(d) if !d.ports.iter().any(|port| port.id == end.port) => {
                    issues.push(ValidationIssue::new(
                        "link-unknown-port",
                        format!("{key}:{}/{}", end.device, end.port),
                    ));
                }
                Some(_) => {
                    if !used_ports.insert((end.device.as_str(), end.port.as_str())) {
                        issues.push(ValidationIssue::new(
                            "port-already-linked",
                            format!("{}/{}", end.device, end.port),
                        ));
                    }
                }
            }
        }
    }

    for (key, g) in &p.groups {
        for m in &g.members {
            if !p.devices.contains_key(m) {
                issues.push(ValidationIssue::new(
                    "group-unknown-device",
                    format!("{key}:{m}"),
                ));
            }
        }
    }

    if !p.sim.speed.is_finite() || p.sim.speed <= 0.0 {
        issues.push(ValidationIssue::new(
            "invalid-sim-speed",
            p.sim.speed.to_string(),
        ));
    }
    if let Some(lab) = &p.lab {
        let mut ids = BTreeSet::new();
        for o in &lab.objectives {
            if !ids.insert(o.id.as_str()) {
                issues.push(ValidationIssue::new("duplicate-objective", o.id.clone()));
            }
        }
    }

    issues
}

/// Árbol de expansión, ACL y NAT.
fn validate_phase3(key: &str, c: &crate::DeviceConfig, issues: &mut Vec<ValidationIssue>) {
    if c.stp.priority > 61_440 || !c.stp.priority.is_multiple_of(4096) {
        issues.push(ValidationIssue::new(
            "bad-stp-priority",
            format!("{key}:{}", c.stp.priority),
        ));
    }
    let mut names = BTreeSet::new();
    for a in &c.acls {
        if !names.insert(a.name.as_str()) {
            issues.push(ValidationIssue::new(
                "duplicate-acl",
                format!("{key}:{}", a.name),
            ));
        }
    }
    let pools: BTreeSet<&str> = c.nat.pools.iter().map(|p| p.name.as_str()).collect();
    for d in &c.nat.dynamics {
        if let Some(p) = &d.pool
            && !pools.contains(p.as_str())
        {
            issues.push(ValidationIssue::new(
                "nat-unknown-pool",
                format!("{key}:{p}"),
            ));
        }
    }
    validate_phase5(key, c, issues);
}

/// EtherChannel e inalámbrico.
fn validate_phase5(key: &str, c: &crate::DeviceConfig, issues: &mut Vec<ValidationIssue>) {
    for (port, i) in &c.interfaces {
        if let Some(g) = i.channel_group
            && !(1..=64).contains(&g.group)
        {
            issues.push(ValidationIssue::new(
                "bad-channel-group",
                format!("{key}:{port}"),
            ));
        }
    }
    if let Some(w) = &c.wireless {
        if w.ssid.is_empty() || w.ssid.len() > 32 {
            issues.push(ValidationIssue::new("bad-ssid", key.to_owned()));
        }
        let psk_ok = w
            .passphrase
            .as_ref()
            .is_some_and(|p| (8..=63).contains(&p.len()));
        if w.security == crate::WirelessSecurity::Wpa2Psk && !psk_ok {
            issues.push(ValidationIssue::new("bad-passphrase", key.to_owned()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;
    use proptest::prelude::*;

    fn project() -> ProjectFile {
        ProjectFile::new_empty(&NewProject {
            id: "p".into(),
            title: "t".into(),
            now_iso: "2026-11-23T00:00:00Z".into(),
            locale: Locale::En,
            seed: "s".into(),
            app_version: "0.1.0".into(),
        })
    }

    fn device(id: &str, ports: &[&str]) -> Device {
        Device {
            id: id.into(),
            kind: DeviceKind::Pc,
            model: "PC-1".into(),
            name: id.into(),
            position: Point { x: 0.0, y: 0.0 },
            ports: ports
                .iter()
                .map(|p| Port {
                    id: (*p).into(),
                    name: (*p).into(),
                    media: PortMedia::Copper,
                    mac: "02:00:00:00:00:01".into(),
                    speed_mbps: 1000,
                })
                .collect(),
            config: DeviceConfig::default(),
            powered: true,
        }
    }

    fn link(id: &str, a: (&str, &str), b: (&str, &str)) -> Link {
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
            cable: CableKind::CopperStraight,
        }
    }

    fn codes(p: &ProjectFile) -> Vec<&'static str> {
        validate(p).into_iter().map(|i| i.code).collect()
    }

    #[test]
    fn empty_project_is_valid() {
        assert_eq!(validate(&project()), Vec::new());
    }

    #[test]
    fn valid_link_between_two_devices() {
        let mut p = project();
        p.devices.insert("a".into(), device("a", &["e0"]));
        p.devices.insert("b".into(), device("b", &["e0"]));
        p.links
            .insert("l".into(), link("l", ("a", "e0"), ("b", "e0")));
        assert_eq!(validate(&p), Vec::new());
    }

    #[test]
    fn detects_every_reference_problem() {
        let mut p = project();
        p.devices.insert("a".into(), device("a", &["e0", "e0"]));
        p.devices.insert("wrong-key".into(), device("b", &["e0"]));
        p.devices
            .get_mut("a")
            .expect("a")
            .config
            .interfaces
            .insert("e9".into(), InterfaceConfig::default());
        p.links
            .insert("l1".into(), link("l1", ("a", "e0"), ("ghost", "e0")));
        p.links
            .insert("l2".into(), link("l2", ("a", "e5"), ("a", "e0")));
        p.links
            .insert("l3".into(), link("l3", ("a", "e0"), ("a", "e0")));
        p.links
            .insert("lx".into(), link("other", ("wrong-key", "e0"), ("a", "e0")));
        p.groups.insert(
            "g".into(),
            Group {
                id: "g".into(),
                name: "G".into(),
                members: vec!["nobody".into()],
            },
        );
        p.sim.speed = 0.0;
        let a = p.devices.get_mut("a").expect("a");
        a.config.subinterfaces.push(SubinterfaceConfig {
            id: "x0.5".into(),
            parent: "x0".into(),
            vlan: 5,
            shutdown: false,
            ipv4: None,
            helper_address: None,
            ..Default::default()
        });
        a.config.vlans.push(VlanConfig {
            id: 5000,
            name: "fuera de rango".into(),
        });
        let c = codes(&p);
        for expected in [
            "subif-unknown-parent",
            "bad-vlan",
            "duplicate-port",
            "device-key-mismatch",
            "config-unknown-port",
            "link-unknown-device",
            "link-unknown-port",
            "link-self-loop",
            "port-already-linked",
            "link-key-mismatch",
            "group-unknown-device",
            "invalid-sim-speed",
        ] {
            assert!(c.contains(&expected), "falta {expected} en {c:?}");
        }
    }

    #[test]
    fn non_finite_speed_is_invalid() {
        let mut p = project();
        p.sim.speed = f64::NAN;
        assert_eq!(codes(&p), vec!["invalid-sim-speed"]);
    }

    proptest! {
        /// Una cadena de N dispositivos unidos en línea siempre es válida y
        /// sobrevive a un ciclo serializar → parsear sin cambios.
        #[test]
        fn chain_topologies_are_valid_and_roundtrip(n in 1usize..40) {
            let mut p = project();
            for i in 0..n {
                let id = format!("d{i:03}");
                p.devices.insert(id.clone(), device(&id, &["left", "right"]));
            }
            for i in 1..n {
                let id = format!("l{i:03}");
                p.links.insert(
                    id.clone(),
                    link(&id, (&format!("d{:03}", i - 1), "right"), (&format!("d{i:03}"), "left")),
                );
            }
            prop_assert!(validate(&p).is_empty());
            let json = to_json_pretty(&p).expect("serializa");
            prop_assert_eq!(parse_project(&json).expect("parsea"), p);
        }

        /// Serializar dos veces el mismo documento da exactamente el mismo texto.
        #[test]
        fn serialization_is_deterministic(ids in proptest::collection::btree_set("[a-z]{1,8}", 0..20)) {
            let mut p = project();
            for id in &ids {
                p.devices.insert(id.clone(), device(id, &["e0"]));
            }
            prop_assert_eq!(to_json_pretty(&p).expect("a"), to_json_pretty(&p.clone()).expect("b"));
        }
    }

    #[test]
    fn phase3_settings_are_checked() {
        let mut p = project();
        let mut d = device("r", &["g0/0"]);
        d.config.stp.priority = 1000;
        let entry = AclEntry {
            action: AclAction::Permit,
            protocol: AclProtocol::Ip,
            source: AclAddress {
                address: "0.0.0.0".into(),
                wildcard: "255.255.255.255".into(),
            },
            source_port: None,
            destination: None,
            destination_port: None,
            icmp_type: None,
        };
        let acl = Acl {
            name: "10".into(),
            kind: AclKind::Standard,
            entries: vec![entry],
        };
        d.config.acls = vec![acl.clone(), acl];
        d.config.nat.dynamics.push(NatDynamic {
            acl: "10".into(),
            pool: Some("NADA".into()),
            interface: None,
            overload: true,
        });
        d.config.ospf = Some(OspfConfig {
            process_id: 1,
            router_id: None,
            networks: vec![OspfNetwork {
                address: "10.0.0.0".into(),
                wildcard: "0.0.0.255".into(),
                area: 1,
            }],
            passive_interfaces: Vec::new(),
        });
        // Varias áreas OSPF son válidas desde la Fase 5.
        d.config.interfaces.insert(
            "g0/0".into(),
            InterfaceConfig {
                channel_group: Some(ChannelGroup {
                    group: 99,
                    mode: ChannelMode::Active,
                }),
                ..InterfaceConfig::default()
            },
        );
        d.config.wireless = Some(WirelessConfig {
            ssid: String::new(),
            security: WirelessSecurity::Wpa2Psk,
            passphrase: Some("corta".into()),
        });
        p.devices.insert("r".into(), d);
        let codes: Vec<&str> = validate(&p).iter().map(|i| i.code).collect();
        assert_eq!(
            codes,
            [
                "bad-stp-priority",
                "duplicate-acl",
                "nat-unknown-pool",
                "bad-channel-group",
                "bad-ssid",
                "bad-passphrase"
            ]
        );
    }
}
