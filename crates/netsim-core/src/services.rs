//! Servicios de aplicación: cliente, servidor y relay DHCP; servidor y resolutor DNS;
//! HTTP sobre un TCP simplificado (saludo de tres vías, una petición, una respuesta y
//! cierre) para el navegador de los equipos.

use std::fmt::Write as _;
use std::net::Ipv4Addr;

use crate::addr::{IfaceAddr, MacAddr, parse_ipv4};
use crate::api::{Direction, Out};
use crate::core::{Core, Ev, tr};
use crate::device::{
    AfterResolve, DhcpClient, DhcpState, Lease, ResolveJob, Role, TcpClient, TcpState,
};
use crate::packet::{
    App, Dhcp, DhcpOp, Dns, Frame, Http, IpPayload, Ipv4, L3, PORT_DHCP_CLIENT, PORT_DHCP_SERVER,
    PORT_DNS, PORT_HTTP, Tcp, TcpFlags, Udp,
};
use crate::{Priority, SimTime};

pub const DHCP_RETRY: SimTime = SimTime::from_secs(4);
pub const DHCP_ATTEMPTS: u8 = 3;
pub const DNS_TIMEOUT: SimTime = SimTime::from_secs(3);
pub const TCP_TIMEOUT: SimTime = SimTime::from_secs(5);
/// Contenido de un error 404.
pub const NOT_FOUND_BODY: &str = "404\nLa página no existe en este servidor.";

/// ¿Es una respuesta DHCP dirigida a un cliente (puerto 68)?
pub fn is_dhcp_to_client(ip: &Ipv4) -> bool {
    matches!(
        &ip.payload,
        IpPayload::Udp(Udp {
            dst_port: PORT_DHCP_CLIENT,
            app: App::Dhcp(_),
            ..
        })
    )
}

/// Separa `http://host[:puerto]/ruta` en (host, ruta).
pub fn parse_url(url: &str) -> Option<(String, String)> {
    let u = url.trim();
    let lower = u.to_ascii_lowercase();
    if lower.starts_with("https://") {
        return None;
    }
    let rest = if lower.starts_with("http://") {
        &u[7..]
    } else {
        u
    };
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let host = host.split(':').next().unwrap_or("").to_ascii_lowercase();
    if host.is_empty() || host.contains(char::is_whitespace) {
        return None;
    }
    Some((host, path.to_owned()))
}

fn dhcp_packet(
    src: Ipv4Addr,
    dst: Ipv4Addr,
    sport: u16,
    dport: u16,
    ttl: u8,
    id: u16,
    m: Dhcp,
) -> Ipv4 {
    Ipv4 {
        src,
        dst,
        ttl,
        id,
        payload: IpPayload::Udp(Udp {
            src_port: sport,
            dst_port: dport,
            app: App::Dhcp(m),
        }),
    }
}

impl Core {
    // ------------------------------------------------------------------ DHCP cliente

    /// Programa el arranque del cliente DHCP en las interfaces que lo necesitan.
    pub(crate) fn kick_dhcp(&mut self) {
        let mut todo = Vec::new();
        for (id, d) in &self.devices {
            if d.role != Role::Host || !d.powered {
                continue;
            }
            for (i, x) in d.l3.iter().enumerate() {
                if x.dhcp
                    && x.addr.is_none()
                    && !d.dhcp_clients.contains_key(&i)
                    && self.iface_up(id, i)
                {
                    todo.push((id.clone(), i));
                }
            }
        }
        for (dev, iface) in todo {
            if let Some(d) = self.devices.get_mut(&dev) {
                d.dhcp_clients.insert(
                    iface,
                    DhcpClient {
                        state: DhcpState::Selecting,
                        xid: 0,
                        attempts: 0,
                        server: Ipv4Addr::UNSPECIFIED,
                        offered: Ipv4Addr::UNSPECIFIED,
                        gateway: None,
                        dns: None,
                        notify: false,
                    },
                );
            }
            self.sched.schedule_in(
                SimTime::from_millis(1),
                Priority::Application,
                Ev::DhcpStart { dev, iface },
            );
        }
    }

    /// Empieza (o reinicia) el intercambio DHCP en una interfaz.
    pub(crate) fn dhcp_start(&mut self, dev: &str, iface: usize, notify: bool) {
        let xid = u32::try_from(self.rng.next_u64() & 0xffff_ffff)
            .unwrap_or(1)
            .max(1);
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        if !d.l3.get(iface).is_some_and(|x| x.dhcp) {
            d.dhcp_clients.remove(&iface);
            return;
        }
        let keep_notify = d.dhcp_clients.get(&iface).is_some_and(|c| c.notify);
        d.dhcp_clients.insert(
            iface,
            DhcpClient {
                state: DhcpState::Selecting,
                xid,
                attempts: 1,
                server: Ipv4Addr::UNSPECIFIED,
                offered: Ipv4Addr::UNSPECIFIED,
                gateway: None,
                dns: None,
                notify: notify || keep_notify,
            },
        );
        self.send_discover(dev, iface, xid, 1);
    }

    fn send_discover(&mut self, dev: &str, iface: usize, xid: u32, attempt: u8) {
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let mac = d.l3[iface].mac;
        let id = d.alloc_ip_id();
        let m = Dhcp {
            op: DhcpOp::Discover,
            xid,
            client_mac: mac,
            yiaddr: Ipv4Addr::UNSPECIFIED,
            giaddr: Ipv4Addr::UNSPECIFIED,
            server: Ipv4Addr::UNSPECIFIED,
            prefix_len: None,
            router: None,
            dns: None,
        };
        let pkt = dhcp_packet(
            Ipv4Addr::UNSPECIFIED,
            Ipv4Addr::BROADCAST,
            PORT_DHCP_CLIENT,
            PORT_DHCP_SERVER,
            128,
            id,
            m,
        );
        let preview = Frame {
            src: mac,
            dst: MacAddr::BROADCAST,
            vlan: None,
            payload: L3::Ipv4(pkt.clone()),
        };
        self.trace_if(
            dev,
            iface,
            Direction::Out,
            &preview,
            "dhcp-discover-sent",
            vec![attempt.to_string()],
        );
        self.l3_emit(dev, iface, MacAddr::BROADCAST, L3::Ipv4(pkt));
        self.sched.schedule_in(
            DHCP_RETRY,
            Priority::Application,
            Ev::DhcpTimeout {
                dev: dev.to_owned(),
                iface,
                xid,
                attempt,
            },
        );
    }

    pub(crate) fn dhcp_timeout(&mut self, dev: &str, iface: usize, xid: u32, attempt: u8) {
        let lang = self.lang;
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let Some(c) = d.dhcp_clients.get_mut(&iface) else {
            return;
        };
        if c.xid != xid || c.state == DhcpState::Bound {
            return;
        }
        if attempt < DHCP_ATTEMPTS {
            c.attempts = attempt + 1;
            c.state = DhcpState::Selecting;
            self.send_discover(dev, iface, xid, attempt + 1);
            return;
        }
        let notify = c.notify;
        // Sin respuesta: la interfaz queda sin dirección. Se vuelve a intentar cuando el
        // enlace cambie o con `ipconfig /renew`.
        c.notify = false;
        c.state = DhcpState::Selecting;
        c.xid = 0;
        if notify {
            let name = d.l3[iface].name.clone();
            self.out(
                dev,
                format!(
                    "{} {name}: {}\n",
                    tr(lang, "Adaptador", "Adapter"),
                    tr(
                        lang,
                        "ningún servidor DHCP respondió.",
                        "no DHCP server answered."
                    ),
                ),
            );
            self.emit_prompt(dev);
        }
    }

    // Máquina de estados del cliente DHCP: un brazo por mensaje.
    #[allow(clippy::too_many_lines)]
    fn on_dhcp_client(&mut self, dev: &str, iface: usize, frame: &Frame, m: &Dhcp) {
        let lang = self.lang;
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let Some(x) = d.l3.get(iface) else { return };
        let my_mac = x.mac;
        let name = x.name.clone();
        let Some(c) = d
            .dhcp_clients
            .get_mut(&iface)
            .filter(|c| c.xid == m.xid && m.client_mac == my_mac)
        else {
            self.trace_if(dev, iface, Direction::Drop, frame, "dhcp-not-mine", vec![]);
            return;
        };
        match (m.op, c.state) {
            (DhcpOp::Offer, DhcpState::Selecting) => {
                c.state = DhcpState::Requesting;
                c.offered = m.yiaddr;
                c.server = m.server;
                let xid = c.xid;
                let id = d.alloc_ip_id();
                self.trace_if(
                    dev,
                    iface,
                    Direction::In,
                    frame,
                    "dhcp-offer-received",
                    vec![m.yiaddr.to_string(), m.server.to_string()],
                );
                let req = Dhcp {
                    op: DhcpOp::Request,
                    xid,
                    client_mac: my_mac,
                    yiaddr: m.yiaddr,
                    giaddr: Ipv4Addr::UNSPECIFIED,
                    server: m.server,
                    prefix_len: None,
                    router: None,
                    dns: None,
                };
                let pkt = dhcp_packet(
                    Ipv4Addr::UNSPECIFIED,
                    Ipv4Addr::BROADCAST,
                    PORT_DHCP_CLIENT,
                    PORT_DHCP_SERVER,
                    128,
                    id,
                    req,
                );
                self.l3_emit(dev, iface, MacAddr::BROADCAST, L3::Ipv4(pkt));
            }
            (DhcpOp::Ack, DhcpState::Requesting) => {
                c.state = DhcpState::Bound;
                c.gateway = m.router;
                c.dns = m.dns;
                let notify = std::mem::take(&mut c.notify);
                let len = m.prefix_len.unwrap_or(24);
                if let Some(x) = d.l3.get_mut(iface) {
                    x.addr = Some(IfaceAddr { ip: m.yiaddr, len });
                }
                self.trace_if(
                    dev,
                    iface,
                    Direction::In,
                    frame,
                    "dhcp-ack-received",
                    vec![m.yiaddr.to_string()],
                );
                if notify {
                    let mut text = format!(
                        "{} {name}: {} {}/{len}",
                        tr(lang, "Adaptador", "Adapter"),
                        tr(lang, "dirección obtenida", "address obtained"),
                        m.yiaddr,
                    );
                    if let Some(r) = m.router {
                        let _ = write!(text, ", {} {r}", tr(lang, "puerta de enlace", "gateway"));
                    }
                    text.push('\n');
                    self.out(dev, text);
                    self.emit_prompt(dev);
                }
            }
            (DhcpOp::Nak, _) => {
                self.trace_if(
                    dev,
                    iface,
                    Direction::In,
                    frame,
                    "dhcp-nak-received",
                    vec![],
                );
                self.dhcp_start(dev, iface, false);
            }
            _ => {
                self.trace_if(
                    dev,
                    iface,
                    Direction::Drop,
                    frame,
                    "dhcp-unexpected",
                    vec![],
                );
            }
        }
    }

    // ------------------------------------------------------------------ DHCP servidor

    /// Primera dirección libre del pool (sin excluidas, puerta de enlace ni propias).
    fn free_address(&self, dev: &str, pool: usize, mac: MacAddr) -> Option<Ipv4Addr> {
        let d = self.devices.get(dev)?;
        if let Some(l) = d
            .leases
            .get(&mac)
            .filter(|l| d.pools[pool].prefix.contains(l.ip))
        {
            return Some(l.ip);
        }
        let p = &d.pools[pool];
        p.prefix.hosts().find(|ip| {
            Some(*ip) != p.router
                && !d.owns_ip(*ip)
                && !d.excluded.iter().any(|(a, b)| ip >= a && ip <= b)
                && !d.leases.values().any(|l| l.ip == *ip)
        })
    }

    #[allow(clippy::too_many_lines)]
    fn on_dhcp_server(&mut self, dev: &str, iface: usize, frame: &Frame, m: &Dhcp) -> bool {
        let Some(d) = self.devices.get(dev) else {
            return false;
        };
        if d.pools.is_empty() {
            return false;
        }
        let Some(my_ip) = d.l3.get(iface).and_then(|x| x.addr).map(|a| a.ip) else {
            return false;
        };
        let subnet_hint = if m.giaddr.is_unspecified() {
            my_ip
        } else {
            m.giaddr
        };
        let Some(pool) = d.pools.iter().position(|p| p.prefix.contains(subnet_hint)) else {
            self.trace_if(
                dev,
                iface,
                Direction::Drop,
                frame,
                "dhcp-no-pool",
                vec![subnet_hint.to_string()],
            );
            return true;
        };
        let p = d.pools[pool].clone();
        let (op, yiaddr) = match m.op {
            DhcpOp::Discover => {
                if let Some(ip) = self.free_address(dev, pool, m.client_mac) {
                    (DhcpOp::Offer, ip)
                } else {
                    self.trace_if(
                        dev,
                        iface,
                        Direction::Drop,
                        frame,
                        "dhcp-pool-exhausted",
                        vec![p.name],
                    );
                    return true;
                }
            }
            DhcpOp::Request => {
                if m.server != my_ip && !m.server.is_unspecified() {
                    // Eligió otro servidor: se olvida la oferta.
                    if let Some(d) = self.devices.get_mut(dev) {
                        d.leases
                            .retain(|mac, l| !(*mac == m.client_mac && l.ip == m.yiaddr));
                    }
                    self.trace_if(
                        dev,
                        iface,
                        Direction::Drop,
                        frame,
                        "dhcp-other-server",
                        vec![],
                    );
                    return true;
                }
                if p.prefix.contains(m.yiaddr) {
                    (DhcpOp::Ack, m.yiaddr)
                } else {
                    (DhcpOp::Nak, Ipv4Addr::UNSPECIFIED)
                }
            }
            _ => return false,
        };
        let Some(d) = self.devices.get_mut(dev) else {
            return true;
        };
        if op != DhcpOp::Nak {
            d.leases.insert(
                m.client_mac,
                Lease {
                    ip: yiaddr,
                    pool: p.name.clone(),
                },
            );
        }
        let id = d.alloc_ip_id();
        let reply = Dhcp {
            op,
            xid: m.xid,
            client_mac: m.client_mac,
            yiaddr,
            giaddr: m.giaddr,
            server: my_ip,
            prefix_len: Some(p.prefix.len),
            router: p.router,
            dns: p.dns,
        };
        let code = match op {
            DhcpOp::Offer => "dhcp-offer-sent",
            DhcpOp::Ack => "dhcp-ack-sent",
            _ => "dhcp-nak-sent",
        };
        self.trace_if(
            dev,
            iface,
            Direction::In,
            frame,
            code,
            vec![yiaddr.to_string(), m.client_mac.to_string()],
        );
        if m.giaddr.is_unspecified() {
            let pkt = dhcp_packet(
                my_ip,
                Ipv4Addr::BROADCAST,
                PORT_DHCP_SERVER,
                PORT_DHCP_CLIENT,
                255,
                id,
                reply,
            );
            self.l3_emit(dev, iface, m.client_mac, L3::Ipv4(pkt));
        } else {
            // Respuesta al relay, que la entregará en el segmento del cliente.
            let pkt = dhcp_packet(
                my_ip,
                m.giaddr,
                PORT_DHCP_SERVER,
                PORT_DHCP_SERVER,
                128,
                id,
                reply,
            );
            self.ip_send(dev, pkt);
        }
        true
    }

    /// Relay DHCP (`ip helper-address`): cliente → servidor y servidor → cliente.
    fn on_dhcp_relay(
        &mut self,
        dev: &str,
        iface: usize,
        frame: &Frame,
        ip: &Ipv4,
        m: &Dhcp,
    ) -> bool {
        let Some(d) = self.devices.get(dev) else {
            return false;
        };
        if !d.ip_routing {
            return false;
        }
        let x = &d.l3[iface];
        match m.op {
            DhcpOp::Discover | DhcpOp::Request if m.giaddr.is_unspecified() => {
                let (Some(helper), Some(my)) = (x.helper, x.addr) else {
                    return false;
                };
                let Some(d) = self.devices.get_mut(dev) else {
                    return false;
                };
                let id = d.alloc_ip_id();
                let relayed = Dhcp {
                    giaddr: my.ip,
                    ..m.clone()
                };
                self.trace_if(
                    dev,
                    iface,
                    Direction::In,
                    frame,
                    "dhcp-relayed",
                    vec![helper.to_string()],
                );
                let pkt = dhcp_packet(
                    my.ip,
                    helper,
                    PORT_DHCP_SERVER,
                    PORT_DHCP_SERVER,
                    255,
                    id,
                    relayed,
                );
                self.ip_send(dev, pkt);
                true
            }
            DhcpOp::Offer | DhcpOp::Ack | DhcpOp::Nak
                if d.owns_ip(m.giaddr) && ip.dst == m.giaddr =>
            {
                let Some(out) =
                    d.l3.iter()
                        .position(|x| x.addr.is_some_and(|a| a.ip == m.giaddr))
                else {
                    return false;
                };
                let Some(d) = self.devices.get_mut(dev) else {
                    return false;
                };
                let id = d.alloc_ip_id();
                self.trace_if(
                    dev,
                    iface,
                    Direction::In,
                    frame,
                    "dhcp-relayed-back",
                    vec![m.yiaddr.to_string()],
                );
                let pkt = dhcp_packet(
                    m.giaddr,
                    Ipv4Addr::BROADCAST,
                    PORT_DHCP_SERVER,
                    PORT_DHCP_CLIENT,
                    255,
                    id,
                    m.clone(),
                );
                self.l3_emit(dev, out, m.client_mac, L3::Ipv4(pkt));
                true
            }
            _ => false,
        }
    }

    // ------------------------------------------------------------------ UDP

    pub(crate) fn on_udp(&mut self, dev: &str, iface: usize, frame: &Frame, ip: &Ipv4, u: &Udp) {
        let handled = match (&u.app, u.dst_port) {
            (App::Dhcp(m), PORT_DHCP_SERVER) => {
                self.on_dhcp_server(dev, iface, frame, m)
                    || self.on_dhcp_relay(dev, iface, frame, ip, m)
            }
            (App::Dhcp(m), PORT_DHCP_CLIENT) => {
                if self
                    .devices
                    .get(dev)
                    .is_some_and(|d| d.l3.get(iface).is_some_and(|x| x.dhcp))
                {
                    self.on_dhcp_client(dev, iface, frame, m);
                    true
                } else {
                    false
                }
            }
            (App::Dns(q), PORT_DNS) if !q.response => {
                self.on_dns_query(dev, iface, frame, ip, u, q)
            }
            (App::Dns(r), _) if r.response => {
                self.on_dns_answer(dev, iface, frame, r);
                true
            }
            (App::Rip(r), crate::packet::PORT_RIP) => self.on_rip(dev, iface, frame, ip, r),
            _ => false,
        };
        if !handled && ip.dst != Ipv4Addr::BROADCAST {
            self.trace_if(
                dev,
                iface,
                Direction::Drop,
                frame,
                "udp-no-service",
                vec![u.dst_port.to_string()],
            );
        }
    }

    // ------------------------------------------------------------------ DNS

    fn on_dns_query(
        &mut self,
        dev: &str,
        iface: usize,
        frame: &Frame,
        ip: &Ipv4,
        u: &Udp,
        q: &Dns,
    ) -> bool {
        let Some(d) = self.devices.get_mut(dev) else {
            return false;
        };
        if d.dns_records.is_empty() {
            return false;
        }
        let answer = d.dns_records.get(&q.name.to_ascii_lowercase()).copied();
        let id = d.alloc_ip_id();
        let ttl = d.role.default_ttl();
        self.trace_if(
            dev,
            iface,
            Direction::In,
            frame,
            "dns-query-answered",
            vec![
                q.name.clone(),
                answer.map_or_else(|| "NXDOMAIN".to_owned(), |a| a.to_string()),
            ],
        );
        let reply = Ipv4 {
            src: ip.dst,
            dst: ip.src,
            ttl,
            id,
            payload: IpPayload::Udp(Udp {
                src_port: PORT_DNS,
                dst_port: u.src_port,
                app: App::Dns(Dns {
                    id: q.id,
                    name: q.name.clone(),
                    response: true,
                    answer,
                }),
            }),
        };
        self.ip_send(dev, reply);
        true
    }

    fn on_dns_answer(&mut self, dev: &str, iface: usize, frame: &Frame, r: &Dns) {
        let job = self
            .devices
            .get_mut(dev)
            .and_then(|d| d.resolves.remove(&r.id));
        let Some(job) = job else {
            self.trace_if(dev, iface, Direction::Drop, frame, "dns-unexpected", vec![]);
            return;
        };
        self.trace_if(
            dev,
            iface,
            Direction::In,
            frame,
            "dns-answer-received",
            vec![
                r.name.clone(),
                r.answer
                    .map_or_else(|| "NXDOMAIN".to_owned(), |a| a.to_string()),
            ],
        );
        match r.answer {
            Some(ip) => self.resolved(dev, &job, ip),
            None => self.resolve_failed(dev, &job, "dns-nx"),
        }
    }

    /// Resuelve un nombre (o acepta una IP) y continúa con `then`.
    pub(crate) fn start_resolve(&mut self, dev: &str, name: &str, then: AfterResolve) {
        let job = ResolveJob {
            name: name.to_owned(),
            then,
        };
        if let Some(ip) = parse_ipv4(name) {
            self.resolved(dev, &job, ip);
            return;
        }
        let Some(server) = self
            .devices
            .get(dev)
            .and_then(crate::device::DeviceRt::dns_server)
        else {
            self.resolve_failed(dev, &job, "no-dns");
            return;
        };
        let Some((iface, nh, src)) = self.source_for(dev, server) else {
            self.resolve_failed(dev, &job, "no-route");
            return;
        };
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let id = d.alloc_ident();
        let port = d.alloc_port();
        let ttl = d.role.default_ttl();
        let ipid = d.alloc_ip_id();
        let mac = d.l3[iface].mac;
        d.resolves.insert(id, job);
        let pkt = Ipv4 {
            src,
            dst: server,
            ttl,
            id: ipid,
            payload: IpPayload::Udp(Udp {
                src_port: port,
                dst_port: PORT_DNS,
                app: App::Dns(Dns {
                    id,
                    name: name.to_ascii_lowercase(),
                    response: false,
                    answer: None,
                }),
            }),
        };
        let preview = Frame {
            src: mac,
            dst: MacAddr::ZERO,
            vlan: None,
            payload: L3::Ipv4(pkt.clone()),
        };
        self.trace_if(
            dev,
            iface,
            Direction::Out,
            &preview,
            "dns-query-sent",
            vec![name.to_owned(), server.to_string()],
        );
        self.resolve_and_send(dev, iface, nh, pkt);
        self.sched.schedule_in(
            DNS_TIMEOUT,
            Priority::Application,
            Ev::DnsTimeout {
                dev: dev.to_owned(),
                id,
            },
        );
        self.emit_prompt(dev);
    }

    pub(crate) fn dns_timeout(&mut self, dev: &str, id: u16) {
        let job = self
            .devices
            .get_mut(dev)
            .and_then(|d| d.resolves.remove(&id));
        if let Some(job) = job {
            self.resolve_failed(dev, &job, "dns-timeout");
        }
    }

    fn resolved(&mut self, dev: &str, job: &ResolveJob, ip: Ipv4Addr) {
        let lang = self.lang;
        match &job.then {
            AfterResolve::Ping { count, style } => {
                if self
                    .start_ping(dev, std::net::IpAddr::V4(ip), *count, *style)
                    .is_err()
                {
                    self.emit_prompt(dev);
                }
            }
            AfterResolve::Lookup => {
                let server = self
                    .devices
                    .get(dev)
                    .and_then(crate::device::DeviceRt::dns_server)
                    .map_or_else(|| "-".to_owned(), |s| s.to_string());
                self.out(
                    dev,
                    format!(
                        "{}: {server}\n{}: {}\n{}: {ip}\n",
                        tr(lang, "Servidor", "Server"),
                        tr(lang, "Nombre", "Name"),
                        job.name,
                        tr(lang, "Dirección", "Address"),
                    ),
                );
                self.emit_prompt(dev);
            }
            AfterResolve::Browse { url, path } => {
                self.tcp_connect(dev, ip, &job.name, path, url);
            }
        }
    }

    fn resolve_failed(&mut self, dev: &str, job: &ResolveJob, code: &'static str) {
        let lang = self.lang;
        if let AfterResolve::Browse { url, .. } = &job.then {
            self.emit(Out::Browser {
                device: dev.to_owned(),
                url: url.clone(),
                status: None,
                body: None,
                error: Some(code),
            });
            return;
        }
        let msg = match code {
            "dns-nx" => format!(
                "«{}» {}\n",
                job.name,
                tr(lang, "no existe en el DNS.", "does not exist in DNS.")
            ),
            "no-dns" => format!(
                "{} «{}»: {}\n",
                tr(lang, "No se puede resolver", "Cannot resolve"),
                job.name,
                tr(
                    lang,
                    "el equipo no tiene servidor DNS.",
                    "this device has no DNS server."
                ),
            ),
            "no-route" => format!(
                "{} «{}»: {}\n",
                tr(lang, "No se puede resolver", "Cannot resolve"),
                job.name,
                tr(
                    lang,
                    "no hay ruta hasta el servidor DNS.",
                    "no route to the DNS server."
                ),
            ),
            _ => format!(
                "{} «{}»: {}\n",
                tr(lang, "No se puede resolver", "Cannot resolve"),
                job.name,
                tr(
                    lang,
                    "el servidor DNS no respondió.",
                    "the DNS server did not answer."
                ),
            ),
        };
        self.out(dev, msg);
        self.emit_prompt(dev);
    }

    // ------------------------------------------------------------------ HTTP / TCP

    /// El navegador del equipo abre una URL.
    pub(crate) fn browse(&mut self, dev: &str, url: &str) {
        match parse_url(url) {
            Some((host, path)) => self.start_resolve(
                dev,
                &host,
                AfterResolve::Browse {
                    url: url.to_owned(),
                    path,
                },
            ),
            None => self.emit(Out::Browser {
                device: dev.to_owned(),
                url: url.to_owned(),
                status: None,
                body: None,
                error: Some("bad-url"),
            }),
        }
    }

    fn browser_error(&mut self, dev: &str, url: &str, code: &'static str) {
        self.emit(Out::Browser {
            device: dev.to_owned(),
            url: url.to_owned(),
            status: None,
            body: None,
            error: Some(code),
        });
    }

    fn tcp_connect(&mut self, dev: &str, server: Ipv4Addr, host: &str, path: &str, url: &str) {
        let Some((iface, nh, src)) = self.source_for(dev, server) else {
            self.browser_error(dev, url, "no-route");
            return;
        };
        let isn = u32::try_from(self.rng.next_u64() % 1_000_000).unwrap_or(1);
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let port = d.alloc_port();
        let ttl = d.role.default_ttl();
        let id = d.alloc_ip_id();
        let mac = d.l3[iface].mac;
        d.tcp.insert(
            port,
            TcpClient {
                host: host.to_owned(),
                path: path.to_owned(),
                url: url.to_owned(),
                state: TcpState::SynSent,
                seq: isn,
                ack: 0,
            },
        );
        let pkt = Ipv4 {
            src,
            dst: server,
            ttl,
            id,
            payload: IpPayload::Tcp(Tcp {
                src_port: port,
                dst_port: PORT_HTTP,
                seq: isn,
                ack: 0,
                flags: TcpFlags {
                    syn: true,
                    ..TcpFlags::default()
                },
                app: None,
            }),
        };
        let preview = Frame {
            src: mac,
            dst: MacAddr::ZERO,
            vlan: None,
            payload: L3::Ipv4(pkt.clone()),
        };
        self.trace_if(
            dev,
            iface,
            Direction::Out,
            &preview,
            "tcp-syn-sent",
            vec![server.to_string()],
        );
        self.resolve_and_send(dev, iface, nh, pkt);
        self.sched.schedule_in(
            TCP_TIMEOUT,
            Priority::Application,
            Ev::TcpTimeout {
                dev: dev.to_owned(),
                port,
            },
        );
    }

    /// Una ACL rechazó la conexión que abría el navegador desde `port`.
    pub(crate) fn tcp_prohibited(&mut self, dev: &str, port: u16) {
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        if d.tcp
            .get(&port)
            .is_some_and(|c| c.state == TcpState::SynSent)
            && let Some(c) = d.tcp.remove(&port)
        {
            self.browser_error(dev, &c.url, "prohibited");
        }
    }

    pub(crate) fn tcp_timeout(&mut self, dev: &str, port: u16) {
        let Some(c) = self.devices.get_mut(dev).and_then(|d| d.tcp.remove(&port)) else {
            return;
        };
        if c.state != TcpState::Closing {
            self.browser_error(dev, &c.url, "timeout");
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn tcp_reply(
        &mut self,
        dev: &str,
        ip: &Ipv4,
        t: &Tcp,
        seq: u32,
        ack: u32,
        flags: TcpFlags,
        app: Option<App>,
    ) {
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let ttl = d.role.default_ttl();
        let id = d.alloc_ip_id();
        let pkt = Ipv4 {
            src: ip.dst,
            dst: ip.src,
            ttl,
            id,
            payload: IpPayload::Tcp(Tcp {
                src_port: t.dst_port,
                dst_port: t.src_port,
                seq,
                ack,
                flags,
                app,
            }),
        };
        self.ip_send(dev, pkt);
    }

    pub(crate) fn on_tcp(&mut self, dev: &str, iface: usize, frame: &Frame, ip: &Ipv4, t: &Tcp) {
        if t.dst_port == PORT_HTTP {
            self.on_http_server(dev, iface, frame, ip, t);
        } else {
            self.on_http_client(dev, iface, frame, ip, t);
        }
    }

    fn on_http_server(&mut self, dev: &str, iface: usize, frame: &Frame, ip: &Ipv4, t: &Tcp) {
        let serves = self
            .devices
            .get(dev)
            .is_some_and(|d| !d.http_pages.is_empty());
        let ack = TcpFlags {
            ack: true,
            ..TcpFlags::default()
        };
        if !serves {
            self.trace_if(
                dev,
                iface,
                Direction::Drop,
                frame,
                "tcp-refused",
                vec![PORT_HTTP.to_string()],
            );
            if !t.flags.rst {
                let rst = TcpFlags {
                    rst: true,
                    ack: true,
                    ..TcpFlags::default()
                };
                self.tcp_reply(dev, ip, t, 0, t.seq.wrapping_add(1), rst, None);
            }
            return;
        }
        if t.flags.syn && !t.flags.ack {
            self.trace_if(
                dev,
                iface,
                Direction::In,
                frame,
                "tcp-syn-received",
                vec![ip.src.to_string()],
            );
            let isn = u32::try_from(self.rng.next_u64() % 1_000_000).unwrap_or(1);
            let synack = TcpFlags {
                syn: true,
                ack: true,
                ..TcpFlags::default()
            };
            self.tcp_reply(dev, ip, t, isn, t.seq.wrapping_add(1), synack, None);
            return;
        }
        if let Some(App::Http(Http::Get { path, .. })) = &t.app {
            let page = self.devices.get(dev).and_then(|d| {
                d.http_pages
                    .get(path)
                    .or_else(|| (path.is_empty()).then(|| d.http_pages.get("/")).flatten())
                    .cloned()
            });
            let (status, body) = page.map_or((404, NOT_FOUND_BODY.to_owned()), |b| (200, b));
            self.trace_if(
                dev,
                iface,
                Direction::In,
                frame,
                "http-get-served",
                vec![path.clone(), status.to_string()],
            );
            let len = u32::from(t.app.as_ref().map_or(0, App::len));
            self.tcp_reply(
                dev,
                ip,
                t,
                t.ack,
                t.seq.wrapping_add(len),
                ack,
                Some(App::Http(Http::Response { status, body })),
            );
            return;
        }
        if t.flags.fin {
            self.trace_if(dev, iface, Direction::In, frame, "tcp-fin-received", vec![]);
            let finack = TcpFlags {
                fin: true,
                ack: true,
                ..TcpFlags::default()
            };
            self.tcp_reply(dev, ip, t, t.ack, t.seq.wrapping_add(1), finack, None);
            return;
        }
        self.trace_if(dev, iface, Direction::In, frame, "tcp-ack-received", vec![]);
    }

    fn on_http_client(&mut self, dev: &str, iface: usize, frame: &Frame, ip: &Ipv4, t: &Tcp) {
        let Some(c) = self
            .devices
            .get(dev)
            .and_then(|d| d.tcp.get(&t.dst_port))
            .cloned()
        else {
            self.trace_if(
                dev,
                iface,
                Direction::Drop,
                frame,
                "tcp-no-conn",
                vec![t.dst_port.to_string()],
            );
            return;
        };
        if t.flags.rst {
            self.devices.get_mut(dev).map(|d| d.tcp.remove(&t.dst_port));
            self.trace_if(
                dev,
                iface,
                Direction::In,
                frame,
                "tcp-reset",
                vec![ip.src.to_string()],
            );
            self.browser_error(dev, &c.url, "refused");
            return;
        }
        let ack = TcpFlags {
            ack: true,
            ..TcpFlags::default()
        };
        if t.flags.syn && t.flags.ack && c.state == TcpState::SynSent {
            self.trace_if(
                dev,
                iface,
                Direction::In,
                frame,
                "tcp-established",
                vec![ip.src.to_string()],
            );
            let seq = c.seq.wrapping_add(1);
            let ackn = t.seq.wrapping_add(1);
            if let Some(cc) = self
                .devices
                .get_mut(dev)
                .and_then(|d| d.tcp.get_mut(&t.dst_port))
            {
                cc.state = TcpState::Established;
                cc.seq = seq;
                cc.ack = ackn;
            }
            // ACK del saludo y petición en el mismo segmento.
            let get = App::Http(Http::Get {
                host: c.host.clone(),
                path: c.path.clone(),
            });
            self.tcp_reply(dev, ip, t, seq, ackn, ack, Some(get));
            return;
        }
        if let Some(App::Http(Http::Response { status, body })) = &t.app {
            self.trace_if(
                dev,
                iface,
                Direction::In,
                frame,
                "http-response-received",
                vec![status.to_string()],
            );
            self.emit(Out::Browser {
                device: dev.to_owned(),
                url: c.url.clone(),
                status: Some(*status),
                body: Some(body.clone()),
                error: None,
            });
            if let Some(cc) = self
                .devices
                .get_mut(dev)
                .and_then(|d| d.tcp.get_mut(&t.dst_port))
            {
                cc.state = TcpState::Closing;
            }
            let fin = TcpFlags {
                fin: true,
                ack: true,
                ..TcpFlags::default()
            };
            let len = u32::from(t.app.as_ref().map_or(0, App::len));
            self.tcp_reply(dev, ip, t, t.ack, t.seq.wrapping_add(len), fin, None);
            return;
        }
        if t.flags.fin {
            self.devices.get_mut(dev).map(|d| d.tcp.remove(&t.dst_port));
            self.trace_if(dev, iface, Direction::In, frame, "tcp-closed", vec![]);
            return;
        }
        self.trace_if(dev, iface, Direction::In, frame, "tcp-ack-received", vec![]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(
            parse_url("http://web.lab"),
            Some(("web.lab".into(), "/".into()))
        );
        assert_eq!(
            parse_url("HTTP://Web.Lab:8080/a/b"),
            Some(("web.lab".into(), "/a/b".into()))
        );
        assert_eq!(
            parse_url("10.0.0.5/x"),
            Some(("10.0.0.5".into(), "/x".into()))
        );
        assert_eq!(parse_url("https://web.lab"), None);
        assert_eq!(parse_url("http://"), None);
        assert_eq!(parse_url("   "), None);
        assert_eq!(parse_url("a b"), None);
    }
}
