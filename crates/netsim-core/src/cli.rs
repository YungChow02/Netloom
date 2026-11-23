//! Consola de routers y switches.
//!
//! Los comandos se describen como datos (una tabla de patrones por modo). Con la tabla se
//! resuelven las abreviaturas por prefijo único (`conf t`, `sh ip int br`), la ayuda con
//! `?` y el autocompletado con Tab. Las palabras clave siguen la convención de la industria;
//! los mensajes, la ayuda y el formato de las salidas son propios y están traducidos.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use netsim_schema::{InterfaceConfig, Ipv4Config, Locale, StaticRoute};

use crate::addr::{Prefix, mask_to_len, parse_ipv4};
use crate::api::{Completion, LinkStatus};
use crate::core::{Core, tr};
use crate::device::{DeviceRt, PingStyle, Role, long_iface_name, parse_iface_addr};

/// Modo de la consola.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    User,
    Privileged,
    Config,
    /// Configuración de la interfaz con ese índice de puerto.
    ConfigIf(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum M {
    U,
    P,
    C,
    I,
}

impl M {
    fn of(m: Mode) -> Self {
        match m {
            Mode::User => Self::U,
            Mode::Privileged => Self::P,
            Mode::Config => Self::C,
            Mode::ConfigIf(_) => Self::I,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum T {
    K(&'static str),
    Ip,
    Mask,
    Iface,
    Word,
    /// El resto de la línea (al menos una palabra).
    Rest,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum A {
    Enable,
    Disable,
    Exit,
    End,
    ConfT,
    Hostname,
    Interface,
    IpAddr,
    NoIpAddr,
    Shut,
    NoShut,
    Desc,
    NoDesc,
    RouteNh,
    RouteIf,
    NoRouteNh,
    NoRouteIf,
    Ping,
    ShIntBr,
    ShRoute,
    ShArp,
    ShMac,
    ShRun,
    Do,
}

const ROUTER: u8 = 1;
const SWITCH: u8 = 2;
const BOTH: u8 = ROUTER | SWITCH;

struct Cmd {
    modes: &'static [M],
    roles: u8,
    toks: &'static [T],
    a: A,
}

use T::{Iface, Ip, K, Mask, Rest, Word};

const ALL: &[M] = &[M::U, M::P, M::C, M::I];
const EXEC: &[M] = &[M::U, M::P];
const CFG: &[M] = &[M::C, M::I];

#[rustfmt::skip]
const CMDS: &[Cmd] = &[
    Cmd { modes: &[M::U], roles: BOTH, toks: &[K("enable")], a: A::Enable },
    Cmd { modes: &[M::P], roles: BOTH, toks: &[K("disable")], a: A::Disable },
    Cmd { modes: ALL, roles: BOTH, toks: &[K("exit")], a: A::Exit },
    Cmd { modes: CFG, roles: BOTH, toks: &[K("end")], a: A::End },
    Cmd { modes: &[M::P], roles: BOTH, toks: &[K("configure"), K("terminal")], a: A::ConfT },
    Cmd { modes: &[M::C], roles: BOTH, toks: &[K("hostname"), Word], a: A::Hostname },
    Cmd { modes: CFG, roles: BOTH, toks: &[K("interface"), Iface], a: A::Interface },
    Cmd { modes: &[M::I], roles: ROUTER, toks: &[K("ip"), K("address"), Ip, Mask], a: A::IpAddr },
    Cmd { modes: &[M::I], roles: ROUTER, toks: &[K("no"), K("ip"), K("address")], a: A::NoIpAddr },
    Cmd { modes: &[M::I], roles: BOTH, toks: &[K("shutdown")], a: A::Shut },
    Cmd { modes: &[M::I], roles: BOTH, toks: &[K("no"), K("shutdown")], a: A::NoShut },
    Cmd { modes: &[M::I], roles: BOTH, toks: &[K("description"), Rest], a: A::Desc },
    Cmd { modes: &[M::I], roles: BOTH, toks: &[K("no"), K("description")], a: A::NoDesc },
    Cmd { modes: &[M::C], roles: ROUTER, toks: &[K("ip"), K("route"), Ip, Mask, Ip], a: A::RouteNh },
    Cmd { modes: &[M::C], roles: ROUTER, toks: &[K("ip"), K("route"), Ip, Mask, Iface], a: A::RouteIf },
    Cmd { modes: &[M::C], roles: ROUTER, toks: &[K("no"), K("ip"), K("route"), Ip, Mask, Ip], a: A::NoRouteNh },
    Cmd { modes: &[M::C], roles: ROUTER, toks: &[K("no"), K("ip"), K("route"), Ip, Mask, Iface], a: A::NoRouteIf },
    Cmd { modes: EXEC, roles: ROUTER, toks: &[K("ping"), Ip], a: A::Ping },
    Cmd { modes: EXEC, roles: BOTH, toks: &[K("show"), K("ip"), K("interface"), K("brief")], a: A::ShIntBr },
    Cmd { modes: EXEC, roles: ROUTER, toks: &[K("show"), K("ip"), K("route")], a: A::ShRoute },
    Cmd { modes: EXEC, roles: ROUTER, toks: &[K("show"), K("arp")], a: A::ShArp },
    Cmd { modes: EXEC, roles: SWITCH, toks: &[K("show"), K("mac"), K("address-table")], a: A::ShMac },
    Cmd { modes: &[M::P], roles: BOTH, toks: &[K("show"), K("running-config")], a: A::ShRun },
    Cmd { modes: CFG, roles: BOTH, toks: &[K("do"), Rest], a: A::Do },
];

fn kw_help(lang: Locale, kw: &str) -> &'static str {
    match kw {
        "enable" => tr(
            lang,
            "Entra en el modo privilegiado",
            "Enter privileged mode",
        ),
        "disable" => tr(lang, "Vuelve al modo usuario", "Return to user mode"),
        "exit" => tr(lang, "Sale del modo actual", "Leave the current mode"),
        "end" => tr(
            lang,
            "Vuelve al modo privilegiado",
            "Return to privileged mode",
        ),
        "configure" => tr(
            lang,
            "Entra en el modo de configuración",
            "Enter configuration mode",
        ),
        "terminal" => tr(
            lang,
            "Configura desde esta consola",
            "Configure from this console",
        ),
        "hostname" => tr(lang, "Cambia el nombre del equipo", "Set the device name"),
        "interface" => tr(lang, "Configura una interfaz", "Configure an interface"),
        "ip" => tr(lang, "Opciones de IPv4", "IPv4 options"),
        "address" => tr(
            lang,
            "Dirección IPv4 de la interfaz",
            "Interface IPv4 address",
        ),
        "route" => tr(lang, "Ruta estática", "Static route"),
        "no" => tr(lang, "Anula un comando", "Negate a command"),
        "shutdown" => tr(lang, "Apaga la interfaz", "Shut the interface down"),
        "description" => tr(lang, "Descripción de la interfaz", "Interface description"),
        "ping" => tr(lang, "Envía ecos ICMP", "Send ICMP echoes"),
        "show" => tr(lang, "Muestra información", "Show information"),
        "brief" => tr(
            lang,
            "Resumen de una línea por interfaz",
            "One line per interface",
        ),
        "arp" => tr(lang, "Tabla ARP", "ARP table"),
        "mac" => tr(
            lang,
            "Información de direcciones MAC",
            "MAC address information",
        ),
        "address-table" => tr(lang, "Tabla de direcciones MAC", "MAC address table"),
        "running-config" => tr(lang, "Configuración en uso", "Current configuration"),
        "do" => tr(
            lang,
            "Ejecuta un comando de modo privilegiado",
            "Run a privileged-mode command",
        ),
        _ => "",
    }
}

fn applies(c: &Cmd, mode: Mode, role: Role) -> bool {
    let r = match role {
        Role::Router => ROUTER,
        Role::Switch => SWITCH,
        Role::Host | Role::Inert => 0,
    };
    c.roles & r != 0 && c.modes.contains(&M::of(mode))
}

fn rest_index(c: &Cmd) -> Option<usize> {
    c.toks.iter().position(|t| *t == Rest)
}

fn tok_matches(t: T, w: &str, d: &DeviceRt) -> bool {
    match t {
        K(k) => k.starts_with(&w.to_ascii_lowercase()),
        Ip => parse_ipv4(w).is_some(),
        Mask => parse_ipv4(w).and_then(mask_to_len).is_some(),
        Iface => d.resolve_port(w).is_some(),
        Word | Rest => true,
    }
}

enum Filter {
    Ok(Vec<&'static Cmd>),
    Invalid(usize),
    Ambiguous(usize, Vec<&'static str>),
}

/// Candidatos que aceptan todas las palabras dadas.
fn filter(mode: Mode, d: &DeviceRt, words: &[&str]) -> Filter {
    let mut cands: Vec<&'static Cmd> = CMDS.iter().filter(|c| applies(c, mode, d.role)).collect();
    for (i, w) in words.iter().enumerate() {
        let mut next: Vec<&'static Cmd> = cands
            .iter()
            .copied()
            .filter(|c| {
                rest_index(c).is_some_and(|r| r < i)
                    || c.toks.get(i).is_some_and(|t| tok_matches(*t, w, d))
            })
            .collect();
        let at_kw = |c: &&Cmd| match c.toks.get(i) {
            Some(K(k)) if rest_index(c).is_none_or(|r| r >= i) => Some(*k),
            _ => None,
        };
        let kws: BTreeSet<&'static str> = next.iter().filter_map(at_kw).collect();
        if kws.len() > 1 {
            let lw = w.to_ascii_lowercase();
            if let Some(exact) = kws.iter().find(|k| **k == lw).copied() {
                next.retain(|c| at_kw(c).is_none_or(|k| k == exact));
            } else {
                return Filter::Ambiguous(i, kws.into_iter().collect());
            }
        }
        if next.is_empty() {
            return Filter::Invalid(i);
        }
        cands = next;
    }
    Filter::Ok(cands)
}

fn is_complete(c: &Cmd, n: usize) -> bool {
    match rest_index(c) {
        Some(r) => n > r,
        None => c.toks.len() == n,
    }
}

enum Parse {
    Ok(&'static Cmd, Vec<String>),
    Invalid(usize),
    Ambiguous(usize, Vec<&'static str>),
    Incomplete,
}

fn parse(mode: Mode, d: &DeviceRt, words: &[&str]) -> Parse {
    match filter(mode, d, words) {
        Filter::Invalid(i) => Parse::Invalid(i),
        Filter::Ambiguous(i, k) => Parse::Ambiguous(i, k),
        Filter::Ok(cands) => match cands.into_iter().find(|c| is_complete(c, words.len())) {
            None => Parse::Incomplete,
            Some(c) => {
                let mut args = Vec::new();
                for (i, t) in c.toks.iter().enumerate() {
                    match t {
                        K(_) => {}
                        Rest => {
                            args.push(words[i..].join(" "));
                            break;
                        }
                        _ => args.push(words[i].to_owned()),
                    }
                }
                Parse::Ok(c, args)
            }
        },
    }
}

/// `R1#`, `R1(config)#`…
pub fn prompt(d: &DeviceRt) -> String {
    let suffix = match d.mode {
        Mode::User => ">",
        Mode::Privileged => "#",
        Mode::Config => "(config)#",
        Mode::ConfigIf(_) => "(config-if)#",
    };
    format!("{}{suffix}", d.hostname())
}

fn arg_label(lang: Locale, t: T) -> (&'static str, &'static str) {
    match t {
        Ip => ("A.B.C.D", tr(lang, "Dirección IPv4", "IPv4 address")),
        Mask => ("A.B.C.D", tr(lang, "Máscara de red", "Network mask")),
        Iface => (
            "<iface>",
            tr(lang, "Interfaz, p. ej. g0/0", "Interface, e.g. g0/0"),
        ),
        Word => ("<name>", tr(lang, "Nombre", "Name")),
        Rest => ("<text>", tr(lang, "Texto libre", "Free text")),
        K(_) => ("", ""),
    }
}

fn hostname_ok(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && s.len() <= 63
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn pad(s: &str, w: usize) -> String {
    format!("{s:<w$}")
}

impl Core {
    /// Ayuda contextual para una línea terminada en `?`.
    fn cli_help(&self, d: &DeviceRt, line: &str) -> String {
        let lang = self.lang;
        let partial = !line.is_empty() && !line.ends_with(' ');
        let words: Vec<&str> = line.split_whitespace().collect();
        let (prefix, last) = if partial {
            (&words[..words.len() - 1], words.last().copied())
        } else {
            (&words[..], None)
        };
        let Filter::Ok(cands) = filter(d.mode, d, prefix) else {
            return format!(
                "% {}\n",
                tr(lang, "Entrada no reconocida.", "Unrecognized input.")
            );
        };
        let pos = prefix.len();
        let mut rows: Vec<(String, String)> = Vec::new();
        let mut seen = BTreeSet::new();
        for c in &cands {
            if rest_index(c).is_some_and(|r| r < pos) {
                continue;
            }
            match c.toks.get(pos) {
                Some(K(k)) => {
                    if last.is_none_or(|p| k.starts_with(&p.to_ascii_lowercase()))
                        && seen.insert(*k)
                    {
                        rows.push(((*k).to_owned(), kw_help(lang, k).to_owned()));
                    }
                }
                Some(t) if last.is_none() => {
                    let (l, h) = arg_label(lang, *t);
                    if seen.insert(l) {
                        rows.push((l.to_owned(), h.to_owned()));
                    }
                }
                _ => {}
            }
        }
        if last.is_none() && cands.iter().any(|c| is_complete(c, pos)) {
            rows.push((
                "<cr>".to_owned(),
                tr(lang, "Ejecuta el comando", "Run the command").to_owned(),
            ));
        }
        if rows.is_empty() {
            return format!("% {}\n", tr(lang, "No hay opciones.", "No options."));
        }
        let w = rows.iter().map(|r| r.0.len()).max().unwrap_or(0) + 3;
        let mut s = String::new();
        for (k, h) in rows {
            let _ = writeln!(s, "  {}{h}", pad(&k, w));
        }
        s
    }

    pub(crate) fn cli_complete(&self, dev: &str, line: &str) -> Completion {
        let none = Completion {
            line: line.to_owned(),
            options: Vec::new(),
        };
        let Some(d) = self.devices.get(dev) else {
            return none;
        };
        if line.is_empty() || line.ends_with(' ') {
            return none;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some(last) = words.last().copied() else {
            return none;
        };
        let prefix = &words[..words.len() - 1];
        let Filter::Ok(cands) = filter(d.mode, d, prefix) else {
            return none;
        };
        let pos = prefix.len();
        let lw = last.to_ascii_lowercase();
        let mut opts: BTreeSet<String> = BTreeSet::new();
        for c in &cands {
            match c.toks.get(pos) {
                Some(K(k)) if k.starts_with(&lw) => {
                    opts.insert((*k).to_owned());
                }
                Some(Iface) => {
                    for p in &d.ports {
                        if p.name.to_ascii_lowercase().starts_with(&lw) {
                            opts.insert(p.name.clone());
                        }
                    }
                }
                _ => {}
            }
        }
        complete_with(line, last, opts.into_iter().collect())
    }

    pub(crate) fn cli_input(&mut self, dev: &str, line: &str) {
        let lang = self.lang;
        let Some(d) = self.devices.get(dev) else {
            return;
        };
        if d.ping.is_some() {
            return;
        }
        let trimmed = line.trim_start();
        if let Some(before) = trimmed.strip_suffix('?') {
            let text = self.cli_help(d, before);
            self.out(dev, text);
            self.emit_prompt(dev);
            return;
        }
        let words: Vec<&str> = trimmed.split_whitespace().collect();
        if words.is_empty() {
            self.emit_prompt(dev);
            return;
        }
        match parse(d.mode, d, &words) {
            Parse::Invalid(i) => {
                let msg = format!(
                    "% {} «{}». {}\n",
                    tr(lang, "Entrada no válida en", "Invalid input at"),
                    words[i],
                    tr(
                        lang,
                        "Escribe ? para ver las opciones.",
                        "Type ? to see the options."
                    ),
                );
                self.out(dev, msg);
            }
            Parse::Ambiguous(i, kws) => {
                let msg = format!(
                    "% {} «{}»: {}\n",
                    tr(lang, "Comando ambiguo", "Ambiguous command"),
                    words[i],
                    kws.join(", "),
                );
                self.out(dev, msg);
            }
            Parse::Incomplete => {
                let msg = format!(
                    "% {}\n",
                    tr(
                        lang,
                        "Comando incompleto. Escribe ? para ver cómo continuar.",
                        "Incomplete command. Type ? to see how to continue."
                    ),
                );
                self.out(dev, msg);
            }
            Parse::Ok(cmd, args) => self.exec(dev, cmd.a, &args),
        }
        self.emit_prompt(dev);
    }

    #[allow(clippy::too_many_lines)]
    fn exec(&mut self, dev: &str, a: A, args: &[String]) {
        let lang = self.lang;
        let Some(d) = self.devices.get(dev) else {
            return;
        };
        let mode = d.mode;
        let mut cfg = d.config().clone();
        let mut new_mode = mode;
        let mut changed = false;
        let mut msg = String::new();
        let arg = |i: usize| args.get(i).map_or("", String::as_str);
        let cur_port = match mode {
            Mode::ConfigIf(p) => Some(p),
            _ => None,
        };

        match a {
            A::Enable | A::End => new_mode = Mode::Privileged,
            A::Disable => new_mode = Mode::User,
            A::Exit => {
                new_mode = match mode {
                    Mode::User | Mode::Privileged => Mode::User,
                    Mode::Config => Mode::Privileged,
                    Mode::ConfigIf(_) => Mode::Config,
                };
            }
            A::ConfT => {
                new_mode = Mode::Config;
                msg = format!(
                    "{}\n",
                    tr(
                        lang,
                        "Modo de configuración: un comando por línea; termina con «end».",
                        "Configuration mode: one command per line; finish with “end”."
                    )
                );
            }
            A::Hostname => {
                if hostname_ok(arg(0)) {
                    arg(0).clone_into(&mut cfg.hostname);
                    changed = true;
                } else {
                    msg = format!(
                        "% {}\n",
                        tr(
                            lang,
                            "Nombre no válido: empieza por letra y usa letras, números o guiones (máx. 63).",
                            "Invalid name: start with a letter and use letters, digits or hyphens (max 63)."
                        )
                    );
                }
            }
            A::Interface => {
                if let Some(p) = d.resolve_port(arg(0)) {
                    new_mode = Mode::ConfigIf(p);
                }
            }
            A::IpAddr | A::NoIpAddr | A::Shut | A::NoShut | A::Desc | A::NoDesc => {
                let Some(p) = cur_port else { return };
                let port = &d.ports[p];
                let entry =
                    cfg.interfaces
                        .entry(port.id.clone())
                        .or_insert_with(|| InterfaceConfig {
                            shutdown: port.shutdown,
                            ..InterfaceConfig::default()
                        });
                match a {
                    A::IpAddr => match parse_iface_addr(arg(0), arg(1)) {
                        Ok(addr) => {
                            let clash = d.ports.iter().enumerate().find(|(i, o)| {
                                *i != p
                                    && o.addr.is_some_and(|x| {
                                        x.prefix().contains(addr.ip) || addr.prefix().contains(x.ip)
                                    })
                            });
                            if let Some((_, o)) = clash {
                                msg = format!(
                                    "% {} {} {}\n",
                                    addr.prefix(),
                                    tr(lang, "se solapa con", "overlaps with"),
                                    o.name
                                );
                            } else {
                                entry.ipv4 = Some(Ipv4Config::Static {
                                    address: addr.ip.to_string(),
                                    prefix_length: addr.len,
                                });
                                changed = true;
                            }
                        }
                        Err(code) => {
                            msg = format!(
                                "% {}\n",
                                match code {
                                    "not-host" => tr(
                                        lang,
                                        "La dirección es de red o de difusión para esa máscara.",
                                        "That is a network or broadcast address for the mask."
                                    ),
                                    "bad-mask" => tr(lang, "Máscara no válida.", "Invalid mask."),
                                    _ => tr(lang, "Dirección no válida.", "Invalid address."),
                                }
                            );
                        }
                    },
                    A::NoIpAddr => {
                        entry.ipv4 = None;
                        changed = true;
                    }
                    A::Shut | A::NoShut => {
                        entry.shutdown = a == A::Shut;
                        changed = true;
                        msg = format!(
                            "{} {}: {}\n",
                            tr(lang, "Interfaz", "Interface"),
                            long_iface_name(&port.name),
                            if a == A::Shut {
                                tr(lang, "apagada administrativamente", "administratively down")
                            } else {
                                tr(lang, "activada", "enabled")
                            }
                        );
                    }
                    A::Desc => {
                        entry.description = Some(arg(0).to_owned());
                        changed = true;
                    }
                    _ => {
                        entry.description = None;
                        changed = true;
                    }
                }
            }
            A::RouteNh | A::RouteIf | A::NoRouteNh | A::NoRouteIf => {
                let (Some(net), Some(len)) =
                    (parse_ipv4(arg(0)), parse_ipv4(arg(1)).and_then(mask_to_len))
                else {
                    return;
                };
                let prefix = Prefix::new(net, len);
                if prefix.network == net {
                    let via_if = matches!(a, A::RouteIf | A::NoRouteIf);
                    let route = StaticRoute {
                        prefix: prefix.to_string(),
                        next_hop: (!via_if).then(|| arg(2).to_owned()),
                        exit_port: if via_if {
                            d.resolve_port(arg(2)).map(|p| d.ports[p].id.clone())
                        } else {
                            None
                        },
                        distance: None,
                    };
                    let same = |r: &StaticRoute| {
                        r.prefix == route.prefix
                            && r.next_hop == route.next_hop
                            && r.exit_port == route.exit_port
                    };
                    if matches!(a, A::RouteNh | A::RouteIf) {
                        if !cfg.static_routes.iter().any(same) {
                            cfg.static_routes.push(route);
                            changed = true;
                        }
                    } else {
                        let before = cfg.static_routes.len();
                        cfg.static_routes.retain(|r| !same(r));
                        changed = cfg.static_routes.len() != before;
                        if !changed {
                            msg = format!(
                                "% {}\n",
                                tr(lang, "Esa ruta no existe.", "No such route.")
                            );
                        }
                    }
                } else {
                    msg = format!(
                        "% {} {} {}\n",
                        arg(0),
                        tr(
                            lang,
                            "no es una dirección de red para la máscara",
                            "is not a network address for mask"
                        ),
                        arg(1)
                    );
                }
            }
            A::Ping => {
                if let Some(ip) = parse_ipv4(arg(0))
                    && self.start_ping(dev, ip, 5, PingStyle::Router) == Err("no-ip")
                {
                    msg = format!(
                        "% {}\n",
                        tr(
                            lang,
                            "Ninguna interfaz tiene dirección IP.",
                            "No interface has an IP address."
                        )
                    );
                }
            }
            A::ShIntBr => msg = self.show_ip_int_brief(dev),
            A::ShRoute => msg = self.show_ip_route(dev),
            A::ShArp => msg = self.show_arp(dev),
            A::ShMac => msg = self.show_mac(dev),
            A::ShRun => msg = self.show_run(dev),
            A::Do => {
                let words: Vec<&str> = arg(0).split_whitespace().collect();
                let Some(d) = self.devices.get(dev) else {
                    return;
                };
                match parse(Mode::Privileged, d, &words) {
                    Parse::Ok(c, sub)
                        if matches!(
                            c.a,
                            A::ShIntBr | A::ShRoute | A::ShArp | A::ShMac | A::ShRun | A::Ping
                        ) =>
                    {
                        self.exec(dev, c.a, &sub);
                    }
                    _ => {
                        msg = format!(
                            "% {}\n",
                            tr(
                                lang,
                                "«do» solo admite comandos show y ping.",
                                "“do” only accepts show and ping commands."
                            )
                        );
                    }
                }
            }
        }

        if !msg.is_empty() {
            self.out(dev, msg);
        }
        if changed {
            self.apply_config(dev, cfg);
        }
        if let Some(d) = self.devices.get_mut(dev) {
            d.mode = new_mode;
        }
    }

    fn show_ip_int_brief(&self, dev: &str) -> String {
        let lang = self.lang;
        let Some(d) = self.devices.get(dev) else {
            return String::new();
        };
        let mut s = format!(
            "{}{}{}{}\n",
            pad(tr(lang, "Interfaz", "Interface"), 22),
            pad(tr(lang, "Dirección IP", "IP address"), 18),
            pad(tr(lang, "Admin", "Admin"), 10),
            tr(lang, "Enlace", "Link"),
        );
        for (i, p) in d.ports.iter().enumerate() {
            let ip = p.addr.map_or_else(
                || tr(lang, "sin asignar", "unassigned").to_owned(),
                |a| a.ip.to_string(),
            );
            let admin = if p.shutdown {
                tr(lang, "apagada", "down")
            } else {
                tr(lang, "activa", "up")
            };
            let link = self
                .links
                .values()
                .find(|l| (l.a.0 == dev && l.a.1 == i) || (l.b.0 == dev && l.b.1 == i));
            let state = match link.map(|l| l.state) {
                Some(LinkStatus::Up) => tr(lang, "activo", "up"),
                Some(LinkStatus::Negotiating) => tr(lang, "negociando", "negotiating"),
                _ => tr(lang, "inactivo", "down"),
            };
            let _ = writeln!(
                s,
                "{}{}{}{state}",
                pad(&long_iface_name(&p.name), 22),
                pad(&ip, 18),
                pad(admin, 10)
            );
        }
        s
    }

    fn show_ip_route(&self, dev: &str) -> String {
        let lang = self.lang;
        let rows = self.route_rows(dev);
        let mut s = format!(
            "{}\n\n",
            tr(
                lang,
                "Códigos: C - conectada, S - estática",
                "Codes: C - connected, S - static"
            )
        );
        if rows.is_empty() {
            s.push_str(tr(
                lang,
                "La tabla de rutas está vacía.\n",
                "The routing table is empty.\n",
            ));
            return s;
        }
        for r in rows {
            let via = match (r.next_hop, r.port) {
                (None, Some(p)) if r.code == "C" => {
                    format!(
                        "{}, {p}",
                        tr(lang, "conectada directamente", "directly connected")
                    )
                }
                (Some(nh), _) => format!("{} {nh}", tr(lang, "vía", "via")),
                (None, Some(p)) => format!("{} {p}", tr(lang, "salida", "exit")),
                (None, None) => String::new(),
            };
            let _ = writeln!(s, "{}  {} {via}", r.code, pad(&r.prefix, 18));
        }
        s
    }

    fn show_arp(&self, dev: &str) -> String {
        let lang = self.lang;
        let Some(d) = self.devices.get(dev) else {
            return String::new();
        };
        let Some(t) = self.tables(dev) else {
            return String::new();
        };
        let mut s = format!(
            "{}{}{}{}\n",
            pad(tr(lang, "Dirección IP", "IP address"), 18),
            pad(tr(lang, "Dirección MAC", "MAC address"), 20),
            pad(tr(lang, "Edad (min)", "Age (min)"), 12),
            tr(lang, "Interfaz", "Interface"),
        );
        for p in &d.ports {
            if let Some(a) = p.addr {
                let _ = writeln!(
                    s,
                    "{}{}{}{}",
                    pad(&a.ip.to_string(), 18),
                    pad(&p.mac.to_string(), 20),
                    pad("-", 12),
                    p.name
                );
            }
        }
        for r in t.arp {
            let _ = writeln!(
                s,
                "{}{}{}{}",
                pad(&r.ip, 18),
                pad(&r.mac, 20),
                pad(&(r.age_s / 60).to_string(), 12),
                r.port
            );
        }
        s
    }

    fn show_mac(&self, dev: &str) -> String {
        let lang = self.lang;
        let Some(t) = self.tables(dev) else {
            return String::new();
        };
        let mut s = format!(
            "{}{}{}\n",
            pad(tr(lang, "Dirección MAC", "MAC address"), 20),
            pad(tr(lang, "Puerto", "Port"), 10),
            tr(lang, "Edad (s)", "Age (s)"),
        );
        if t.mac_table.is_empty() {
            s.push_str(tr(lang, "(sin entradas)\n", "(no entries)\n"));
        }
        for r in t.mac_table {
            let _ = writeln!(s, "{}{}{}", pad(&r.mac, 20), pad(&r.port, 10), r.age_s);
        }
        s
    }

    fn show_run(&self, dev: &str) -> String {
        let Some(d) = self.devices.get(dev) else {
            return String::new();
        };
        let cfg = d.config();
        let mut s = String::from("!\n");
        let _ = writeln!(s, "hostname {}\n!", cfg.hostname);
        for p in &d.ports {
            let _ = writeln!(s, "interface {}", p.name);
            if let Some(desc) = cfg
                .interfaces
                .get(&p.id)
                .and_then(|c| c.description.as_ref())
            {
                let _ = writeln!(s, " description {desc}");
            }
            if let Some(a) = p.addr {
                let _ = writeln!(s, " ip address {} {}", a.ip, a.prefix().mask());
            }
            s.push_str(if p.shutdown {
                " shutdown\n"
            } else {
                " no shutdown\n"
            });
            s.push_str("!\n");
        }
        for r in &cfg.static_routes {
            if let Some(pf) = Prefix::parse_cidr(&r.prefix) {
                let via = r
                    .next_hop
                    .clone()
                    .or_else(|| r.exit_port.clone())
                    .unwrap_or_default();
                let _ = writeln!(s, "ip route {} {} {via}", pf.network, pf.mask());
            }
        }
        if !cfg.static_routes.is_empty() {
            s.push_str("!\n");
        }
        s.push_str("end\n");
        s
    }
}

/// Completa la última palabra con las opciones dadas.
pub(crate) fn complete_with(line: &str, last: &str, opts: Vec<String>) -> Completion {
    let base = &line[..line.len() - last.len()];
    match opts.len() {
        0 => Completion {
            line: line.to_owned(),
            options: Vec::new(),
        },
        1 => Completion {
            line: format!("{base}{} ", opts[0]),
            options: Vec::new(),
        },
        _ => {
            let first = &opts[0];
            let common = first
                .char_indices()
                .map(|(i, c)| i + c.len_utf8())
                .take_while(|&end| opts.iter().all(|o| o.get(..end) == first.get(..end)))
                .last()
                .unwrap_or(0);
            let ext = if common > last.len() {
                &first[..common]
            } else {
                last
            };
            Completion {
                line: format!("{base}{ext}"),
                options: opts,
            }
        }
    }
}
