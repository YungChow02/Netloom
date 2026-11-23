//! Símbolo del sistema de los equipos finales (PC, portátil, servidor).

use std::fmt::Write as _;

use crate::addr::parse_ipv4;
use crate::api::Completion;
use crate::cli::complete_with;
use crate::core::{Core, tr};
use crate::device::PingStyle;

const COMMANDS: &[&str] = &["arp", "help", "ipconfig", "ping"];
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

    pub(crate) fn pc_input(&mut self, dev: &str, line: &str) {
        let lang = self.lang;
        let Some(d) = self.devices.get(dev) else {
            return;
        };
        if d.ping.is_some() {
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
                        "ping <IP> [-n N]",
                        "Comprueba la conectividad con eco ICMP",
                        "Test connectivity with ICMP echo",
                    ),
                    ("arp -a", "Muestra la caché ARP", "Show the ARP cache"),
                    ("arp -d", "Vacía la caché ARP", "Clear the ARP cache"),
                    ("cls", "Limpia la pantalla", "Clear the screen"),
                ] {
                    let _ = writeln!(s, "  {c:<20}{}", tr(lang, es, en));
                }
                s
            }
            "ipconfig" => self.ipconfig(dev),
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
                Ok((ip, count)) => match self.start_ping(dev, ip, count, PingStyle::Host) {
                    Err("no-ip") => format!(
                        "{}\n",
                        tr(
                            lang,
                            "Este equipo no tiene dirección IP. Configúrala en el panel del dispositivo.",
                            "This device has no IP address. Set it in the device panel."
                        )
                    ),
                    Ok(()) | Err(_) => String::new(),
                },
                Err(()) => format!(
                    "{}: ping <IP> [-n 1-{MAX_PING_COUNT}]\n",
                    tr(lang, "Uso", "Usage")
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
        let mut s = String::new();
        for p in &d.ports {
            let _ = writeln!(s, "\n{} {}:", tr(lang, "Adaptador", "Adapter"), p.name);
            let none = tr(lang, "(sin configurar)", "(not set)");
            let (ip, mask) = p.addr.map_or_else(
                || (none.to_owned(), none.to_owned()),
                |a| (a.ip.to_string(), a.prefix().mask().to_string()),
            );
            let gw = d.gateway.map_or_else(|| none.to_owned(), |g| g.to_string());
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
            let _ = writeln!(
                s,
                "   {:<22}{}",
                tr(lang, "Dirección física", "Physical address"),
                p.mac
            );
        }
        s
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

/// `ping 10.0.0.1`, `ping -n 2 10.0.0.1`, `ping 10.0.0.1 -n 2`.
fn parse_ping_args(args: &[&str]) -> Result<(std::net::Ipv4Addr, u16), ()> {
    let mut ip = None;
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
        } else if ip.is_none() {
            ip = Some(parse_ipv4(args[i]).ok_or(())?);
            i += 1;
        } else {
            return Err(());
        }
    }
    Ok((ip.ok_or(())?, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ping_args() {
        let ip = |s: &str| s.parse::<std::net::Ipv4Addr>().expect("ip");
        assert_eq!(parse_ping_args(&["10.0.0.1"]), Ok((ip("10.0.0.1"), 4)));
        assert_eq!(
            parse_ping_args(&["-n", "2", "10.0.0.1"]),
            Ok((ip("10.0.0.1"), 2))
        );
        assert_eq!(
            parse_ping_args(&["10.0.0.1", "-N", "7"]),
            Ok((ip("10.0.0.1"), 7))
        );
        assert_eq!(parse_ping_args(&[]), Err(()));
        assert_eq!(parse_ping_args(&["10.0.0.1", "-n", "0"]), Err(()));
        assert_eq!(parse_ping_args(&["10.0.0.1", "-n"]), Err(()));
        assert_eq!(parse_ping_args(&["host"]), Err(()));
        assert_eq!(parse_ping_args(&["10.0.0.1", "10.0.0.2"]), Err(()));
    }
}
