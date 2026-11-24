//! Estado en tiempo de ejecución de cada dispositivo, derivado del documento.

use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;

use netsim_schema::{
    Device, DeviceConfig, DeviceKind, Ipv4Config, PortMedia, SwitchportConfig, SwitchportMode,
};

use crate::SimTime;
use crate::addr::{IfaceAddr, MacAddr, Prefix, mask_to_len, parse_ipv4};
use crate::cli::Mode;
use crate::packet::Ipv4;

/// Comportamiento de red del dispositivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// PC, portátil o servidor: una pila IP con puerta de enlace.
    Host,
    /// Conmutador. Con `l3`, puede enrutar entre sus SVI (`ip routing`).
    Switch { l3: bool },
    /// Router: enruta entre interfaces y subinterfaces.
    Router,
    /// Dispositivos aún sin modelo de red (fases posteriores): no procesan tráfico.
    Inert,
}

impl Role {
    pub fn of(kind: DeviceKind) -> Self {
        match kind {
            DeviceKind::Pc | DeviceKind::Laptop | DeviceKind::Server => Self::Host,
            DeviceKind::SwitchL2 => Self::Switch { l3: false },
            DeviceKind::SwitchL3 => Self::Switch { l3: true },
            DeviceKind::Router => Self::Router,
            DeviceKind::Ap | DeviceKind::Firewall | DeviceKind::Cloud => Self::Inert,
        }
    }

    pub fn is_switch(self) -> bool {
        matches!(self, Self::Switch { .. })
    }

    /// Clase de cableado: los conmutadores cruzan pares internamente (MDI-X).
    pub fn is_mdix(self) -> bool {
        self.is_switch()
    }

    pub fn default_ttl(self) -> u8 {
        if matches!(self, Self::Router | Self::Switch { .. }) {
            255
        } else {
            128
        }
    }
}

/// Configuración efectiva de un puerto de switch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switchport {
    pub trunk: bool,
    pub access_vlan: u16,
    pub native_vlan: u16,
    /// `None` = todas permitidas.
    pub allowed: Option<BTreeSet<u16>>,
}

impl Switchport {
    fn from_cfg(c: Option<&SwitchportConfig>) -> Self {
        let c = c.cloned().unwrap_or_default();
        Self {
            trunk: c.mode == SwitchportMode::Trunk,
            access_vlan: c.access_vlan,
            native_vlan: c.native_vlan,
            allowed: (!c.allowed_vlans.is_empty()).then(|| c.allowed_vlans.into_iter().collect()),
        }
    }

    /// ¿Transporta este puerto la VLAN `v`?
    pub fn carries(&self, v: u16) -> bool {
        if self.trunk {
            self.allowed.as_ref().is_none_or(|a| a.contains(&v))
        } else {
            self.access_vlan == v
        }
    }
}

#[derive(Clone, Debug)]
pub struct PortRt {
    pub id: String,
    pub name: String,
    pub mac: MacAddr,
    pub media: PortMedia,
    pub shutdown: bool,
    pub sw: Switchport,
}

/// Dónde vive una interfaz de capa 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum L3Kind {
    /// Sobre un puerto físico, sin etiqueta.
    Phys(usize),
    /// Subinterfaz de router: etiqueta 802.1Q sobre un puerto.
    Sub { port: usize, vlan: u16 },
    /// Interfaz de VLAN de un switch.
    Svi(u16),
}

#[derive(Clone, Debug)]
pub struct L3If {
    pub name: String,
    pub kind: L3Kind,
    pub mac: MacAddr,
    pub shutdown: bool,
    pub addr: Option<IfaceAddr>,
    /// Obtiene su dirección por DHCP.
    pub dhcp: bool,
    pub helper: Option<Ipv4Addr>,
    /// Enlace punto a punto (serial): no hay ARP.
    pub p2p: bool,
    pub acl_in: Option<String>,
    pub acl_out: Option<String>,
    pub nat: Option<netsim_schema::NatSide>,
}

#[derive(Clone, Debug)]
pub struct StaticRouteRt {
    pub prefix: Prefix,
    pub next_hop: Option<Ipv4Addr>,
    /// Interfaz de salida (índice en `l3`).
    pub exit: Option<usize>,
    pub distance: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct ArpEntry {
    pub mac: MacAddr,
    pub iface: usize,
    pub learned: SimTime,
}

#[derive(Clone, Copy, Debug)]
pub struct MacEntry {
    pub port: usize,
    pub learned: SimTime,
}

#[derive(Clone, Debug)]
pub struct Pending {
    pub iface: usize,
    pub packets: Vec<Ipv4>,
    pub attempts: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PingStyle {
    /// Formato de escritorio: una línea por respuesta y resumen final.
    Host,
    /// Formato de equipo de red: un carácter por eco.
    Router,
}

#[derive(Clone, Debug)]
pub struct PingJob {
    pub job: u64,
    pub style: PingStyle,
    pub target: Ipv4Addr,
    pub ident: u16,
    pub count: u16,
    pub next_seq: u16,
    pub received: u16,
    pub rtts_ns: Vec<u64>,
    pub outstanding: BTreeMap<u16, SimTime>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolRt {
    pub name: String,
    pub prefix: Prefix,
    pub router: Option<Ipv4Addr>,
    pub dns: Option<Ipv4Addr>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DhcpState {
    Selecting,
    Requesting,
    Bound,
}

/// Cliente DHCP de una interfaz.
#[derive(Clone, Debug)]
pub struct DhcpClient {
    pub state: DhcpState,
    pub xid: u32,
    pub attempts: u8,
    pub server: Ipv4Addr,
    pub offered: Ipv4Addr,
    pub gateway: Option<Ipv4Addr>,
    pub dns: Option<Ipv4Addr>,
    /// Consola que pidió `ipconfig /renew` y espera el resultado.
    pub notify: bool,
}

#[derive(Clone, Debug)]
pub struct Lease {
    pub ip: Ipv4Addr,
    pub pool: String,
}

/// Qué hacer cuando termine una resolución DNS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AfterResolve {
    Ping { count: u16, style: PingStyle },
    Browse { url: String, path: String },
    Lookup,
}

#[derive(Clone, Debug)]
pub struct ResolveJob {
    pub name: String,
    pub then: AfterResolve,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TcpState {
    SynSent,
    Established,
    Closing,
}

/// Conexión TCP del navegador (cliente).
#[derive(Clone, Debug)]
pub struct TcpClient {
    pub host: String,
    pub path: String,
    pub url: String,
    pub state: TcpState,
    pub seq: u32,
    pub ack: u32,
}

pub const ARP_TTL: SimTime = SimTime::from_secs(300);
pub const MAC_TTL: SimTime = SimTime::from_secs(300);
pub const EPHEMERAL_START: u16 = 49_152;

#[derive(Clone, Debug)]
pub struct DeviceRt {
    pub id: String,
    pub role: Role,
    pub powered: bool,
    pub ports: Vec<PortRt>,
    pub port_index: BTreeMap<String, usize>,
    pub l3: Vec<L3If>,
    pub routes: Vec<StaticRouteRt>,
    /// Reenvía paquetes entre interfaces.
    pub ip_routing: bool,
    pub vlans: BTreeMap<u16, String>,
    pub pools: Vec<PoolRt>,
    pub excluded: Vec<(Ipv4Addr, Ipv4Addr)>,
    pub dns_records: BTreeMap<String, Ipv4Addr>,
    pub http_pages: BTreeMap<String, String>,
    /// Copia del dispositivo en el documento; la CLI la modifica y la reenvía a la UI.
    pub schema: Device,
    pub arp: BTreeMap<Ipv4Addr, ArpEntry>,
    pub mac_table: BTreeMap<(u16, MacAddr), MacEntry>,
    pub pending: BTreeMap<Ipv4Addr, Pending>,
    pub mode: Mode,
    pub ping: Option<PingJob>,
    pub dhcp_clients: BTreeMap<usize, DhcpClient>,
    pub leases: BTreeMap<MacAddr, Lease>,
    pub resolves: BTreeMap<u16, ResolveJob>,
    pub tcp: BTreeMap<u16, TcpClient>,
    pub next_ip_id: u16,
    pub next_ident: u16,
    pub next_port: u16,
    /// Árbol de expansión (solo switches).
    pub stp: Option<crate::stp::StpBridge>,
    pub rip: Option<crate::routing::RipRt>,
    pub ospf: Option<crate::routing::OspfRt>,
    /// Rutas aprendidas por RIP y OSPF.
    pub dyn_routes: Vec<crate::routing::DynRoute>,
    /// Listas de acceso por nombre.
    pub acls: BTreeMap<String, crate::acl::AclRt>,
    pub nat: Option<crate::nat::NatRt>,
}

fn iface_addr(cfg: Option<&Ipv4Config>) -> Option<IfaceAddr> {
    match cfg? {
        Ipv4Config::Static {
            address,
            prefix_length,
        } => {
            let ip = parse_ipv4(address)?;
            (*prefix_length <= 32).then_some(IfaceAddr {
                ip,
                len: *prefix_length,
            })
        }
        Ipv4Config::Dhcp => None,
    }
}

fn is_dhcp(cfg: Option<&Ipv4Config>) -> bool {
    matches!(cfg, Some(Ipv4Config::Dhcp))
}

/// MAC de una interfaz virtual: la del primer puerto con el último byte desplazado.
fn virtual_mac(base: MacAddr, salt: u16) -> MacAddr {
    let mut m = base.0;
    let [hi, lo] = salt.to_be_bytes();
    m[4] ^= hi;
    m[5] = m[5].wrapping_add(lo).wrapping_add(0x80);
    MacAddr(m)
}

impl DeviceRt {
    /// Construye el estado a partir del documento. Si `prev` es el mismo dispositivo,
    /// conserva las tablas dinámicas y las direcciones obtenidas por DHCP.
    #[allow(clippy::too_many_lines)]
    pub fn from_schema(d: &Device, prev: Option<Self>) -> Self {
        let role = Role::of(d.kind);
        let cfg = &d.config;
        let mut port_index = BTreeMap::new();
        let ports: Vec<PortRt> = d
            .ports
            .iter()
            .enumerate()
            .map(|(i, p)| {
                port_index.insert(p.id.clone(), i);
                let c = cfg.interfaces.get(&p.id);
                PortRt {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    mac: MacAddr::parse(&p.mac).unwrap_or_default(),
                    media: p.media,
                    // Sin configuración explícita: los routers arrancan apagados, como el
                    // hardware real; el resto, encendido.
                    shutdown: c.map_or(role == Role::Router, |c| c.shutdown),
                    sw: Switchport::from_cfg(c.and_then(|c| c.switchport.as_ref())),
                }
            })
            .collect();
        let base_mac = ports.first().map_or(MacAddr::ZERO, |p| p.mac);

        let mut l3 = Vec::new();
        match role {
            Role::Host | Role::Router => {
                for (i, p) in ports.iter().enumerate() {
                    let c = cfg.interfaces.get(&p.id);
                    let ipv4 = c.and_then(|c| c.ipv4.as_ref());
                    l3.push(L3If {
                        name: p.name.clone(),
                        kind: L3Kind::Phys(i),
                        mac: p.mac,
                        shutdown: false,
                        addr: iface_addr(ipv4),
                        dhcp: is_dhcp(ipv4),
                        helper: c
                            .and_then(|c| c.helper_address.as_deref())
                            .and_then(parse_ipv4),
                        p2p: p.media == PortMedia::Serial,
                        acl_in: c.and_then(|c| c.acl_in.clone()),
                        acl_out: c.and_then(|c| c.acl_out.clone()),
                        nat: c.and_then(|c| c.nat),
                    });
                }
                if role == Role::Router {
                    for s in &cfg.subinterfaces {
                        let Some(&port) = port_index.get(&s.parent) else {
                            continue;
                        };
                        if s.vlan == 0 {
                            continue;
                        }
                        l3.push(L3If {
                            name: s.id.clone(),
                            kind: L3Kind::Sub { port, vlan: s.vlan },
                            mac: ports[port].mac,
                            shutdown: s.shutdown,
                            addr: iface_addr(s.ipv4.as_ref()),
                            dhcp: false,
                            helper: s.helper_address.as_deref().and_then(parse_ipv4),
                            p2p: false,
                            acl_in: s.acl_in.clone(),
                            acl_out: s.acl_out.clone(),
                            nat: s.nat,
                        });
                    }
                }
            }
            Role::Switch { .. } => {
                for s in &cfg.vlan_interfaces {
                    l3.push(L3If {
                        name: format!("vlan{}", s.vlan),
                        kind: L3Kind::Svi(s.vlan),
                        mac: virtual_mac(base_mac, s.vlan),
                        shutdown: s.shutdown,
                        addr: iface_addr(s.ipv4.as_ref()),
                        dhcp: false,
                        helper: s.helper_address.as_deref().and_then(parse_ipv4),
                        p2p: false,
                        acl_in: s.acl_in.clone(),
                        acl_out: s.acl_out.clone(),
                        nat: s.nat,
                    });
                }
            }
            Role::Inert => {}
        }
        let l3_by_name: BTreeMap<String, usize> = l3
            .iter()
            .enumerate()
            .map(|(i, x)| (x.name.clone(), i))
            .collect();

        let routes = cfg
            .static_routes
            .iter()
            .filter_map(|r| {
                Some(StaticRouteRt {
                    prefix: Prefix::parse_cidr(&r.prefix)?,
                    next_hop: r.next_hop.as_deref().and_then(parse_ipv4),
                    exit: r
                        .exit_port
                        .as_ref()
                        .and_then(|p| l3_by_name.get(p).copied()),
                    distance: r.distance.unwrap_or(1),
                })
            })
            .filter(|r| r.next_hop.is_some() || r.exit.is_some())
            .collect();

        let mut vlans: BTreeMap<u16, String> =
            cfg.vlans.iter().map(|v| (v.id, v.name.clone())).collect();
        if role.is_switch() {
            vlans.entry(1).or_insert_with(|| "default".to_owned());
        }

        let pools = cfg
            .dhcp_pools
            .iter()
            .filter_map(|p| {
                Some(PoolRt {
                    name: p.name.clone(),
                    prefix: Prefix::parse_cidr(p.network.as_deref()?)?,
                    router: p.default_router.as_deref().and_then(parse_ipv4),
                    dns: p.dns_server.as_deref().and_then(parse_ipv4),
                })
            })
            .collect();
        let excluded = cfg
            .dhcp_excluded
            .iter()
            .filter_map(|r| {
                let a = parse_ipv4(&r.start)?;
                let b = parse_ipv4(&r.end).unwrap_or(a);
                Some(if a <= b { (a, b) } else { (b, a) })
            })
            .collect();

        let mut rt = Self {
            id: d.id.clone(),
            role,
            powered: d.powered,
            ports,
            port_index,
            l3,
            routes,
            ip_routing: match role {
                Role::Router => true,
                Role::Switch { l3: true } => cfg.ip_routing,
                _ => false,
            },
            vlans,
            pools,
            excluded,
            dns_records: cfg
                .dns_records
                .iter()
                .filter_map(|r| Some((r.name.to_ascii_lowercase(), parse_ipv4(&r.address)?)))
                .collect(),
            http_pages: cfg
                .http_pages
                .iter()
                .map(|p| (p.path.clone(), p.content.clone()))
                .collect(),
            schema: d.clone(),
            arp: BTreeMap::new(),
            mac_table: BTreeMap::new(),
            pending: BTreeMap::new(),
            mode: Mode::User,
            ping: None,
            dhcp_clients: BTreeMap::new(),
            leases: BTreeMap::new(),
            resolves: BTreeMap::new(),
            tcp: BTreeMap::new(),
            next_ip_id: 1,
            next_ident: 1,
            next_port: EPHEMERAL_START,
            stp: role
                .is_switch()
                .then(|| crate::stp::StpBridge::from_schema(d, base_mac, None)),
            rip: None,
            ospf: None,
            dyn_routes: Vec::new(),
            acls: BTreeMap::new(),
            nat: None,
        };
        let prev_same = prev.as_ref().filter(|p| p.id == d.id);
        rt.acls = cfg
            .acls
            .iter()
            .map(|a| {
                let old = prev_same.and_then(|p| p.acls.get(&a.name));
                (a.name.clone(), crate::acl::AclRt::from_schema(a, old))
            })
            .collect();
        rt.nat = crate::nat::NatRt::from_config(cfg, prev_same.and_then(|p| p.nat.clone()));
        let dynamic = rt.ip_routing;
        let (prev_rip, prev_ospf, prev_dyn) = match &prev {
            Some(p) if p.id == d.id => (p.rip.clone(), p.ospf.clone(), p.dyn_routes.clone()),
            _ => (None, None, Vec::new()),
        };
        if dynamic {
            rt.rip = crate::routing::RipRt::from_config(cfg, prev_rip);
            rt.ospf = crate::routing::OspfRt::from_config(cfg, prev_ospf);
            rt.dyn_routes = prev_dyn
                .into_iter()
                .filter(|r| match r.source {
                    crate::routing::RouteSource::Rip => rt.rip.is_some(),
                    crate::routing::RouteSource::Ospf => rt.ospf.is_some(),
                })
                .filter(|r| r.iface < rt.l3.len())
                .collect();
        }
        if let Some(p) = prev.filter(|p| p.id == d.id && p.ports.len() == rt.ports.len()) {
            if rt.stp.is_some() {
                rt.stp = Some(crate::stp::StpBridge::from_schema(d, base_mac, p.stp));
            }
            // Las direcciones obtenidas por DHCP sobreviven a cambios de configuración que
            // no toquen el modo de la interfaz.
            for (i, iface) in rt.l3.iter_mut().enumerate() {
                if iface.dhcp
                    && let Some(old) = p.l3.get(i).filter(|o| o.dhcp && o.name == iface.name)
                {
                    iface.addr = old.addr;
                }
            }
            rt.dhcp_clients = p
                .dhcp_clients
                .into_iter()
                .filter(|(i, _)| rt.l3.get(*i).is_some_and(|x| x.dhcp))
                .collect();
            rt.arp = p
                .arp
                .into_iter()
                .filter(|(_, e)| e.iface < rt.l3.len())
                .collect();
            rt.mac_table = p.mac_table;
            rt.pending = p
                .pending
                .into_iter()
                .filter(|(_, e)| e.iface < rt.l3.len())
                .collect();
            rt.mode = p.mode;
            rt.ping = p.ping;
            rt.leases = p.leases;
            rt.resolves = p.resolves;
            rt.tcp = p.tcp;
            rt.next_ip_id = p.next_ip_id;
            rt.next_ident = p.next_ident;
            rt.next_port = p.next_port;
        }
        rt
    }

    /// Nombre visible: el hostname configurado.
    pub fn hostname(&self) -> &str {
        &self.schema.config.hostname
    }

    pub fn config(&self) -> &DeviceConfig {
        &self.schema.config
    }

    pub fn owns_ip(&self, ip: Ipv4Addr) -> bool {
        self.l3.iter().any(|x| x.addr.is_some_and(|a| a.ip == ip))
    }

    /// Puerta de enlace efectiva: la configurada o la recibida por DHCP.
    pub fn gateway(&self) -> Option<Ipv4Addr> {
        self.config()
            .default_gateway
            .as_deref()
            .and_then(parse_ipv4)
            .or_else(|| {
                self.dhcp_clients
                    .values()
                    .find_map(|c| (c.state == DhcpState::Bound).then_some(c.gateway).flatten())
            })
    }

    /// Servidor DNS efectivo: el configurado o el recibido por DHCP.
    pub fn dns_server(&self) -> Option<Ipv4Addr> {
        self.config()
            .dns_server
            .as_deref()
            .and_then(parse_ipv4)
            .or_else(|| {
                self.dhcp_clients
                    .values()
                    .find_map(|c| (c.state == DhcpState::Bound).then_some(c.dns).flatten())
            })
    }

    pub fn alloc_ip_id(&mut self) -> u16 {
        let id = self.next_ip_id;
        self.next_ip_id = self.next_ip_id.wrapping_add(1);
        id
    }

    pub fn alloc_ident(&mut self) -> u16 {
        let id = self.next_ident;
        self.next_ident = self.next_ident.wrapping_add(1).max(1);
        id
    }

    pub fn alloc_port(&mut self) -> u16 {
        let p = self.next_port;
        self.next_port = if p == u16::MAX {
            EPHEMERAL_START
        } else {
            p + 1
        };
        p
    }

    /// Resuelve un nombre de interfaz escrito por el usuario (`g0/0`, `Gi0/0`,
    /// `GigabitEthernet0/0`, `fa0/1`, `eth0`) a su índice de puerto físico.
    pub fn resolve_port(&self, input: &str) -> Option<usize> {
        let norm = normalize_iface(input)?;
        self.ports
            .iter()
            .position(|p| normalize_iface(&p.name).as_deref() == Some(norm.as_str()))
    }

    /// Interfaz de capa 3 por nombre (`g0/0`, `g0/0.10`, `vlan10`).
    pub fn resolve_l3(&self, input: &str) -> Option<usize> {
        let norm = normalize_iface(input)?;
        self.l3
            .iter()
            .position(|x| normalize_iface(&x.name).as_deref() == Some(norm.as_str()))
    }

    /// Interfaz de capa 3 que recibe una trama por `port` con etiqueta `vlan`.
    pub fn l3_for_ingress(&self, port: usize, vlan: Option<u16>) -> Option<usize> {
        self.l3.iter().position(|x| match (x.kind, vlan) {
            (L3Kind::Phys(p), None) => p == port,
            (L3Kind::Sub { port: p, vlan: v }, Some(t)) => p == port && v == t,
            _ => false,
        })
    }

    pub fn svi(&self, vlan: u16) -> Option<usize> {
        self.l3.iter().position(|x| x.kind == L3Kind::Svi(vlan))
    }
}

/// Forma canónica: inicial del tipo + numeración (`g0/0`, `f0/1`, `eth0` → `e0`,
/// `vlan 10` → `v10`, `g0/0.10` se conserva con su sufijo).
pub fn normalize_iface(s: &str) -> Option<String> {
    let s: String = s
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let split = s.find(|c: char| c.is_ascii_digit())?;
    let (letters, nums) = s.split_at(split);
    let kind = match letters {
        "g" | "gi" | "gig" | "giga" | "gigabit" | "gigabitethernet" => 'g',
        "f" | "fa" | "fast" | "fastethernet" => 'f',
        "e" | "et" | "eth" | "ethernet" => 'e',
        "s" | "se" | "ser" | "serial" => 's',
        "v" | "vl" | "vla" | "vlan" => 'v',
        _ => return None,
    };
    if !nums
        .chars()
        .all(|c| c.is_ascii_digit() || c == '/' || c == '.')
    {
        return None;
    }
    Some(format!("{kind}{nums}"))
}

/// Nombre largo para las salidas de la CLI.
pub fn long_iface_name(short: &str) -> String {
    match normalize_iface(short) {
        Some(n) => {
            let (k, rest) = n.split_at(1);
            let prefix = match k {
                "g" => "GigabitEthernet",
                "f" => "FastEthernet",
                "s" => "Serial",
                "v" => "Vlan",
                _ => "Ethernet",
            };
            format!("{prefix}{rest}")
        }
        None => short.to_owned(),
    }
}

/// Valida un par IP + máscara de interfaz. Devuelve la dirección o un código de error.
pub fn parse_iface_addr(ip: &str, mask: &str) -> Result<IfaceAddr, &'static str> {
    let ip = parse_ipv4(ip).ok_or("bad-ip")?;
    let len = parse_ipv4(mask).and_then(mask_to_len).ok_or("bad-mask")?;
    let a = IfaceAddr { ip, len };
    if !a.is_valid_host() {
        return Err("not-host");
    }
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iface_names() {
        assert_eq!(
            normalize_iface("GigabitEthernet0/1").as_deref(),
            Some("g0/1")
        );
        assert_eq!(normalize_iface("gi0/1").as_deref(), Some("g0/1"));
        assert_eq!(normalize_iface("Fa0/24").as_deref(), Some("f0/24"));
        assert_eq!(normalize_iface("eth0").as_deref(), Some("e0"));
        assert_eq!(normalize_iface("g0/0.10").as_deref(), Some("g0/0.10"));
        assert_eq!(normalize_iface("vlan 10").as_deref(), Some("v10"));
        assert_eq!(normalize_iface("Vlan10").as_deref(), Some("v10"));
        assert_eq!(normalize_iface("se0/0/0").as_deref(), Some("s0/0/0"));
        assert_eq!(normalize_iface("x0/1"), None);
        assert_eq!(normalize_iface("g"), None);
        assert_eq!(normalize_iface("g0/1x"), None);
        assert_eq!(long_iface_name("g0/0"), "GigabitEthernet0/0");
        assert_eq!(long_iface_name("g0/0.10"), "GigabitEthernet0/0.10");
        assert_eq!(long_iface_name("f0/3"), "FastEthernet0/3");
        assert_eq!(long_iface_name("eth0"), "Ethernet0");
        assert_eq!(long_iface_name("s0/0/0"), "Serial0/0/0");
        assert_eq!(long_iface_name("vlan10"), "Vlan10");
        assert_eq!(long_iface_name("??"), "??");
    }

    #[test]
    fn iface_addr_validation() {
        assert!(parse_iface_addr("10.0.0.1", "255.255.255.0").is_ok());
        assert_eq!(
            parse_iface_addr("10.0.0.0", "255.255.255.0"),
            Err("not-host")
        );
        assert_eq!(parse_iface_addr("10.0.0.1", "255.0.255.0"), Err("bad-mask"));
        assert_eq!(parse_iface_addr("10.0.0", "255.255.255.0"), Err("bad-ip"));
    }

    #[test]
    fn roles() {
        assert_eq!(Role::of(DeviceKind::Laptop), Role::Host);
        assert_eq!(Role::of(DeviceKind::SwitchL3), Role::Switch { l3: true });
        assert_eq!(Role::of(DeviceKind::Cloud), Role::Inert);
        assert!(Role::Switch { l3: false }.is_mdix());
        assert_eq!(Role::Router.default_ttl(), 255);
        assert_eq!(Role::Host.default_ttl(), 128);
    }

    #[test]
    fn switchport_carries() {
        let access = Switchport {
            trunk: false,
            access_vlan: 10,
            native_vlan: 1,
            allowed: None,
        };
        assert!(access.carries(10));
        assert!(!access.carries(20));
        let all = Switchport {
            trunk: true,
            access_vlan: 1,
            native_vlan: 1,
            allowed: None,
        };
        assert!(all.carries(4094));
        let some = Switchport {
            trunk: true,
            allowed: Some([10, 20].into()),
            ..all
        };
        assert!(some.carries(20));
        assert!(!some.carries(30));
    }

    #[test]
    fn virtual_macs_differ_per_vlan() {
        let base = MacAddr([2, 1, 2, 3, 4, 0]);
        assert_ne!(virtual_mac(base, 10), virtual_mac(base, 20));
        assert_ne!(virtual_mac(base, 10), base);
    }
}
