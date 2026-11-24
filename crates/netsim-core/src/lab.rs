//! Comprobación de los objetivos de una actividad (Fase 4).
//!
//! Las comprobaciones que necesitan tráfico (ping, web) se hacen sobre una copia del
//! simulador: la red del alumno no ve ni un paquete de más y el resultado es determinista.

use std::net::IpAddr;

use netsim_schema::{LabCheck, LabDefinition};
use serde::Serialize;

use crate::addr::{Prefix, parse_ipv4};
use crate::addr6::{Prefix6, parse_ipv6};
use crate::api::Out;
use crate::core::Core;
use crate::device::PingStyle;
use crate::lacp::Member;
use crate::time::SimTime;

/// Tiempo simulado máximo de cada sonda.
const PROBE_LIMIT: SimTime = SimTime::from_secs(20);
/// Ecos que envía la sonda de ping: el primero puede perderse mientras se resuelve ARP.
const PROBE_ECHOES: u16 = 3;

/// Motivo de un resultado, con argumentos para la traducción (`lab.detail.<code>`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Detail {
    pub code: &'static str,
    pub args: Vec<String>,
}

fn detail(code: &'static str, args: &[&str]) -> Detail {
    Detail {
        code,
        args: args.iter().map(|s| (*s).to_owned()).collect(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectiveResult {
    pub id: String,
    pub passed: bool,
    pub points: u32,
    /// Por qué no se cumple (o un dato útil si se cumple).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Detail>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabReport {
    pub results: Vec<ObjectiveResult>,
    /// Puntos obtenidos y puntos posibles.
    pub score: u32,
    pub total: u32,
}

type Outcome = Result<Option<Detail>, Detail>;

impl Core {
    /// Evalúa todos los objetivos sobre el estado actual.
    pub(crate) fn check_lab(&self, lab: &LabDefinition) -> LabReport {
        let results: Vec<ObjectiveResult> = lab
            .objectives
            .iter()
            .map(|o| {
                let (passed, detail) = match self.check(&o.check) {
                    Ok(d) => (true, d),
                    Err(d) => (false, Some(d)),
                };
                ObjectiveResult {
                    id: o.id.clone(),
                    passed,
                    points: o.points,
                    detail,
                }
            })
            .collect();
        LabReport {
            score: results.iter().filter(|r| r.passed).map(|r| r.points).sum(),
            total: results.iter().map(|r| r.points).sum(),
            results,
        }
    }

    /// Id del dispositivo con ese nombre visible (sin distinguir mayúsculas).
    fn by_name(&self, name: &str) -> Result<String, Detail> {
        self.devices
            .iter()
            .find(|(_, d)| d.schema.name.eq_ignore_ascii_case(name.trim()))
            .map(|(id, _)| id.clone())
            .ok_or_else(|| detail("no-device", &[name]))
    }

    fn check(&self, c: &LabCheck) -> Outcome {
        match c {
            LabCheck::DeviceCount { kind, min } => {
                let n = self
                    .devices
                    .values()
                    .filter(|d| d.schema.kind == *kind)
                    .count();
                let n32 = u32::try_from(n).unwrap_or(u32::MAX);
                if n32 >= *min {
                    Ok(None)
                } else {
                    Err(detail("count", &[&n.to_string(), &min.to_string()]))
                }
            }
            LabCheck::Linked { a, b } => {
                let (ia, ib) = (self.by_name(a)?, self.by_name(b)?);
                let ok = self
                    .links
                    .values()
                    .any(|l| (l.a.0 == ia && l.b.0 == ib) || (l.a.0 == ib && l.b.0 == ia));
                if ok {
                    Ok(None)
                } else {
                    Err(detail("no-link", &[a, b]))
                }
            }
            LabCheck::InterfaceIp {
                device,
                port,
                address,
            } => self.check_ip(device, port, address),
            LabCheck::Ping { from, to } => {
                let reply = self.probe_ping(from, to)?;
                if reply {
                    Ok(None)
                } else {
                    Err(detail("no-reply", &[from, to]))
                }
            }
            LabCheck::Blocked { from, to } => {
                let reply = self.probe_ping(from, to)?;
                if reply {
                    Err(detail("replied", &[from, to]))
                } else {
                    Ok(None)
                }
            }
            LabCheck::Web {
                from,
                url,
                contains,
            } => self.probe_web(from, url, contains.as_deref()),
            LabCheck::WebBlocked { from, url } => match self.probe_web(from, url, None) {
                Ok(_) => Err(detail("web-opened", &[from, url])),
                Err(d) if d.code == "no-device" => Err(d),
                Err(_) => Ok(None),
            },
            LabCheck::Route {
                device,
                prefix,
                code,
            } => self.check_route(device, prefix, code.as_deref()),
            LabCheck::OspfNeighbors { device, min } => {
                let id = self.by_name(device)?;
                let full = self.tables(&id).and_then(|t| t.ospf).map_or(0, |o| {
                    o.neighbors.iter().filter(|n| n.state == "full").count()
                });
                if u32::try_from(full).unwrap_or(u32::MAX) >= *min {
                    Ok(None)
                } else {
                    Err(detail(
                        "neighbors",
                        &[device, &full.to_string(), &min.to_string()],
                    ))
                }
            }
            LabCheck::StpRoot { device } => {
                let id = self.by_name(device)?;
                match self.tables(&id).and_then(|t| t.stp) {
                    Some(s) if s.is_root => Ok(None),
                    Some(s) => Err(detail("not-root", &[device, &s.root])),
                    None => Err(detail("no-stp", &[device])),
                }
            }
            LabCheck::InterfaceIpv6 {
                device,
                port,
                prefix,
            } => self.check_ip6(device, port, prefix),
            LabCheck::WirelessAssociated { device, ap } => {
                self.check_wireless(device, ap.as_deref())
            }
            LabCheck::EtherChannel { device, group, min } => {
                self.check_channel(device, *group, *min)
            }
        }
    }

    fn check_channel(&self, device: &str, group: u16, min: u32) -> Outcome {
        let id = self.by_name(device)?;
        let n = self
            .channel_rows(&id)
            .iter()
            .find(|c| c.group == group)
            .map_or(0, |c| {
                c.ports
                    .iter()
                    .filter(|p| p.flag == Member::Bundled.flag())
                    .count()
            });
        if u32::try_from(n).unwrap_or(u32::MAX) >= min {
            Ok(None)
        } else {
            Err(detail(
                "bundled",
                &[device, &group.to_string(), &n.to_string(), &min.to_string()],
            ))
        }
    }

    fn check_ip6(&self, device: &str, port: &str, prefix: &str) -> Outcome {
        let id = self.by_name(device)?;
        let d = &self.devices[&id];
        let want = Prefix6::parse_cidr(prefix).ok_or_else(|| detail("bad-objective", &[prefix]))?;
        let Some(l3) =
            d.l3.iter()
                .find(|x| x.name.eq_ignore_ascii_case(port.trim()))
        else {
            return Err(detail("no-port", &[device, port]));
        };
        if let Some(a) = l3.globals6().find(|a| want.contains(a.ip)) {
            return Ok(Some(detail("ipv6", &[&format!("{}/{}", a.ip, a.len)])));
        }
        Err(detail("no-ipv6", &[device, port, &want.to_string()]))
    }

    fn check_wireless(&self, device: &str, ap: Option<&str>) -> Outcome {
        let id = self.by_name(device)?;
        let info = self.wifi_infos().into_iter().find(|w| w.station == id);
        let name = |dev: &str| {
            self.devices
                .get(dev)
                .map_or_else(|| dev.to_owned(), |d| d.hostname().to_owned())
        };
        match info {
            Some(w) if w.state == crate::api::LinkStatus::Up => {
                let got = name(&w.ap);
                match ap {
                    Some(want) if !got.eq_ignore_ascii_case(want.trim()) => {
                        Err(detail("wrong-ap", &[device, &got]))
                    }
                    _ => Ok(Some(detail("associated", &[&got]))),
                }
            }
            Some(w) => Err(detail("not-associated", &[device, w.reason.unwrap_or("-")])),
            None => Err(detail("not-associated", &[device, "no-ap"])),
        }
    }

    fn check_route(&self, device: &str, prefix: &str, code: Option<&str>) -> Outcome {
        let id = self.by_name(device)?;
        let want = Prefix::parse_cidr(prefix).map_or_else(|| prefix.to_owned(), |p| p.to_string());
        let t = self
            .tables(&id)
            .ok_or_else(|| detail("no-device", &[device]))?;
        let hit = t
            .routes
            .iter()
            .find(|r| r.prefix == want && code.is_none_or(|c| c.eq_ignore_ascii_case(r.code)));
        match hit {
            Some(r) => Ok(Some(detail("route", &[r.code, &r.prefix]))),
            None => Err(detail("no-route", &[device, &want])),
        }
    }

    fn check_ip(&self, device: &str, port: &str, address: &str) -> Outcome {
        let id = self.by_name(device)?;
        let d = &self.devices[&id];
        let Some(l3) =
            d.l3.iter()
                .find(|x| x.name.eq_ignore_ascii_case(port.trim()))
        else {
            return Err(detail("no-port", &[device, port]));
        };
        let (ip, len) = address
            .split_once('/')
            .and_then(|(ip, len)| Some((parse_ipv4(ip)?, len.parse::<u8>().ok()?)))
            .ok_or_else(|| detail("bad-objective", &[address]))?;
        match l3.addr {
            Some(a) if a.ip == ip && a.len == len => Ok(None),
            Some(a) => Err(detail(
                "wrong-ip",
                &[device, port, &format!("{}/{}", a.ip, a.len)],
            )),
            None => Err(detail("no-ip", &[device, port])),
        }
    }

    /// Dirección a la que apuntar: una IP o la primera dirección del dispositivo con ese
    /// nombre.
    fn target(&self, to: &str) -> Result<IpAddr, Detail> {
        if let Some(ip) = parse_ipv4(to.trim()) {
            return Ok(IpAddr::V4(ip));
        }
        if let Some(ip) = parse_ipv6(to.trim()) {
            return Ok(IpAddr::V6(ip));
        }
        let id = self.by_name(to)?;
        self.devices[&id]
            .l3
            .iter()
            .find_map(|x| x.addr.map(|a| IpAddr::V4(a.ip)))
            .ok_or_else(|| detail("no-ip", &[to, "-"]))
    }

    /// Copia del simulador lista para una sonda: sin trabajos de consola en curso en `dev`
    /// y con la bandeja de salida vacía.
    fn probe_core(&self, dev: &str) -> Self {
        let mut c = self.clone();
        c.outbox.clear();
        c.mute = false;
        if let Some(d) = c.devices.get_mut(dev) {
            d.ping = None;
        }
        c
    }

    /// Avanza la copia hasta que `done` se cumpla o se agote el tiempo.
    fn run_probe(&mut self, mut done: impl FnMut(&Self) -> bool) {
        let until = self.now() + PROBE_LIMIT;
        while !done(self) && self.sched.peek_time().is_some_and(|t| t <= until) {
            self.step();
        }
    }

    fn probe_ping(&self, from: &str, to: &str) -> Result<bool, Detail> {
        let id = self.by_name(from)?;
        let target = self.target(to)?;
        let mut c = self.probe_core(&id);
        let style = if matches!(c.devices[&id].role, crate::device::Role::Host) {
            PingStyle::Host
        } else {
            PingStyle::Router
        };
        if let Err(e) = c.start_ping(&id, target, PROBE_ECHOES, style) {
            return Err(detail(
                if e == "no-ip" { "no-ip" } else { "cannot-ping" },
                &[from, "-"],
            ));
        }
        let mut replied = false;
        c.run_probe(
            |core| match core.devices.get(&id).and_then(|d| d.ping.as_ref()) {
                Some(j) if j.received > 0 => {
                    replied = true;
                    true
                }
                Some(_) => false,
                None => true,
            },
        );
        Ok(replied)
    }

    fn probe_web(&self, from: &str, url: &str, contains: Option<&str>) -> Outcome {
        let id = self.by_name(from)?;
        let mut c = self.probe_core(&id);
        if let Some(d) = c.devices.get_mut(&id) {
            d.tcp.clear();
        }
        c.browse(&id, url);
        let found = |core: &Self| {
            core.outbox.iter().find_map(|o| match o {
                Out::Browser {
                    device,
                    status,
                    body,
                    error,
                    ..
                } if *device == id => Some((*status, body.clone(), *error)),
                _ => None,
            })
        };
        c.run_probe(|core| found(core).is_some());
        match found(&c) {
            Some((Some(200), body, _)) => match contains {
                Some(t) if !body.unwrap_or_default().contains(t) => {
                    Err(detail("text-missing", &[t]))
                }
                _ => Ok(None),
            },
            Some((Some(code), _, _)) => Err(detail("http-status", &[&code.to_string()])),
            Some((None, _, Some(err))) => Err(detail("http-error", &[err])),
            _ => Err(detail("http-error", &["timeout"])),
        }
    }
}
