//! Tramas y paquetes que circulan por la simulación.

use std::net::Ipv4Addr;

use serde::Serialize;

use crate::addr::MacAddr;

pub const ETHERTYPE_IPV4: u16 = 0x0800;
pub const ETHERTYPE_ARP: u16 = 0x0806;
pub const TPID_8021Q: u16 = 0x8100;
pub const IPPROTO_ICMP: u8 = 1;
pub const IPPROTO_TCP: u8 = 6;
pub const IPPROTO_UDP: u8 = 17;
pub const IPPROTO_OSPF: u8 = 89;
/// Destino de las BPDU del árbol de expansión.
pub const MAC_STP: MacAddr = MacAddr([0x01, 0x80, 0xc2, 0x00, 0x00, 0x00]);
/// Grupo de routers `RIPv2`.
pub const IP_RIP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 9);
/// Grupo de todos los routers OSPF.
pub const IP_OSPF: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 5);
pub const PORT_RIP: u16 = 520;
/// Bytes de datos de un eco ICMP, como el ping de escritorio habitual.
pub const ECHO_DATA_BYTES: u16 = 32;

pub const PORT_DNS: u16 = 53;
pub const PORT_DHCP_SERVER: u16 = 67;
pub const PORT_DHCP_CLIENT: u16 = 68;
pub const PORT_HTTP: u16 = 80;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub src: MacAddr,
    pub dst: MacAddr,
    /// Etiqueta 802.1Q, si la trama va etiquetada por un trunk.
    pub vlan: Option<u16>,
    pub payload: L3,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum L3 {
    Arp(Arp),
    Ipv4(Ipv4),
    /// BPDU del árbol de expansión (LLC, sin IP).
    Bpdu(Bpdu),
    Ipv6(crate::packet5::Ipv6),
    /// LACPDU de un EtherChannel.
    Lacp(crate::packet5::Lacpdu),
    /// Gestión de 802.11 y EAPOL entre un cliente y su punto de acceso.
    Wlan(crate::packet5::Wlan),
}

/// Identificador de puente: prioridad y MAC. Menor es mejor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BridgeId {
    pub priority: u16,
    pub mac: MacAddr,
}

impl std::fmt::Display for BridgeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} / {}", self.priority, self.mac)
    }
}

/// Papel del puerto que envía la BPDU (solo en RSTP).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BpduRole {
    Root,
    Designated,
    Alternate,
}

/// BPDU de configuración (802.1D) o RST (802.1w).
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Bpdu {
    /// RST BPDU (versión 2); si no, BPDU de configuración clásica.
    pub rstp: bool,
    pub root: BridgeId,
    pub cost: u32,
    pub bridge: BridgeId,
    /// Prioridad (byte alto) y número (byte bajo) del puerto que envía.
    pub port: u16,
    pub role: BpduRole,
    pub proposal: bool,
    pub agreement: bool,
    pub tc: bool,
    pub learning: bool,
    pub forwarding: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArpOp {
    Request,
    Reply,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arp {
    pub op: ArpOp,
    pub sender_mac: MacAddr,
    pub sender_ip: Ipv4Addr,
    pub target_mac: MacAddr,
    pub target_ip: Ipv4Addr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ipv4 {
    pub src: Ipv4Addr,
    pub dst: Ipv4Addr,
    pub ttl: u8,
    pub id: u16,
    pub payload: IpPayload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IpPayload {
    Icmp(Icmp),
    Udp(Udp),
    Tcp(Tcp),
    Ospf(Ospf),
}

/// Enlace descrito en un LSA de router.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LsaLink {
    /// Adyacencia con otro router.
    Router { id: Ipv4Addr, cost: u32 },
    /// Red a la que se llega por este router.
    Stub {
        prefix: crate::addr6::NetPrefix,
        cost: u32,
    },
}

/// Tipo de LSA: de router (1, dentro del área) o de resumen (3, lo que un router frontera
/// de área anuncia de las demás áreas; aquí uno por router y área con todas sus redes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LsaKind {
    Router,
    Summary,
}

/// LSA: los enlaces de un router (o las redes que resume) y su número de secuencia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lsa {
    pub kind: LsaKind,
    pub router: Ipv4Addr,
    pub seq: u32,
    pub links: Vec<LsaLink>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OspfBody {
    Hello {
        mask_len: u8,
        hello_s: u16,
        dead_s: u16,
        priority: u8,
        dr: Ipv4Addr,
        bdr: Ipv4Addr,
        /// Vecinos que este router ya oye en el segmento.
        neighbors: Vec<Ipv4Addr>,
    },
    /// Actualización de estado de enlace con uno o varios LSA.
    Update { lsas: Vec<Lsa> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ospf {
    /// OSPFv3 (sobre IPv6).
    pub v3: bool,
    pub router_id: Ipv4Addr,
    pub area: u32,
    pub body: OspfBody,
}

/// Datos mínimos del paquete original que viajan dentro de un error ICMP.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quoted {
    pub src: Ipv4Addr,
    pub dst: Ipv4Addr,
    pub ident: u16,
    pub seq: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreachable {
    Net = 0,
    Host = 1,
    Port = 3,
    /// Filtrado por una ACL ("administratively prohibited").
    Admin = 13,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Icmp {
    EchoRequest { ident: u16, seq: u16 },
    EchoReply { ident: u16, seq: u16 },
    DestUnreachable { code: Unreachable, quoted: Quoted },
    TimeExceeded { quoted: Quoted },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Udp {
    pub src_port: u16,
    pub dst_port: u16,
    pub app: App,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
/// Banderas de la cabecera TCP (son bits del protocolo, no un estado).
#[allow(clippy::struct_excessive_bools)]
pub struct TcpFlags {
    pub syn: bool,
    pub ack: bool,
    pub fin: bool,
    pub rst: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tcp {
    pub src_port: u16,
    pub dst_port: u16,
    pub seq: u32,
    pub ack: u32,
    pub flags: TcpFlags,
    pub app: Option<App>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum App {
    Dhcp(Dhcp),
    Dns(Dns),
    Http(Http),
    Rip(Rip),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RipCommand {
    Request,
    Response,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RipRoute {
    pub prefix: crate::addr::Prefix,
    /// Saltos; 16 = inalcanzable.
    pub metric: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rip {
    pub command: RipCommand,
    pub routes: Vec<RipRoute>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DhcpOp {
    Discover,
    Offer,
    Request,
    Ack,
    Nak,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dhcp {
    pub op: DhcpOp,
    pub xid: u32,
    pub client_mac: MacAddr,
    /// Dirección ofrecida o asignada.
    pub yiaddr: Ipv4Addr,
    /// Relay que reenvió la petición (0.0.0.0 si no hubo).
    pub giaddr: Ipv4Addr,
    /// Servidor que ofrece (opción 54).
    pub server: Ipv4Addr,
    pub prefix_len: Option<u8>,
    pub router: Option<Ipv4Addr>,
    pub dns: Option<Ipv4Addr>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dns {
    pub id: u16,
    pub name: String,
    pub response: bool,
    /// Respuesta A; `None` en una respuesta significa "el nombre no existe".
    pub answer: Option<Ipv4Addr>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Http {
    Get { host: String, path: String },
    Response { status: u16, body: String },
}

/// Protocolo visible en la línea de tiempo y en los filtros (el de la capa más alta).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Arp,
    Icmp,
    Dhcp,
    Dns,
    Tcp,
    Http,
    Stp,
    Rip,
    Ospf,
    Icmpv6,
    Ndp,
    Lacp,
    Wlan,
}

/// Una capa del inspector. Las claves de campo son estables: la UI las traduce.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Layer {
    pub osi: u8,
    pub name: &'static str,
    pub fields: Vec<(&'static str, String)>,
}

impl App {
    fn protocol(&self) -> Protocol {
        match self {
            Self::Dhcp(_) => Protocol::Dhcp,
            Self::Dns(_) => Protocol::Dns,
            Self::Http(_) => Protocol::Http,
            Self::Rip(_) => Protocol::Rip,
        }
    }

    pub(crate) fn len(&self) -> u16 {
        match self {
            Self::Dhcp(_) => 300,
            Self::Dns(d) => {
                12 + u16::try_from(d.name.len()).unwrap_or(255)
                    + if d.answer.is_some() { 16 } else { 4 }
            }
            Self::Http(Http::Get { host, path }) => {
                u16::try_from(30 + host.len() + path.len()).unwrap_or(u16::MAX)
            }
            Self::Http(Http::Response { body, .. }) => {
                u16::try_from(60 + body.len()).unwrap_or(u16::MAX)
            }
            Self::Rip(r) => u16::try_from(4 + 20 * r.routes.len()).unwrap_or(u16::MAX),
        }
    }

    fn layer(&self) -> Layer {
        match self {
            Self::Dhcp(d) => {
                let op = match d.op {
                    DhcpOp::Discover => "discover",
                    DhcpOp::Offer => "offer",
                    DhcpOp::Request => "request",
                    DhcpOp::Ack => "ack",
                    DhcpOp::Nak => "nak",
                };
                let mut fields = vec![
                    ("dhcpType", op.to_owned()),
                    ("xid", format!("0x{:08x}", d.xid)),
                    ("clientMac", d.client_mac.to_string()),
                ];
                if !d.yiaddr.is_unspecified() {
                    fields.push(("yourIp", d.yiaddr.to_string()));
                }
                if !d.giaddr.is_unspecified() {
                    fields.push(("relayIp", d.giaddr.to_string()));
                }
                if !d.server.is_unspecified() {
                    fields.push(("serverId", d.server.to_string()));
                }
                if let Some(l) = d.prefix_len {
                    fields.push(("mask", crate::addr::len_to_mask(l).to_string()));
                }
                if let Some(r) = d.router {
                    fields.push(("router", r.to_string()));
                }
                if let Some(s) = d.dns {
                    fields.push(("dnsServer", s.to_string()));
                }
                Layer {
                    osi: 7,
                    name: "DHCP",
                    fields,
                }
            }
            Self::Dns(d) => {
                let mut fields = vec![
                    ("dnsId", d.id.to_string()),
                    (
                        "dnsKind",
                        if d.response { "response" } else { "query" }.to_owned(),
                    ),
                    ("dnsName", d.name.clone()),
                ];
                if d.response {
                    fields.push((
                        "dnsAnswer",
                        d.answer
                            .map_or_else(|| "NXDOMAIN".to_owned(), |a| a.to_string()),
                    ));
                }
                Layer {
                    osi: 7,
                    name: "DNS",
                    fields,
                }
            }
            Self::Http(Http::Get { host, path }) => Layer {
                osi: 7,
                name: "HTTP",
                fields: vec![
                    ("httpRequest", format!("GET {path}")),
                    ("httpHost", host.clone()),
                ],
            },
            Self::Http(Http::Response { status, body }) => Layer {
                osi: 7,
                name: "HTTP",
                fields: vec![
                    ("httpStatus", status.to_string()),
                    ("httpLength", body.len().to_string()),
                ],
            },
            Self::Rip(r) => Layer {
                osi: 7,
                name: "RIPv2",
                fields: vec![
                    (
                        "ripCommand",
                        match r.command {
                            RipCommand::Request => "request",
                            RipCommand::Response => "response",
                        }
                        .to_owned(),
                    ),
                    (
                        "ripRoutes",
                        r.routes
                            .iter()
                            .map(|x| format!("{} ({})", x.prefix, x.metric))
                            .collect::<Vec<_>>()
                            .join(", "),
                    ),
                ],
            },
        }
    }
}

impl Frame {
    pub fn protocol(&self) -> Protocol {
        match &self.payload {
            L3::Arp(_) => Protocol::Arp,
            L3::Ipv4(ip) => match &ip.payload {
                IpPayload::Icmp(_) => Protocol::Icmp,
                IpPayload::Udp(u) => u.app.protocol(),
                IpPayload::Tcp(t) => t.app.as_ref().map_or(Protocol::Tcp, App::protocol),
                IpPayload::Ospf(_) => Protocol::Ospf,
            },
            L3::Bpdu(_) => Protocol::Stp,
            L3::Ipv6(ip) => match &ip.payload {
                crate::packet5::Ip6Payload::Icmp6(i) if i.is_nd() => Protocol::Ndp,
                crate::packet5::Ip6Payload::Icmp6(_) => Protocol::Icmpv6,
                crate::packet5::Ip6Payload::Ospf(_) => Protocol::Ospf,
            },
            L3::Lacp(_) => Protocol::Lacp,
            L3::Wlan(_) => Protocol::Wlan,
        }
    }

    pub fn ethertype(&self) -> u16 {
        match &self.payload {
            L3::Arp(_) => ETHERTYPE_ARP,
            L3::Ipv4(_) => ETHERTYPE_IPV4,
            // 802.3 con LLC: el campo lleva la longitud de la BPDU.
            L3::Bpdu(b) => b.len(),
            L3::Ipv6(_) => crate::packet5::ETHERTYPE_IPV6,
            L3::Lacp(_) => crate::packet5::ETHERTYPE_SLOW,
            L3::Wlan(w) if w.is_eapol() => crate::packet5::ETHERTYPE_EAPOL,
            // Las tramas de gestión de 802.11 no llevan tipo: se muestra su longitud.
            L3::Wlan(w) => w.len(),
        }
    }

    /// Tamaño en bytes en el cable (cabecera Ethernet + 802.1Q + carga, mínimo 64).
    pub fn wire_len(&self) -> u16 {
        let payload = match &self.payload {
            L3::Arp(_) => 28,
            L3::Ipv4(ip) => 20u16.saturating_add(ip.payload.len()),
            L3::Bpdu(b) => b.len(),
            L3::Ipv6(ip) => ip.len(),
            L3::Lacp(_) => 110,
            L3::Wlan(w) => w.len(),
        };
        let tag = if self.vlan.is_some() { 4 } else { 0 };
        (14u16 + tag)
            .saturating_add(payload)
            .saturating_add(4)
            .max(64)
    }

    /// Desglose por capas OSI para el inspector.
    #[allow(clippy::too_many_lines)]
    pub fn layers(&self) -> Vec<Layer> {
        let mut eth = vec![
            ("dstMac", self.dst.to_string()),
            ("srcMac", self.src.to_string()),
        ];
        if let Some(v) = self.vlan {
            eth.push(("vlanTag", format!("0x{TPID_8021Q:04x} · VLAN {v}")));
        }
        let llc = matches!(self.payload, L3::Bpdu(_));
        let mgmt = matches!(&self.payload, L3::Wlan(w) if !w.is_eapol());
        if llc {
            eth.push(("etherType", format!("{} (802.3 LLC)", self.ethertype())));
        } else if mgmt {
            eth.push(("etherType", format!("{} (802.11)", self.ethertype())));
        } else {
            eth.push(("etherType", format!("0x{:04x}", self.ethertype())));
        }
        eth.push(("length", self.wire_len().to_string()));
        let mut out = vec![Layer {
            osi: 2,
            name: if llc {
                "Ethernet 802.3"
            } else if mgmt {
                "802.11 MAC"
            } else {
                "Ethernet II"
            },
            fields: eth,
        }];
        match &self.payload {
            L3::Arp(a) => out.push(Layer {
                osi: 3,
                name: "ARP",
                fields: vec![
                    (
                        "operation",
                        match a.op {
                            ArpOp::Request => "request".into(),
                            ArpOp::Reply => "reply".into(),
                        },
                    ),
                    ("senderMac", a.sender_mac.to_string()),
                    ("senderIp", a.sender_ip.to_string()),
                    ("targetMac", a.target_mac.to_string()),
                    ("targetIp", a.target_ip.to_string()),
                ],
            }),
            L3::Bpdu(b) => out.push(b.layer()),
            L3::Ipv6(ip) => ip.layers(&mut out),
            L3::Lacp(l) => out.push(l.layer()),
            L3::Wlan(w) => out.push(w.layer()),
            L3::Ipv4(ip) => {
                let proto = match ip.payload {
                    IpPayload::Icmp(_) => format!("{IPPROTO_ICMP} (ICMP)"),
                    IpPayload::Udp(_) => format!("{IPPROTO_UDP} (UDP)"),
                    IpPayload::Tcp(_) => format!("{IPPROTO_TCP} (TCP)"),
                    IpPayload::Ospf(_) => format!("{IPPROTO_OSPF} (OSPF)"),
                };
                out.push(Layer {
                    osi: 3,
                    name: "IPv4",
                    fields: vec![
                        ("srcIp", ip.src.to_string()),
                        ("dstIp", ip.dst.to_string()),
                        ("ttl", ip.ttl.to_string()),
                        ("protocol", proto),
                        ("id", ip.id.to_string()),
                    ],
                });
                match &ip.payload {
                    IpPayload::Icmp(i) => out.push(i.layer()),
                    IpPayload::Ospf(o) => out.push(o.layer()),
                    IpPayload::Udp(u) => {
                        out.push(Layer {
                            osi: 4,
                            name: "UDP",
                            fields: vec![
                                ("srcPort", u.src_port.to_string()),
                                ("dstPort", u.dst_port.to_string()),
                            ],
                        });
                        out.push(u.app.layer());
                    }
                    IpPayload::Tcp(t) => {
                        let mut flags = Vec::new();
                        if t.flags.syn {
                            flags.push("SYN");
                        }
                        if t.flags.ack {
                            flags.push("ACK");
                        }
                        if t.flags.fin {
                            flags.push("FIN");
                        }
                        if t.flags.rst {
                            flags.push("RST");
                        }
                        out.push(Layer {
                            osi: 4,
                            name: "TCP",
                            fields: vec![
                                ("srcPort", t.src_port.to_string()),
                                ("dstPort", t.dst_port.to_string()),
                                ("tcpFlags", flags.join(", ")),
                                ("tcpSeq", t.seq.to_string()),
                                ("tcpAck", t.ack.to_string()),
                            ],
                        });
                        if let Some(app) = &t.app {
                            out.push(app.layer());
                        }
                    }
                }
            }
        }
        out
    }
}

impl IpPayload {
    fn len(&self) -> u16 {
        match self {
            Self::Icmp(i) => i.len(),
            Self::Udp(u) => 8u16.saturating_add(u.app.len()),
            Self::Tcp(t) => 20u16.saturating_add(t.app.as_ref().map_or(0, App::len)),
            Self::Ospf(o) => o.len(),
        }
    }
}

impl Bpdu {
    /// Bytes de la BPDU con su cabecera LLC.
    fn len(&self) -> u16 {
        if self.rstp { 39 } else { 38 }
    }

    fn layer(&self) -> Layer {
        let mut flags = Vec::new();
        if self.proposal {
            flags.push("proposal");
        }
        if self.agreement {
            flags.push("agreement");
        }
        if self.tc {
            flags.push("TC");
        }
        if self.learning {
            flags.push("learning");
        }
        if self.forwarding {
            flags.push("forwarding");
        }
        let mut fields = vec![
            (
                "stpVersion",
                if self.rstp {
                    "802.1w (RSTP)"
                } else {
                    "802.1D (STP)"
                }
                .to_owned(),
            ),
            ("stpRoot", self.root.to_string()),
            ("stpCost", self.cost.to_string()),
            ("stpBridge", self.bridge.to_string()),
            (
                "stpPort",
                format!("{}.{}", self.port >> 8, self.port & 0xff),
            ),
        ];
        if self.rstp {
            fields.push((
                "stpRole",
                match self.role {
                    BpduRole::Root => "root",
                    BpduRole::Designated => "designated",
                    BpduRole::Alternate => "alternate",
                }
                .to_owned(),
            ));
        }
        fields.push(("stpFlags", flags.join(", ")));
        Layer {
            osi: 2,
            name: "STP",
            fields,
        }
    }
}

impl Ospf {
    pub(crate) fn len(&self) -> u16 {
        match &self.body {
            OspfBody::Hello { neighbors, .. } => {
                u16::try_from(44 + 4 * neighbors.len()).unwrap_or(u16::MAX)
            }
            OspfBody::Update { lsas } => {
                let per_link = if self.v3 { 24 } else { 12 };
                u16::try_from(
                    28 + lsas
                        .iter()
                        .map(|l| 24 + per_link * l.links.len())
                        .sum::<usize>(),
                )
                .unwrap_or(u16::MAX)
            }
        }
    }

    pub(crate) fn layer(&self) -> Layer {
        let mut fields = vec![
            ("routerId", self.router_id.to_string()),
            ("ospfArea", self.area.to_string()),
        ];
        match &self.body {
            OspfBody::Hello {
                hello_s,
                dead_s,
                dr,
                neighbors,
                ..
            } => {
                fields.insert(0, ("ospfType", "1 (hello)".to_owned()));
                fields.push(("ospfTimers", format!("{hello_s} / {dead_s} s")));
                fields.push(("ospfDr", dr.to_string()));
                fields.push((
                    "ospfNeighbors",
                    neighbors
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", "),
                ));
            }
            OspfBody::Update { lsas } => {
                fields.insert(0, ("ospfType", "4 (LS update)".to_owned()));
                fields.push((
                    "ospfLsas",
                    lsas.iter()
                        .map(|l| {
                            let kind = match l.kind {
                                LsaKind::Router => "router",
                                LsaKind::Summary => "summary",
                            };
                            format!("{kind} {} #{}", l.router, l.seq)
                        })
                        .collect::<Vec<_>>()
                        .join(", "),
                ));
            }
        }
        Layer {
            osi: 3,
            name: if self.v3 { "OSPFv3" } else { "OSPF" },
            fields,
        }
    }
}

impl Icmp {
    fn len(&self) -> u16 {
        match self {
            Self::EchoRequest { .. } | Self::EchoReply { .. } => 8 + ECHO_DATA_BYTES,
            Self::DestUnreachable { .. } | Self::TimeExceeded { .. } => 8 + 28,
        }
    }

    pub fn type_code(&self) -> (u8, u8) {
        match self {
            Self::EchoReply { .. } => (0, 0),
            Self::DestUnreachable { code, .. } => (3, *code as u8),
            Self::EchoRequest { .. } => (8, 0),
            Self::TimeExceeded { .. } => (11, 0),
        }
    }

    pub fn is_error(&self) -> bool {
        matches!(
            self,
            Self::DestUnreachable { .. } | Self::TimeExceeded { .. }
        )
    }

    fn layer(&self) -> Layer {
        let (t, c) = self.type_code();
        let kind = match self {
            Self::EchoRequest { .. } => "echo-request",
            Self::EchoReply { .. } => "echo-reply",
            Self::DestUnreachable { .. } => "dest-unreachable",
            Self::TimeExceeded { .. } => "time-exceeded",
        };
        let mut fields = vec![
            ("icmpType", format!("{t} ({kind})")),
            ("icmpCode", c.to_string()),
        ];
        match self {
            Self::EchoRequest { ident, seq } | Self::EchoReply { ident, seq } => {
                fields.push(("ident", ident.to_string()));
                fields.push(("seq", seq.to_string()));
            }
            Self::DestUnreachable { quoted, .. } | Self::TimeExceeded { quoted } => {
                fields.push(("quotedSrc", quoted.src.to_string()));
                fields.push(("quotedDst", quoted.dst.to_string()));
            }
        }
        Layer {
            osi: 3,
            name: "ICMP",
            fields,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().expect("ip")
    }

    fn ipv4(payload: IpPayload) -> Frame {
        Frame {
            src: MacAddr::ZERO,
            dst: MacAddr::BROADCAST,
            vlan: None,
            payload: L3::Ipv4(Ipv4 {
                src: ip("1.1.1.1"),
                dst: ip("2.2.2.2"),
                ttl: 64,
                id: 1,
                payload,
            }),
        }
    }

    #[test]
    fn arp_layers() {
        let f = Frame {
            src: MacAddr([2, 0, 0, 0, 0, 1]),
            dst: MacAddr::BROADCAST,
            vlan: None,
            payload: L3::Arp(Arp {
                op: ArpOp::Request,
                sender_mac: MacAddr([2, 0, 0, 0, 0, 1]),
                sender_ip: ip("10.0.0.1"),
                target_mac: MacAddr::ZERO,
                target_ip: ip("10.0.0.2"),
            }),
        };
        assert_eq!(f.protocol(), Protocol::Arp);
        assert_eq!(f.wire_len(), 64);
        let l = f.layers();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].fields[2].1, "0x0806");
        assert_eq!(l[1].fields[0].1, "request");
    }

    #[test]
    fn vlan_tag_shows_in_layers_and_length() {
        let mut f = ipv4(IpPayload::Icmp(Icmp::EchoRequest { ident: 1, seq: 2 }));
        let untagged = f.wire_len();
        f.vlan = Some(10);
        assert_eq!(f.wire_len(), untagged + 4);
        assert_eq!(
            f.layers()[0].fields[2],
            ("vlanTag", "0x8100 · VLAN 10".to_owned())
        );
    }

    #[test]
    fn icmp_layers_and_codes() {
        let echo = ipv4(IpPayload::Icmp(Icmp::EchoRequest { ident: 1, seq: 2 }));
        assert_eq!(echo.protocol(), Protocol::Icmp);
        assert_eq!(echo.wire_len(), 14 + 20 + 40 + 4);
        let l = echo.layers();
        assert_eq!(l.len(), 3);
        assert_eq!(l[2].fields[0].1, "8 (echo-request)");
        let q = Quoted {
            src: ip("1.1.1.1"),
            dst: ip("2.2.2.2"),
            ident: 1,
            seq: 2,
        };
        assert_eq!(
            Icmp::DestUnreachable {
                code: Unreachable::Host,
                quoted: q
            }
            .type_code(),
            (3, 1)
        );
        assert_eq!(
            Icmp::DestUnreachable {
                code: Unreachable::Port,
                quoted: q
            }
            .type_code(),
            (3, 3)
        );
        assert_eq!(Icmp::TimeExceeded { quoted: q }.type_code(), (11, 0));
        assert_eq!(Icmp::EchoReply { ident: 0, seq: 0 }.type_code(), (0, 0));
        assert!(Icmp::TimeExceeded { quoted: q }.is_error());
        assert_eq!(
            Icmp::TimeExceeded { quoted: q }.layer().fields[2].1,
            "1.1.1.1"
        );
    }

    #[test]
    fn udp_apps_layers() {
        let dhcp = ipv4(IpPayload::Udp(Udp {
            src_port: PORT_DHCP_SERVER,
            dst_port: PORT_DHCP_CLIENT,
            app: App::Dhcp(Dhcp {
                op: DhcpOp::Offer,
                xid: 0xabc,
                client_mac: MacAddr([2, 0, 0, 0, 0, 9]),
                yiaddr: ip("10.0.0.50"),
                giaddr: ip("10.0.0.1"),
                server: ip("10.0.0.1"),
                prefix_len: Some(24),
                router: Some(ip("10.0.0.1")),
                dns: Some(ip("10.0.0.2")),
            }),
        }));
        assert_eq!(dhcp.protocol(), Protocol::Dhcp);
        let l = dhcp.layers();
        assert_eq!(
            l.iter().map(|x| x.osi).collect::<Vec<_>>(),
            vec![2, 3, 4, 7]
        );
        assert!(l[3].fields.contains(&("mask", "255.255.255.0".into())));
        assert!(l[3].fields.contains(&("relayIp", "10.0.0.1".into())));

        let nx = ipv4(IpPayload::Udp(Udp {
            src_port: PORT_DNS,
            dst_port: 50_000,
            app: App::Dns(Dns {
                id: 7,
                name: "web.lab".into(),
                response: true,
                answer: None,
            }),
        }));
        assert_eq!(nx.protocol(), Protocol::Dns);
        assert!(
            nx.layers()[3]
                .fields
                .contains(&("dnsAnswer", "NXDOMAIN".into()))
        );
    }

    #[test]
    fn tcp_and_http_layers() {
        let syn = ipv4(IpPayload::Tcp(Tcp {
            src_port: 50_000,
            dst_port: PORT_HTTP,
            seq: 100,
            ack: 0,
            flags: TcpFlags {
                syn: true,
                ..TcpFlags::default()
            },
            app: None,
        }));
        assert_eq!(syn.protocol(), Protocol::Tcp);
        assert_eq!(syn.layers()[2].fields[2].1, "SYN");
        let get = ipv4(IpPayload::Tcp(Tcp {
            src_port: 50_000,
            dst_port: PORT_HTTP,
            seq: 101,
            ack: 501,
            flags: TcpFlags {
                ack: true,
                fin: true,
                rst: true,
                ..TcpFlags::default()
            },
            app: Some(App::Http(Http::Get {
                host: "web.lab".into(),
                path: "/".into(),
            })),
        }));
        assert_eq!(get.protocol(), Protocol::Http);
        let l = get.layers();
        assert_eq!(l[2].fields[2].1, "ACK, FIN, RST");
        assert_eq!(l[3].fields[0].1, "GET /");
        let resp = App::Http(Http::Response {
            status: 200,
            body: "hola".into(),
        });
        assert_eq!(resp.layer().fields[1].1, "4");
        assert!(resp.len() > 60);
    }
}
