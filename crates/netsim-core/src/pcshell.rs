//! Símbolo del sistema de los equipos finales (PC, portátil, servidor).

use std::fmt::Write as _;

use crate::api::Completion;
use crate::cli::complete_with;
use crate::core::{Core, tr};
use crate::device::{AfterResolve, PingStyle};

const COMMANDS: &[&str] = &["arp", "help", "ipconfig", "nslookup", "ping"];
const MAX_PING_COUNT: u16 = 100;

impl Core {
    pub(crate) fn pc_complete(line: &str) -> Completion {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.len() != 1 || line.ends_with(' ') {
            return Completion {
                line: line.to_owned(),
                options: Vec::new(),
            };
        }
        let lw = words[0].to_ascii_lowercase();
        let opts = COMMANDS
            .iter()
            .filter(|c| c.starts_with(&lw))
            .map(|c| (*c).to_owned())
            .collect();
        complete_with(line, words[0], opts)
    }

    fn busy(&self, dev: &str) -> bool {
        self.devices.get(dev).is_none_or(|d| {
            d.ping.is_some()
                || d.resolves
                    .values()
                    .any(|r| !matches!(r.then, AfterResolve::Browse { .. }))
                || d.dhcp_clients.values().any(|c| c.notify)
        })
    }

    // Despachador de órdenes del símbolo del sistema.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn pc_input(&mut self, dev: &str, line: &str) {
        let lang = self.lang;
        if self.busy(dev) {
            return;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some(cmd) = words.first().map(|w| w.to_ascii_lowercase()) else {
            self.emit_prompt(dev);
            return;
        };
        let msg = match cmd.as_str() {
            "help" | "?" => {
                let mut s = String::new();
                for (c, es, en) in [
                    (
                        "ipconfig",
                        "Muestra la configuración IP",
                        "Show the IP configuration",
                    ),
                    (
                        "ipconfig /renew",
                        "Pide una dirección por DHCP",
                        "Request an address via DHCP",
                    ),
                    (
                        "ipconfig /release",
                        "Libera la dirección DHCP",
                        "Release the DHCP address",
                    ),
                    (
                        "ping <IP|nombre> [-n N]",
                        "Comprueba la conectividad con eco ICMP",
                        "Test connectivity with ICMP echo",
                    ),
                    (
                        "nslookup <nombre>",
                        "Pregunta al servidor DNS",
                        "Query the DNS server",
                    ),
                    ("arp -a", "Muestra la caché ARP", "Show the ARP cache"),
                    ("arp -d", "Vacía la caché ARP", "Clear the ARP cache"),
                    ("cls", "Limpia la pantalla", "Clear the screen"),
                ] {
                    let _ = writeln!(s, "  {c:<26}{}", tr(lang, es, en));
                }
                s
            }
            "ipconfig" => match words.get(1).map(|w| w.to_ascii_lowercase()).as_deref() {
                None | Some("/all") => self.ipconfig(dev),
                Some("/renew") => self.ipconfig_renew(dev),
                Some("/release") => self.ipconfig_release(dev),
                _ => format!(
                    "{}: ipconfig [/renew | /release]\n",
                    tr(lang, "Uso", "Usage")
                ),
            },
            "arp" => match words.get(1).map(|w| w.to_ascii_lowercase()).as_deref() {
                Some("-a") => self.arp_listing(dev),
                Some("-d") => {
                    if let Some(d) = self.devices.get_mut(dev) {
                        d.arp.clear();
                    }
                    format!("{}\n", tr(lang, "Caché ARP vaciada.", "ARP cache cleared."))
                }
                _ => format!("{}: arp -a | arp -d\n", tr(lang, "Uso", "Usage")),
            },
            "ping" => match parse_ping_args(&words[1..]) {
                Ok((target, count)) if crate::addr6::parse_ipv6(&target).is_some() => {
                    let ip = crate::addr6::parse_ipv6(&target)
                        .unwrap_or(std::net::Ipv6Addr::UNSPECIFIED);
                    match self.start_ping(dev, std::net::IpAddr::V6(ip), count, PingStyle::Host) {
                        Ok(()) => return,
                        Err(_) => format!(
                            "{}
",
                            tr(
                                lang,
                                "Este equipo no tiene IPv6. Actívalo en el panel.",
                                "This device has no IPv6. Enable it in the panel."
                            )
                        ),
                    }
                }
                Ok((target, count)) => {
                    if self
                        .devices
                        .get(dev)
                        .is_some_and(|d| d.l3.iter().all(|x| x.addr.is_none()))
                    {
                        format!(
                            "{}\n",
                            tr(
                                lang,
                                "Este equipo no tiene dirección IP. Configúrala en el panel o usa ipconfig /renew si es DHCP.",
                                "This device has no IP address. Set it in the panel or use ipconfig /renew for DHCP."
                            )
                        )
                    } else {
                        self.start_resolve(
                            dev,
                            &target,
                            AfterResolve::Ping {
                                count,
                                style: PingStyle::Host,
                            },
                        );
                        return;
                    }
                }
                Err(()) => format!(
                    "{}: ping <IP|{}> [-n 1-{MAX_PING_COUNT}]\n",
                    tr(lang, "Uso", "Usage"),
                    tr(lang, "nombre", "name")
                ),
            },
            "nslookup" => match words.get(1) {
                Some(name) if words.len() == 2 => {
                    self.start_resolve(dev, name, AfterResolve::Lookup);
                    return;
                }
                _ => format!(
                    "{}: nslookup <{}>\n",
                    tr(lang, "Uso", "Usage"),
                    tr(lang, "nombre", "name")
                ),
            },
            _ => format!(
                "«{}» {}\n",
                words[0],
                tr(
                    lang,
                    "no es un comando reconocido. Escribe help para ver la lista.",
                    "is not a recognized command. Type help for the list."
                )
            ),
        };
        if !msg.is_empty() {
            self.out(dev, msg);
        }
        self.emit_prompt(dev);
    }

    fn ipconfig(&self, dev: &str) -> String {
        let lang = self.lang;
        let Some(d) = self.devices.get(dev) else {
            return String::new();
        };
        let none = tr(lang, "(sin configurar)", "(not set)");
        let mut s = String::new();
        for x in &d.l3 {
            let origin = if x.dhcp { " (DHCP)" } else { "" };
            let _ = writeln!(
                s,
                "\n{} {}{origin}:",
                tr(lang, "Adaptador", "Adapter"),
                x.name
            );
            let (ip, mask) = x.addr.map_or_else(
                || {
                    let why = if x.dhcp {
                        tr(lang, "(esperando a DHCP)", "(waiting for DHCP)")
                    } else {
                        none
                    };
                    (why.to_owned(), none.to_owned())
                },
                |a| (a.ip.to_string(), a.prefix().mask().to_string()),
            );
            let gw = d
                .gateway()
                .map_or_else(|| none.to_owned(), |g| g.to_string());
            let dns = d
                .dns_server()
                .map_or_else(|| none.to_owned(), |g| g.to_string());
            let _ = writeln!(
                s,
                "   {:<22}{ip}",
                tr(lang, "Dirección IPv4", "IPv4 address")
            );
            let _ = writeln!(
                s,
                "   {:<22}{mask}",
                tr(lang, "Máscara de subred", "Subnet mask")
            );
            let _ = writeln!(
                s,
                "   {:<22}{gw}",
                tr(lang, "Puerta de enlace", "Default gateway")
            );
            let _ = writeln!(s, "   {:<22}{dns}", tr(lang, "Servidor DNS", "DNS server"));
            if x.v6_on {
                for a in &x.v6 {
                    let label = if a.origin == crate::addr6::Origin6::LinkLocal {
                        tr(lang, "IPv6 de enlace local", "Link-local IPv6")
                    } else {
                        tr(lang, "Dirección IPv6", "IPv6 address")
                    };
                    let _ = writeln!(s, "   {label:<22}{}/{} ({})", a.ip, a.len, a.origin.name());
                }
                let gw6 = d
                    .gateway6()
                    .map_or_else(|| none.to_owned(), |g| g.to_string());
                let _ = writeln!(
                    s,
                    "   {:<22}{gw6}",
                    tr(lang, "Puerta de enlace IPv6", "IPv6 gateway")
                );
            }
            let _ = writeln!(
                s,
                "   {:<22}{}",
                tr(lang, "Dirección física", "Physical address"),
                x.mac
            );
        }
        s.push_str(&self.ipconfig_wireless(dev));
        s
    }

    /// Estado inalámbrico para `ipconfig` (vacío si el equipo no usa radio).
    fn ipconfig_wireless(&self, dev: &str) -> String {
        let lang = self.lang;
        let mut s = String::new();
        if let Some(w) = self.wireless_view(dev) {
            let state = match (w.state, w.ap.as_deref()) {
                (Some(crate::api::LinkStatus::Up), Some(ap)) => {
                    format!("{} {ap}", tr(lang, "asociado a", "associated with"))
                }
                (Some(crate::api::LinkStatus::Negotiating), _) => {
                    tr(lang, "asociando…", "associating…").to_owned()
                }
                _ => format!(
                    "{} ({})",
                    tr(lang, "sin asociar", "not associated"),
                    wifi_reason(lang, w.reason)
                ),
            };
            let _ = writeln!(
                s,
                "
{}:",
                tr(lang, "Red inalámbrica", "Wireless network")
            );
            let _ = writeln!(s, "   {:<22}{}", "SSID", w.ssid);
            let _ = writeln!(
                s,
                "   {:<22}{}",
                tr(lang, "Seguridad", "Security"),
                w.security
            );
            let _ = writeln!(s, "   {:<22}{state}", tr(lang, "Estado", "State"));
        }
        s
    }

    fn ipconfig_renew(&mut self, dev: &str) -> String {
        let lang = self.lang;
        let ifaces: Vec<usize> = self.devices.get(dev).map_or_default(|d| {
            d.l3.iter()
                .enumerate()
                .filter(|(_, x)| x.dhcp)
                .map(|(i, _)| i)
                .collect()
        });
        if ifaces.is_empty() {
            return format!(
                "{}\n",
                tr(
                    lang,
                    "Ningún adaptador usa DHCP. Actívalo en el panel del dispositivo.",
                    "No adapter uses DHCP. Enable it in the device panel."
                )
            );
        }
        for i in ifaces {
            if let Some(d) = self.devices.get_mut(dev)
                && let Some(x) = d.l3.get_mut(i)
            {
                x.addr = None;
            }
            self.dhcp_start(dev, i, true);
        }
        String::new()
    }

    fn ipconfig_release(&mut self, dev: &str) -> String {
        let lang = self.lang;
        let Some(d) = self.devices.get_mut(dev) else {
            return String::new();
        };
        let mut n = 0;
        for (i, x) in d.l3.iter_mut().enumerate() {
            if x.dhcp && x.addr.is_some() {
                x.addr = None;
                d.dhcp_clients.remove(&i);
                n += 1;
            }
        }
        // Que el cliente no vuelva a pedir solo hasta un /renew o un cambio de enlace.
        for (i, x) in d.l3.iter().enumerate() {
            if x.dhcp {
                d.dhcp_clients.insert(
                    i,
                    crate::device::DhcpClient {
                        state: crate::device::DhcpState::Selecting,
                        xid: 0,
                        attempts: 0,
                        server: std::net::Ipv4Addr::UNSPECIFIED,
                        offered: std::net::Ipv4Addr::UNSPECIFIED,
                        gateway: None,
                        dns: None,
                        notify: false,
                    },
                );
            }
        }
        if n == 0 {
            format!(
                "{}\n",
                tr(
                    lang,
                    "No había ninguna dirección DHCP que liberar.",
                    "There was no DHCP address to release."
                )
            )
        } else {
            format!(
                "{}\n",
                tr(lang, "Dirección DHCP liberada.", "DHCP address released.")
            )
        }
    }

    fn arp_listing(&self, dev: &str) -> String {
        let lang = self.lang;
        let Some(t) = self.tables(dev) else {
            return String::new();
        };
        if t.arp.is_empty() {
            return format!("{}\n", tr(lang, "No hay entradas ARP.", "No ARP entries."));
        }
        let mut s = format!(
            "  {:<18}{:<20}{}\n",
            tr(lang, "Dirección IP", "IP address"),
            tr(lang, "Dirección física", "Physical address"),
            tr(lang, "Edad (s)", "Age (s)"),
        );
        for r in t.arp {
            let _ = writeln!(s, "  {:<18}{:<20}{}", r.ip, r.mac, r.age_s);
        }
        s
    }
}

/// `ping 10.0.0.1`, `ping -n 2 web.lab`, `ping 10.0.0.1 -n 2`.
fn wifi_reason(lang: netsim_schema::Locale, reason: Option<&str>) -> &'static str {
    match reason {
        Some("wifi-auth-failed") => tr(lang, "clave incorrecta", "wrong key"),
        Some("wifi-security-mismatch") => tr(lang, "seguridad distinta", "security mismatch"),
        Some("wifi-no-ap") => tr(
            lang,
            "ningún punto de acceso al alcance",
            "no access point in range",
        ),
        _ => "-",
    }
}

fn parse_ping_args(args: &[&str]) -> Result<(String, u16), ()> {
    let mut target = None;
    let mut count = 4;
    let mut i = 0;
    while i < args.len() {
        if args[i].eq_ignore_ascii_case("-n") {
            count = args
                .get(i + 1)
                .and_then(|n| n.parse::<u16>().ok())
                .filter(|n| (1..=MAX_PING_COUNT).contains(n))
                .ok_or(())?;
            i += 2;
        } else if target.is_none() && !args[i].starts_with('-') {
            target = Some(args[i].to_owned());
            i += 1;
        } else {
            return Err(());
        }
    }
    Ok((target.ok_or(())?, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ping_args() {
        assert_eq!(parse_ping_args(&["10.0.0.1"]), Ok(("10.0.0.1".into(), 4)));
        assert_eq!(
            parse_ping_args(&["-n", "2", "web.lab"]),
            Ok(("web.lab".into(), 2))
        );
        assert_eq!(
            parse_ping_args(&["10.0.0.1", "-N", "7"]),
            Ok(("10.0.0.1".into(), 7))
        );
        assert_eq!(parse_ping_args(&[]), Err(()));
        assert_eq!(parse_ping_args(&["10.0.0.1", "-n", "0"]), Err(()));
        assert_eq!(parse_ping_args(&["10.0.0.1", "-n"]), Err(()));
        assert_eq!(parse_ping_args(&["-x"]), Err(()));
        assert_eq!(parse_ping_args(&["10.0.0.1", "10.0.0.2"]), Err(()));
    }
}
