//! Consola, Fase 5: IPv6 (direcciones, rutas estáticas, OSPFv3) y EtherChannel.

use std::fmt::Write as _;

use netsim_schema::{
    ChannelGroup, ChannelMode, DeviceConfig, InterfaceConfig, Ipv6Address, Ipv6Config,
    Ospfv3Config, StaticRoute,
};

use super::{A, Mode, Target, pad, port_cfg};
use crate::addr::parse_ipv4;
use crate::addr6::{Prefix6, parse_ipv6};
use crate::core::{Core, tr};
use crate::device::DeviceRt;

/// `2001:db8:1::1/64`: dirección y longitud de prefijo.
pub(super) fn parse_addr6_len(w: &str) -> Option<(std::net::Ipv6Addr, u8)> {
    let (a, l) = w.split_once('/')?;
    let len: u8 = l.parse().ok().filter(|l| *l <= 128)?;
    Some((parse_ipv6(a)?, len))
}

/// Área OSPF en decimal (`1`) o con puntos (`0.0.0.1`).
pub(super) fn parse_area(w: &str) -> Option<u32> {
    w.parse::<u32>()
        .ok()
        .or_else(|| parse_ipv4(w).map(u32::from))
}

type Reply = (String, bool, Option<Mode>);

impl Core {
    /// Órdenes de la Fase 5. `None` si `a` no es de esta fase.
    #[allow(clippy::too_many_lines)]
    pub(super) fn exec_phase5(
        &self,
        d: &DeviceRt,
        a: A,
        args: &[String],
        cfg: &mut DeviceConfig,
        mode: &Mode,
    ) -> Option<Reply> {
        let lang = self.lang;
        let dev = d.id.as_str();
        let arg = |i: usize| args.get(i).map_or("", String::as_str);
        let err = |es: &'static str, en: &'static str| -> Reply {
            (format!("% {}\n", tr(lang, es, en)), false, None)
        };
        let port = match mode {
            Mode::ConfigIf(Target::Port(p)) => Some(*p),
            _ => None,
        };
        let need_port = || {
            err(
                "IPv6 y EtherChannel se configuran en interfaces físicas.",
                "IPv6 and EtherChannel are set on physical interfaces.",
            )
        };
        let ok = (String::new(), true, None);
        Some(match a {
            A::Ipv6Routing | A::NoIpv6Routing => {
                cfg.ipv6_routing = a == A::Ipv6Routing;
                ok
            }
            A::Ipv6RouteNh | A::NoIpv6RouteNh => {
                let (Some(pf), Some(nh)) = (Prefix6::parse_cidr(arg(0)), parse_ipv6(arg(1))) else {
                    return Some(err("Ruta no válida.", "Invalid route."));
                };
                let prefix = pf.to_string();
                let nh = nh.to_string();
                let before = cfg.ipv6_routes.len();
                cfg.ipv6_routes
                    .retain(|r| !(r.prefix == prefix && r.next_hop.as_deref() == Some(&nh)));
                if a == A::Ipv6RouteNh {
                    cfg.ipv6_routes.push(StaticRoute {
                        prefix,
                        next_hop: Some(nh),
                        exit_port: None,
                        distance: None,
                    });
                }
                (
                    String::new(),
                    a == A::Ipv6RouteNh || cfg.ipv6_routes.len() != before,
                    None,
                )
            }
            A::Ipv6Router => {
                let Some(pid) = arg(0).parse::<u16>().ok().filter(|p| *p >= 1) else {
                    return Some(err(
                        "Número de proceso no válido (1-65535).",
                        "Invalid process number (1-65535).",
                    ));
                };
                let mut changed = false;
                match &cfg.ospfv3 {
                    Some(o) if o.process_id != pid => {
                        return Some(err(
                            "Ya hay un proceso OSPFv3 con otro número; bórralo antes.",
                            "Another OSPFv3 process exists; remove it first.",
                        ));
                    }
                    Some(_) => {}
                    None => {
                        cfg.ospfv3 = Some(Ospfv3Config {
                            process_id: pid,
                            router_id: None,
                            passive_interfaces: Vec::new(),
                        });
                        changed = true;
                    }
                }
                (String::new(), changed, Some(Mode::RouterOspf6(pid)))
            }
            A::NoIpv6Router => {
                if cfg
                    .ospfv3
                    .as_ref()
                    .is_some_and(|o| o.process_id.to_string() == arg(0))
                {
                    cfg.ospfv3 = None;
                    ok
                } else {
                    err("No existe ese proceso OSPFv3.", "No such OSPFv3 process.")
                }
            }
            A::Ipv6Addr | A::Ipv6AddrEui | A::NoIpv6Addr | A::Ipv6Autoconfig | A::Ipv6Enable => {
                let Some(p) = port else {
                    return Some(need_port());
                };
                let c = port_cfg(cfg, d, p)
                    .ipv6
                    .get_or_insert_with(Ipv6Config::default);
                match a {
                    A::Ipv6Addr | A::Ipv6AddrEui => {
                        let Some((ip, len)) = parse_addr6_len(arg(0)) else {
                            return Some(err("Dirección IPv6 no válida.", "Invalid IPv6 address."));
                        };
                        let eui64 = a == A::Ipv6AddrEui;
                        if eui64 && len != 64 {
                            return Some(err(
                                "EUI-64 necesita un prefijo /64.",
                                "EUI-64 needs a /64 prefix.",
                            ));
                        }
                        if ip.segments()[0] & 0xffc0 == 0xfe80 {
                            return Some(err(
                                "La dirección de enlace local se genera sola.",
                                "The link-local address is generated automatically.",
                            ));
                        }
                        let address = if eui64 {
                            Prefix6::new(ip, 64).network.to_string()
                        } else {
                            ip.to_string()
                        };
                        c.addresses.retain(|x| x.address != address);
                        c.addresses.push(Ipv6Address {
                            address,
                            prefix_length: len,
                            eui64,
                        });
                    }
                    A::NoIpv6Addr => {
                        c.addresses.clear();
                        c.autoconfig = false;
                    }
                    A::Ipv6Autoconfig => c.autoconfig = true,
                    _ => {}
                }
                ok
            }
            A::NoIpv6Enable => {
                let Some(p) = port else {
                    return Some(need_port());
                };
                port_cfg(cfg, d, p).ipv6 = None;
                ok
            }
            A::Ipv6OspfArea | A::NoIpv6OspfArea => {
                let Some(p) = port else {
                    return Some(need_port());
                };
                let Some(area) = parse_area(arg(1)) else {
                    return Some(err("Área no válida.", "Invalid area."));
                };
                if cfg
                    .ospfv3
                    .as_ref()
                    .is_none_or(|o| o.process_id.to_string() != arg(0))
                {
                    return Some(err(
                        "Crea antes el proceso con «ipv6 router ospf N».",
                        "Create the process first with “ipv6 router ospf N”.",
                    ));
                }
                let c = port_cfg(cfg, d, p)
                    .ipv6
                    .get_or_insert_with(Ipv6Config::default);
                c.ospf_area = (a == A::Ipv6OspfArea).then_some(area);
                ok
            }
            A::ChannelGroup => {
                let Some(p) = port else {
                    return Some(need_port());
                };
                let Some(group) = arg(0).parse::<u16>().ok().filter(|g| (1..=64).contains(g))
                else {
                    return Some(err("Grupo no válido (1-64).", "Invalid group (1-64)."));
                };
                let mode = match arg(1).to_ascii_lowercase().as_str() {
                    "active" => ChannelMode::Active,
                    "passive" => ChannelMode::Passive,
                    "on" => ChannelMode::On,
                    _ => {
                        return Some(err(
                            "Modo no válido: active, passive u on.",
                            "Invalid mode: active, passive or on.",
                        ));
                    }
                };
                port_cfg(cfg, d, p).channel_group = Some(ChannelGroup { group, mode });
                let msg = format!(
                    "{}{group}.\n",
                    tr(
                        lang,
                        "Puerto añadido a Port-channel",
                        "Port added to Port-channel"
                    )
                );
                (msg, true, None)
            }
            A::NoChannelGroup => {
                let Some(p) = port else {
                    return Some(need_port());
                };
                port_cfg(cfg, d, p).channel_group = None;
                ok
            }
            A::ShIpv6IntBr => (self.show_ipv6_int_brief(dev), false, None),
            A::ShIpv6Route => (self.show_ipv6_route(dev), false, None),
            A::ShIpv6Nbr => (self.show_ipv6_neighbors(dev), false, None),
            A::ShIpv6OspfNbr => (
                self.ospf_neighbor_text(self.tables(dev).and_then(|t| t.ospf3), true),
                false,
                None,
            ),
            A::ShEtherchannel => (self.show_etherchannel(dev), false, None),
            _ => return None,
        })
    }

    fn show_ipv6_int_brief(&self, dev: &str) -> String {
        let lang = self.lang;
        let rows = self.iface6_rows(dev);
        if rows.is_empty() {
            return format!(
                "{}\n",
                tr(
                    lang,
                    "Ninguna interfaz tiene IPv6.",
                    "No interface has IPv6."
                )
            );
        }
        let mut s = String::new();
        for r in rows {
            let state = if r.up { "[up/up]" } else { "[down/down]" };
            let _ = writeln!(s, "{}{state}", pad(&r.name, 24));
            for a in r.addresses {
                let _ = writeln!(s, "    {}/{} ({})", a.address, a.prefix_len, a.origin);
            }
        }
        s
    }

    fn show_ipv6_route(&self, dev: &str) -> String {
        let lang = self.lang;
        let mut s = format!(
            "{}\n\n",
            tr(
                lang,
                "Códigos: C - conectada, L - local, S - estática, O - OSPF, OI - OSPF entre áreas",
                "Codes: C - connected, L - local, S - static, O - OSPF, OI - OSPF inter-area"
            )
        );
        if self.devices.get(dev).is_some_and(|d| !d.ipv6_routing) {
            s.push_str(tr(
                lang,
                "El enrutamiento IPv6 está desactivado (usa «ipv6 unicast-routing»).\n",
                "IPv6 routing is disabled (use “ipv6 unicast-routing”).\n",
            ));
        }
        let rows = self.route6_rows(dev);
        if rows.is_empty() {
            s.push_str(tr(
                lang,
                "La tabla de rutas IPv6 está vacía.\n",
                "The IPv6 routing table is empty.\n",
            ));
            return s;
        }
        for r in rows {
            let code = if r.code == "O IA" { "OI" } else { r.code };
            let _ = writeln!(
                s,
                "{} {} [{}/{}]",
                pad(code, 3),
                r.prefix,
                r.distance.unwrap_or(0),
                r.metric.unwrap_or(0)
            );
            let via = match (r.next_hop, r.port) {
                (Some(nh), Some(p)) => format!("{} {nh}, {p}", tr(lang, "vía", "via")),
                (Some(nh), None) => format!("{} {nh}", tr(lang, "vía", "via")),
                (None, Some(p)) => format!(
                    "{}, {p}",
                    tr(lang, "conectada directamente", "directly connected")
                ),
                (None, None) => String::new(),
            };
            let _ = writeln!(s, "     {via}");
        }
        s
    }

    fn show_ipv6_neighbors(&self, dev: &str) -> String {
        let lang = self.lang;
        let rows = self.nd_rows(dev);
        let mut s = format!(
            "{}{}{}{}\n",
            pad(tr(lang, "Dirección IPv6", "IPv6 Address"), 30),
            pad(tr(lang, "Edad", "Age"), 6),
            pad(tr(lang, "Dirección MAC", "Link-layer Addr"), 16),
            tr(lang, "Interfaz", "Interface"),
        );
        if rows.is_empty() {
            s.push_str(tr(lang, "(sin vecinos)\n", "(no neighbors)\n"));
        }
        for n in rows {
            let _ = writeln!(
                s,
                "{}{}{}{}{}",
                pad(&n.ip, 30),
                pad(&(n.age_s / 60).to_string(), 6),
                pad(&n.mac, 16),
                n.port,
                if n.router { " (R)" } else { "" }
            );
        }
        s
    }

    fn show_etherchannel(&self, dev: &str) -> String {
        let lang = self.lang;
        let rows = self.channel_rows(dev);
        let mut s = format!(
            "{}\n\n",
            tr(
                lang,
                "Indicadores: P - agregado, I - independiente, s - suspendido, D - caído, U - en uso",
                "Flags: P - bundled, I - stand-alone, s - suspended, D - down, U - in use"
            )
        );
        if rows.is_empty() {
            s.push_str(tr(
                lang,
                "No hay grupos de EtherChannel.\n",
                "No EtherChannel groups.\n",
            ));
            return s;
        }
        let _ = writeln!(
            s,
            "{}{}{}{}",
            pad(tr(lang, "Grupo", "Group"), 7),
            pad("Port-channel", 15),
            pad(tr(lang, "Protocolo", "Protocol"), 11),
            tr(lang, "Puertos", "Ports"),
        );
        for c in rows {
            let ports: Vec<String> = c
                .ports
                .iter()
                .map(|p| format!("{}({})", p.port, p.flag))
                .collect();
            let _ = writeln!(
                s,
                "{}{}{}{}",
                pad(&c.group.to_string(), 7),
                pad(
                    &format!("Po{}({})", c.group, if c.up { "SU" } else { "SD" }),
                    15
                ),
                pad(if c.lacp { "LACP" } else { "-" }, 11),
                ports.join(" ")
            );
        }
        s
    }
}

/// Líneas de `show running-config` de la Fase 5 dentro de una interfaz.
pub(super) fn run_iface5(c: &InterfaceConfig) -> String {
    let mut s = String::new();
    if let Some(v6) = &c.ipv6 {
        if v6.addresses.is_empty() && !v6.autoconfig {
            s.push_str(" ipv6 enable\n");
        }
        for a in &v6.addresses {
            let eui = if a.eui64 { " eui-64" } else { "" };
            let _ = writeln!(s, " ipv6 address {}/{}{eui}", a.address, a.prefix_length);
        }
        if v6.autoconfig {
            s.push_str(" ipv6 address autoconfig\n");
        }
    }
    if let Some(g) = c.channel_group {
        let mode = match g.mode {
            ChannelMode::Active => "active",
            ChannelMode::Passive => "passive",
            ChannelMode::On => "on",
        };
        let _ = writeln!(s, " channel-group {} mode {mode}", g.group);
    }
    s
}

/// Línea `ipv6 ospf` de una interfaz (necesita el número de proceso).
pub(super) fn run_iface_ospf6(cfg: &DeviceConfig, c: &InterfaceConfig) -> String {
    match (&cfg.ospfv3, c.ipv6.as_ref().and_then(|v| v.ospf_area)) {
        (Some(o), Some(area)) => format!(" ipv6 ospf {} area {area}\n", o.process_id),
        _ => String::new(),
    }
}

/// Bloques globales de la Fase 5 en `show running-config`.
pub(super) fn run_tail5(cfg: &DeviceConfig, router: bool) -> String {
    let mut s = String::new();
    if !router {
        return s;
    }
    if cfg.ipv6_routing {
        s.push_str("ipv6 unicast-routing\n!\n");
    }
    for r in &cfg.ipv6_routes {
        let via = r
            .next_hop
            .clone()
            .or_else(|| r.exit_port.clone())
            .unwrap_or_default();
        let _ = writeln!(s, "ipv6 route {} {via}", r.prefix);
    }
    if !cfg.ipv6_routes.is_empty() {
        s.push_str("!\n");
    }
    if let Some(o) = &cfg.ospfv3 {
        let _ = writeln!(s, "ipv6 router ospf {}", o.process_id);
        if let Some(id) = &o.router_id {
            let _ = writeln!(s, " router-id {id}");
        }
        for p in &o.passive_interfaces {
            let _ = writeln!(s, " passive-interface {p}");
        }
        s.push_str("!\n");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_and_prefixes() {
        assert_eq!(parse_area("0"), Some(0));
        assert_eq!(parse_area("0.0.0.1"), Some(1));
        assert_eq!(parse_area("x"), None);
        assert_eq!(
            parse_addr6_len("2001:db8::1/64").map(|(a, l)| (a.to_string(), l)),
            Some(("2001:db8::1".into(), 64))
        );
        assert_eq!(parse_addr6_len("2001:db8::1"), None);
        assert_eq!(parse_addr6_len("2001:db8::1/129"), None);
    }
}
