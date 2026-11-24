//! Tipos del documento (versión actual del formato: ver `CURRENT_SCHEMA_VERSION`).
//!
//! Los mapas usan `BTreeMap` para que la serialización y la iteración sean deterministas.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::migrate::{CURRENT_SCHEMA_VERSION, FORMAT_ID};

/// Identificador de dispositivo (ULID en texto).
pub type DeviceId = String;
/// Identificador de puerto, único dentro de su dispositivo.
pub type PortId = String;
/// Identificador de enlace (ULID en texto).
pub type LinkId = String;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectFile {
    pub format: String,
    pub schema_version: u32,
    pub app_version: String,
    pub meta: ProjectMeta,
    pub sim: SimSettings,
    pub devices: BTreeMap<DeviceId, Device>,
    pub links: BTreeMap<LinkId, Link>,
    pub annotations: BTreeMap<String, Annotation>,
    pub groups: BTreeMap<String, Group>,
    /// Actividad con objetivos (Fase 4). Sin ella, el documento es una topología libre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub lab: Option<LabDefinition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectMeta {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub locale: Locale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    Es,
    En,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SimSettings {
    /// Semilla del generador pseudoaleatorio del motor.
    pub seed: String,
    /// Multiplicador del reloj virtual en modo tiempo real.
    pub speed: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "kebab-case")]
pub enum DeviceKind {
    Pc,
    Laptop,
    Server,
    SwitchL2,
    SwitchL3,
    Router,
    Ap,
    Firewall,
    Cloud,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Device {
    pub id: DeviceId,
    pub kind: DeviceKind,
    /// Modelo propio de Netloom (por ejemplo, "R-2P").
    pub model: String,
    pub name: String,
    pub position: Point,
    pub ports: Vec<Port>,
    pub config: DeviceConfig,
    pub powered: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum PortMedia {
    Copper,
    Fiber,
    Serial,
    Wireless,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Port {
    pub id: PortId,
    /// Nombre visible, por ejemplo "g0/0" o "eth0".
    pub name: String,
    pub media: PortMedia,
    /// MAC en formato `aa:bb:cc:dd:ee:ff`.
    pub mac: String,
    pub speed_mbps: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Endpoint {
    pub device: DeviceId,
    pub port: PortId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "kebab-case")]
pub enum CableKind {
    CopperStraight,
    CopperCross,
    Fiber,
    SerialDceDte,
    Wireless,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Link {
    pub id: LinkId,
    pub a: Endpoint,
    pub b: Endpoint,
    pub cable: CableKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceConfig {
    pub hostname: String,
    pub interfaces: BTreeMap<PortId, InterfaceConfig>,
    pub static_routes: Vec<StaticRoute>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub default_gateway: Option<String>,
    /// Servidor DNS del equipo (en los equipos finales; DHCP también puede darlo).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub dns_server: Option<String>,
    /// Enrutamiento entre interfaces en un switch de capa 3 (los routers siempre enrutan).
    #[serde(default)]
    pub ip_routing: bool,
    #[serde(default)]
    pub vlans: Vec<VlanConfig>,
    /// Subinterfaces de router (`g0/0.10`) para enrutar entre VLAN por un trunk.
    #[serde(default)]
    pub subinterfaces: Vec<SubinterfaceConfig>,
    /// Interfaces de VLAN (SVI) de los switches.
    #[serde(default)]
    pub vlan_interfaces: Vec<SviConfig>,
    #[serde(default)]
    pub dhcp_pools: Vec<DhcpPool>,
    #[serde(default)]
    pub dhcp_excluded: Vec<AddressRange>,
    /// Registros A del servicio DNS (servidores).
    #[serde(default)]
    pub dns_records: Vec<DnsRecord>,
    /// Páginas del servicio HTTP (servidores).
    #[serde(default)]
    pub http_pages: Vec<HttpPage>,
    /// Árbol de expansión (switches).
    #[serde(default)]
    pub stp: StpConfig,
    /// RIP versión 2. `None` = desactivado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub rip: Option<RipConfig>,
    /// OSPF de área única. `None` = desactivado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ospf: Option<OspfConfig>,
    /// Listas de control de acceso, en el orden en que se crearon.
    #[serde(default)]
    pub acls: Vec<Acl>,
    #[serde(default)]
    pub nat: NatConfig,
    /// Reenvío de IPv6 entre interfaces (`ipv6 unicast-routing`, Fase 5).
    #[serde(default)]
    pub ipv6_routing: bool,
    /// Rutas estáticas IPv6 (prefijo y siguiente salto en IPv6).
    #[serde(default)]
    pub ipv6_routes: Vec<StaticRoute>,
    /// Puerta de enlace IPv6 de un equipo final (si no, la que anuncie el router).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ipv6_gateway: Option<String>,
    /// OSPFv3. `None` = desactivado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ospfv3: Option<Ospfv3Config>,
    /// Red inalámbrica: la que crea un punto de acceso o a la que se une un cliente.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub wireless: Option<WirelessConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InterfaceConfig {
    pub shutdown: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ipv4: Option<Ipv4Config>,
    /// Modo del puerto de un switch. Sin él: acceso en la VLAN 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub switchport: Option<SwitchportConfig>,
    /// Relay DHCP: los DHCPDISCOVER que llegan por aquí se reenvían a este servidor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub helper_address: Option<String>,
    /// ACL aplicada al tráfico que entra por la interfaz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub acl_in: Option<String>,
    /// ACL aplicada al tráfico que sale por la interfaz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub acl_out: Option<String>,
    /// Lado de la interfaz para NAT.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub nat: Option<NatSide>,
    /// Coste OSPF fijado a mano (si no, se calcula con el ancho de banda).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ospf_cost: Option<u32>,
    /// Ajustes del árbol de expansión del puerto (switches).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub stp: Option<StpPortConfig>,
    /// IPv6 de la interfaz (Fase 5). Con él, la interfaz tiene al menos dirección de enlace local.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ipv6: Option<Ipv6Config>,
    /// Miembro de un EtherChannel (switches).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub channel_group: Option<ChannelGroup>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum SwitchportMode {
    #[default]
    Access,
    Trunk,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SwitchportConfig {
    pub mode: SwitchportMode,
    pub access_vlan: u16,
    pub native_vlan: u16,
    /// VLAN permitidas en el trunk; vacía = todas.
    pub allowed_vlans: Vec<u16>,
}

impl Default for SwitchportConfig {
    fn default() -> Self {
        Self {
            mode: SwitchportMode::Access,
            access_vlan: 1,
            native_vlan: 1,
            allowed_vlans: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VlanConfig {
    pub id: u16,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubinterfaceConfig {
    /// Nombre completo, por ejemplo "g0/0.10".
    pub id: String,
    pub parent: PortId,
    /// VLAN de la etiqueta 802.1Q (`encapsulation dot1q`); 0 = aún sin configurar.
    pub vlan: u16,
    pub shutdown: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ipv4: Option<Ipv4Config>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub helper_address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub acl_in: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub acl_out: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub nat: Option<NatSide>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SviConfig {
    pub vlan: u16,
    pub shutdown: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ipv4: Option<Ipv4Config>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub helper_address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub acl_in: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub acl_out: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub nat: Option<NatSide>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DhcpPool {
    pub name: String,
    /// Red en notación CIDR (`network` en la CLI).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub network: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub default_router: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub dns_server: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddressRange {
    pub start: String,
    pub end: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DnsRecord {
    pub name: String,
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HttpPage {
    /// Ruta, por ejemplo "/" o "/contacto".
    pub path: String,
    /// Contenido en texto plano: la primera línea hace de título.
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "mode"
)]
pub enum Ipv4Config {
    Static { address: String, prefix_length: u8 },
    Dhcp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StaticRoute {
    /// Prefijo en notación CIDR, por ejemplo "10.0.0.0/8".
    pub prefix: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub next_hop: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub exit_port: Option<PortId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub distance: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Annotation {
    pub id: String,
    pub text: String,
    pub position: Point,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub members: Vec<DeviceId>,
}

/// Datos para crear un proyecto vacío.
#[derive(Debug, Clone)]
pub struct NewProject {
    pub id: String,
    pub title: String,
    pub now_iso: String,
    pub locale: Locale,
    pub seed: String,
    pub app_version: String,
}

impl ProjectFile {
    /// Crea un documento vacío en la versión actual del formato.
    pub fn new_empty(p: &NewProject) -> Self {
        Self {
            format: FORMAT_ID.to_owned(),
            schema_version: CURRENT_SCHEMA_VERSION,
            app_version: p.app_version.clone(),
            meta: ProjectMeta {
                id: p.id.clone(),
                title: p.title.clone(),
                created_at: p.now_iso.clone(),
                updated_at: p.now_iso.clone(),
                locale: p.locale,
            },
            sim: SimSettings {
                seed: p.seed.clone(),
                speed: 1.0,
            },
            devices: BTreeMap::new(),
            links: BTreeMap::new(),
            annotations: BTreeMap::new(),
            groups: BTreeMap::new(),
            lab: None,
        }
    }
}

// ------------------------------------------------------------------ Fase 3

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum StpMode {
    /// 802.1D clásico: escucha y aprendizaje de 15 s cada uno.
    Stp,
    /// 802.1w (Rapid): propuesta y acuerdo, convergencia en milisegundos.
    #[default]
    Rstp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StpConfig {
    pub mode: StpMode,
    /// Prioridad del puente: múltiplo de 4096 entre 0 y 61440.
    pub priority: u16,
}

impl Default for StpConfig {
    fn default() -> Self {
        Self {
            mode: StpMode::Rstp,
            priority: 32_768,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StpPortConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub cost: Option<u32>,
    /// Prioridad del puerto: múltiplo de 16 entre 0 y 240.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub priority: Option<u8>,
    /// Puerto frontera (PortFast): pasa a reenviar sin esperar.
    #[serde(default)]
    pub edge: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RipConfig {
    /// Redes con clase de la orden `network` (por ejemplo "10.0.0.0").
    pub networks: Vec<String>,
    /// Interfaces que escuchan pero no anuncian.
    #[serde(default)]
    pub passive_interfaces: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OspfNetwork {
    pub address: String,
    /// Máscara comodín, por ejemplo "0.0.0.255".
    pub wildcard: String,
    pub area: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OspfConfig {
    pub process_id: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub router_id: Option<String>,
    pub networks: Vec<OspfNetwork>,
    #[serde(default)]
    pub passive_interfaces: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum AclKind {
    /// Solo mira el origen.
    Standard,
    /// Protocolo, origen, destino y puertos.
    Extended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum AclAction {
    Permit,
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum AclProtocol {
    Ip,
    Icmp,
    Tcp,
    Udp,
}

/// Dirección con máscara comodín. `any` = 0.0.0.0 255.255.255.255; `host X` = X 0.0.0.0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AclAddress {
    pub address: String,
    pub wildcard: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum PortOp {
    Eq,
    Neq,
    Gt,
    Lt,
    Range,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PortMatch {
    pub op: PortOp,
    pub port: u16,
    /// Fin del rango (solo con `range`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub port_end: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AclEntry {
    pub action: AclAction,
    pub protocol: AclProtocol,
    pub source: AclAddress,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub source_port: Option<PortMatch>,
    /// Solo en las extendidas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub destination: Option<AclAddress>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub destination_port: Option<PortMatch>,
    /// Tipo ICMP con nombre: echo, echo-reply, unreachable, time-exceeded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub icmp_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Acl {
    /// Número (1-99 estándar, 100-199 extendida) o nombre.
    pub name: String,
    pub kind: AclKind,
    pub entries: Vec<AclEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum NatSide {
    Inside,
    Outside,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum NatProtocol {
    Tcp,
    Udp,
}

/// `ip nat inside source static [tcp|udp] <local> [puerto] <global> [puerto]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NatStatic {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub protocol: Option<NatProtocol>,
    pub local: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub local_port: Option<u16>,
    pub global: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub global_port: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NatPool {
    pub name: String,
    pub start: String,
    pub end: String,
    pub prefix_length: u8,
}

/// `ip nat inside source list <acl> {pool <nombre> | interface <iface>} [overload]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NatDynamic {
    pub acl: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub pool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub interface: Option<String>,
    pub overload: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NatConfig {
    pub statics: Vec<NatStatic>,
    pub pools: Vec<NatPool>,
    pub dynamics: Vec<NatDynamic>,
}

// ------------------------------------------------------------------ laboratorios (Fase 4)

/// Actividad con objetivos verificables. Los dispositivos se nombran por su nombre visible
/// (el hostname), así un objetivo puede referirse a equipos que el alumno aún debe añadir.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LabDefinition {
    pub title: String,
    /// Enunciado en texto plano; los párrafos se separan con una línea en blanco.
    pub instructions: String,
    pub objectives: Vec<LabObjective>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LabObjective {
    /// Identificador estable dentro de la actividad.
    pub id: String,
    /// Lo que ve el alumno.
    pub description: String,
    pub points: u32,
    pub check: LabCheck,
}

/// Comprobación automática de un objetivo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    tag = "type"
)]
pub enum LabCheck {
    /// Existen al menos `min` dispositivos de ese tipo.
    DeviceCount { kind: DeviceKind, min: u32 },
    /// Hay un cable entre los dos dispositivos.
    Linked { a: String, b: String },
    /// La interfaz tiene esa dirección, en CIDR (`192.168.1.1/24`). Vale también si la obtuvo
    /// por DHCP.
    InterfaceIp {
        device: String,
        port: String,
        address: String,
    },
    /// `from` recibe respuesta a un ping hacia `to` (IP o nombre de dispositivo).
    Ping { from: String, to: String },
    /// Un ping de `from` a `to` no obtiene respuesta (por ejemplo, por una ACL).
    Blocked { from: String, to: String },
    /// El navegador de `from` abre `url` con un 200 y, si se indica, el texto aparece.
    Web {
        from: String,
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        contains: Option<String>,
    },
    /// El navegador de `from` no consigue abrir `url` (por ejemplo, por una ACL).
    WebBlocked { from: String, url: String },
    /// La tabla de rutas tiene ese prefijo; si se indica, con ese código (C, S, R u O).
    Route {
        device: String,
        prefix: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        code: Option<String>,
    },
    /// El router tiene al menos `min` vecinos OSPF en estado FULL.
    OspfNeighbors { device: String, min: u32 },
    /// La interfaz tiene una dirección IPv6 global dentro de ese prefijo (`2001:db8:1::/64`),
    /// fija o por SLAAC.
    InterfaceIpv6 {
        device: String,
        port: String,
        prefix: String,
    },
    /// El cliente inalámbrico está asociado a un punto de acceso (si se indica, ese).
    WirelessAssociated {
        device: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        ap: Option<String>,
    },
    /// El switch tiene el Port-channel con al menos `min` puertos agregados.
    EtherChannel {
        device: String,
        group: u16,
        min: u32,
    },
    /// El switch es la raíz del árbol de expansión.
    StpRoot { device: String },
}

// ------------------------------------------------------------------ Fase 5

/// IPv6 de una interfaz.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Ipv6Config {
    /// Direcciones globales fijas.
    #[serde(default)]
    pub addresses: Vec<Ipv6Address>,
    /// Autoconfiguración sin estado (SLAAC) con el prefijo que anuncie el router.
    #[serde(default)]
    pub autoconfig: bool,
    /// Área de OSPFv3 de la interfaz (`ipv6 ospf <proceso> area <n>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ospf_area: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Ipv6Address {
    /// Dirección, o solo el prefijo si `eui64` (`2001:db8:1::`).
    pub address: String,
    pub prefix_length: u8,
    /// La parte de interfaz se forma con la MAC (EUI-64).
    #[serde(default)]
    pub eui64: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Ospfv3Config {
    pub process_id: u16,
    /// Obligatorio si el router no tiene ninguna dirección IPv4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub router_id: Option<String>,
    #[serde(default)]
    pub passive_interfaces: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum ChannelMode {
    /// LACP: inicia la negociación.
    Active,
    /// LACP: solo responde.
    Passive,
    /// Agregación fija, sin protocolo.
    On,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelGroup {
    /// Número del Port-channel (1-64).
    pub group: u16,
    pub mode: ChannelMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "kebab-case")]
pub enum WirelessSecurity {
    #[default]
    Open,
    Wpa2Psk,
}

/// Red inalámbrica simplificada: nombre, seguridad y clave.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WirelessConfig {
    pub ssid: String,
    pub security: WirelessSecurity,
    /// Frase de paso WPA2 (8-63 caracteres). Se guarda en el proyecto en claro: es una
    /// simulación.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub passphrase: Option<String>,
}
