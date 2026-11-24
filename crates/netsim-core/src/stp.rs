//! Árbol de expansión: 802.1D (STP) y 802.1w (RSTP), con una sola instancia para todas las
//! VLAN.
//!
//! Modelo:
//! - Cada switch elige raíz, puerto raíz y puertos designados con el vector de prioridad
//!   `(raíz, coste, puente, puerto)`; el resto queda alternativo (o de respaldo si la BPDU
//!   viene del propio switch) y no reenvía.
//! - RSTP: un puerto designado nuevo propone y pasa a reenviar en cuanto el vecino acuerda;
//!   antes de acordar, el vecino bloquea sus propios designados (sincronización). Si nadie
//!   acuerda (vecino 802.1D), cae a los temporizadores clásicos.
//! - STP: los puertos pasan por escucha y aprendizaje (15 s cada uno).
//! - Los puertos hacia equipos que no son switches son frontera: reenvían al momento y no
//!   reciben BPDU (detección automática; `spanning-tree portfast` lo fuerza).
//! - Cuando un puerto no frontera empieza a reenviar hay cambio de topología: se vacían
//!   las tablas MAC y se avisa a los vecinos con la marca TC.

use netsim_schema::{Device, StpMode};

use crate::addr::MacAddr;
use crate::api::{Direction, StpPortRow, StpTable};
use crate::core::{Core, Ev};
use crate::packet::{Bpdu, BpduRole, BridgeId, Frame, L3, MAC_STP};
use crate::{Priority, SimTime};

pub const HELLO: SimTime = SimTime::from_secs(2);
pub const FORWARD_DELAY: SimTime = SimTime::from_secs(15);
pub const MAX_AGE: SimTime = SimTime::from_secs(20);
/// RSTP: la información de un vecino caduca tras tres saludos perdidos.
pub const RSTP_INFO_LIFE: SimTime = SimTime::from_secs(6);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortRole {
    Disabled,
    Root,
    Designated,
    Alternate,
    Backup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PortState {
    Discarding,
    Learning,
    Forwarding,
}

/// Vector de prioridad. Menor es mejor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Vector {
    pub root: BridgeId,
    pub cost: u32,
    pub bridge: BridgeId,
    pub port: u16,
}

#[derive(Clone, Debug)]
pub struct Received {
    pub vector: Vector,
    pub at: SimTime,
}

#[derive(Clone, Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct StpPort {
    pub role: PortRole,
    pub state: PortState,
    /// `spanning-tree portfast`.
    pub admin_edge: bool,
    /// Frontera efectiva: forzada o hacia un equipo que no es switch, salvo que lleguen BPDU.
    pub oper_edge: bool,
    pub cost: u32,
    pub id: u16,
    pub info: Option<Received>,
    /// El vecino habla 802.1D: sin propuesta ni acuerdo.
    pub legacy: bool,
    /// Generación del temporizador de retardo de reenvío (invalida los antiguos).
    pub timer: u64,
    /// Llegó una BPDU con TC desde el último cálculo.
    pub up: bool,
}

#[derive(Clone, Debug)]
pub struct StpBridge {
    pub mode: StpMode,
    pub id: BridgeId,
    pub root: BridgeId,
    pub root_cost: u32,
    pub root_port: Option<usize>,
    pub ports: Vec<StpPort>,
    /// Hasta cuándo se envían BPDU con la marca TC.
    pub tc_until: SimTime,
    pub topology_changes: u32,
    /// La cadena de saludos está en marcha.
    pub started: bool,
    pub hello_gen: u64,
}

/// Coste de puerto 802.1D-1998 según la velocidad.
pub fn default_cost(speed_mbps: u32) -> u32 {
    match speed_mbps {
        0..=10 => 100,
        11..=100 => 19,
        101..=1000 => 4,
        _ => 2,
    }
}

impl StpBridge {
    /// Construye el estado desde el documento conservando lo dinámico de `prev`.
    pub fn from_schema(d: &Device, base_mac: MacAddr, prev: Option<Self>) -> Self {
        let cfg = &d.config;
        let id = BridgeId {
            priority: cfg.stp.priority,
            mac: base_mac,
        };
        let ports: Vec<StpPort> = d
            .ports
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let pc = cfg.interfaces.get(&p.id).and_then(|c| c.stp.clone());
                let pc = pc.unwrap_or_default();
                let prio = u16::from(pc.priority.unwrap_or(128));
                StpPort {
                    role: PortRole::Disabled,
                    state: PortState::Discarding,
                    admin_edge: pc.edge,
                    oper_edge: pc.edge,
                    cost: pc.cost.unwrap_or_else(|| default_cost(p.speed_mbps)),
                    id: (prio << 8) | u16::try_from(i + 1).unwrap_or(0xff),
                    info: None,
                    legacy: false,
                    timer: 0,
                    up: false,
                }
            })
            .collect();
        let mut b = Self {
            mode: cfg.stp.mode,
            id,
            root: id,
            root_cost: 0,
            root_port: None,
            ports,
            tc_until: SimTime::ZERO,
            topology_changes: 0,
            started: false,
            hello_gen: 0,
        };
        if let Some(p) = prev.filter(|p| p.ports.len() == b.ports.len()) {
            b.started = p.started;
            b.hello_gen = p.hello_gen;
            b.tc_until = p.tc_until;
            b.topology_changes = p.topology_changes;
            if p.mode == b.mode {
                b.root = p.root;
                b.root_cost = p.root_cost;
                b.root_port = p.root_port;
                for (n, o) in b.ports.iter_mut().zip(p.ports) {
                    n.role = o.role;
                    n.state = o.state;
                    n.info = o.info;
                    n.legacy = o.legacy;
                    n.timer = o.timer;
                    n.up = o.up;
                    n.oper_edge = o.oper_edge || n.admin_edge;
                }
            }
        }
        b
    }

    fn rstp(&self) -> bool {
        self.mode == StpMode::Rstp
    }

    /// Vector que este puente anunciaría por el puerto `i` como designado.
    fn designated_vector(&self, i: usize) -> Vector {
        Vector {
            root: self.root,
            cost: self.root_cost,
            bridge: self.id,
            port: self.ports[i].id,
        }
    }

    pub fn forwarding(&self, port: usize) -> bool {
        self.ports
            .get(port)
            .is_none_or(|p| p.state == PortState::Forwarding)
    }

    pub fn learning(&self, port: usize) -> bool {
        self.ports
            .get(port)
            .is_none_or(|p| p.state >= PortState::Learning)
    }

    /// Nombre del estado para mostrar (en 802.1D se distingue escucha de bloqueo).
    pub fn state_name(&self, port: usize) -> &'static str {
        let Some(p) = self.ports.get(port) else {
            return "forwarding";
        };
        match p.state {
            PortState::Forwarding => "forwarding",
            PortState::Learning => "learning",
            PortState::Discarding => match (self.rstp(), p.role) {
                (_, PortRole::Disabled) => "disabled",
                (false, PortRole::Root | PortRole::Designated) => "listening",
                (false, _) => "blocking",
                (true, _) => "discarding",
            },
        }
    }
}

fn role_name(r: PortRole) -> &'static str {
    match r {
        PortRole::Disabled => "disabled",
        PortRole::Root => "root",
        PortRole::Designated => "designated",
        PortRole::Alternate => "alternate",
        PortRole::Backup => "backup",
    }
}

impl Core {
    fn stp(&self, dev: &str) -> Option<&StpBridge> {
        self.devices.get(dev).and_then(|d| d.stp.as_ref())
    }

    fn stp_mut(&mut self, dev: &str) -> Option<&mut StpBridge> {
        self.devices.get_mut(dev).and_then(|d| d.stp.as_mut())
    }

    /// Arranca los saludos de un switch si aún no lo están.
    pub(crate) fn stp_start(&mut self, dev: &str) {
        let Some(b) = self.stp_mut(dev) else {
            return;
        };
        if b.started {
            return;
        }
        b.started = true;
        b.hello_gen += 1;
        let generation = b.hello_gen;
        self.stp_recompute(dev, None);
        self.sched.schedule_in(
            SimTime::ZERO,
            Priority::Link,
            Ev::StpHello {
                dev: dev.to_owned(),
                generation,
            },
        );
    }

    pub(crate) fn on_stp_hello(&mut self, dev: &str, generation: u64) {
        let Some(b) = self.stp(dev) else {
            return;
        };
        if b.hello_gen != generation {
            return;
        }
        // Caduca la información de vecinos que dejaron de hablar.
        let now = self.now();
        let mut expired = false;
        if let Some(b) = self.stp_mut(dev) {
            let life = if b.rstp() { RSTP_INFO_LIFE } else { MAX_AGE };
            for p in &mut b.ports {
                if p.info
                    .as_ref()
                    .is_some_and(|r| now.saturating_sub(r.at) >= life)
                {
                    p.info = None;
                    expired = true;
                }
            }
        }
        if expired {
            self.stp_recompute(dev, None);
        }
        let n = self.stp(dev).map_or(0, |b| b.ports.len());
        for i in 0..n {
            self.stp_send_designated(dev, i);
        }
        self.sched.schedule_in(
            HELLO,
            Priority::Link,
            Ev::StpHello {
                dev: dev.to_owned(),
                generation,
            },
        );
    }

    /// Temporizador de retardo de reenvío: descartando → aprendiendo → reenviando.
    pub(crate) fn on_stp_timer(&mut self, dev: &str, port: usize, generation: u64) {
        let Some(p) = self.stp(dev).and_then(|b| b.ports.get(port)) else {
            return;
        };
        if p.timer != generation
            || !matches!(p.role, PortRole::Root | PortRole::Designated)
            || p.state == PortState::Forwarding
        {
            return;
        }
        if p.state == PortState::Discarding {
            if let Some(p) = self.stp_mut(dev).and_then(|b| b.ports.get_mut(port)) {
                p.state = PortState::Learning;
            }
            self.stp_trace(dev, port, "stp-learning", vec![self.port_name(dev, port)]);
            self.stp_port_changed(dev, port);
            self.sched.schedule_in(
                FORWARD_DELAY,
                Priority::Link,
                Ev::StpTimer {
                    dev: dev.to_owned(),
                    port,
                    generation,
                },
            );
        } else {
            self.stp_set_forwarding(dev, port);
        }
    }

    /// Lleva un puerto a reenvío y, si no es frontera, avisa del cambio de topología.
    fn stp_set_forwarding(&mut self, dev: &str, port: usize) {
        let now = self.now();
        let Some(b) = self.stp_mut(dev) else {
            return;
        };
        let Some(p) = b.ports.get_mut(port) else {
            return;
        };
        if p.state == PortState::Forwarding {
            return;
        }
        p.state = PortState::Forwarding;
        p.timer += 1;
        let edge = p.oper_edge;
        if !edge {
            b.tc_until = now + HELLO + HELLO;
            b.topology_changes += 1;
        }
        let name = self.port_name(dev, port);
        self.stp_trace(dev, port, "stp-forwarding", vec![name]);
        if !edge {
            self.stp_flush(dev, Some(port));
        }
        self.stp_port_changed(dev, port);
    }

    /// Vacía la tabla MAC salvo lo aprendido en `keep` y en puertos frontera.
    fn stp_flush(&mut self, dev: &str, keep: Option<usize>) {
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let edges: Vec<bool> = d
            .stp
            .as_ref()
            .map_or_default(|b| b.ports.iter().map(|p| p.oper_edge).collect());
        d.mac_table
            .retain(|_, e| Some(e.port) == keep || edges.get(e.port).copied().unwrap_or(false));
    }

    /// Un enlace del switch cambió de estado.
    pub(crate) fn stp_link_changed(&mut self, dev: &str, port: usize) {
        let up = self.stp_port_up(dev, port);
        let peer_switch = self.peer_is_switch(dev, port);
        let Some(p) = self.stp_mut(dev).and_then(|b| b.ports.get_mut(port)) else {
            return;
        };
        if p.up == up {
            return;
        }
        p.up = up;
        p.info = None;
        p.legacy = false;
        p.oper_edge = p.admin_edge || (up && !peer_switch);
        self.stp_recompute(dev, None);
        if up {
            self.stp_send_designated(dev, port);
        }
    }

    pub(crate) fn on_bpdu(&mut self, dev: &str, port: usize, frame: &Frame, bpdu: &Bpdu) {
        let now = self.now();
        let pname = Some(self.port_name(dev, port));
        let Some(b) = self.stp(dev) else {
            self.trace(dev, pname, Direction::Drop, frame, "stp-ignored", vec![]);
            return;
        };
        let rstp_here = b.rstp();
        let my_role = b.ports.get(port).map(|p| (p.role, p.state));
        self.trace(
            dev,
            pname,
            Direction::In,
            frame,
            "stp-bpdu-received",
            vec![
                bpdu.bridge.to_string(),
                bpdu.root.to_string(),
                bpdu.cost.to_string(),
            ],
        );
        if let Some(p) = self.stp_mut(dev).and_then(|b| b.ports.get_mut(port)) {
            // Una BPDU en un puerto frontera lo convierte en un puerto normal.
            p.oper_edge = false;
            p.legacy = !bpdu.rstp;
        }
        if bpdu.tc {
            let fresh = self.stp(dev).is_some_and(|b| b.tc_until <= now);
            self.stp_flush(dev, Some(port));
            if fresh && let Some(b) = self.stp_mut(dev) {
                b.tc_until = now + HELLO + HELLO;
            }
        }
        // Acuerdo de RSTP: llega por un puerto raíz del vecino hacia nuestro designado.
        if bpdu.rstp && bpdu.role != BpduRole::Designated {
            if bpdu.agreement
                && rstp_here
                && my_role
                    .is_some_and(|(r, s)| r == PortRole::Designated && s != PortState::Forwarding)
            {
                self.stp_set_forwarding(dev, port);
            }
            return;
        }
        let vector = Vector {
            root: bpdu.root,
            cost: bpdu.cost,
            bridge: bpdu.bridge,
            port: bpdu.port,
        };
        if let Some(p) = self.stp_mut(dev).and_then(|b| b.ports.get_mut(port)) {
            p.info = Some(Received { vector, at: now });
        }
        self.stp_recompute(dev, Some(port));
        let Some(b) = self.stp(dev) else {
            return;
        };
        let role = b.ports.get(port).map(|p| p.role);
        match role {
            Some(PortRole::Root) if bpdu.proposal && b.rstp() => {
                // La sincronización ya bloqueó nuestros designados: acordamos.
                self.stp_send(dev, port, BpduRole::Root, true);
            }
            // Un puerto alternativo ya descarta: también acuerda, y el designado del
            // vecino no espera a los temporizadores.
            Some(PortRole::Alternate | PortRole::Backup) if bpdu.proposal && b.rstp() => {
                self.stp_send(dev, port, BpduRole::Alternate, true);
            }
            // Si somos mejores que lo recibido, respondemos de inmediato.
            Some(PortRole::Designated) => self.stp_send_designated(dev, port),
            _ => {}
        }
    }

    /// Recalcula raíz y papeles. `via` es el puerto por el que llegó la información nueva.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn stp_recompute(&mut self, dev: &str, via: Option<usize>) {
        let _ = via;
        let Some(b) = self.stp(dev) else {
            return;
        };
        let n = b.ports.len();
        let ups: Vec<bool> = (0..n).map(|i| self.stp_port_up(dev, i)).collect();
        let Some(b) = self.stp(dev) else {
            return;
        };
        let old_root = (b.root, b.root_port);
        let old: Vec<(PortRole, PortState)> = b.ports.iter().map(|p| (p.role, p.state)).collect();

        // 1. Puerto raíz: el mejor vector recibido más el coste del puerto.
        let own = Vector {
            root: b.id,
            cost: 0,
            bridge: b.id,
            port: 0,
        };
        let mut best: Option<(Vector, u16, usize)> = None;
        for (i, p) in b.ports.iter().enumerate() {
            if !ups[i] || p.oper_edge {
                continue;
            }
            let Some(r) = &p.info else { continue };
            // La información propia que vuelve (bucle sobre el mismo switch) no sirve.
            if r.vector.bridge == b.id {
                continue;
            }
            let cand = Vector {
                cost: r.vector.cost.saturating_add(p.cost),
                ..r.vector
            };
            let key = (cand, p.id, i);
            if best.is_none_or(|bk| (key.0, key.1) < (bk.0, bk.1)) {
                best = Some(key);
            }
        }
        let (root, root_cost, root_port) = match best {
            Some((v, _, i)) if v.root < own.root => (v.root, v.cost, Some(i)),
            _ => (b.id, 0, None),
        };

        // 2. Papeles del resto de puertos.
        let mut roles = vec![PortRole::Disabled; n];
        for (i, p) in b.ports.iter().enumerate() {
            if !ups[i] {
                continue;
            }
            if Some(i) == root_port {
                roles[i] = PortRole::Root;
                continue;
            }
            if p.oper_edge {
                roles[i] = PortRole::Designated;
                continue;
            }
            let mine = Vector {
                root,
                cost: root_cost,
                bridge: b.id,
                port: p.id,
            };
            roles[i] = match &p.info {
                Some(r) if r.vector < mine => {
                    if r.vector.bridge == b.id {
                        PortRole::Backup
                    } else {
                        PortRole::Alternate
                    }
                }
                _ => PortRole::Designated,
            };
        }
        let rstp = b.rstp();
        let root_changed = (root, root_port) != old_root;

        // 3. Aplica y decide los estados.
        let mut to_forward = Vec::new();
        let mut timers = Vec::new();
        let mut changed = Vec::new();
        let mut propose = Vec::new();
        if let Some(b) = self.stp_mut(dev) {
            b.root = root;
            b.root_cost = root_cost;
            b.root_port = root_port;
            for i in 0..n {
                let (old_role, old_state) = old[i];
                let role = roles[i];
                let p = &mut b.ports[i];
                p.role = role;
                match role {
                    PortRole::Disabled | PortRole::Alternate | PortRole::Backup => {
                        p.state = PortState::Discarding;
                        p.timer += 1;
                    }
                    PortRole::Root => {
                        if rstp && !p.legacy {
                            to_forward.push(i);
                        } else if old_role != PortRole::Root && old_state != PortState::Forwarding
                            || old_role == PortRole::Disabled
                        {
                            p.state = PortState::Discarding;
                            p.timer += 1;
                            timers.push((i, p.timer));
                        }
                    }
                    PortRole::Designated => {
                        if p.oper_edge {
                            to_forward.push(i);
                        } else if old_role != PortRole::Designated
                            || (rstp && root_changed && root_port.is_some())
                        {
                            // Designado nuevo, o sincronización tras cambiar la raíz.
                            p.state = PortState::Discarding;
                            p.timer += 1;
                            timers.push((i, p.timer));
                            if rstp && !p.legacy {
                                propose.push(i);
                            }
                        }
                    }
                }
                if (p.role, p.state) != (old_role, old_state) {
                    changed.push(i);
                }
            }
        }
        if root_changed {
            let me = self.stp(dev).is_some_and(|b| b.root == b.id);
            let args = vec![root.to_string(), root_cost.to_string()];
            let code = if me { "stp-i-am-root" } else { "stp-new-root" };
            let at = root_port.unwrap_or(0);
            self.stp_trace(dev, at, code, args);
        }
        for i in &changed {
            let (role, _) = self
                .stp(dev)
                .map_or((PortRole::Disabled, PortState::Discarding), |b| {
                    (b.ports[*i].role, b.ports[*i].state)
                });
            if role != PortRole::Disabled {
                let name = self.port_name(dev, *i);
                let state = self.stp(dev).map_or("", |b| b.state_name(*i));
                self.stp_trace(
                    dev,
                    *i,
                    "stp-port-role",
                    vec![name, role_name(role).into(), state.into()],
                );
            }
            self.stp_port_changed(dev, *i);
        }
        for (i, generation) in timers {
            self.sched.schedule_in(
                FORWARD_DELAY,
                Priority::Link,
                Ev::StpTimer {
                    dev: dev.to_owned(),
                    port: i,
                    generation,
                },
            );
        }
        for i in to_forward {
            self.stp_set_forwarding(dev, i);
        }
        for i in propose {
            self.stp_send_designated(dev, i);
        }
    }

    /// Envía nuestra BPDU por un puerto designado (con propuesta si aún no reenvía).
    fn stp_send_designated(&mut self, dev: &str, port: usize) {
        let ok = self
            .stp(dev)
            .and_then(|b| b.ports.get(port))
            .is_some_and(|p| p.role == PortRole::Designated && !p.oper_edge)
            && self.stp_port_up(dev, port);
        if ok {
            self.stp_send(dev, port, BpduRole::Designated, false);
        }
    }

    fn stp_bpdu(&self, dev: &str, port: usize, role: BpduRole, agreement: bool) -> Option<Bpdu> {
        let b = self.stp(dev)?;
        let p = b.ports.get(port)?;
        let rstp = b.rstp() && !p.legacy;
        let v = b.designated_vector(port);
        Some(Bpdu {
            rstp,
            root: v.root,
            cost: v.cost,
            bridge: v.bridge,
            port: v.port,
            role,
            proposal: rstp
                && role == BpduRole::Designated
                && p.role == PortRole::Designated
                && p.state != PortState::Forwarding,
            agreement,
            tc: self.now() < b.tc_until,
            learning: p.state >= PortState::Learning,
            forwarding: p.state == PortState::Forwarding,
        })
    }

    fn stp_frame(&self, dev: &str, port: usize, bpdu: Bpdu) -> Frame {
        let src = self
            .devices
            .get(dev)
            .and_then(|d| d.ports.get(port))
            .map_or(MacAddr::ZERO, |p| p.mac);
        Frame {
            src,
            dst: MAC_STP,
            vlan: None,
            payload: L3::Bpdu(bpdu),
        }
    }

    fn stp_send(&mut self, dev: &str, port: usize, role: BpduRole, agreement: bool) {
        let Some(bpdu) = self.stp_bpdu(dev, port, role, agreement) else {
            return;
        };
        let frame = self.stp_frame(dev, port, bpdu);
        let _ = self.send_logical(dev, port, frame);
    }

    /// Traza de una decisión del árbol (con nuestra BPDU como contexto).
    fn stp_trace(&mut self, dev: &str, port: usize, code: &'static str, args: Vec<String>) {
        if self.mute {
            return;
        }
        let Some(bpdu) = self.stp_bpdu(dev, port, BpduRole::Designated, false) else {
            return;
        };
        let frame = self.stp_frame(dev, port, bpdu);
        let name = Some(self.port_name(dev, port));
        self.trace(dev, name, Direction::In, &frame, code, args);
    }

    /// El estado de un puerto cambió: la UI repinta el extremo del cable.
    fn stp_port_changed(&mut self, dev: &str, port: usize) {
        if let Some(info) = self.link_info_at(dev, port) {
            self.emit(crate::api::Out::LinkState(info));
        }
    }

    /// Estado del árbol para el inspector y `show spanning-tree`.
    pub(crate) fn stp_table(&self, dev: &str) -> Option<StpTable> {
        let d = self.devices.get(dev)?;
        let b = d.stp.as_ref()?;
        Some(StpTable {
            mode: if b.rstp() { "rstp" } else { "stp" },
            bridge: b.id.to_string(),
            root: b.root.to_string(),
            is_root: b.root == b.id,
            root_cost: b.root_cost,
            root_port: b.root_port.map(|i| d.ports[i].name.clone()),
            topology_changes: b.topology_changes,
            ports: b
                .ports
                .iter()
                .enumerate()
                .filter(|(i, p)| p.role != PortRole::Disabled && self.stp_port_up(dev, *i))
                .map(|(i, p)| StpPortRow {
                    port: self.port_display(dev, i),
                    role: role_name(p.role),
                    state: b.state_name(i),
                    cost: p.cost,
                    id: format!("{}.{}", p.id >> 8, p.id & 0xff),
                    edge: p.oper_edge,
                })
                .collect(),
        })
    }
}
