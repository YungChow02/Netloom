//! Consola, Fase 3: análisis de las órdenes de ACL y NAT, y salidas `show` del árbol de
//! expansión, los protocolos de enrutamiento, las ACL y las traducciones NAT.

use std::fmt::Write as _;

use netsim_schema::{
    AclAction, AclAddress, AclEntry, AclKind, AclProtocol, DeviceConfig, NatProtocol, NatSide,
    NatStatic, PortMatch, PortOp, StpMode,
};

use crate::addr::{len_to_mask, mask_to_len, parse_ipv4};
use crate::core::{Core, tr};

fn pad(s: &str, w: usize) -> String {
    format!("{s:<w$}")
}

/// Puerto por número o por nombre habitual.
pub fn port_number(w: &str) -> Option<u16> {
    let named = match w.to_ascii_lowercase().as_str() {
        "ftp" => 21,
        "ssh" => 22,
        "telnet" => 23,
        "smtp" => 25,
        "domain" => 53,
        "bootps" => 67,
        "bootpc" => 68,
        "tftp" => 69,
        "www" | "http" => 80,
        "pop3" => 110,
        "snmp" => 161,
        "https" => 443,
        "rip" => 520,
        _ => return w.parse().ok(),
    };
    Some(named)
}

/// Lee una dirección de ACL: `any`, `host A` o `A [comodín]`. Devuelve las palabras usadas.
fn acl_addr(words: &[&str], wildcard_needed: bool) -> Option<(AclAddress, usize)> {
    let w0 = words.first()?;
    if w0.eq_ignore_ascii_case("any") {
        return Some((
            AclAddress {
                address: "0.0.0.0".into(),
                wildcard: "255.255.255.255".into(),
            },
            1,
        ));
    }
    if w0.eq_ignore_ascii_case("host") {
        let ip = parse_ipv4(words.get(1)?)?;
        return Some((
            AclAddress {
                address: ip.to_string(),
                wildcard: "0.0.0.0".into(),
            },
            2,
        ));
    }
    let ip = parse_ipv4(w0)?;
    match words.get(1).and_then(|w| parse_ipv4(w)) {
        Some(w) => Some((
            AclAddress {
                address: ip.to_string(),
                wildcard: w.to_string(),
            },
            2,
        )),
        // En las estándar, una IP sola es un host.
        None if !wildcard_needed => Some((
            AclAddress {
                address: ip.to_string(),
                wildcard: "0.0.0.0".into(),
            },
            1,
        )),
        None => None,
    }
}

fn port_match(words: &[&str]) -> Option<(PortMatch, usize)> {
    let op = match words.first()?.to_ascii_lowercase().as_str() {
        "eq" => PortOp::Eq,
        "neq" => PortOp::Neq,
        "gt" => PortOp::Gt,
        "lt" => PortOp::Lt,
        "range" => PortOp::Range,
        _ => return None,
    };
    let port = port_number(words.get(1)?)?;
    if op == PortOp::Range {
        let end = port_number(words.get(2)?)?;
        if end < port {
            return None;
        }
        return Some((
            PortMatch {
                op,
                port,
                port_end: Some(end),
            },
            3,
        ));
    }
    Some((
        PortMatch {
            op,
            port,
            port_end: None,
        },
        2,
    ))
}

/// `permit|deny ...` de una ACL. `Err` lleva la palabra que no se entendió.
pub fn parse_acl_entry(kind: AclKind, words: &[&str]) -> Result<AclEntry, String> {
    let bad = |i: usize| {
        words
            .get(i)
            .map_or_else(|| "<cr>".to_owned(), |w| (*w).to_owned())
    };
    let action = match words.first().map(|w| w.to_ascii_lowercase()).as_deref() {
        Some("permit") => AclAction::Permit,
        Some("deny") => AclAction::Deny,
        _ => return Err(bad(0)),
    };
    let mut i = 1;
    if kind == AclKind::Standard {
        let (src, n) = acl_addr(&words[i..], false).ok_or_else(|| bad(i))?;
        i += n;
        if i != words.len() {
            return Err(bad(i));
        }
        return Ok(AclEntry {
            action,
            protocol: AclProtocol::Ip,
            source: src,
            source_port: None,
            destination: None,
            destination_port: None,
            icmp_type: None,
        });
    }
    let protocol = match words.get(i).map(|w| w.to_ascii_lowercase()).as_deref() {
        Some("ip") => AclProtocol::Ip,
        Some("icmp") => AclProtocol::Icmp,
        Some("tcp") => AclProtocol::Tcp,
        Some("udp") => AclProtocol::Udp,
        _ => return Err(bad(i)),
    };
    i += 1;
    let (src, n) = acl_addr(&words[i..], true).ok_or_else(|| bad(i))?;
    i += n;
    let ports = matches!(protocol, AclProtocol::Tcp | AclProtocol::Udp);
    let mut source_port = None;
    if ports && let Some((m, n)) = port_match(&words[i..]) {
        source_port = Some(m);
        i += n;
    }
    let (dst, n) = acl_addr(&words[i..], true).ok_or_else(|| bad(i))?;
    i += n;
    let mut destination_port = None;
    if ports && let Some((m, n)) = port_match(&words[i..]) {
        destination_port = Some(m);
        i += n;
    }
    let mut icmp_type = None;
    if protocol == AclProtocol::Icmp
        && let Some(t) = words.get(i)
        && crate::acl::icmp_type_code(&t.to_ascii_lowercase()).is_some()
    {
        icmp_type = Some(t.to_ascii_lowercase());
        i += 1;
    }
    if i != words.len() {
        return Err(bad(i));
    }
    Ok(AclEntry {
        action,
        protocol,
        source: src,
        source_port,
        destination: Some(dst),
        destination_port,
        icmp_type,
    })
}

/// `[tcp|udp] local [puerto] global [puerto]`.
pub fn parse_nat_static(words: &[&str]) -> Option<NatStatic> {
    let protocol = match words.first()?.to_ascii_lowercase().as_str() {
        "tcp" => Some(NatProtocol::Tcp),
        "udp" => Some(NatProtocol::Udp),
        _ => None,
    };
    let w = if protocol.is_some() {
        &words[1..]
    } else {
        words
    };
    if protocol.is_some() {
        let [l, lp, g, gp] = w else { return None };
        Some(NatStatic {
            protocol,
            local: parse_ipv4(l)?.to_string(),
            local_port: Some(port_number(lp)?),
            global: parse_ipv4(g)?.to_string(),
            global_port: Some(port_number(gp)?),
        })
    } else {
        let [l, g] = w else { return None };
        Some(NatStatic {
            protocol: None,
            local: parse_ipv4(l)?.to_string(),
            local_port: None,
            global: parse_ipv4(g)?.to_string(),
            global_port: None,
        })
    }
}

/// `pool NOMBRE [overload]` o `interface IF [overload]` → (pool, interfaz, overload).
pub fn parse_nat_list(words: &[&str]) -> Option<(Option<String>, Option<String>, bool)> {
    let (kind, name, rest) = match words {
        [k, n, rest @ ..] => (k.to_ascii_lowercase(), (*n).to_owned(), rest),
        _ => return None,
    };
    let overload = match rest {
        [] => false,
        [o] if o.eq_ignore_ascii_case("overload") => true,
        _ => return None,
    };
    match kind.as_str() {
        "pool" => Some((Some(name), None, overload)),
        "interface" => Some((None, Some(name), overload)),
        _ => None,
    }
}

/// `netmask M` o `prefix-length N`.
pub fn parse_pool_mask(words: &[&str]) -> Option<u8> {
    match words {
        [k, m] if k.eq_ignore_ascii_case("netmask") => mask_to_len(parse_ipv4(m)?),
        [k, n] if k.eq_ignore_ascii_case("prefix-length") => n.parse().ok().filter(|n| *n <= 32),
        _ => None,
    }
}

fn addr_text(a: &AclAddress) -> String {
    match a.wildcard.as_str() {
        "255.255.255.255" => "any".to_owned(),
        "0.0.0.0" => format!("host {}", a.address),
        w => format!("{} {w}", a.address),
    }
}

fn port_text(p: Option<&PortMatch>) -> String {
    let Some(p) = p else {
        return String::new();
    };
    let op = match p.op {
        PortOp::Eq => "eq",
        PortOp::Neq => "neq",
        PortOp::Gt => "gt",
        PortOp::Lt => "lt",
        PortOp::Range => "range",
    };
    match p.port_end {
        Some(e) if p.op == PortOp::Range => format!(" {op} {} {e}", p.port),
        _ => format!(" {op} {}", p.port),
    }
}

/// Entrada en la sintaxis de la consola.
pub fn entry_text(kind: AclKind, e: &AclEntry) -> String {
    let action = match e.action {
        AclAction::Permit => "permit",
        AclAction::Deny => "deny",
    };
    if kind == AclKind::Standard {
        return format!("{action} {}", addr_text(&e.source));
    }
    let proto = match e.protocol {
        AclProtocol::Ip => "ip",
        AclProtocol::Icmp => "icmp",
        AclProtocol::Tcp => "tcp",
        AclProtocol::Udp => "udp",
    };
    let dst = e
        .destination
        .as_ref()
        .map_or_else(|| "any".to_owned(), addr_text);
    let icmp = e.icmp_type.as_deref().map_or_default(|t| format!(" {t}"));
    format!(
        "{action} {proto} {}{} {dst}{}{icmp}",
        addr_text(&e.source),
        port_text(e.source_port.as_ref()),
        port_text(e.destination_port.as_ref()),
    )
}

/// ¿Es un número de ACL (1-199)?
pub fn acl_number_kind(name: &str) -> Option<AclKind> {
    match name.parse::<u16>().ok()? {
        1..=99 => Some(AclKind::Standard),
        100..=199 => Some(AclKind::Extended),
        _ => None,
    }
}

/// Bloques de `show running-config` de la Fase 3 que van antes de las interfaces.
pub fn run_global(cfg: &DeviceConfig, switch: bool) -> String {
    let mut s = String::new();
    if switch {
        let mode = match cfg.stp.mode {
            StpMode::Stp => "stp",
            StpMode::Rstp => "rapid-pvst",
        };
        let _ = writeln!(s, "spanning-tree mode {mode}");
        if cfg.stp.priority != 32_768 {
            let _ = writeln!(s, "spanning-tree priority {}", cfg.stp.priority);
        }
        s.push_str("!\n");
    }
    s
}

/// Líneas de interfaz de la Fase 3 (ACL, NAT, OSPF, árbol).
pub fn run_iface(
    acl_in: Option<&String>,
    acl_out: Option<&String>,
    nat: Option<NatSide>,
    ospf_cost: Option<u32>,
    stp: Option<&netsim_schema::StpPortConfig>,
) -> String {
    let mut s = String::new();
    if let Some(a) = acl_in {
        let _ = writeln!(s, " ip access-group {a} in");
    }
    if let Some(a) = acl_out {
        let _ = writeln!(s, " ip access-group {a} out");
    }
    match nat {
        Some(NatSide::Inside) => s.push_str(" ip nat inside\n"),
        Some(NatSide::Outside) => s.push_str(" ip nat outside\n"),
        None => {}
    }
    if let Some(c) = ospf_cost {
        let _ = writeln!(s, " ip ospf cost {c}");
    }
    if let Some(p) = stp {
        if p.edge {
            s.push_str(" spanning-tree portfast\n");
        }
        if let Some(c) = p.cost {
            let _ = writeln!(s, " spanning-tree cost {c}");
        }
        if let Some(pr) = p.priority {
            let _ = writeln!(s, " spanning-tree port-priority {pr}");
        }
    }
    s
}

/// Bloques de `show running-config` de la Fase 3 que van después de las interfaces.
pub fn run_tail(cfg: &DeviceConfig) -> String {
    let mut s = String::new();
    if let Some(r) = &cfg.rip {
        s.push_str("router rip\n version 2\n");
        for n in &r.networks {
            let _ = writeln!(s, " network {n}");
        }
        for p in &r.passive_interfaces {
            let _ = writeln!(s, " passive-interface {p}");
        }
        s.push_str(" no auto-summary\n!\n");
    }
    if let Some(o) = &cfg.ospf {
        let _ = writeln!(s, "router ospf {}", o.process_id);
        if let Some(id) = &o.router_id {
            let _ = writeln!(s, " router-id {id}");
        }
        for p in &o.passive_interfaces {
            let _ = writeln!(s, " passive-interface {p}");
        }
        for n in &o.networks {
            let _ = writeln!(s, " network {} {} area {}", n.address, n.wildcard, n.area);
        }
        s.push_str("!\n");
    }
    for p in &cfg.nat.pools {
        let _ = writeln!(
            s,
            "ip nat pool {} {} {} netmask {}",
            p.name,
            p.start,
            p.end,
            len_to_mask(p.prefix_length)
        );
    }
    for d in &cfg.nat.dynamics {
        let target = match (&d.pool, &d.interface) {
            (Some(p), _) => format!("pool {p}"),
            (None, Some(i)) => format!("interface {i}"),
            (None, None) => String::new(),
        };
        let ov = if d.overload { " overload" } else { "" };
        let _ = writeln!(s, "ip nat inside source list {} {target}{ov}", d.acl);
    }
    for st in &cfg.nat.statics {
        match st.protocol {
            Some(p) => {
                let proto = match p {
                    NatProtocol::Tcp => "tcp",
                    NatProtocol::Udp => "udp",
                };
                let _ = writeln!(
                    s,
                    "ip nat inside source static {proto} {} {} {} {}",
                    st.local,
                    st.local_port.unwrap_or(0),
                    st.global,
                    st.global_port.unwrap_or(0)
                );
            }
            None => {
                let _ = writeln!(s, "ip nat inside source static {} {}", st.local, st.global);
            }
        }
    }
    if !cfg.nat.pools.is_empty() || !cfg.nat.dynamics.is_empty() || !cfg.nat.statics.is_empty() {
        s.push_str("!\n");
    }
    for a in &cfg.acls {
        if acl_number_kind(&a.name) == Some(a.kind) {
            for e in &a.entries {
                let _ = writeln!(s, "access-list {} {}", a.name, entry_text(a.kind, e));
            }
        } else {
            let kind = match a.kind {
                AclKind::Standard => "standard",
                AclKind::Extended => "extended",
            };
            let _ = writeln!(s, "ip access-list {kind} {}", a.name);
            for e in &a.entries {
                let _ = writeln!(s, " {}", entry_text(a.kind, e));
            }
        }
        s.push_str("!\n");
    }
    s
}

impl Core {
    pub(crate) fn show_stp(&self, dev: &str) -> String {
        let lang = self.lang;
        let Some(t) = self.tables(dev).and_then(|t| t.stp) else {
            return String::new();
        };
        let mode = if t.mode == "rstp" {
            "rstp (802.1w)"
        } else {
            "stp (802.1D)"
        };
        let mut s = format!("{}: {mode}\n", tr(lang, "Protocolo", "Protocol"));
        let _ = writeln!(
            s,
            "{}  {}",
            pad(tr(lang, "ID de la raíz", "Root ID"), 16),
            t.root
        );
        if t.is_root {
            let _ = writeln!(
                s,
                "{}  {}",
                pad("", 16),
                tr(lang, "Este switch es la raíz", "This bridge is the root")
            );
        } else {
            let _ = writeln!(
                s,
                "{}  {} {}, {} {}",
                pad("", 16),
                tr(lang, "coste", "cost"),
                t.root_cost,
                tr(lang, "puerto", "port"),
                t.root_port.unwrap_or_default()
            );
        }
        let _ = writeln!(
            s,
            "{}  {}",
            pad(tr(lang, "ID del puente", "Bridge ID"), 16),
            t.bridge
        );
        let _ = writeln!(
            s,
            "{}  {}\n",
            pad(tr(lang, "Cambios de topología", "Topology changes"), 16),
            t.topology_changes
        );
        let _ = writeln!(
            s,
            "{}{}{}{}{}",
            pad(tr(lang, "Puerto", "Port"), 10),
            pad(tr(lang, "Papel", "Role"), 12),
            pad(tr(lang, "Estado", "State"), 12),
            pad(tr(lang, "Coste", "Cost"), 7),
            tr(lang, "Prio.Nº", "Prio.Nbr"),
        );
        for p in t.ports {
            let edge = if p.edge {
                tr(lang, "  frontera", "  edge")
            } else {
                ""
            };
            let _ = writeln!(
                s,
                "{}{}{}{}{}{edge}",
                pad(&p.port, 10),
                pad(p.role, 12),
                pad(p.state, 12),
                pad(&p.cost.to_string(), 7),
                p.id
            );
        }
        s
    }

    pub(crate) fn show_protocols(&self, dev: &str) -> String {
        let lang = self.lang;
        let Some(d) = self.devices.get(dev) else {
            return String::new();
        };
        let cfg = d.config();
        let mut s = String::new();
        if let Some(r) = &cfg.rip {
            let _ = writeln!(
                s,
                "RIP v2: {} 30 s, {} 180 s, {} 240 s",
                tr(lang, "actualización", "update"),
                tr(lang, "inválida", "invalid"),
                tr(lang, "borrado", "flush"),
            );
            let _ = writeln!(
                s,
                "  {}: {}",
                tr(lang, "Redes", "Networks"),
                r.networks.join(", ")
            );
            if !r.passive_interfaces.is_empty() {
                let _ = writeln!(
                    s,
                    "  {}: {}",
                    tr(lang, "Pasivas", "Passive"),
                    r.passive_interfaces.join(", ")
                );
            }
            let _ = writeln!(s, "  {}: 120", tr(lang, "Distancia", "Distance"));
        }
        if let (Some(o), Some(rt)) = (&cfg.ospf, &d.ospf) {
            let _ = writeln!(s, "OSPF {}: router-id {}", o.process_id, rt.router_id);
            for n in &o.networks {
                let _ = writeln!(s, "  network {} {} area {}", n.address, n.wildcard, n.area);
            }
            if !o.passive_interfaces.is_empty() {
                let _ = writeln!(
                    s,
                    "  {}: {}",
                    tr(lang, "Pasivas", "Passive"),
                    o.passive_interfaces.join(", ")
                );
            }
            let _ = writeln!(s, "  {}: 110", tr(lang, "Distancia", "Distance"));
        }
        if s.is_empty() {
            s = format!(
                "{}\n",
                tr(
                    lang,
                    "No hay protocolos de enrutamiento configurados.",
                    "No routing protocols configured."
                )
            );
        }
        s
    }

    pub(crate) fn show_ospf_neighbors(&self, dev: &str) -> String {
        self.ospf_neighbor_text(self.tables(dev).and_then(|t| t.ospf), false)
    }

    /// Tabla de vecinos de OSPFv2 o de OSPFv3.
    pub(crate) fn ospf_neighbor_text(&self, t: Option<crate::api::OspfTable>, v3: bool) -> String {
        let lang = self.lang;
        let Some(t) = t else {
            return format!(
                "{}\n",
                if v3 {
                    tr(
                        lang,
                        "OSPFv3 no está configurado.",
                        "OSPFv3 is not configured.",
                    )
                } else {
                    tr(lang, "OSPF no está configurado.", "OSPF is not configured.")
                }
            );
        };
        let mut s = format!(
            "{}{}{}{}{}\n",
            pad(tr(lang, "Vecino", "Neighbor ID"), 17),
            pad(tr(lang, "Estado", "State"), 15),
            pad(tr(lang, "Muerto en", "Dead time"), 11),
            pad(tr(lang, "Dirección", "Address"), if v3 { 27 } else { 17 }),
            tr(lang, "Interfaz", "Interface"),
        );
        if t.neighbors.is_empty() {
            s.push_str(tr(lang, "(sin vecinos)\n", "(no neighbors)\n"));
        }
        for n in t.neighbors {
            let state = format!("{}/{}", n.state.to_ascii_uppercase(), n.role);
            let _ = writeln!(
                s,
                "{}{}{}{}{}",
                pad(&n.router_id, 17),
                pad(&state, 15),
                pad(&format!("{} s", n.dead_s), 11),
                pad(&n.address, if v3 { 27 } else { 17 }),
                n.iface
            );
        }
        s
    }

    pub(crate) fn show_access_lists(&self, dev: &str) -> String {
        let lang = self.lang;
        let Some(t) = self.tables(dev) else {
            return String::new();
        };
        if t.acls.is_empty() {
            return format!(
                "{}\n",
                tr(lang, "No hay listas de acceso.", "No access lists.")
            );
        }
        let mut s = String::new();
        for a in t.acls {
            let kind = if a.extended {
                tr(lang, "extendida", "Extended")
            } else {
                tr(lang, "estándar", "Standard")
            };
            let _ = writeln!(
                s,
                "{} {kind} {}",
                tr(lang, "Lista de acceso", "access list"),
                a.name
            );
            for (i, e) in a.entries.iter().enumerate() {
                let _ = writeln!(
                    s,
                    "    {} {} ({} {})",
                    (i + 1) * 10,
                    e.text,
                    e.matches,
                    tr(lang, "coincidencias", "matches")
                );
            }
            let _ = writeln!(
                s,
                "    {} ({} {})",
                tr(lang, "deny any implícito", "implicit deny any"),
                a.implicit_matches,
                tr(lang, "coincidencias", "matches")
            );
        }
        s
    }

    pub(crate) fn show_nat(&self, dev: &str) -> String {
        let lang = self.lang;
        let Some(t) = self.tables(dev) else {
            return String::new();
        };
        if t.nat.is_empty() {
            return format!(
                "{}\n",
                tr(lang, "No hay traducciones NAT.", "No NAT translations.")
            );
        }
        let mut s = format!(
            "{}{}{}{}\n",
            pad(tr(lang, "Prot", "Pro"), 6),
            pad(tr(lang, "Global interior", "Inside global"), 22),
            pad(tr(lang, "Local interior", "Inside local"), 22),
            tr(lang, "Exterior", "Outside"),
        );
        for r in t.nat {
            let _ = writeln!(
                s,
                "{}{}{}{}",
                pad(r.protocol.unwrap_or("---"), 6),
                pad(&r.inside_global, 22),
                pad(&r.inside_local, 22),
                r.outside.as_deref().unwrap_or("---")
            );
        }
        s
    }
}
