//! EtherChannel con LACP (802.3ad) en los switches.
//!
//! Modelo:
//! - Los puertos con el mismo `channel-group` forman un Port-channel. Su puerto lógico es el
//!   miembro de menor índice: el árbol de expansión, la tabla MAC y el reenvío lo usan como
//!   un solo puerto, y cada trama sale por un miembro agregado elegido con un hash de las MAC.
//! - `mode on` agrega sin protocolo. `active` envía LACPDU; `passive` solo responde. Hace
//!   falta al menos un extremo activo.
//! - Un miembro se agrega (P) cuando oye al vecino y la LACPDU del vecino ya lo nombra a él.
//!   Si no, queda independiente (I) y funciona como un puerto normal. Si su vecino es otro
//!   switch que el del resto del grupo, o su modo de switchport difiere, queda suspendido (s).
//! - LACPDU cada 30 s (ritmo lento); un vecino que calla 90 s se da por perdido.

use netsim_schema::ChannelMode;

use crate::addr::MacAddr;
use crate::api::{ChannelPortRow, ChannelRow, Direction};
use crate::core::{Core, Ev};
use crate::packet::{Frame, L3};
use crate::packet5::{LacpInfo, Lacpdu, MAC_LACP};
use crate::{Priority, SimTime};

pub const LACP_PERIOD: SimTime = SimTime::from_secs(30);
pub const LACP_TIMEOUT: SimTime = SimTime::from_secs(90);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Member {
    #[default]
    Down,
    /// Independiente: funciona como un puerto normal.
    Individual,
    /// Agregado al Port-channel.
    Bundled,
    /// Suspendido: no transporta tráfico.
    Suspended,
}

impl Member {
    pub fn flag(self) -> &'static str {
        match self {
            Self::Down => "D",
            Self::Individual => "I",
            Self::Bundled => "P",
            Self::Suspended => "s",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct LacpPort {
    pub state: Member,
    /// Última información del vecino.
    pub partner: Option<LacpInfo>,
    /// Lo que el vecino sabe de nosotros, según su última LACPDU.
    pub partner_view: Option<LacpInfo>,
    pub heard: SimTime,
}

fn same_peer(a: &LacpInfo, b: &LacpInfo) -> bool {
    a.system == b.system && a.key == b.key && a.port == b.port && a.active == b.active
}

impl Core {
    fn channel_of(&self, dev: &str, port: usize) -> Option<(u16, ChannelMode)> {
        let c = self.devices.get(dev)?.ports.get(port)?.channel?;
        Some((c.group, c.mode))
    }

    /// Miembros de un grupo, en orden.
    fn members(&self, dev: &str, group: u16) -> Vec<usize> {
        self.devices.get(dev).map_or_default(|d| {
            d.ports
                .iter()
                .enumerate()
                .filter(|(_, p)| p.channel.is_some_and(|c| c.group == group))
                .map(|(i, _)| i)
                .collect()
        })
    }

    fn member_state(&self, dev: &str, port: usize) -> Member {
        self.devices
            .get(dev)
            .and_then(|d| d.ports.get(port))
            .map_or(Member::Down, |p| p.lacp.state)
    }

    /// Miembros agregados y con enlace de un grupo.
    fn bundled_up(&self, dev: &str, group: u16) -> Vec<usize> {
        self.members(dev, group)
            .into_iter()
            .filter(|&p| self.member_state(dev, p) == Member::Bundled && self.port_up(dev, p))
            .collect()
    }

    /// Puerto lógico que representa a `port`: el del Port-channel si está agregado.
    pub(crate) fn logical_port(&self, dev: &str, port: usize) -> usize {
        match self.channel_of(dev, port) {
            Some((g, _)) if self.member_state(dev, port) == Member::Bundled => {
                self.members(dev, g).first().copied().unwrap_or(port)
            }
            _ => port,
        }
    }

    /// Nombre para las tablas: `Po1` si el puerto representa a un Port-channel activo.
    pub(crate) fn port_display(&self, dev: &str, port: usize) -> String {
        if let Some((g, _)) = self.channel_of(dev, port)
            && self.members(dev, g).first() == Some(&port)
            && !self.bundled_up(dev, g).is_empty()
        {
            return format!("Po{g}");
        }
        self.port_name(dev, port)
    }

    /// El puerto no puede transportar tráfico (miembro suspendido).
    pub(crate) fn lacp_suspended(&self, dev: &str, port: usize) -> bool {
        self.member_state(dev, port) == Member::Suspended
    }

    /// Puerto disponible para el árbol de expansión y la conmutación: un miembro agregado
    /// solo cuenta a través del puerto lógico, que está activo mientras quede algún miembro.
    pub(crate) fn stp_port_up(&self, dev: &str, port: usize) -> bool {
        let Some((g, _)) = self.channel_of(dev, port) else {
            return self.port_up(dev, port);
        };
        let members = self.members(dev, g);
        let logical = members.first().copied() == Some(port);
        match self.member_state(dev, port) {
            Member::Individual => self.port_up(dev, port),
            // El Port-channel sigue vivo mientras quede algún miembro agregado, aunque su
            // puerto lógico (el primero) se haya caído.
            Member::Bundled | Member::Down | Member::Suspended => {
                logical && !self.bundled_up(dev, g).is_empty()
            }
        }
    }

    /// Envía por un puerto lógico: si es un Port-channel, por uno de sus miembros.
    pub(crate) fn send_logical(
        &mut self,
        dev: &str,
        port: usize,
        frame: Frame,
    ) -> Result<(), Frame> {
        if let Some((g, _)) = self.channel_of(dev, port)
            && self.members(dev, g).first() == Some(&port)
        {
            let up = self.bundled_up(dev, g);
            if !up.is_empty() {
                let h = usize::from(frame.src.0[5] ^ frame.dst.0[5]);
                return self.send(dev, up[h % up.len()], frame);
            }
        }
        self.send(dev, port, frame)
    }

    fn lacp_actor(&self, dev: &str, port: usize) -> Option<LacpInfo> {
        let d = self.devices.get(dev)?;
        let p = d.ports.get(port)?;
        let c = p.channel?;
        Some(LacpInfo {
            system: d.ports.first().map_or(MacAddr::ZERO, |p| p.mac),
            key: c.group,
            port: u16::try_from(port + 1).unwrap_or(u16::MAX),
            active: c.mode == ChannelMode::Active,
            sync: p.lacp.state == Member::Bundled,
        })
    }

    fn lacp_send(&mut self, dev: &str, port: usize) {
        let Some(actor) = self.lacp_actor(dev, port) else {
            return;
        };
        let Some(d) = self.devices.get(dev) else {
            return;
        };
        let p = &d.ports[port];
        let frame = Frame {
            src: p.mac,
            dst: MAC_LACP,
            vlan: None,
            payload: L3::Lacp(Lacpdu {
                actor,
                partner: p.lacp.partner,
            }),
        };
        let name = Some(p.name.clone());
        self.trace(dev, name, Direction::Out, &frame, "lacp-sent", vec![]);
        let _ = self.send(dev, port, frame);
    }

    /// Ajusta los miembros a los cambios de enlace y arranca los envíos periódicos.
    pub(crate) fn lacp_refresh(&mut self) {
        let devs: Vec<String> = self
            .devices
            .values()
            .filter(|d| d.ports.iter().any(|p| p.channel.is_some()))
            .map(|d| d.id.clone())
            .collect();
        for dev in devs {
            let n = self.devices.get(&dev).map_or(0, |d| d.ports.len());
            let mut fresh = Vec::new();
            for port in 0..n {
                let Some((_, mode)) = self.channel_of(&dev, port) else {
                    continue;
                };
                let up = self.port_up(&dev, port);
                let Some(p) = self.devices.get_mut(&dev).map(|d| &mut d.ports[port]) else {
                    continue;
                };
                if !up {
                    p.lacp = LacpPort::default();
                } else if p.lacp.state == Member::Down {
                    p.lacp.state = Member::Individual;
                    if mode == ChannelMode::Active {
                        fresh.push(port);
                    }
                }
            }
            let started = self.devices.get(&dev).is_some_and(|d| d.lacp_gen != 0);
            if !started {
                let generation = self.fresh_gen();
                if let Some(d) = self.devices.get_mut(&dev) {
                    d.lacp_gen = generation;
                }
                self.sched.schedule_in(
                    LACP_PERIOD,
                    Priority::Network,
                    Ev::LacpTick {
                        dev: dev.clone(),
                        generation,
                    },
                );
            }
            let changed = self.lacp_evaluate(&dev);
            for port in fresh {
                self.lacp_send(&dev, port);
            }
            for port in changed {
                self.lacp_send(&dev, port);
            }
        }
    }

    pub(crate) fn on_lacp_tick(&mut self, dev: &str, generation: u64) {
        let Some(d) = self.devices.get(dev).filter(|d| d.lacp_gen == generation) else {
            return;
        };
        let ports: Vec<usize> = d
            .ports
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.channel.is_some_and(|c| {
                    c.mode == ChannelMode::Active
                        || (c.mode == ChannelMode::Passive && p.lacp.partner.is_some())
                })
            })
            .map(|(i, _)| i)
            .collect();
        for p in ports {
            if self.port_up(dev, p) {
                self.lacp_send(dev, p);
            }
        }
        self.sched.schedule_in(
            LACP_PERIOD,
            Priority::Network,
            Ev::LacpTick {
                dev: dev.to_owned(),
                generation,
            },
        );
    }

    pub(crate) fn on_lacp_timeout(&mut self, dev: &str, port: usize, heard: SimTime) {
        let live = self
            .devices
            .get(dev)
            .and_then(|d| d.ports.get(port))
            .is_some_and(|p| p.lacp.partner.is_some() && p.lacp.heard == heard);
        if !live {
            return;
        }
        if let Some(p) = self.devices.get_mut(dev).map(|d| &mut d.ports[port]) {
            p.lacp.partner = None;
            p.lacp.partner_view = None;
        }
        let name = Some(self.port_name(dev, port));
        let probe = Frame {
            src: MacAddr::ZERO,
            dst: MAC_LACP,
            vlan: None,
            payload: L3::Lacp(Lacpdu {
                actor: self.lacp_actor(dev, port).unwrap_or(LacpInfo {
                    system: MacAddr::ZERO,
                    key: 0,
                    port: 0,
                    active: false,
                    sync: false,
                }),
                partner: None,
            }),
        };
        self.trace(dev, name, Direction::Drop, &probe, "lacp-timeout", vec![]);
        let changed = self.lacp_evaluate(dev);
        for p in changed {
            self.lacp_send(dev, p);
        }
    }

    pub(crate) fn on_lacp(&mut self, dev: &str, port: usize, frame: &Frame, pdu: &Lacpdu) {
        let now = self.now();
        let pname = Some(self.port_name(dev, port));
        let Some((_, mode)) = self.channel_of(dev, port) else {
            self.trace(dev, pname, Direction::Drop, frame, "lacp-ignored", vec![]);
            return;
        };
        if mode == ChannelMode::On {
            self.trace(dev, pname, Direction::Drop, frame, "lacp-mode-on", vec![]);
            return;
        }
        let Some(me) = self.lacp_actor(dev, port) else {
            return;
        };
        let Some(p) = self.devices.get_mut(dev).map(|d| &mut d.ports[port]) else {
            return;
        };
        let record_changed = p
            .lacp
            .partner
            .is_none_or(|old| !same_peer(&old, &pdu.actor));
        p.lacp.partner = Some(pdu.actor);
        p.lacp.partner_view = pdu.partner;
        p.lacp.heard = now;
        let view_stale = pdu
            .partner
            .is_none_or(|v| v.system != me.system || v.port != me.port || v.sync != me.sync);
        self.sched.schedule_in(
            LACP_TIMEOUT,
            Priority::Network,
            Ev::LacpTimeout {
                dev: dev.to_owned(),
                port,
                heard: now,
            },
        );
        self.trace(
            dev,
            pname,
            Direction::In,
            frame,
            "lacp-received",
            vec![pdu.actor.system.to_string()],
        );
        let changed = self.lacp_evaluate(dev);
        let mut reply = record_changed || view_stale;
        for p in changed {
            if p == port {
                reply = true;
            } else {
                self.lacp_send(dev, p);
            }
        }
        if reply {
            self.lacp_send(dev, port);
        }
    }

    /// Recalcula el estado de los miembros. Devuelve los puertos que cambiaron.
    fn lacp_evaluate(&mut self, dev: &str) -> Vec<usize> {
        let Some(d) = self.devices.get(dev) else {
            return Vec::new();
        };
        let mut groups: Vec<u16> = d
            .ports
            .iter()
            .filter_map(|p| p.channel.map(|c| c.group))
            .collect();
        groups.sort_unstable();
        groups.dedup();
        let mut changed = Vec::new();
        for g in groups {
            changed.extend(self.lacp_evaluate_group(dev, g));
        }
        if !changed.is_empty() {
            // El árbol ve el Port-channel como un solo puerto.
            let all: Vec<usize> = (0..self.devices.get(dev).map_or(0, |d| d.ports.len())).collect();
            for p in all {
                self.stp_link_changed(dev, p);
            }
        }
        changed
    }

    fn lacp_evaluate_group(&mut self, dev: &str, group: u16) -> Vec<usize> {
        let members = self.members(dev, group);
        let Some(&logical) = members.first() else {
            return Vec::new();
        };
        let Some(d) = self.devices.get(dev) else {
            return Vec::new();
        };
        let system = d.ports.first().map_or(MacAddr::ZERO, |p| p.mac);
        let sw = d.ports[logical].sw.clone();
        let mut aggregator: Option<(MacAddr, u16)> = None;
        let mut next = Vec::new();
        for &i in &members {
            let p = &d.ports[i];
            let up = self.port_up(dev, i);
            let mode = p.channel.map_or(ChannelMode::On, |c| c.mode);
            let candidate = match mode {
                ChannelMode::On => up,
                _ => {
                    up && p.lacp.partner.is_some_and(|pt| {
                        (mode == ChannelMode::Active || pt.active)
                            && p.lacp.partner_view.is_some_and(|v| {
                                v.system == system && v.port == u16::try_from(i + 1).unwrap_or(0)
                            })
                    })
                }
            };
            let peer = p.lacp.partner.map(|pt| (pt.system, pt.key));
            let state = if !up {
                Member::Down
            } else if !candidate {
                Member::Individual
            } else if p.sw != sw {
                Member::Suspended
            } else {
                match (aggregator, peer) {
                    (None, peer) => {
                        aggregator = peer.or(Some((MacAddr::ZERO, 0)));
                        Member::Bundled
                    }
                    (Some(agg), Some(other)) if agg == other => Member::Bundled,
                    (Some(agg), None) if agg.0 == MacAddr::ZERO => Member::Bundled,
                    _ => Member::Suspended,
                }
            };
            next.push(state);
        }
        // Si el grupo funciona sin su puerto lógico, ese puerto no puede ir por libre.
        let any_bundled = next.contains(&Member::Bundled);
        if any_bundled && next[0] == Member::Individual {
            next[0] = Member::Suspended;
        }
        let mut changed = Vec::new();
        for (&i, state) in members.iter().zip(next) {
            let old = self.member_state(dev, i);
            if old == state {
                continue;
            }
            if let Some(p) = self.devices.get_mut(dev).map(|d| &mut d.ports[i]) {
                p.lacp.state = state;
            }
            changed.push(i);
            let code = match state {
                Member::Bundled => "lacp-bundled",
                Member::Suspended => "lacp-suspended",
                Member::Individual => "lacp-individual",
                Member::Down => continue,
            };
            if let Some(actor) = self.lacp_actor(dev, i) {
                let probe = Frame {
                    src: system,
                    dst: MAC_LACP,
                    vlan: None,
                    payload: L3::Lacp(Lacpdu {
                        actor,
                        partner: self.devices.get(dev).and_then(|d| d.ports[i].lacp.partner),
                    }),
                };
                let name = Some(self.port_name(dev, i));
                self.trace(
                    dev,
                    name,
                    Direction::In,
                    &probe,
                    code,
                    vec![format!("Po{group}")],
                );
            }
        }
        changed
    }

    /// Resumen de los Port-channel para el inspector y `show etherchannel summary`.
    pub(crate) fn channel_rows(&self, dev: &str) -> Vec<ChannelRow> {
        let Some(d) = self.devices.get(dev) else {
            return Vec::new();
        };
        let mut groups: Vec<(u16, ChannelMode)> = d
            .ports
            .iter()
            .filter_map(|p| p.channel.map(|c| (c.group, c.mode)))
            .collect();
        groups.sort_by_key(|g| g.0);
        groups.dedup_by_key(|g| g.0);
        groups
            .into_iter()
            .map(|(g, mode)| ChannelRow {
                group: g,
                lacp: mode != ChannelMode::On,
                up: !self.bundled_up(dev, g).is_empty(),
                ports: self
                    .members(dev, g)
                    .into_iter()
                    .map(|i| ChannelPortRow {
                        port: d.ports[i].name.clone(),
                        flag: self.member_state(dev, i).flag(),
                    })
                    .collect(),
            })
            .collect()
    }
}
