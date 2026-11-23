//! Estado en tiempo de ejecución de cada dispositivo, derivado del documento.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;

use netsim_schema::{Device, DeviceConfig, DeviceKind, Ipv4Config, PortMedia};

use crate::SimTime;
use crate::addr::{IfaceAddr, MacAddr, Prefix, mask_to_len, parse_ipv4};
use crate::cli::Mode;
use crate::packet::Ipv4;

/// Comportamiento de red del dispositivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// PC, portátil o servidor: una pila IP con puerta de enlace.
    Host,
    /// Conmutador de capa 2: aprende MAC y reenvía tramas.
    Switch,
    /// Router: enruta entre interfaces.
    Router,
    /// Dispositivos aún sin modelo de red (fases posteriores): no procesan tráfico.
    Inert,
}

impl Role {
    pub fn of(kind: DeviceKind) -> Self {
        match kind {
            DeviceKind::Pc | DeviceKind::Laptop | DeviceKind::Server => Self::Host,
            DeviceKind::SwitchL2 | DeviceKind::SwitchL3 => Self::Switch,
            DeviceKind::Router => Self::Router,
            DeviceKind::Ap | DeviceKind::Firewall | DeviceKind::Cloud => Self::Inert,
        }
    }

    /// Clase de cableado: los conmutadores cruzan pares internamente (MDI-X).
    pub fn is_mdix(self) -> bool {
        self == Self::Switch
    }

    pub fn default_ttl(self) -> u8 {
        if self == Self::Router { 255 } else { 128 }
    }
}

#[derive(Clone, Debug)]
pub struct PortRt {
    pub id: String,
    pub name: String,
    pub mac: MacAddr,
    pub media: PortMedia,
    pub shutdown: bool,
    pub addr: Option<IfaceAddr>,
}

#[derive(Clone, Debug)]
pub struct StaticRouteRt {
    pub prefix: Prefix,
    pub next_hop: Option<Ipv4Addr>,
    pub exit: Option<usize>,
    pub distance: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct ArpEntry {
    pub mac: MacAddr,
    pub port: usize,
    pub learned: SimTime,
}

#[derive(Clone, Copy, Debug)]
pub struct MacEntry {
    pub port: usize,
    pub learned: SimTime,
}

#[derive(Clone, Debug)]
pub struct Pending {
    pub port: usize,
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

pub const ARP_TTL: SimTime = SimTime::from_secs(300);
pub const MAC_TTL: SimTime = SimTime::from_secs(300);

#[derive(Clone, Debug)]
pub struct DeviceRt {
    pub id: String,
    pub role: Role,
    pub powered: bool,
    pub ports: Vec<PortRt>,
    pub port_index: BTreeMap<String, usize>,
    pub gateway: Option<Ipv4Addr>,
    pub routes: Vec<StaticRouteRt>,
    /// Copia del dispositivo en el documento; la CLI la modifica y la reenvía a la UI.
    pub schema: Device,
    pub arp: BTreeMap<Ipv4Addr, ArpEntry>,
    pub mac_table: BTreeMap<MacAddr, MacEntry>,
    pub pending: BTreeMap<Ipv4Addr, Pending>,
    pub mode: Mode,
    pub ping: Option<PingJob>,
    pub next_ip_id: u16,
    pub next_ident: u16,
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

impl DeviceRt {
    /// Construye el estado a partir del documento. Si `prev` es el mismo dispositivo,
    /// conserva las tablas dinámicas (ARP, MAC, pendientes, terminal y ping).
    pub fn from_schema(d: &Device, prev: Option<Self>) -> Self {
        let role = Role::of(d.kind);
        let mut port_index = BTreeMap::new();
        let ports: Vec<PortRt> = d
            .ports
            .iter()
            .enumerate()
            .map(|(i, p)| {
                port_index.insert(p.id.clone(), i);
                let cfg = d.config.interfaces.get(&p.id);
                PortRt {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    mac: MacAddr::parse(&p.mac).unwrap_or_default(),
                    media: p.media,
                    // Sin configuración explícita: los routers arrancan apagados, como el
                    // hardware real; el resto, encendido.
                    shutdown: cfg.map_or(role == Role::Router, |c| c.shutdown),
                    addr: if role == Role::Switch {
                        None
                    } else {
                        iface_addr(cfg.and_then(|c| c.ipv4.as_ref()))
                    },
                }
            })
            .collect();

        let routes = d
            .config
            .static_routes
            .iter()
            .filter_map(|r| {
                Some(StaticRouteRt {
                    prefix: Prefix::parse_cidr(&r.prefix)?,
                    next_hop: r.next_hop.as_deref().and_then(parse_ipv4),
                    exit: r
                        .exit_port
                        .as_ref()
                        .and_then(|p| port_index.get(p).copied()),
                    distance: r.distance.unwrap_or(1),
                })
            })
            .filter(|r| r.next_hop.is_some() || r.exit.is_some())
            .collect();

        let mut rt = Self {
            id: d.id.clone(),
            role,
            powered: d.powered,
            ports,
            port_index,
            gateway: d.config.default_gateway.as_deref().and_then(parse_ipv4),
            routes,
            schema: d.clone(),
            arp: BTreeMap::new(),
            mac_table: BTreeMap::new(),
            pending: BTreeMap::new(),
            mode: Mode::User,
            ping: None,
            next_ip_id: 1,
            next_ident: 1,
        };
        if let Some(p) = prev.filter(|p| p.id == d.id && p.ports.len() == rt.ports.len()) {
            rt.arp = p.arp;
            rt.mac_table = p.mac_table;
            rt.pending = p.pending;
            rt.mode = p.mode;
            rt.ping = p.ping;
            rt.next_ip_id = p.next_ip_id;
            rt.next_ident = p.next_ident;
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
        self.ports
            .iter()
            .any(|p| p.addr.is_some_and(|a| a.ip == ip))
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

    /// Resuelve un nombre de interfaz escrito por el usuario (`g0/0`, `Gi0/0`,
    /// `GigabitEthernet0/0`, `fa0/1`, `eth0`) a su índice.
    pub fn resolve_port(&self, input: &str) -> Option<usize> {
        let norm = normalize_iface(input)?;
        self.ports
            .iter()
            .position(|p| normalize_iface(&p.name).as_deref() == Some(norm.as_str()))
    }
}

/// Forma canónica: inicial del tipo + numeración (`g0/0`, `f0/1`, `eth0` → `e0`).
pub fn normalize_iface(s: &str) -> Option<String> {
    let s = s.trim().to_ascii_lowercase();
    let split = s.find(|c: char| c.is_ascii_digit())?;
    let (letters, nums) = s.split_at(split);
    let kind = match letters {
        "g" | "gi" | "gig" | "giga" | "gigabit" | "gigabitethernet" => 'g',
        "f" | "fa" | "fast" | "fastethernet" => 'f',
        "e" | "et" | "eth" | "ethernet" => 'e',
        "s" | "se" | "serial" => 's',
        _ => return None,
    };
    if !nums.chars().all(|c| c.is_ascii_digit() || c == '/') {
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
        assert_eq!(normalize_iface("x0/1"), None);
        assert_eq!(normalize_iface("g"), None);
        assert_eq!(normalize_iface("g0/1x"), None);
        assert_eq!(long_iface_name("g0/0"), "GigabitEthernet0/0");
        assert_eq!(long_iface_name("f0/3"), "FastEthernet0/3");
        assert_eq!(long_iface_name("eth0"), "Ethernet0");
        assert_eq!(long_iface_name("s0/0"), "Serial0/0");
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
        assert_eq!(Role::of(DeviceKind::SwitchL3), Role::Switch);
        assert_eq!(Role::of(DeviceKind::Cloud), Role::Inert);
        assert!(Role::Switch.is_mdix());
        assert_eq!(Role::Router.default_ttl(), 255);
        assert_eq!(Role::Host.default_ttl(), 128);
    }
}
