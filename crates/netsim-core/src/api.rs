//! Contrato con la interfaz: comandos que entran y eventos que salen del motor.
//! Todo se serializa a JSON con claves camelCase.

use netsim_schema::{Device, DeviceConfig, Link, Locale};
use serde::{Deserialize, Serialize};

use crate::packet::{Layer, Protocol};

/// Comandos que modifican el estado. Se graban durante el modo simulación para poder
/// retroceder en la línea de tiempo re-simulando.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "t", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum Command {
    SetLocale {
        locale: Locale,
    },
    UpsertDevice {
        device: Box<Device>,
    },
    RemoveDevice {
        id: String,
    },
    UpsertLink {
        link: Link,
    },
    RemoveLink {
        id: String,
    },
    TerminalOpen {
        device: String,
    },
    TerminalInput {
        device: String,
        line: String,
    },
    TerminalInterrupt {
        device: String,
    },
    /// El navegador del equipo abre una URL (`http://web.lab/ruta` o una IP).
    Browse {
        device: String,
        url: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkStatus {
    Up,
    Down,
    Negotiating,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkInfo {
    pub link: String,
    pub state: LinkStatus,
    /// Motivo si está caído: "admin-down", "powered-off", "wrong-cable", "media-mismatch",
    /// "wireless-auto", "wifi-auth-failed", "wifi-security-mismatch".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    /// Estado del árbol de expansión en cada extremo, si es un switch:
    /// "forwarding", "learning", "listening", "blocking", "discarding".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stp_a: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stp_b: Option<&'static str>,
}

/// Un salto de una trama por un cable, para animar el sobre.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hop {
    pub hop: u64,
    pub link: String,
    pub from: String,
    pub to: String,
    pub start_ns: u64,
    pub end_ns: u64,
    pub protocol: Protocol,
    /// Paso de la línea de tiempo en el que se emitió.
    pub step: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// La trama llegó al dispositivo.
    In,
    /// El dispositivo originó la trama.
    Out,
    /// La trama se descartó.
    Drop,
}

/// Decisión tomada por el dispositivo. `code` es una clave estable que la UI traduce.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Decision {
    pub code: &'static str,
    pub args: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TraceEntry {
    pub step: u64,
    pub time_ns: u64,
    pub device: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    pub direction: Direction,
    pub protocol: Protocol,
    pub layers: Vec<Layer>,
    pub decision: Decision,
}

/// Eventos hacia la interfaz.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "t", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum Out {
    LinkState(LinkInfo),
    PacketHop(Hop),
    Trace(TraceEntry),
    /// Texto para la consola del dispositivo (puede no terminar en salto de línea).
    Terminal {
        device: String,
        text: String,
    },
    TerminalState {
        device: String,
        prompt: String,
        busy: bool,
    },
    /// La CLI cambió la configuración: la UI la incorpora al documento.
    ConfigChanged {
        device: String,
        config: Box<DeviceConfig>,
    },
    /// Estado completo tras retroceder en la línea de tiempo.
    Sync {
        now_ns: u64,
        processed: u64,
        inflight: Vec<Hop>,
        links: Vec<LinkInfo>,
        wireless: Vec<WifiLinkInfo>,
    },
    /// Enlaces de radio actuales (cambian con la configuración y las posiciones).
    Wireless {
        links: Vec<WifiLinkInfo>,
    },
    /// Resultado de una carga del navegador. Si falla, `error` es un código estable
    /// ("dns-nx", "dns-timeout", "no-dns", "refused", "prohibited", "timeout", "no-route",
    /// "bad-url").
    Browser {
        device: String,
        url: String,
        status: Option<u16>,
        body: Option<String>,
        error: Option<&'static str>,
    },
}

/// Resultado de autocompletar con Tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Completion {
    /// Línea completada (igual a la entrada si no hubo avance).
    pub line: String,
    /// Alternativas cuando hay más de una.
    pub options: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MacRow {
    pub vlan: u16,
    pub mac: String,
    pub port: String,
    pub age_s: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArpRow {
    pub ip: String,
    pub mac: String,
    pub port: String,
    pub age_s: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteRow {
    /// "C" conectada, "S" estática.
    pub code: &'static str,
    pub prefix: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_hop: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    /// Distancia administrativa (no en las conectadas).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metric: Option<u32>,
}

/// Tablas para el panel de inspección.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceTables {
    pub mac_table: Vec<MacRow>,
    pub arp: Vec<ArpRow>,
    pub routes: Vec<RouteRow>,
    /// Interfaces de capa 3 con su dirección efectiva (incluida la obtenida por DHCP).
    pub interfaces: Vec<IfaceRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gateway: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dns: Option<String>,
    /// Concesiones del servidor DHCP.
    pub leases: Vec<LeaseRow>,
    /// Árbol de expansión (solo switches).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stp: Option<StpTable>,
    /// Proceso OSPF (si está configurado).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ospf: Option<OspfTable>,
    /// Listas de acceso con sus contadores.
    pub acls: Vec<AclView>,
    /// Traducciones NAT.
    pub nat: Vec<NatRow>,
    /// Proceso OSPFv3.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ospf3: Option<OspfTable>,
    /// Interfaces con IPv6.
    pub ipv6: Vec<Iface6Row>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gateway6: Option<String>,
    pub routes6: Vec<RouteRow>,
    /// Caché de vecinos IPv6.
    pub neighbors6: Vec<Nd6Row>,
    /// EtherChannel.
    pub channels: Vec<ChannelRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wireless: Option<WirelessView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Addr6Row {
    pub address: String,
    pub prefix_len: u8,
    /// "link-local", "manual", "eui-64" o "slaac".
    pub origin: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Iface6Row {
    pub name: String,
    pub addresses: Vec<Addr6Row>,
    pub up: bool,
    pub slaac: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Nd6Row {
    pub ip: String,
    pub mac: String,
    pub port: String,
    pub router: bool,
    pub age_s: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelPortRow {
    pub port: String,
    /// "P" agregado, "I" independiente, "s" suspendido, "D" caído.
    pub flag: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelRow {
    pub group: u16,
    /// LACP (si no, `mode on`).
    pub lacp: bool,
    /// Algún miembro agregado y activo.
    pub up: bool,
    pub ports: Vec<ChannelPortRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WifiLinkInfo {
    pub link: String,
    pub station: String,
    pub ap: String,
    pub state: LinkStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WifiClientRow {
    pub device: String,
    pub mac: String,
    pub state: LinkStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
}

/// Estado inalámbrico: el de un punto de acceso (con sus clientes) o el de un cliente.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WirelessView {
    pub ssid: String,
    /// "open" o "wpa2-psk".
    pub security: &'static str,
    /// Cliente: punto de acceso al que se asocia.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ap: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<LinkStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    pub clients: Vec<WifiClientRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OspfAreaRow {
    pub area: u32,
    pub router_lsas: u32,
    pub summary_lsas: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AclView {
    pub name: String,
    pub extended: bool,
    pub entries: Vec<AclLine>,
    /// Paquetes rechazados por el `deny` implícito.
    pub implicit_matches: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AclLine {
    pub text: String,
    pub matches: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NatRow {
    /// "icmp", "tcp", "udp" o nada en las traducciones sin puertos.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<&'static str>,
    pub inside_global: String,
    pub inside_local: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outside: Option<String>,
    /// Estática (configurada).
    pub fixed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OspfTable {
    pub process_id: u16,
    pub router_id: String,
    /// Router frontera de área.
    pub abr: bool,
    pub neighbors: Vec<OspfNeighborRow>,
    /// LSA en la base de datos (todas las áreas).
    pub lsas: u32,
    pub areas: Vec<OspfAreaRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OspfNeighborRow {
    pub router_id: String,
    pub address: String,
    pub iface: String,
    pub area: u32,
    /// "init" o "full".
    pub state: &'static str,
    /// "DR", "BDR", "DROTHER" o "-" en enlaces punto a punto.
    pub role: &'static str,
    /// Segundos que faltan para darlo por muerto.
    pub dead_s: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StpTable {
    /// "stp" o "rstp".
    pub mode: &'static str,
    pub bridge: String,
    pub root: String,
    pub is_root: bool,
    pub root_cost: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root_port: Option<String>,
    pub topology_changes: u32,
    pub ports: Vec<StpPortRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StpPortRow {
    pub port: String,
    pub role: &'static str,
    pub state: &'static str,
    pub cost: u32,
    /// Prioridad y número, "128.3".
    pub id: String,
    pub edge: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IfaceRow {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix_len: Option<u8>,
    pub dhcp: bool,
    pub up: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaseRow {
    pub ip: String,
    pub mac: String,
    pub pool: String,
}
