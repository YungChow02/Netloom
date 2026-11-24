//! Consola de routers y switches.
//!
//! Los comandos se describen como datos (una tabla de patrones por modo y tipo de equipo).
//! Con la tabla se resuelven las abreviaturas por prefijo único (`conf t`, `sh ip int br`),
//! la ayuda con `?` y el autocompletado con Tab. Las palabras clave siguen la convención
//! de la industria; los mensajes, la ayuda y el formato de las salidas son propios.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use netsim_schema::{
    Acl, AclKind, AddressRange, DeviceConfig, DhcpPool, InterfaceConfig, Ipv4Config, Locale,
    NatDynamic, NatPool, NatSide, OspfConfig, OspfNetwork, RipConfig, StaticRoute, StpMode,
    StpPortConfig, SubinterfaceConfig, SviConfig, SwitchportConfig, SwitchportMode, VlanConfig,
};

mod phase5;

use crate::cli_ext::{
    acl_number_kind, parse_acl_entry, parse_nat_list, parse_nat_static, parse_pool_mask,
    run_global, run_iface, run_tail,
};

use crate::addr::{Prefix, mask_to_len, parse_ipv4};
use crate::api::{Completion, LinkStatus};
use crate::core::{Core, tr};
use crate::device::{
    DeviceRt, L3Kind, PingStyle, Role, long_iface_name, normalize_iface, parse_iface_addr,
};

/// Qué interfaz se está configurando.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Port(usize),
    /// Subinterfaz de router, por nombre (`g0/0.10`).
    Sub(String),
    /// Interfaz de VLAN de un switch.
    Svi(u16),
}

/// Modo de la consola.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    User,
    Privileged,
    Config,
    ConfigIf(Target),
    ConfigVlan(u16),
    DhcpPool(String),
    RouterRip,
    RouterOspf(u16),
    /// `ipv6 router ospf N`.
    RouterOspf6(u16),
    /// Lista de acceso con nombre (`ip access-list standard|extended NOMBRE`).
    Acl(String, AclKind),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum M {
    U,
    P,
    C,
    I,
    V,
    D,
    /// `router rip`
    R,
    /// `router ospf N`
    O,
    /// `ipv6 router ospf N`
    O6,
    /// Lista de acceso con nombre.
    L,
}

impl M {
    fn of(m: &Mode) -> Self {
        match m {
            Mode::User => Self::U,
            Mode::Privileged => Self::P,
            Mode::Config => Self::C,
            Mode::ConfigIf(_) => Self::I,
            Mode::ConfigVlan(_) => Self::V,
            Mode::DhcpPool(_) => Self::D,
            Mode::RouterRip => Self::R,
            Mode::RouterOspf(_) => Self::O,
            Mode::RouterOspf6(_) => Self::O6,
            Mode::Acl(..) => Self::L,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum T {
    K(&'static str),
    Ip,
    Mask,
    /// Dirección IPv6.
    Ip6,
    /// Dirección IPv6 con longitud (`2001:db8::1/64`).
    Ip6Len,
    Iface,
    /// Número de VLAN (1-4094).
    Vlan,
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
    InterfaceVlan,
    IpAddr,
    NoIpAddr,
    Shut,
    NoShut,
    Desc,
    NoDesc,
    Encap,
    Helper,
    NoHelper,
    SwModeAccess,
    SwModeTrunk,
    SwAccessVlan,
    SwNativeVlan,
    SwAllowed,
    Vlan,
    NoVlan,
    VlanName,
    IpRouting,
    NoIpRouting,
    DefaultGw,
    NoDefaultGw,
    RouteNh,
    RouteIf,
    NoRouteNh,
    NoRouteIf,
    DhcpPool,
    NoDhcpPool,
    PoolNetwork,
    PoolRouter,
    PoolDns,
    Excluded1,
    Excluded2,
    Ping,
    ShIntBr,
    ShRoute,
    ShArp,
    ShMac,
    ShVlan,
    ShTrunk,
    ShDhcp,
    ShRun,
    Do,
    StpMode,
    StpPrio,
    StpVlanPrio,
    Portfast,
    NoPortfast,
    StpCost,
    StpPortPrio,
    ShStp,
    RouterRip,
    NoRouterRip,
    RipVersion,
    RipNetwork,
    NoRipNetwork,
    NoAutoSummary,
    AutoSummary,
    Passive,
    NoPassive,
    RouterOspf,
    NoRouterOspf,
    OspfNetwork,
    NoOspfNetwork,
    OspfRid,
    NoOspfRid,
    OspfCost,
    NoOspfCost,
    AccessList,
    NoAccessList,
    IpAclStd,
    IpAclExt,
    NoIpAcl,
    AclPermit,
    AclDeny,
    AccessGroup,
    NoAccessGroup,
    NatInside,
    NatOutside,
    NoNatSide,
    NatStatic,
    NoNatStatic,
    NatList,
    NoNatList,
    NatPool,
    NoNatPool,
    ShAcl,
    ShNat,
    ShProtocols,
    ShOspfNbr,
    // Fase 5.
    Ping6,
    Ipv6Routing,
    NoIpv6Routing,
    Ipv6RouteNh,
    NoIpv6RouteNh,
    Ipv6Router,
    NoIpv6Router,
    Ipv6Addr,
    Ipv6AddrEui,
    NoIpv6Addr,
    Ipv6Autoconfig,
    Ipv6Enable,
    NoIpv6Enable,
    Ipv6OspfArea,
    NoIpv6OspfArea,
    ChannelGroup,
    NoChannelGroup,
    ShIpv6IntBr,
    ShIpv6Route,
    ShIpv6Nbr,
    ShIpv6OspfNbr,
    ShEtherchannel,
}

const ROUTER: u8 = 1;
const L2: u8 = 2;
const L3SW: u8 = 4;
const SW: u8 = L2 | L3SW;
const ROUTING: u8 = ROUTER | L3SW;
const ALL: u8 = ROUTER | SW;

struct Cmd {
    modes: &'static [M],
    roles: u8,
    toks: &'static [T],
    a: A,
}

use T::{Iface, Ip, Ip6, Ip6Len, K, Mask, Rest, Vlan, Word};

const ANY: &[M] = &[M::U, M::P, M::C, M::I, M::V, M::D, M::R, M::O, M::O6, M::L];
const EXEC: &[M] = &[M::U, M::P];
const CFG: &[M] = &[M::C, M::I, M::V, M::D, M::R, M::O, M::O6, M::L];
const GLOBAL: &[M] = &[M::C, M::I, M::V, M::D, M::R, M::O, M::O6, M::L];
const ROUTER_MODES: &[M] = &[M::R, M::O, M::O6];
const OSPF_MODES: &[M] = &[M::O, M::O6];

#[rustfmt::skip]
const CMDS: &[Cmd] = &[
    Cmd { modes: &[M::U], roles: ALL, toks: &[K("enable")], a: A::Enable },
    Cmd { modes: &[M::P], roles: ALL, toks: &[K("disable")], a: A::Disable },
    Cmd { modes: ANY, roles: ALL, toks: &[K("exit")], a: A::Exit },
    Cmd { modes: CFG, roles: ALL, toks: &[K("end")], a: A::End },
    Cmd { modes: &[M::P], roles: ALL, toks: &[K("configure"), K("terminal")], a: A::ConfT },
    Cmd { modes: &[M::C], roles: ALL, toks: &[K("hostname"), Word], a: A::Hostname },
    Cmd { modes: GLOBAL, roles: ALL, toks: &[K("interface"), Iface], a: A::Interface },
    Cmd { modes: GLOBAL, roles: SW, toks: &[K("interface"), K("vlan"), Vlan], a: A::InterfaceVlan },
    Cmd { modes: &[M::I], roles: ALL, toks: &[K("ip"), K("address"), Ip, Mask], a: A::IpAddr },
    Cmd { modes: &[M::I], roles: ALL, toks: &[K("no"), K("ip"), K("address")], a: A::NoIpAddr },
    Cmd { modes: &[M::I], roles: ALL, toks: &[K("shutdown")], a: A::Shut },
    Cmd { modes: &[M::I], roles: ALL, toks: &[K("no"), K("shutdown")], a: A::NoShut },
    Cmd { modes: &[M::I], roles: ALL, toks: &[K("description"), Rest], a: A::Desc },
    Cmd { modes: &[M::I], roles: ALL, toks: &[K("no"), K("description")], a: A::NoDesc },
    Cmd { modes: &[M::I], roles: ROUTER, toks: &[K("encapsulation"), K("dot1q"), Vlan], a: A::Encap },
    Cmd { modes: &[M::I], roles: ROUTING, toks: &[K("ip"), K("helper-address"), Ip], a: A::Helper },
    Cmd { modes: &[M::I], roles: ROUTING, toks: &[K("no"), K("ip"), K("helper-address")], a: A::NoHelper },
    Cmd { modes: &[M::I], roles: SW, toks: &[K("switchport"), K("mode"), K("access")], a: A::SwModeAccess },
    Cmd { modes: &[M::I], roles: SW, toks: &[K("switchport"), K("mode"), K("trunk")], a: A::SwModeTrunk },
    Cmd { modes: &[M::I], roles: SW, toks: &[K("switchport"), K("access"), K("vlan"), Vlan], a: A::SwAccessVlan },
    Cmd { modes: &[M::I], roles: SW, toks: &[K("switchport"), K("trunk"), K("native"), K("vlan"), Vlan], a: A::SwNativeVlan },
    Cmd { modes: &[M::I], roles: SW, toks: &[K("switchport"), K("trunk"), K("allowed"), K("vlan"), Word], a: A::SwAllowed },
    Cmd { modes: GLOBAL, roles: SW, toks: &[K("vlan"), Vlan], a: A::Vlan },
    Cmd { modes: &[M::C], roles: SW, toks: &[K("no"), K("vlan"), Vlan], a: A::NoVlan },
    Cmd { modes: &[M::V], roles: SW, toks: &[K("name"), Word], a: A::VlanName },
    Cmd { modes: &[M::C], roles: L3SW, toks: &[K("ip"), K("routing")], a: A::IpRouting },
    Cmd { modes: &[M::C], roles: L3SW, toks: &[K("no"), K("ip"), K("routing")], a: A::NoIpRouting },
    Cmd { modes: &[M::C], roles: SW, toks: &[K("ip"), K("default-gateway"), Ip], a: A::DefaultGw },
    Cmd { modes: &[M::C], roles: SW, toks: &[K("no"), K("ip"), K("default-gateway")], a: A::NoDefaultGw },
    Cmd { modes: &[M::C], roles: ROUTING, toks: &[K("ip"), K("route"), Ip, Mask, Ip], a: A::RouteNh },
    Cmd { modes: &[M::C], roles: ROUTING, toks: &[K("ip"), K("route"), Ip, Mask, Iface], a: A::RouteIf },
    Cmd { modes: &[M::C], roles: ROUTING, toks: &[K("no"), K("ip"), K("route"), Ip, Mask, Ip], a: A::NoRouteNh },
    Cmd { modes: &[M::C], roles: ROUTING, toks: &[K("no"), K("ip"), K("route"), Ip, Mask, Iface], a: A::NoRouteIf },
    Cmd { modes: GLOBAL, roles: ROUTING, toks: &[K("ip"), K("dhcp"), K("pool"), Word], a: A::DhcpPool },
    Cmd { modes: &[M::C], roles: ROUTING, toks: &[K("no"), K("ip"), K("dhcp"), K("pool"), Word], a: A::NoDhcpPool },
    Cmd { modes: &[M::C], roles: ROUTING, toks: &[K("ip"), K("dhcp"), K("excluded-address"), Ip], a: A::Excluded1 },
    Cmd { modes: &[M::C], roles: ROUTING, toks: &[K("ip"), K("dhcp"), K("excluded-address"), Ip, Ip], a: A::Excluded2 },
    Cmd { modes: &[M::D], roles: ROUTING, toks: &[K("network"), Ip, Mask], a: A::PoolNetwork },
    Cmd { modes: &[M::D], roles: ROUTING, toks: &[K("default-router"), Ip], a: A::PoolRouter },
    Cmd { modes: &[M::D], roles: ROUTING, toks: &[K("dns-server"), Ip], a: A::PoolDns },
    Cmd { modes: EXEC, roles: ALL, toks: &[K("ping"), Ip], a: A::Ping },
    Cmd { modes: EXEC, roles: ALL, toks: &[K("show"), K("ip"), K("interface"), K("brief")], a: A::ShIntBr },
    Cmd { modes: EXEC, roles: ROUTING, toks: &[K("show"), K("ip"), K("route")], a: A::ShRoute },
    Cmd { modes: EXEC, roles: ALL, toks: &[K("show"), K("arp")], a: A::ShArp },
    Cmd { modes: EXEC, roles: SW, toks: &[K("show"), K("mac"), K("address-table")], a: A::ShMac },
    Cmd { modes: EXEC, roles: SW, toks: &[K("show"), K("vlan"), K("brief")], a: A::ShVlan },
    Cmd { modes: EXEC, roles: SW, toks: &[K("show"), K("interfaces"), K("trunk")], a: A::ShTrunk },
    Cmd { modes: EXEC, roles: ROUTING, toks: &[K("show"), K("ip"), K("dhcp"), K("binding")], a: A::ShDhcp },
    Cmd { modes: &[M::P], roles: ALL, toks: &[K("show"), K("running-config")], a: A::ShRun },
    Cmd { modes: CFG, roles: ALL, toks: &[K("do"), Rest], a: A::Do },
    // Árbol de expansión.
    Cmd { modes: &[M::C], roles: SW, toks: &[K("spanning-tree"), K("mode"), Word], a: A::StpMode },
    Cmd { modes: &[M::C], roles: SW, toks: &[K("spanning-tree"), K("priority"), Word], a: A::StpPrio },
    Cmd { modes: &[M::C], roles: SW, toks: &[K("spanning-tree"), K("vlan"), Word, K("priority"), Word], a: A::StpVlanPrio },
    Cmd { modes: &[M::I], roles: SW, toks: &[K("spanning-tree"), K("portfast")], a: A::Portfast },
    Cmd { modes: &[M::I], roles: SW, toks: &[K("no"), K("spanning-tree"), K("portfast")], a: A::NoPortfast },
    Cmd { modes: &[M::I], roles: SW, toks: &[K("spanning-tree"), K("cost"), Word], a: A::StpCost },
    Cmd { modes: &[M::I], roles: SW, toks: &[K("spanning-tree"), K("port-priority"), Word], a: A::StpPortPrio },
    Cmd { modes: EXEC, roles: SW, toks: &[K("show"), K("spanning-tree")], a: A::ShStp },
    // RIP.
    Cmd { modes: GLOBAL, roles: ROUTING, toks: &[K("router"), K("rip")], a: A::RouterRip },
    Cmd { modes: &[M::C], roles: ROUTING, toks: &[K("no"), K("router"), K("rip")], a: A::NoRouterRip },
    Cmd { modes: &[M::R], roles: ROUTING, toks: &[K("version"), Word], a: A::RipVersion },
    Cmd { modes: &[M::R], roles: ROUTING, toks: &[K("network"), Ip], a: A::RipNetwork },
    Cmd { modes: &[M::R], roles: ROUTING, toks: &[K("no"), K("network"), Ip], a: A::NoRipNetwork },
    Cmd { modes: &[M::R], roles: ROUTING, toks: &[K("no"), K("auto-summary")], a: A::NoAutoSummary },
    Cmd { modes: &[M::R], roles: ROUTING, toks: &[K("auto-summary")], a: A::AutoSummary },
    Cmd { modes: ROUTER_MODES, roles: ROUTING, toks: &[K("passive-interface"), Iface], a: A::Passive },
    Cmd { modes: ROUTER_MODES, roles: ROUTING, toks: &[K("no"), K("passive-interface"), Iface], a: A::NoPassive },
    // OSPF.
    Cmd { modes: GLOBAL, roles: ROUTING, toks: &[K("router"), K("ospf"), Word], a: A::RouterOspf },
    Cmd { modes: &[M::C], roles: ROUTING, toks: &[K("no"), K("router"), K("ospf"), Word], a: A::NoRouterOspf },
    Cmd { modes: &[M::O], roles: ROUTING, toks: &[K("network"), Ip, Ip, K("area"), Word], a: A::OspfNetwork },
    Cmd { modes: &[M::O], roles: ROUTING, toks: &[K("no"), K("network"), Ip, Ip, K("area"), Word], a: A::NoOspfNetwork },
    Cmd { modes: OSPF_MODES, roles: ROUTING, toks: &[K("router-id"), Ip], a: A::OspfRid },
    Cmd { modes: OSPF_MODES, roles: ROUTING, toks: &[K("no"), K("router-id")], a: A::NoOspfRid },
    Cmd { modes: &[M::I], roles: ROUTING, toks: &[K("ip"), K("ospf"), K("cost"), Word], a: A::OspfCost },
    Cmd { modes: &[M::I], roles: ROUTING, toks: &[K("no"), K("ip"), K("ospf"), K("cost")], a: A::NoOspfCost },
    // Listas de acceso.
    Cmd { modes: &[M::C], roles: ROUTING, toks: &[K("access-list"), Word, Rest], a: A::AccessList },
    Cmd { modes: &[M::C], roles: ROUTING, toks: &[K("no"), K("access-list"), Word], a: A::NoAccessList },
    Cmd { modes: GLOBAL, roles: ROUTING, toks: &[K("ip"), K("access-list"), K("standard"), Word], a: A::IpAclStd },
    Cmd { modes: GLOBAL, roles: ROUTING, toks: &[K("ip"), K("access-list"), K("extended"), Word], a: A::IpAclExt },
    Cmd { modes: &[M::C], roles: ROUTING, toks: &[K("no"), K("ip"), K("access-list"), Word, Word], a: A::NoIpAcl },
    Cmd { modes: &[M::L], roles: ROUTING, toks: &[K("permit"), Rest], a: A::AclPermit },
    Cmd { modes: &[M::L], roles: ROUTING, toks: &[K("deny"), Rest], a: A::AclDeny },
    Cmd { modes: &[M::I], roles: ROUTING, toks: &[K("ip"), K("access-group"), Word, Word], a: A::AccessGroup },
    Cmd { modes: &[M::I], roles: ROUTING, toks: &[K("no"), K("ip"), K("access-group"), Word, Word], a: A::NoAccessGroup },
    Cmd { modes: EXEC, roles: ROUTING, toks: &[K("show"), K("access-lists")], a: A::ShAcl },
    // NAT.
    Cmd { modes: &[M::I], roles: ROUTER, toks: &[K("ip"), K("nat"), K("inside")], a: A::NatInside },
    Cmd { modes: &[M::I], roles: ROUTER, toks: &[K("ip"), K("nat"), K("outside")], a: A::NatOutside },
    Cmd { modes: &[M::I], roles: ROUTER, toks: &[K("no"), K("ip"), K("nat"), Word], a: A::NoNatSide },
    Cmd { modes: &[M::C], roles: ROUTER, toks: &[K("ip"), K("nat"), K("inside"), K("source"), K("static"), Rest], a: A::NatStatic },
    Cmd { modes: &[M::C], roles: ROUTER, toks: &[K("no"), K("ip"), K("nat"), K("inside"), K("source"), K("static"), Rest], a: A::NoNatStatic },
    Cmd { modes: &[M::C], roles: ROUTER, toks: &[K("ip"), K("nat"), K("inside"), K("source"), K("list"), Word, Rest], a: A::NatList },
    Cmd { modes: &[M::C], roles: ROUTER, toks: &[K("no"), K("ip"), K("nat"), K("inside"), K("source"), K("list"), Word], a: A::NoNatList },
    Cmd { modes: &[M::C], roles: ROUTER, toks: &[K("ip"), K("nat"), K("pool"), Word, Ip, Ip, Rest], a: A::NatPool },
    Cmd { modes: &[M::C], roles: ROUTER, toks: &[K("no"), K("ip"), K("nat"), K("pool"), Word], a: A::NoNatPool },
    Cmd { modes: EXEC, roles: ROUTER, toks: &[K("show"), K("ip"), K("nat"), K("translations")], a: A::ShNat },
    Cmd { modes: EXEC, roles: ROUTING, toks: &[K("show"), K("ip"), K("protocols")], a: A::ShProtocols },
    Cmd { modes: EXEC, roles: ROUTING, toks: &[K("show"), K("ip"), K("ospf"), K("neighbor")], a: A::ShOspfNbr },
    // IPv6 (solo routers).
    Cmd { modes: EXEC, roles: ALL, toks: &[K("ping"), Ip6], a: A::Ping6 },
    Cmd { modes: &[M::C], roles: ROUTER, toks: &[K("ipv6"), K("unicast-routing")], a: A::Ipv6Routing },
    Cmd { modes: &[M::C], roles: ROUTER, toks: &[K("no"), K("ipv6"), K("unicast-routing")], a: A::NoIpv6Routing },
    Cmd { modes: &[M::C], roles: ROUTER, toks: &[K("ipv6"), K("route"), Ip6Len, Ip6], a: A::Ipv6RouteNh },
    Cmd { modes: &[M::C], roles: ROUTER, toks: &[K("no"), K("ipv6"), K("route"), Ip6Len, Ip6], a: A::NoIpv6RouteNh },
    Cmd { modes: GLOBAL, roles: ROUTER, toks: &[K("ipv6"), K("router"), K("ospf"), Word], a: A::Ipv6Router },
    Cmd { modes: &[M::C], roles: ROUTER, toks: &[K("no"), K("ipv6"), K("router"), K("ospf"), Word], a: A::NoIpv6Router },
    Cmd { modes: &[M::I], roles: ROUTER, toks: &[K("ipv6"), K("address"), Ip6Len], a: A::Ipv6Addr },
    Cmd { modes: &[M::I], roles: ROUTER, toks: &[K("ipv6"), K("address"), Ip6Len, K("eui-64")], a: A::Ipv6AddrEui },
    Cmd { modes: &[M::I], roles: ROUTER, toks: &[K("ipv6"), K("address"), K("autoconfig")], a: A::Ipv6Autoconfig },
    Cmd { modes: &[M::I], roles: ROUTER, toks: &[K("no"), K("ipv6"), K("address")], a: A::NoIpv6Addr },
    Cmd { modes: &[M::I], roles: ROUTER, toks: &[K("ipv6"), K("enable")], a: A::Ipv6Enable },
    Cmd { modes: &[M::I], roles: ROUTER, toks: &[K("no"), K("ipv6"), K("enable")], a: A::NoIpv6Enable },
    Cmd { modes: &[M::I], roles: ROUTER, toks: &[K("ipv6"), K("ospf"), Word, K("area"), Word], a: A::Ipv6OspfArea },
    Cmd { modes: &[M::I], roles: ROUTER, toks: &[K("no"), K("ipv6"), K("ospf"), Word, K("area"), Word], a: A::NoIpv6OspfArea },
    Cmd { modes: EXEC, roles: ROUTER, toks: &[K("show"), K("ipv6"), K("interface"), K("brief")], a: A::ShIpv6IntBr },
    Cmd { modes: EXEC, roles: ROUTER, toks: &[K("show"), K("ipv6"), K("route")], a: A::ShIpv6Route },
    Cmd { modes: EXEC, roles: ROUTER, toks: &[K("show"), K("ipv6"), K("neighbors")], a: A::ShIpv6Nbr },
    Cmd { modes: EXEC, roles: ROUTER, toks: &[K("show"), K("ipv6"), K("ospf"), K("neighbor")], a: A::ShIpv6OspfNbr },
    // EtherChannel (switches).
    Cmd { modes: &[M::I], roles: SW, toks: &[K("channel-group"), Word, K("mode"), Word], a: A::ChannelGroup },
    Cmd { modes: &[M::I], roles: SW, toks: &[K("no"), K("channel-group")], a: A::NoChannelGroup },
    Cmd { modes: EXEC, roles: SW, toks: &[K("show"), K("etherchannel"), K("summary")], a: A::ShEtherchannel },
];

// Tabla de ayuda: una línea por palabra clave.
#[allow(clippy::too_many_lines)]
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
        "routing" => tr(
            lang,
            "Enrutar entre interfaces VLAN",
            "Route between VLAN interfaces",
        ),
        "default-gateway" => tr(
            lang,
            "Puerta de enlace de gestión",
            "Management default gateway",
        ),
        "helper-address" => tr(
            lang,
            "Reenvía DHCP a otro servidor (relay)",
            "Forward DHCP to another server (relay)",
        ),
        "dhcp" => tr(lang, "Servicio DHCP", "DHCP service"),
        "pool" => tr(
            lang,
            "Define un pool de direcciones",
            "Define an address pool",
        ),
        "excluded-address" => tr(
            lang,
            "Direcciones que DHCP no repartirá",
            "Addresses DHCP will not hand out",
        ),
        "network" => tr(lang, "Red del pool", "Pool network"),
        "default-router" => tr(
            lang,
            "Puerta de enlace que se entrega",
            "Gateway handed to clients",
        ),
        "dns-server" => tr(
            lang,
            "Servidor DNS que se entrega",
            "DNS server handed to clients",
        ),
        "encapsulation" => tr(
            lang,
            "Encapsulación de la subinterfaz",
            "Subinterface encapsulation",
        ),
        "dot1q" => tr(lang, "Etiqueta 802.1Q", "802.1Q tag"),
        "switchport" => tr(lang, "Modo del puerto de switch", "Switch port mode"),
        "mode" => tr(lang, "Modo de funcionamiento", "Operating mode"),
        "access" => tr(
            lang,
            "Puerto de acceso (una VLAN)",
            "Access port (one VLAN)",
        ),
        "trunk" => tr(
            lang,
            "Trunk 802.1Q (varias VLAN)",
            "802.1Q trunk (several VLANs)",
        ),
        "native" => tr(lang, "VLAN sin etiqueta del trunk", "Untagged trunk VLAN"),
        "allowed" => tr(
            lang,
            "VLAN permitidas: lista o all",
            "Allowed VLANs: list or all",
        ),
        "vlan" => tr(lang, "VLAN", "VLAN"),
        "name" => tr(lang, "Nombre de la VLAN", "VLAN name"),
        "no" => tr(lang, "Anula un comando", "Negate a command"),
        "shutdown" => tr(lang, "Apaga la interfaz", "Shut the interface down"),
        "description" => tr(lang, "Descripción de la interfaz", "Interface description"),
        "ping" => tr(lang, "Envía ecos ICMP", "Send ICMP echoes"),
        "show" => tr(lang, "Muestra información", "Show information"),
        "brief" => tr(
            lang,
            "Resumen de una línea por elemento",
            "One line per item",
        ),
        "arp" => tr(lang, "Tabla ARP", "ARP table"),
        "mac" => tr(
            lang,
            "Información de direcciones MAC",
            "MAC address information",
        ),
        "address-table" => tr(lang, "Tabla de direcciones MAC", "MAC address table"),
        "interfaces" => tr(lang, "Estado de las interfaces", "Interface status"),
        "binding" => tr(lang, "Concesiones DHCP", "DHCP leases"),
        "running-config" => tr(lang, "Configuración en uso", "Current configuration"),
        "do" => tr(
            lang,
            "Ejecuta un comando de modo privilegiado",
            "Run a privileged-mode command",
        ),
        "spanning-tree" => tr(lang, "Árbol de expansión (STP)", "Spanning tree (STP)"),
        "priority" => tr(
            lang,
            "Prioridad del puente (múltiplo de 4096)",
            "Bridge priority (multiple of 4096)",
        ),
        "portfast" => tr(
            lang,
            "Puerto frontera: reenvía al momento",
            "Edge port: forward at once",
        ),
        "cost" => tr(lang, "Coste del enlace", "Link cost"),
        "port-priority" => tr(
            lang,
            "Prioridad del puerto (múltiplo de 16)",
            "Port priority (multiple of 16)",
        ),
        "router" => tr(lang, "Protocolo de enrutamiento", "Routing protocol"),
        "rip" => tr(lang, "RIP versión 2", "RIP version 2"),
        "ospf" => tr(lang, "OSPF (área única)", "OSPF (single area)"),
        "version" => tr(lang, "Versión del protocolo", "Protocol version"),
        "auto-summary" => tr(lang, "Resumen por clase de red", "Classful summarization"),
        "passive-interface" => tr(
            lang,
            "Escucha pero no anuncia",
            "Listen but do not advertise",
        ),
        "router-id" => tr(lang, "Identificador del router", "Router identifier"),
        "area" => tr(lang, "Área OSPF (0 = troncal)", "OSPF area (0 = backbone)"),
        "ipv6" => tr(lang, "Configuración IPv6", "IPv6 configuration"),
        "unicast-routing" => tr(lang, "Enruta paquetes IPv6", "Route IPv6 packets"),
        "eui-64" => tr(
            lang,
            "Completa la dirección con la MAC (EUI-64)",
            "Complete the address from the MAC (EUI-64)",
        ),
        "autoconfig" => tr(
            lang,
            "Toma la dirección de los anuncios del router (SLAAC)",
            "Take the address from router advertisements (SLAAC)",
        ),
        "neighbors" => tr(lang, "Caché de vecinos IPv6", "IPv6 neighbor cache"),
        "channel-group" => tr(
            lang,
            "Añade el puerto a un EtherChannel",
            "Add the port to an EtherChannel",
        ),
        "etherchannel" => tr(lang, "Grupos de EtherChannel", "EtherChannel groups"),
        "summary" => tr(lang, "Resumen", "Summary"),
        "access-list" => tr(lang, "Lista de acceso", "Access list"),
        "standard" => tr(lang, "Solo mira el origen", "Matches the source only"),
        "extended" => tr(
            lang,
            "Protocolo, origen, destino y puertos",
            "Protocol, source, destination and ports",
        ),
        "permit" => tr(lang, "Deja pasar", "Allow"),
        "deny" => tr(lang, "Descarta", "Drop"),
        "access-group" => tr(lang, "Aplica una lista de acceso", "Apply an access list"),
        "nat" => tr(lang, "Traducción de direcciones", "Address translation"),
        "inside" => tr(lang, "Lado interior", "Inside side"),
        "outside" => tr(lang, "Lado exterior", "Outside side"),
        "source" => tr(lang, "Traduce el origen", "Translate the source"),
        "static" => tr(lang, "Traducción fija", "Fixed translation"),
        "list" => tr(
            lang,
            "Traducción dinámica según una ACL",
            "Dynamic translation by ACL",
        ),
        "translations" => tr(lang, "Tabla de traducciones", "Translation table"),
        "protocols" => tr(lang, "Protocolos de enrutamiento", "Routing protocols"),
        "neighbor" => tr(lang, "Vecinos", "Neighbors"),
        "access-lists" => tr(
            lang,
            "Listas de acceso y contadores",
            "Access lists and counters",
        ),
        _ => "",
    }
}

fn role_bits(role: Role) -> u8 {
    match role {
        Role::Router => ROUTER,
        Role::Switch { l3: false } => L2,
        Role::Switch { l3: true } => L3SW,
        Role::Host | Role::Inert | Role::Ap => 0,
    }
}

fn applies(c: &Cmd, mode: &Mode, role: Role) -> bool {
    c.roles & role_bits(role) != 0 && c.modes.contains(&M::of(mode))
}

fn rest_index(c: &Cmd) -> Option<usize> {
    c.toks.iter().position(|t| *t == Rest)
}

/// Subinterfaz escrita por el usuario (`g0/0.10`) sobre un puerto existente.
fn sub_name(d: &DeviceRt, w: &str) -> Option<(usize, String)> {
    if d.role != Role::Router {
        return None;
    }
    let (base, num) = w.split_once('.')?;
    let n: u16 = num.parse().ok().filter(|n| (1..=4094).contains(n))?;
    let port = d.resolve_port(base)?;
    Some((port, format!("{}.{n}", d.ports[port].name)))
}

fn vlan_num(w: &str) -> Option<u16> {
    w.parse().ok().filter(|v| (1..=4094).contains(v))
}

fn tok_matches(t: T, w: &str, d: &DeviceRt) -> bool {
    match t {
        K(k) => k.starts_with(&w.to_ascii_lowercase()),
        Ip => parse_ipv4(w).is_some(),
        Ip6 => crate::addr6::parse_ipv6(w).is_some(),
        Ip6Len => phase5::parse_addr6_len(w).is_some(),
        Mask => parse_ipv4(w).and_then(mask_to_len).is_some(),
        Iface => {
            d.resolve_port(w).is_some() || sub_name(d, w).is_some() || d.resolve_l3(w).is_some()
        }
        Vlan => vlan_num(w).is_some(),
        Word | Rest => true,
    }
}

enum Filter {
    Ok(Vec<&'static Cmd>),
    Invalid(usize),
    Ambiguous(usize, Vec<&'static str>),
}

/// Candidatos que aceptan todas las palabras dadas.
fn filter(mode: &Mode, d: &DeviceRt, words: &[&str]) -> Filter {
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
        let lw = w.to_ascii_lowercase();
        if let Some(exact) = kws.iter().find(|k| **k == lw).copied() {
            // Una palabra clave exacta gana a los argumentos libres y a otros prefijos.
            next.retain(|c| at_kw(c) == Some(exact));
        } else if kws.len() > 1 {
            return Filter::Ambiguous(i, kws.into_iter().collect());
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

fn parse(mode: &Mode, d: &DeviceRt, words: &[&str]) -> Parse {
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
    let suffix = match &d.mode {
        Mode::User => ">",
        Mode::Privileged => "#",
        Mode::Config => "(config)#",
        Mode::ConfigIf(Target::Sub(_)) => "(config-subif)#",
        Mode::ConfigIf(_) => "(config-if)#",
        Mode::ConfigVlan(_) => "(config-vlan)#",
        Mode::DhcpPool(_) => "(dhcp-config)#",
        Mode::RouterRip | Mode::RouterOspf(_) => "(config-router)#",
        Mode::RouterOspf6(_) => "(config-rtr)#",
        Mode::Acl(_, AclKind::Standard) => "(config-std-nacl)#",
        Mode::Acl(_, AclKind::Extended) => "(config-ext-nacl)#",
    };
    format!("{}{suffix}", d.hostname())
}

fn arg_label(lang: Locale, t: T) -> (&'static str, &'static str) {
    match t {
        Ip => ("A.B.C.D", tr(lang, "Dirección IPv4", "IPv4 address")),
        Mask => ("A.B.C.D", tr(lang, "Máscara de red", "Network mask")),
        Ip6 => ("X:X:X::X", tr(lang, "Dirección IPv6", "IPv6 address")),
        Ip6Len => (
            "X:X:X::X/<0-128>",
            tr(lang, "Dirección IPv6 y prefijo", "IPv6 address and prefix"),
        ),
        Iface => (
            "<iface>",
            tr(
                lang,
                "Interfaz, p. ej. g0/0 o g0/0.10",
                "Interface, e.g. g0/0 or g0/0.10",
            ),
        ),
        Vlan => ("<1-4094>", tr(lang, "Número de VLAN", "VLAN number")),
        Word => ("<name>", tr(lang, "Nombre o lista", "Name or list")),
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

/// `10,20,30-32` o `all`. Vacía = todas.
pub(crate) fn parse_vlan_list(s: &str) -> Option<Vec<u16>> {
    if s.eq_ignore_ascii_case("all") {
        return Some(Vec::new());
    }
    let mut out = BTreeSet::new();
    for part in s.split(',') {
        match part.split_once('-') {
            Some((a, b)) => {
                let (a, b) = (vlan_num(a)?, vlan_num(b)?);
                if a > b {
                    return None;
                }
                out.extend(a..=b);
            }
            None => {
                out.insert(vlan_num(part)?);
            }
        }
    }
    Some(out.into_iter().collect())
}

fn vlan_list_text(v: &[u16]) -> String {
    if v.is_empty() {
        return "all".to_owned();
    }
    let mut parts = Vec::new();
    let mut i = 0;
    while i < v.len() {
        let start = v[i];
        let mut end = start;
        while i + 1 < v.len() && v[i + 1] == end + 1 {
            i += 1;
            end = v[i];
        }
        parts.push(if start == end {
            start.to_string()
        } else {
            format!("{start}-{end}")
        });
        i += 1;
    }
    parts.join(",")
}

fn pad(s: &str, w: usize) -> String {
    format!("{s:<w$}")
}

fn port_cfg<'a>(cfg: &'a mut DeviceConfig, d: &DeviceRt, port: usize) -> &'a mut InterfaceConfig {
    let p = &d.ports[port];
    cfg.interfaces
        .entry(p.id.clone())
        .or_insert_with(|| InterfaceConfig {
            shutdown: p.shutdown,
            ..InterfaceConfig::default()
        })
}

fn sub_cfg<'a>(cfg: &'a mut DeviceConfig, name: &str) -> Option<&'a mut SubinterfaceConfig> {
    cfg.subinterfaces.iter_mut().find(|s| s.id == name)
}

fn svi_cfg(cfg: &mut DeviceConfig, vlan: u16) -> Option<&mut SviConfig> {
    cfg.vlan_interfaces.iter_mut().find(|s| s.vlan == vlan)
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
        let Filter::Ok(cands) = filter(&d.mode, d, prefix) else {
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
        let Filter::Ok(cands) = filter(&d.mode, d, prefix) else {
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
        match parse(&d.mode, d, &words) {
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
                    kws.join(", ")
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

    // Despachador de la tabla de comandos: largo por naturaleza (un brazo por acción).
    #[allow(clippy::too_many_lines, clippy::many_single_char_names)]
    fn exec(&mut self, dev: &str, a: A, args: &[String]) {
        let lang = self.lang;
        let Some(d) = self.devices.get(dev).cloned() else {
            return;
        };
        let mode = d.mode.clone();
        let mut cfg = d.config().clone();
        let mut new_mode = mode.clone();
        let mut changed = false;
        let mut msg = String::new();
        let arg = |i: usize| args.get(i).map_or("", String::as_str);
        let target = match &mode {
            Mode::ConfigIf(t) => Some(t.clone()),
            _ => None,
        };
        let err = |es: &'static str, en: &'static str| format!("% {}\n", tr(lang, es, en));

        match a {
            A::Enable | A::End => new_mode = Mode::Privileged,
            A::Disable => new_mode = Mode::User,
            A::Exit => {
                new_mode = match mode {
                    Mode::User | Mode::Privileged => Mode::User,
                    Mode::Config => Mode::Privileged,
                    Mode::ConfigIf(_)
                    | Mode::ConfigVlan(_)
                    | Mode::DhcpPool(_)
                    | Mode::RouterRip
                    | Mode::RouterOspf(_)
                    | Mode::RouterOspf6(_)
                    | Mode::Acl(..) => Mode::Config,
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
                    msg = err(
                        "Nombre no válido: empieza por letra y usa letras, números o guiones (máx. 63).",
                        "Invalid name: start with a letter and use letters, digits or hyphens (max 63).",
                    );
                }
            }
            A::Interface => {
                if let Some((_, name)) = sub_name(&d, arg(0)) {
                    if sub_cfg(&mut cfg, &name).is_none() {
                        let parent = d.ports[d
                            .resolve_port(arg(0).split('.').next().unwrap_or(""))
                            .unwrap_or(0)]
                        .id
                        .clone();
                        cfg.subinterfaces.push(SubinterfaceConfig {
                            id: name.clone(),
                            parent,
                            vlan: 0,
                            shutdown: false,
                            ipv4: None,
                            helper_address: None,
                            ..Default::default()
                        });
                        changed = true;
                    }
                    new_mode = Mode::ConfigIf(Target::Sub(name));
                } else if let Some(p) = d.resolve_port(arg(0)) {
                    new_mode = Mode::ConfigIf(Target::Port(p));
                } else if let Some(i) = d.resolve_l3(arg(0))
                    && let L3Kind::Svi(v) = d.l3[i].kind
                {
                    new_mode = Mode::ConfigIf(Target::Svi(v));
                }
            }
            A::InterfaceVlan => {
                let v = vlan_num(arg(0)).unwrap_or(1);
                if svi_cfg(&mut cfg, v).is_none() {
                    cfg.vlan_interfaces.push(SviConfig {
                        vlan: v,
                        shutdown: false,
                        ipv4: None,
                        helper_address: None,
                        ..Default::default()
                    });
                    cfg.vlan_interfaces.sort_by_key(|s| s.vlan);
                    changed = true;
                }
                new_mode = Mode::ConfigIf(Target::Svi(v));
            }
            A::IpAddr | A::NoIpAddr => {
                let Some(t) = &target else { return };
                let value = if a == A::IpAddr {
                    match parse_iface_addr(arg(0), arg(1)) {
                        Ok(addr) => {
                            let clash = d.l3.iter().find(|x| {
                                Some(x.name.as_str()) != self.target_l3_name(&d, t).as_deref()
                                    && x.addr.is_some_and(|y| {
                                        y.prefix().contains(addr.ip) || addr.prefix().contains(y.ip)
                                    })
                            });
                            if let Some(x) = clash {
                                msg = format!(
                                    "% {} {} {}\n",
                                    addr.prefix(),
                                    tr(lang, "se solapa con", "overlaps with"),
                                    x.name
                                );
                                None
                            } else {
                                Some(Some(Ipv4Config::Static {
                                    address: addr.ip.to_string(),
                                    prefix_length: addr.len,
                                }))
                            }
                        }
                        Err(code) => {
                            msg = match code {
                                "not-host" => err(
                                    "La dirección es de red o de difusión para esa máscara.",
                                    "That is a network or broadcast address for the mask.",
                                ),
                                "bad-mask" => err("Máscara no válida.", "Invalid mask."),
                                _ => err("Dirección no válida.", "Invalid address."),
                            };
                            None
                        }
                    }
                } else {
                    Some(None)
                };
                if let Some(v) = value {
                    match t {
                        Target::Port(p) if d.role.is_switch() => {
                            let _ = p;
                            msg = err(
                                "En un switch, la dirección IP va en una interfaz VLAN (interface vlan N).",
                                "On a switch, the IP address goes on a VLAN interface (interface vlan N).",
                            );
                        }
                        Target::Port(p) => {
                            port_cfg(&mut cfg, &d, *p).ipv4 = v;
                            changed = true;
                        }
                        Target::Sub(n) => {
                            if let Some(s) = sub_cfg(&mut cfg, n) {
                                if s.vlan == 0 && a == A::IpAddr {
                                    msg = err(
                                        "Configura antes «encapsulation dot1q N».",
                                        "Configure “encapsulation dot1q N” first.",
                                    );
                                } else {
                                    s.ipv4 = v;
                                    changed = true;
                                }
                            }
                        }
                        Target::Svi(vl) => {
                            if let Some(s) = svi_cfg(&mut cfg, *vl) {
                                s.ipv4 = v;
                                changed = true;
                            }
                        }
                    }
                }
            }
            A::Shut | A::NoShut => {
                let Some(t) = &target else { return };
                let down = a == A::Shut;
                match t {
                    Target::Port(p) => port_cfg(&mut cfg, &d, *p).shutdown = down,
                    Target::Sub(n) => {
                        if let Some(s) = sub_cfg(&mut cfg, n) {
                            s.shutdown = down;
                        }
                    }
                    Target::Svi(v) => {
                        if let Some(s) = svi_cfg(&mut cfg, *v) {
                            s.shutdown = down;
                        }
                    }
                }
                changed = true;
                let name = self.target_l3_name(&d, t).unwrap_or_default();
                msg = format!(
                    "{} {}: {}\n",
                    tr(lang, "Interfaz", "Interface"),
                    long_iface_name(&name),
                    if down {
                        tr(lang, "apagada administrativamente", "administratively down")
                    } else {
                        tr(lang, "activada", "enabled")
                    }
                );
            }
            A::Desc | A::NoDesc => match &target {
                Some(Target::Port(p)) => {
                    port_cfg(&mut cfg, &d, *p).description =
                        (a == A::Desc).then(|| arg(0).to_owned());
                    changed = true;
                }
                _ => {
                    msg = err(
                        "Solo las interfaces físicas admiten descripción.",
                        "Only physical interfaces take a description.",
                    );
                }
            },
            A::Encap => {
                if let Some(Target::Sub(n)) = &target {
                    let v = vlan_num(arg(0)).unwrap_or(1);
                    if let Some(s) = sub_cfg(&mut cfg, n) {
                        s.vlan = v;
                        changed = true;
                    }
                } else {
                    msg = err(
                        "La encapsulación se configura en una subinterfaz (g0/0.10).",
                        "Encapsulation is set on a subinterface (g0/0.10).",
                    );
                }
            }
            A::Helper | A::NoHelper => {
                let value = (a == A::Helper).then(|| arg(0).to_owned());
                match &target {
                    Some(Target::Port(p)) if !d.role.is_switch() => {
                        port_cfg(&mut cfg, &d, *p).helper_address = value;
                    }
                    Some(Target::Sub(n)) => {
                        if let Some(s) = sub_cfg(&mut cfg, n) {
                            s.helper_address = value;
                        }
                    }
                    Some(Target::Svi(v)) => {
                        if let Some(s) = svi_cfg(&mut cfg, *v) {
                            s.helper_address = value;
                        }
                    }
                    _ => return,
                }
                changed = true;
            }
            A::SwModeAccess | A::SwModeTrunk | A::SwAccessVlan | A::SwNativeVlan | A::SwAllowed => {
                let Some(Target::Port(p)) = target else {
                    msg = err(
                        "Este comando es para puertos físicos del switch.",
                        "This command is for physical switch ports.",
                    );
                    return self.finish_exec(dev, msg, None, new_mode);
                };
                let c = port_cfg(&mut cfg, &d, p);
                let sp = c.switchport.get_or_insert_with(SwitchportConfig::default);
                match a {
                    A::SwModeAccess => sp.mode = SwitchportMode::Access,
                    A::SwModeTrunk => sp.mode = SwitchportMode::Trunk,
                    A::SwAccessVlan => sp.access_vlan = vlan_num(arg(0)).unwrap_or(1),
                    A::SwNativeVlan => sp.native_vlan = vlan_num(arg(0)).unwrap_or(1),
                    _ => {
                        if let Some(list) = parse_vlan_list(arg(0)) {
                            sp.allowed_vlans = list;
                        } else {
                            msg = err(
                                "Lista de VLAN no válida (ej.: 10,20,30-40 o all).",
                                "Invalid VLAN list (e.g. 10,20,30-40 or all).",
                            );
                            return self.finish_exec(dev, msg, None, new_mode);
                        }
                    }
                }
                changed = true;
                if a == A::SwAccessVlan {
                    let v = vlan_num(arg(0)).unwrap_or(1);
                    if !cfg.vlans.iter().any(|x| x.id == v) && v != 1 {
                        // Como en los equipos reales, asignar un puerto a una VLAN la crea.
                        cfg.vlans.push(VlanConfig {
                            id: v,
                            name: format!("VLAN{v:04}"),
                        });
                        cfg.vlans.sort_by_key(|x| x.id);
                        msg = format!(
                            "% {} {v} {}\n",
                            tr(lang, "La VLAN", "VLAN"),
                            tr(
                                lang,
                                "no existía: se ha creado.",
                                "did not exist: it has been created."
                            )
                        );
                    }
                }
            }
            A::Vlan => {
                let v = vlan_num(arg(0)).unwrap_or(1);
                if v != 1 && !cfg.vlans.iter().any(|x| x.id == v) {
                    cfg.vlans.push(VlanConfig {
                        id: v,
                        name: format!("VLAN{v:04}"),
                    });
                    cfg.vlans.sort_by_key(|x| x.id);
                    changed = true;
                }
                new_mode = Mode::ConfigVlan(v);
            }
            A::NoVlan => {
                let v = vlan_num(arg(0)).unwrap_or(1);
                if v == 1 {
                    msg = err("La VLAN 1 no se puede borrar.", "VLAN 1 cannot be deleted.");
                } else {
                    let before = cfg.vlans.len();
                    cfg.vlans.retain(|x| x.id != v);
                    changed = cfg.vlans.len() != before;
                }
            }
            A::VlanName => {
                if let Mode::ConfigVlan(v) = mode
                    && let Some(x) = cfg.vlans.iter_mut().find(|x| x.id == v)
                {
                    arg(0).clone_into(&mut x.name);
                    changed = true;
                } else if let Mode::ConfigVlan(1) = mode {
                    msg = err(
                        "La VLAN 1 no se puede renombrar.",
                        "VLAN 1 cannot be renamed.",
                    );
                }
            }
            A::IpRouting | A::NoIpRouting => {
                cfg.ip_routing = a == A::IpRouting;
                changed = true;
            }
            A::DefaultGw => {
                cfg.default_gateway = Some(arg(0).to_owned());
                changed = true;
            }
            A::NoDefaultGw => {
                cfg.default_gateway = None;
                changed = true;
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
                            d.resolve_l3(arg(2)).map(|i| d.l3[i].name.clone())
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
                            msg = err("Esa ruta no existe.", "No such route.");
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
            A::DhcpPool => {
                let name = arg(0).to_owned();
                if !cfg.dhcp_pools.iter().any(|p| p.name == name) {
                    cfg.dhcp_pools.push(DhcpPool {
                        name: name.clone(),
                        network: None,
                        default_router: None,
                        dns_server: None,
                    });
                    changed = true;
                }
                new_mode = Mode::DhcpPool(name);
            }
            A::NoDhcpPool => {
                let before = cfg.dhcp_pools.len();
                cfg.dhcp_pools.retain(|p| p.name != arg(0));
                changed = cfg.dhcp_pools.len() != before;
            }
            A::PoolNetwork | A::PoolRouter | A::PoolDns => {
                let Mode::DhcpPool(name) = &mode else { return };
                let Some(p) = cfg.dhcp_pools.iter_mut().find(|p| &p.name == name) else {
                    return;
                };
                match a {
                    A::PoolNetwork => {
                        let (Some(net), Some(len)) =
                            (parse_ipv4(arg(0)), parse_ipv4(arg(1)).and_then(mask_to_len))
                        else {
                            return;
                        };
                        p.network = Some(Prefix::new(net, len).to_string());
                    }
                    A::PoolRouter => p.default_router = Some(arg(0).to_owned()),
                    _ => p.dns_server = Some(arg(0).to_owned()),
                }
                changed = true;
            }
            A::Excluded1 | A::Excluded2 => {
                let start = arg(0).to_owned();
                let end = if a == A::Excluded2 {
                    arg(1).to_owned()
                } else {
                    start.clone()
                };
                cfg.dhcp_excluded.push(AddressRange { start, end });
                changed = true;
            }
            A::Ping => {
                if let Some(ip) = parse_ipv4(arg(0))
                    && self.start_ping(dev, std::net::IpAddr::V4(ip), 5, PingStyle::Router)
                        == Err("no-ip")
                {
                    msg = err(
                        "Ninguna interfaz tiene dirección IP.",
                        "No interface has an IP address.",
                    );
                }
            }
            A::Ping6 => {
                if let Some(ip) = crate::addr6::parse_ipv6(arg(0))
                    && self.start_ping(dev, std::net::IpAddr::V6(ip), 5, PingStyle::Router)
                        == Err("no-ip")
                {
                    msg = err("Ninguna interfaz tiene IPv6.", "No interface has IPv6.");
                }
            }
            A::ShIntBr => msg = self.show_ip_int_brief(dev),
            A::ShRoute => msg = self.show_ip_route(dev),
            A::ShArp => msg = self.show_arp(dev),
            A::ShMac => msg = self.show_mac(dev),
            A::ShVlan => msg = self.show_vlan(dev),
            A::ShTrunk => msg = self.show_trunk(dev),
            A::ShDhcp => msg = self.show_dhcp(dev),
            A::ShRun => msg = self.show_run(dev),
            A::Do => {
                let words: Vec<&str> = arg(0).split_whitespace().collect();
                match parse(&Mode::Privileged, &d, &words) {
                    Parse::Ok(c, sub)
                        if matches!(
                            c.a,
                            A::ShIntBr
                                | A::ShRoute
                                | A::ShArp
                                | A::ShMac
                                | A::ShVlan
                                | A::ShTrunk
                                | A::ShDhcp
                                | A::ShRun
                                | A::Ping
                                | A::ShStp
                                | A::ShAcl
                                | A::ShNat
                                | A::ShProtocols
                                | A::ShOspfNbr
                                | A::Ping6
                                | A::ShIpv6IntBr
                                | A::ShIpv6Route
                                | A::ShIpv6Nbr
                                | A::ShIpv6OspfNbr
                                | A::ShEtherchannel
                        ) =>
                    {
                        self.exec(dev, c.a, &sub);
                    }
                    _ => {
                        msg = err(
                            "«do» solo admite comandos show y ping.",
                            "“do” only accepts show and ping commands.",
                        );
                    }
                }
            }
            _ => {
                let r = self
                    .exec_phase5(&d, a, args, &mut cfg, &mode)
                    .unwrap_or_else(|| self.exec_phase3(&d, a, args, &mut cfg, &mode));
                msg = r.0;
                changed = r.1;
                if let Some(m) = r.2 {
                    new_mode = m;
                }
            }
        }
        self.finish_exec(dev, msg, changed.then_some(cfg), new_mode);
    }

    /// Órdenes de la Fase 3. Devuelve (mensaje, si cambió la configuración, modo nuevo).
    #[allow(clippy::too_many_lines, clippy::many_single_char_names)]
    fn exec_phase3(
        &self,
        d: &DeviceRt,
        a: A,
        args: &[String],
        cfg: &mut DeviceConfig,
        mode: &Mode,
    ) -> (String, bool, Option<Mode>) {
        let lang = self.lang;
        let dev = d.id.as_str();
        let arg = |i: usize| args.get(i).map_or("", String::as_str);
        let err = |es: &'static str, en: &'static str| format!("% {}\n", tr(lang, es, en));
        let target = match mode {
            Mode::ConfigIf(t) => Some(t.clone()),
            _ => None,
        };
        let mut msg = String::new();
        let mut changed = false;
        let mut new_mode = None;
        match a {
            A::StpMode => {
                let m = match arg(0).to_ascii_lowercase().as_str() {
                    "stp" | "pvst" | "ieee" => Some(StpMode::Stp),
                    "rstp" | "rapid-pvst" | "rapid" => Some(StpMode::Rstp),
                    _ => None,
                };
                if let Some(m) = m {
                    cfg.stp.mode = m;
                    changed = true;
                } else {
                    msg = err(
                        "Modo no válido: stp o rapid-pvst.",
                        "Invalid mode: stp or rapid-pvst.",
                    );
                }
            }
            A::StpPrio | A::StpVlanPrio => {
                let v = if a == A::StpPrio { arg(0) } else { arg(1) };
                match v.parse::<u16>() {
                    Ok(p) if p <= 61_440 && p.is_multiple_of(4096) => {
                        cfg.stp.priority = p;
                        changed = true;
                        if a == A::StpVlanPrio {
                            msg = format!(
                                "{}\n",
                                tr(
                                    lang,
                                    "Nota: hay un solo árbol para todas las VLAN; la prioridad se aplica a todas.",
                                    "Note: there is one tree for all VLANs; the priority applies to all of them."
                                )
                            );
                        }
                    }
                    _ => {
                        msg = err(
                            "La prioridad va de 0 a 61440 en múltiplos de 4096.",
                            "Priority ranges from 0 to 61440 in steps of 4096.",
                        );
                    }
                }
            }
            A::Portfast | A::NoPortfast | A::StpCost | A::StpPortPrio => {
                let Some(Target::Port(p)) = target else {
                    return (
                        err(
                            "Este comando es para puertos físicos del switch.",
                            "This command is for physical switch ports.",
                        ),
                        false,
                        None,
                    );
                };
                let c = port_cfg(cfg, d, p);
                let sp = c.stp.get_or_insert_with(StpPortConfig::default);
                match a {
                    A::Portfast => sp.edge = true,
                    A::NoPortfast => sp.edge = false,
                    A::StpCost => match arg(0).parse::<u32>() {
                        Ok(v) if (1..=200_000_000).contains(&v) => sp.cost = Some(v),
                        _ => {
                            return (
                                err(
                                    "Coste no válido (1-200000000).",
                                    "Invalid cost (1-200000000).",
                                ),
                                false,
                                None,
                            );
                        }
                    },
                    _ => match arg(0).parse::<u8>() {
                        Ok(v) if v.is_multiple_of(16) => sp.priority = Some(v),
                        _ => {
                            return (
                                err(
                                    "Prioridad no válida: de 0 a 240 en múltiplos de 16.",
                                    "Invalid priority: 0 to 240 in steps of 16.",
                                ),
                                false,
                                None,
                            );
                        }
                    },
                }
                if *sp == StpPortConfig::default() {
                    c.stp = None;
                }
                changed = true;
                if a == A::Portfast {
                    msg = format!(
                        "{}\n",
                        tr(
                            lang,
                            "Aviso: usa portfast solo hacia equipos finales. Si llega una BPDU, el puerto vuelve a participar en el árbol.",
                            "Warning: use portfast only towards end devices. If a BPDU arrives, the port rejoins the tree."
                        )
                    );
                }
            }
            A::RouterRip => {
                if cfg.rip.is_none() {
                    cfg.rip = Some(RipConfig {
                        networks: Vec::new(),
                        passive_interfaces: Vec::new(),
                    });
                    changed = true;
                }
                new_mode = Some(Mode::RouterRip);
            }
            A::NoRouterRip => changed = cfg.rip.take().is_some(),
            A::RipVersion => {
                if arg(0) != "2" {
                    msg = err(
                        "Solo se admite RIP versión 2.",
                        "Only RIP version 2 is supported.",
                    );
                }
            }
            A::RipNetwork | A::NoRipNetwork => {
                let Some(ip) = parse_ipv4(arg(0)) else {
                    return (msg, false, None);
                };
                let net = crate::routing::classful(ip).network.to_string();
                if let Some(r) = cfg.rip.as_mut() {
                    let had = r.networks.contains(&net);
                    r.networks.retain(|n| n != &net);
                    if a == A::RipNetwork {
                        r.networks.push(net);
                        r.networks.sort();
                    }
                    changed = had || a == A::RipNetwork;
                }
            }
            A::AutoSummary => {
                msg = err(
                    "El resumen automático no está disponible: RIP anuncia siempre las subredes.",
                    "Auto-summary is not available: RIP always advertises subnets.",
                );
            }
            A::Passive | A::NoPassive => {
                let Some(i) = d.resolve_l3(arg(0)) else {
                    return (
                        err(
                            "Esa interfaz no tiene capa 3.",
                            "That interface has no layer 3.",
                        ),
                        false,
                        None,
                    );
                };
                let name = d.l3[i].name.clone();
                let list = match mode {
                    Mode::RouterRip => cfg.rip.as_mut().map(|r| &mut r.passive_interfaces),
                    Mode::RouterOspf(_) => cfg.ospf.as_mut().map(|o| &mut o.passive_interfaces),
                    Mode::RouterOspf6(_) => cfg.ospfv3.as_mut().map(|o| &mut o.passive_interfaces),
                    _ => None,
                };
                if let Some(l) = list {
                    l.retain(|x| x != &name);
                    if a == A::Passive {
                        l.push(name);
                        l.sort();
                    }
                    changed = true;
                }
            }
            A::RouterOspf => {
                let Some(pid) = arg(0).parse::<u16>().ok().filter(|p| *p >= 1) else {
                    return (
                        err(
                            "Número de proceso no válido (1-65535).",
                            "Invalid process number (1-65535).",
                        ),
                        false,
                        None,
                    );
                };
                match &cfg.ospf {
                    Some(o) if o.process_id != pid => {
                        return (
                            err(
                                "Ya hay un proceso OSPF con otro número; bórralo antes con «no router ospf N».",
                                "Another OSPF process exists; remove it first with “no router ospf N”.",
                            ),
                            false,
                            None,
                        );
                    }
                    Some(_) => {}
                    None => {
                        cfg.ospf = Some(OspfConfig {
                            process_id: pid,
                            router_id: None,
                            networks: Vec::new(),
                            passive_interfaces: Vec::new(),
                        });
                        changed = true;
                    }
                }
                new_mode = Some(Mode::RouterOspf(pid));
            }
            A::NoRouterOspf => {
                if cfg
                    .ospf
                    .as_ref()
                    .is_some_and(|o| o.process_id.to_string() == arg(0))
                {
                    cfg.ospf = None;
                    changed = true;
                } else {
                    msg = err("No existe ese proceso OSPF.", "No such OSPF process.");
                }
            }
            A::OspfNetwork | A::NoOspfNetwork => {
                let Some(area) = phase5::parse_area(arg(2)) else {
                    return (err("Área no válida.", "Invalid area."), false, None);
                };
                let (Some(ip), Some(w)) = (parse_ipv4(arg(0)), parse_ipv4(arg(1))) else {
                    return (msg, false, None);
                };
                let net = OspfNetwork {
                    address: std::net::Ipv4Addr::from(u32::from(ip) & !u32::from(w)).to_string(),
                    wildcard: w.to_string(),
                    area,
                };
                if let Some(o) = cfg.ospf.as_mut() {
                    let had = o.networks.contains(&net);
                    o.networks.retain(|n| n != &net);
                    if a == A::OspfNetwork {
                        o.networks.push(net);
                    }
                    changed = had || a == A::OspfNetwork;
                }
            }
            A::OspfRid | A::NoOspfRid if matches!(mode, Mode::RouterOspf6(_)) => {
                if let Some(o) = cfg.ospfv3.as_mut() {
                    o.router_id = (a == A::OspfRid).then(|| arg(0).to_owned());
                    changed = true;
                }
            }
            A::OspfRid | A::NoOspfRid => {
                if let Some(o) = cfg.ospf.as_mut() {
                    o.router_id = (a == A::OspfRid).then(|| arg(0).to_owned());
                    changed = true;
                    msg = format!(
                        "{}\n",
                        tr(
                            lang,
                            "El proceso OSPF se reinicia con el identificador nuevo.",
                            "The OSPF process restarts with the new router-id."
                        )
                    );
                }
            }
            A::OspfCost | A::NoOspfCost => {
                let Some(Target::Port(p)) = target else {
                    return (
                        err(
                            "El coste OSPF se configura en interfaces físicas.",
                            "The OSPF cost is set on physical interfaces.",
                        ),
                        false,
                        None,
                    );
                };
                let value = if a == A::OspfCost {
                    match arg(0).parse::<u32>() {
                        Ok(v) if (1..=65_535).contains(&v) => Some(v),
                        _ => {
                            return (
                                err("Coste no válido (1-65535).", "Invalid cost (1-65535)."),
                                false,
                                None,
                            );
                        }
                    }
                } else {
                    None
                };
                port_cfg(cfg, d, p).ospf_cost = value;
                changed = true;
            }
            A::AccessList => {
                let name = arg(0);
                let Some(kind) = acl_number_kind(name) else {
                    return (
                        err(
                            "Número de lista no válido: 1-99 estándar, 100-199 extendida.",
                            "Invalid list number: 1-99 standard, 100-199 extended.",
                        ),
                        false,
                        None,
                    );
                };
                let words: Vec<&str> = arg(1).split_whitespace().collect();
                match parse_acl_entry(kind, &words) {
                    Ok(e) => {
                        acl_push(cfg, name, kind, e);
                        changed = true;
                    }
                    Err(w) => msg = invalid_at(lang, &w),
                }
            }
            A::NoAccessList => {
                let before = cfg.acls.len();
                cfg.acls.retain(|x| x.name != arg(0));
                changed = cfg.acls.len() != before;
            }
            A::IpAclStd | A::IpAclExt => {
                let kind = if a == A::IpAclStd {
                    AclKind::Standard
                } else {
                    AclKind::Extended
                };
                let name = arg(0).to_owned();
                match cfg.acls.iter().find(|x| x.name == name) {
                    Some(x) if x.kind != kind => {
                        return (
                            err(
                                "Ya existe una lista con ese nombre de otro tipo.",
                                "A list with that name and another type exists.",
                            ),
                            false,
                            None,
                        );
                    }
                    Some(_) => {}
                    None => {
                        if acl_number_kind(&name).is_some_and(|k| k != kind) {
                            return (
                                err(
                                    "Ese número corresponde al otro tipo de lista.",
                                    "That number belongs to the other list type.",
                                ),
                                false,
                                None,
                            );
                        }
                        cfg.acls.push(Acl {
                            name: name.clone(),
                            kind,
                            entries: Vec::new(),
                        });
                        changed = true;
                    }
                }
                new_mode = Some(Mode::Acl(name, kind));
            }
            A::NoIpAcl => {
                let before = cfg.acls.len();
                cfg.acls.retain(|x| x.name != arg(1));
                changed = cfg.acls.len() != before;
            }
            A::AclPermit | A::AclDeny => {
                let Mode::Acl(name, kind) = mode else {
                    return (msg, false, None);
                };
                let mut words = vec![if a == A::AclPermit { "permit" } else { "deny" }];
                words.extend(arg(0).split_whitespace());
                match parse_acl_entry(*kind, &words) {
                    Ok(e) => {
                        acl_push(cfg, name, *kind, e);
                        changed = true;
                    }
                    Err(w) => msg = invalid_at(lang, &w),
                }
            }
            A::AccessGroup | A::NoAccessGroup => {
                let inbound = match arg(1).to_ascii_lowercase().as_str() {
                    "in" => true,
                    "out" => false,
                    _ => return (invalid_at(lang, arg(1)), false, None),
                };
                let value = (a == A::AccessGroup).then(|| arg(0).to_owned());
                let slot = match &target {
                    Some(Target::Port(p)) if !d.role.is_switch() => {
                        let c = port_cfg(cfg, d, *p);
                        Some(if inbound {
                            &mut c.acl_in
                        } else {
                            &mut c.acl_out
                        })
                    }
                    Some(Target::Sub(n)) => sub_cfg(cfg, n).map(|s| {
                        if inbound {
                            &mut s.acl_in
                        } else {
                            &mut s.acl_out
                        }
                    }),
                    Some(Target::Svi(v)) => svi_cfg(cfg, *v).map(|s| {
                        if inbound {
                            &mut s.acl_in
                        } else {
                            &mut s.acl_out
                        }
                    }),
                    _ => None,
                };
                if let Some(slot) = slot {
                    *slot = value;
                    changed = true;
                } else {
                    msg = err(
                        "En un switch, la lista se aplica en una interfaz VLAN.",
                        "On a switch, apply the list on a VLAN interface.",
                    );
                }
            }
            A::NatInside | A::NatOutside | A::NoNatSide => {
                let value = match a {
                    A::NatInside => Some(NatSide::Inside),
                    A::NatOutside => Some(NatSide::Outside),
                    _ => None,
                };
                match &target {
                    Some(Target::Port(p)) => port_cfg(cfg, d, *p).nat = value,
                    Some(Target::Sub(n)) => {
                        if let Some(s) = sub_cfg(cfg, n) {
                            s.nat = value;
                        }
                    }
                    _ => return (msg, false, None),
                }
                changed = true;
            }
            A::NatStatic | A::NoNatStatic => {
                let words: Vec<&str> = arg(0).split_whitespace().collect();
                let Some(st) = parse_nat_static(&words) else {
                    return (
                        err(
                            "Formato: [tcp|udp] local [puerto] global [puerto].",
                            "Format: [tcp|udp] local [port] global [port].",
                        ),
                        false,
                        None,
                    );
                };
                let had = cfg.nat.statics.contains(&st);
                cfg.nat.statics.retain(|x| x != &st);
                if a == A::NatStatic {
                    cfg.nat.statics.push(st);
                }
                changed = had || a == A::NatStatic;
            }
            A::NatList => {
                let words: Vec<&str> = arg(1).split_whitespace().collect();
                let Some((pool, iface, overload)) = parse_nat_list(&words) else {
                    return (
                        err(
                            "Formato: list ACL {pool NOMBRE | interface IF} [overload].",
                            "Format: list ACL {pool NAME | interface IF} [overload].",
                        ),
                        false,
                        None,
                    );
                };
                let iface = match iface {
                    Some(i) => match d.resolve_l3(&i) {
                        Some(x) => Some(d.l3[x].name.clone()),
                        None => return (invalid_at(lang, &i), false, None),
                    },
                    None => None,
                };
                cfg.nat.dynamics.retain(|x| x.acl != arg(0));
                cfg.nat.dynamics.push(NatDynamic {
                    acl: arg(0).to_owned(),
                    pool,
                    interface: iface,
                    overload,
                });
                changed = true;
            }
            A::NoNatList => {
                let before = cfg.nat.dynamics.len();
                cfg.nat.dynamics.retain(|x| x.acl != arg(0));
                changed = cfg.nat.dynamics.len() != before;
            }
            A::NatPool => {
                let words: Vec<&str> = arg(3).split_whitespace().collect();
                let (Some(len), Some(s), Some(e)) = (
                    parse_pool_mask(&words),
                    parse_ipv4(arg(1)),
                    parse_ipv4(arg(2)),
                ) else {
                    return (
                        err(
                            "Formato: pool NOMBRE inicio fin {netmask M | prefix-length N}.",
                            "Format: pool NAME start end {netmask M | prefix-length N}.",
                        ),
                        false,
                        None,
                    );
                };
                if s > e {
                    return (
                        err(
                            "La dirección inicial es mayor que la final.",
                            "The start address is above the end address.",
                        ),
                        false,
                        None,
                    );
                }
                cfg.nat.pools.retain(|x| x.name != arg(0));
                cfg.nat.pools.push(NatPool {
                    name: arg(0).to_owned(),
                    start: s.to_string(),
                    end: e.to_string(),
                    prefix_length: len,
                });
                changed = true;
            }
            A::NoNatPool => {
                let before = cfg.nat.pools.len();
                cfg.nat.pools.retain(|x| x.name != arg(0));
                changed = cfg.nat.pools.len() != before;
            }
            A::ShStp => msg = self.show_stp(dev),
            A::ShAcl => msg = self.show_access_lists(dev),
            A::ShNat => msg = self.show_nat(dev),
            A::ShProtocols => msg = self.show_protocols(dev),
            A::ShOspfNbr => msg = self.show_ospf_neighbors(dev),
            // `no auto-summary` ya es el comportamiento; el resto se atiende en `exec`.
            _ => {}
        }
        (msg, changed, new_mode)
    }

    fn finish_exec(&mut self, dev: &str, msg: String, cfg: Option<DeviceConfig>, mode: Mode) {
        if !msg.is_empty() {
            self.out(dev, msg);
        }
        if let Some(cfg) = cfg {
            self.apply_config(dev, cfg);
        }
        if let Some(d) = self.devices.get_mut(dev) {
            d.mode = mode;
        }
    }

    fn target_l3_name(&self, d: &DeviceRt, t: &Target) -> Option<String> {
        let _ = self;
        Some(match t {
            Target::Port(p) => d.ports.get(*p)?.name.clone(),
            Target::Sub(n) => n.clone(),
            Target::Svi(v) => format!("vlan{v}"),
        })
    }

    fn link_state_text(&self, dev: &str, port: usize) -> &'static str {
        let lang = self.lang;
        let link = self
            .links
            .values()
            .find(|l| (l.a.0 == dev && l.a.1 == port) || (l.b.0 == dev && l.b.1 == port));
        match link.map(|l| l.state) {
            Some(LinkStatus::Up) => tr(lang, "activo", "up"),
            Some(LinkStatus::Negotiating) => tr(lang, "negociando", "negotiating"),
            _ => tr(lang, "inactivo", "down"),
        }
    }

    fn show_ip_int_brief(&self, dev: &str) -> String {
        let lang = self.lang;
        let Some(d) = self.devices.get(dev) else {
            return String::new();
        };
        let unassigned = tr(lang, "sin asignar", "unassigned");
        let mut s = format!(
            "{}{}{}{}\n",
            pad(tr(lang, "Interfaz", "Interface"), 24),
            pad(tr(lang, "Dirección IP", "IP address"), 18),
            pad(tr(lang, "Admin", "Admin"), 10),
            tr(lang, "Enlace", "Link"),
        );
        for (i, p) in d.ports.iter().enumerate() {
            let ip =
                d.l3.iter()
                    .find(|x| x.kind == L3Kind::Phys(i))
                    .and_then(|x| x.addr)
                    .map_or_else(|| unassigned.to_owned(), |a| a.ip.to_string());
            let admin = if p.shutdown {
                tr(lang, "apagada", "down")
            } else {
                tr(lang, "activa", "up")
            };
            let _ = writeln!(
                s,
                "{}{}{}{}",
                pad(&long_iface_name(&p.name), 24),
                pad(&ip, 18),
                pad(admin, 10),
                self.link_state_text(dev, i)
            );
        }
        for (i, x) in d.l3.iter().enumerate() {
            if matches!(x.kind, L3Kind::Phys(_)) {
                continue;
            }
            let ip = x
                .addr
                .map_or_else(|| unassigned.to_owned(), |a| a.ip.to_string());
            let admin = if x.shutdown {
                tr(lang, "apagada", "down")
            } else {
                tr(lang, "activa", "up")
            };
            let link = if self.iface_up(dev, i) {
                tr(lang, "activo", "up")
            } else {
                tr(lang, "inactivo", "down")
            };
            let _ = writeln!(
                s,
                "{}{}{}{link}",
                pad(&long_iface_name(&x.name), 24),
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
                "Códigos: C - conectada, S - estática, R - RIP, O - OSPF, O IA - OSPF entre áreas",
                "Codes: C - connected, S - static, R - RIP, O - OSPF, O IA - OSPF inter-area"
            )
        );
        if self.devices.get(dev).is_some_and(|d| !d.ip_routing) {
            s.push_str(tr(
                lang,
                "El enrutamiento está desactivado (usa «ip routing»).\n",
                "Routing is disabled (use “ip routing”).\n",
            ));
            return s;
        }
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
                (None, Some(p)) if r.code == "C" => format!(
                    "{}, {p}",
                    tr(lang, "conectada directamente", "directly connected")
                ),
                (Some(nh), port) if r.code == "R" || r.code.starts_with('O') => format!(
                    "[{}/{}] {} {nh}, {}",
                    r.distance.unwrap_or(0),
                    r.metric.unwrap_or(0),
                    tr(lang, "vía", "via"),
                    port.unwrap_or_default()
                ),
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
        for x in &d.l3 {
            if let Some(a) = x.addr {
                let _ = writeln!(
                    s,
                    "{}{}{}{}",
                    pad(&a.ip.to_string(), 18),
                    pad(&x.mac.to_string(), 20),
                    pad("-", 12),
                    x.name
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
            "{}{}{}{}\n",
            pad("VLAN", 6),
            pad(tr(lang, "Dirección MAC", "MAC address"), 20),
            pad(tr(lang, "Puerto", "Port"), 10),
            tr(lang, "Edad (s)", "Age (s)"),
        );
        if t.mac_table.is_empty() {
            s.push_str(tr(lang, "(sin entradas)\n", "(no entries)\n"));
        }
        for r in t.mac_table {
            let _ = writeln!(
                s,
                "{}{}{}{}",
                pad(&r.vlan.to_string(), 6),
                pad(&r.mac, 20),
                pad(&r.port, 10),
                r.age_s
            );
        }
        s
    }

    fn show_vlan(&self, dev: &str) -> String {
        let lang = self.lang;
        let Some(d) = self.devices.get(dev) else {
            return String::new();
        };
        let mut s = format!(
            "{}{}{}\n",
            pad("VLAN", 6),
            pad(tr(lang, "Nombre", "Name"), 22),
            tr(lang, "Puertos de acceso", "Access ports")
        );
        for (id, name) in &d.vlans {
            let ports: Vec<&str> = d
                .ports
                .iter()
                .filter(|p| !p.sw.trunk && p.sw.access_vlan == *id)
                .map(|p| p.name.as_str())
                .collect();
            let _ = writeln!(
                s,
                "{}{}{}",
                pad(&id.to_string(), 6),
                pad(name, 22),
                ports.join(", ")
            );
        }
        s
    }

    fn show_trunk(&self, dev: &str) -> String {
        let lang = self.lang;
        let Some(d) = self.devices.get(dev) else {
            return String::new();
        };
        let trunks: Vec<(usize, &crate::device::PortRt)> = d
            .ports
            .iter()
            .enumerate()
            .filter(|(_, p)| p.sw.trunk)
            .collect();
        if trunks.is_empty() {
            return format!(
                "{}\n",
                tr(
                    lang,
                    "No hay puertos en modo trunk.",
                    "No ports in trunk mode."
                )
            );
        }
        let mut s = format!(
            "{}{}{}{}\n",
            pad(tr(lang, "Puerto", "Port"), 10),
            pad(tr(lang, "Estado", "Status"), 12),
            pad(tr(lang, "Nativa", "Native"), 8),
            tr(lang, "VLAN permitidas", "Allowed VLANs"),
        );
        for (i, p) in trunks {
            let allowed: Vec<u16> =
                p.sw.allowed
                    .clone()
                    .map_or_default(|a| a.into_iter().collect());
            let _ = writeln!(
                s,
                "{}{}{}{}",
                pad(&p.name, 10),
                pad(self.link_state_text(dev, i), 12),
                pad(&p.sw.native_vlan.to_string(), 8),
                vlan_list_text(&allowed)
            );
        }
        s
    }

    fn show_dhcp(&self, dev: &str) -> String {
        let lang = self.lang;
        let Some(t) = self.tables(dev) else {
            return String::new();
        };
        if t.leases.is_empty() {
            return format!(
                "{}\n",
                tr(lang, "No hay concesiones DHCP.", "No DHCP leases.")
            );
        }
        let mut s = format!(
            "{}{}{}\n",
            pad(tr(lang, "Dirección IP", "IP address"), 18),
            pad(tr(lang, "Dirección MAC", "MAC address"), 20),
            tr(lang, "Pool", "Pool"),
        );
        for l in t.leases {
            let _ = writeln!(s, "{}{}{}", pad(&l.ip, 18), pad(&l.mac, 20), l.pool);
        }
        s
    }

    #[allow(clippy::too_many_lines)]
    fn show_run(&self, dev: &str) -> String {
        let Some(d) = self.devices.get(dev) else {
            return String::new();
        };
        let cfg = d.config();
        let mut s = String::from("!\n");
        let _ = writeln!(s, "hostname {}\n!", cfg.hostname);
        s.push_str(&run_global(cfg, d.role.is_switch()));
        if cfg.ip_routing && matches!(d.role, Role::Switch { l3: true }) {
            s.push_str("ip routing\n!\n");
        }
        for r in &cfg.dhcp_excluded {
            if r.start == r.end {
                let _ = writeln!(s, "ip dhcp excluded-address {}", r.start);
            } else {
                let _ = writeln!(s, "ip dhcp excluded-address {} {}", r.start, r.end);
            }
        }
        for p in &cfg.dhcp_pools {
            let _ = writeln!(s, "ip dhcp pool {}", p.name);
            if let Some(pf) = p.network.as_deref().and_then(Prefix::parse_cidr) {
                let _ = writeln!(s, " network {} {}", pf.network, pf.mask());
            }
            if let Some(r) = &p.default_router {
                let _ = writeln!(s, " default-router {r}");
            }
            if let Some(r) = &p.dns_server {
                let _ = writeln!(s, " dns-server {r}");
            }
            s.push_str("!\n");
        }
        for v in &cfg.vlans {
            let _ = writeln!(s, "vlan {}\n name {}\n!", v.id, v.name);
        }
        let addr_line = |ipv4: Option<&Ipv4Config>| match ipv4 {
            Some(Ipv4Config::Static {
                address,
                prefix_length,
            }) => {
                format!(
                    " ip address {address} {}\n",
                    crate::addr::len_to_mask(*prefix_length)
                )
            }
            Some(Ipv4Config::Dhcp) => " ip address dhcp\n".to_owned(),
            None => String::new(),
        };
        for p in &d.ports {
            let c = cfg.interfaces.get(&p.id);
            let _ = writeln!(s, "interface {}", p.name);
            if let Some(desc) = c.and_then(|c| c.description.as_ref()) {
                let _ = writeln!(s, " description {desc}");
            }
            if d.role.is_switch() {
                let sp = c.and_then(|c| c.switchport.clone()).unwrap_or_default();
                if sp.mode == SwitchportMode::Trunk {
                    s.push_str(" switchport mode trunk\n");
                    if sp.native_vlan != 1 {
                        let _ = writeln!(s, " switchport trunk native vlan {}", sp.native_vlan);
                    }
                    if !sp.allowed_vlans.is_empty() {
                        let _ = writeln!(
                            s,
                            " switchport trunk allowed vlan {}",
                            vlan_list_text(&sp.allowed_vlans)
                        );
                    }
                } else if sp.access_vlan != 1 {
                    s.push_str(" switchport mode access\n");
                    let _ = writeln!(s, " switchport access vlan {}", sp.access_vlan);
                }
            } else {
                s.push_str(&addr_line(c.and_then(|c| c.ipv4.as_ref())));
                if let Some(h) = c.and_then(|c| c.helper_address.as_ref()) {
                    let _ = writeln!(s, " ip helper-address {h}");
                }
            }
            if let Some(c) = c {
                s.push_str(&phase5::run_iface5(c));
                s.push_str(&phase5::run_iface_ospf6(cfg, c));
                s.push_str(&run_iface(
                    c.acl_in.as_ref(),
                    c.acl_out.as_ref(),
                    c.nat,
                    c.ospf_cost,
                    c.stp.as_ref(),
                ));
            }
            s.push_str(if p.shutdown {
                " shutdown\n"
            } else {
                " no shutdown\n"
            });
            s.push_str("!\n");
        }
        for sub in &cfg.subinterfaces {
            let _ = writeln!(s, "interface {}", sub.id);
            if sub.vlan != 0 {
                let _ = writeln!(s, " encapsulation dot1q {}", sub.vlan);
            }
            s.push_str(&addr_line(sub.ipv4.as_ref()));
            if let Some(h) = &sub.helper_address {
                let _ = writeln!(s, " ip helper-address {h}");
            }
            s.push_str(&run_iface(
                sub.acl_in.as_ref(),
                sub.acl_out.as_ref(),
                sub.nat,
                None,
                None,
            ));
            if sub.shutdown {
                s.push_str(" shutdown\n");
            }
            s.push_str("!\n");
        }
        for svi in &cfg.vlan_interfaces {
            let _ = writeln!(s, "interface vlan {}", svi.vlan);
            s.push_str(&addr_line(svi.ipv4.as_ref()));
            if let Some(h) = &svi.helper_address {
                let _ = writeln!(s, " ip helper-address {h}");
            }
            s.push_str(&run_iface(
                svi.acl_in.as_ref(),
                svi.acl_out.as_ref(),
                svi.nat,
                None,
                None,
            ));
            s.push_str(if svi.shutdown {
                " shutdown\n"
            } else {
                " no shutdown\n"
            });
            s.push_str("!\n");
        }
        if d.role.is_switch()
            && let Some(gw) = &cfg.default_gateway
        {
            let _ = writeln!(s, "ip default-gateway {gw}\n!");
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
        s.push_str(&run_tail(cfg));
        s.push_str(&phase5::run_tail5(cfg, d.role == Role::Router));
        s.push_str("end\n");
        s
    }
}

/// Añade una entrada a una lista (la crea si no existe).
fn acl_push(cfg: &mut DeviceConfig, name: &str, kind: AclKind, e: netsim_schema::AclEntry) {
    if let Some(a) = cfg.acls.iter_mut().find(|a| a.name == name) {
        a.entries.push(e);
    } else {
        cfg.acls.push(Acl {
            name: name.to_owned(),
            kind,
            entries: vec![e],
        });
    }
}

fn invalid_at(lang: Locale, w: &str) -> String {
    format!(
        "% {} «{w}». {}\n",
        tr(lang, "Entrada no válida en", "Invalid input at"),
        tr(
            lang,
            "Escribe ? para ver las opciones.",
            "Type ? to see the options."
        ),
    )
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

/// Normaliza para comparar nombres de interfaz en pruebas y salidas.
#[allow(dead_code)]
pub(crate) fn same_iface(a: &str, b: &str) -> bool {
    normalize_iface(a) == normalize_iface(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vlan_lists() {
        assert_eq!(parse_vlan_list("all"), Some(vec![]));
        assert_eq!(
            parse_vlan_list("10,20,30-32"),
            Some(vec![10, 20, 30, 31, 32])
        );
        assert_eq!(parse_vlan_list("20,10,10"), Some(vec![10, 20]));
        assert_eq!(parse_vlan_list("5-3"), None);
        assert_eq!(parse_vlan_list("0"), None);
        assert_eq!(parse_vlan_list("x"), None);
        assert_eq!(vlan_list_text(&[10, 20, 30, 31, 32]), "10,20,30-32");
        assert_eq!(vlan_list_text(&[]), "all");
        assert!(same_iface("Gi0/0", "g0/0"));
    }
}
