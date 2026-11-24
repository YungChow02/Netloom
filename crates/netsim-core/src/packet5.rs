//! Paquetes de la Fase 5: IPv6 con ICMPv6 y descubrimiento de vecinos, LACP y la gestión
//! simplificada de 802.11 (asociación y saludo de cuatro vías de WPA2).

use std::net::Ipv6Addr;

use crate::addr::MacAddr;
use crate::addr6::Prefix6;
use crate::packet::{ECHO_DATA_BYTES, Layer, Ospf};

pub const ETHERTYPE_IPV6: u16 = 0x86dd;
/// Protocolos lentos (LACP).
pub const ETHERTYPE_SLOW: u16 = 0x8809;
pub const ETHERTYPE_EAPOL: u16 = 0x888e;
pub const NEXT_ICMPV6: u8 = 58;
pub const NEXT_OSPF: u8 = 89;
/// Destino de las LACPDU.
pub const MAC_LACP: MacAddr = MacAddr([0x01, 0x80, 0xc2, 0x00, 0x00, 0x02]);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ipv6 {
    pub src: Ipv6Addr,
    pub dst: Ipv6Addr,
    pub hop_limit: u8,
    pub payload: Ip6Payload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ip6Payload {
    Icmp6(Icmp6),
    Ospf(Ospf),
}

/// Datos del paquete original dentro de un error ICMPv6.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quoted6 {
    pub src: Ipv6Addr,
    pub dst: Ipv6Addr,
    pub ident: u16,
    pub seq: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Icmp6 {
    EchoRequest {
        ident: u16,
        seq: u16,
    },
    EchoReply {
        ident: u16,
        seq: u16,
    },
    /// Código 0: sin ruta; 1: prohibido; 3: dirección inalcanzable.
    DestUnreachable {
        code: u8,
        quoted: Quoted6,
    },
    TimeExceeded {
        quoted: Quoted6,
    },
    RouterSolicit,
    RouterAdvert {
        prefixes: Vec<Prefix6>,
        /// Vida como router por defecto (s); 0 = no usar como puerta de enlace.
        lifetime_s: u16,
    },
    NeighborSolicit {
        target: Ipv6Addr,
    },
    NeighborAdvert {
        target: Ipv6Addr,
        router: bool,
        solicited: bool,
    },
}

impl Icmp6 {
    pub fn type_code(&self) -> (u8, u8) {
        match self {
            Self::DestUnreachable { code, .. } => (1, *code),
            Self::TimeExceeded { .. } => (3, 0),
            Self::EchoRequest { .. } => (128, 0),
            Self::EchoReply { .. } => (129, 0),
            Self::RouterSolicit => (133, 0),
            Self::RouterAdvert { .. } => (134, 0),
            Self::NeighborSolicit { .. } => (135, 0),
            Self::NeighborAdvert { .. } => (136, 0),
        }
    }

    /// Mensaje de descubrimiento de vecinos (NDP) y no de diagnóstico.
    pub fn is_nd(&self) -> bool {
        matches!(
            self,
            Self::RouterSolicit
                | Self::RouterAdvert { .. }
                | Self::NeighborSolicit { .. }
                | Self::NeighborAdvert { .. }
        )
    }

    pub fn is_error(&self) -> bool {
        matches!(
            self,
            Self::DestUnreachable { .. } | Self::TimeExceeded { .. }
        )
    }

    pub(crate) fn len(&self) -> u16 {
        match self {
            Self::EchoRequest { .. } | Self::EchoReply { .. } => 8 + ECHO_DATA_BYTES,
            Self::DestUnreachable { .. } | Self::TimeExceeded { .. } => 8 + 48,
            Self::RouterSolicit => 16,
            Self::RouterAdvert { prefixes, .. } => {
                u16::try_from(24 + 32 * prefixes.len()).unwrap_or(u16::MAX)
            }
            Self::NeighborSolicit { .. } | Self::NeighborAdvert { .. } => 32,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::EchoRequest { .. } => "echo-request",
            Self::EchoReply { .. } => "echo-reply",
            Self::DestUnreachable { .. } => "dest-unreachable",
            Self::TimeExceeded { .. } => "time-exceeded",
            Self::RouterSolicit => "router-solicitation",
            Self::RouterAdvert { .. } => "router-advertisement",
            Self::NeighborSolicit { .. } => "neighbor-solicitation",
            Self::NeighborAdvert { .. } => "neighbor-advertisement",
        }
    }

    pub(crate) fn layer(&self) -> Layer {
        let (t, c) = self.type_code();
        let mut fields = vec![
            ("icmpType", format!("{t} ({})", self.name())),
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
            Self::RouterSolicit => {}
            Self::RouterAdvert {
                prefixes,
                lifetime_s,
            } => {
                fields.push((
                    "raPrefixes",
                    prefixes
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", "),
                ));
                fields.push(("raLifetime", format!("{lifetime_s} s")));
            }
            Self::NeighborSolicit { target } => fields.push(("ndTarget", target.to_string())),
            Self::NeighborAdvert {
                target,
                router,
                solicited,
            } => {
                fields.push(("ndTarget", target.to_string()));
                let mut flags = Vec::new();
                if *router {
                    flags.push("R");
                }
                if *solicited {
                    flags.push("S");
                }
                fields.push(("ndFlags", flags.join(", ")));
            }
        }
        Layer {
            osi: 3,
            name: if self.is_nd() {
                "ICMPv6 (ND)"
            } else {
                "ICMPv6"
            },
            fields,
        }
    }
}

impl Ipv6 {
    pub(crate) fn len(&self) -> u16 {
        let body = match &self.payload {
            Ip6Payload::Icmp6(i) => i.len(),
            Ip6Payload::Ospf(o) => o.len(),
        };
        40u16.saturating_add(body)
    }

    pub(crate) fn layers(&self, out: &mut Vec<Layer>) {
        let next = match self.payload {
            Ip6Payload::Icmp6(_) => format!("{NEXT_ICMPV6} (ICMPv6)"),
            Ip6Payload::Ospf(_) => format!("{NEXT_OSPF} (OSPFv3)"),
        };
        out.push(Layer {
            osi: 3,
            name: "IPv6",
            fields: vec![
                ("srcIp", self.src.to_string()),
                ("dstIp", self.dst.to_string()),
                ("hopLimit", self.hop_limit.to_string()),
                ("nextHeader", next),
            ],
        });
        match &self.payload {
            Ip6Payload::Icmp6(i) => out.push(i.layer()),
            Ip6Payload::Ospf(o) => out.push(o.layer()),
        }
    }
}

/// Datos de un extremo en una LACPDU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct LacpInfo {
    /// MAC del sistema (el switch).
    pub system: MacAddr,
    /// Clave: el número del grupo.
    pub key: u16,
    /// Número de puerto.
    pub port: u16,
    /// Modo activo (si no, pasivo).
    pub active: bool,
    /// El puerto está agregado (sincronizado).
    pub sync: bool,
}

impl LacpInfo {
    fn text(self) -> String {
        let mut flags = vec![if self.active { "active" } else { "passive" }];
        if self.sync {
            flags.push("sync");
        }
        format!(
            "{} · key {} · port {} · {}",
            self.system,
            self.key,
            self.port,
            flags.join(", ")
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lacpdu {
    pub actor: LacpInfo,
    /// Lo que el emisor sabe de su vecino (`None` si aún no ha oído a nadie).
    pub partner: Option<LacpInfo>,
}

impl Lacpdu {
    pub(crate) fn layer(&self) -> Layer {
        Layer {
            osi: 2,
            name: "LACP",
            fields: vec![
                ("lacpActor", self.actor.text()),
                (
                    "lacpPartner",
                    self.partner.map_or_else(|| "—".to_owned(), LacpInfo::text),
                ),
            ],
        }
    }
}

/// Gestión de 802.11 y EAPOL (simplificado).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wlan {
    AssocRequest {
        ssid: String,
        wpa2: bool,
    },
    AssocResponse {
        /// 0 = aceptada; 43 = seguridad no válida.
        status: u16,
    },
    /// Mensaje `msg` (1-4) del saludo de cuatro vías.
    Eapol {
        msg: u8,
        nonce: u32,
        /// Código de integridad (MIC); 0 en el mensaje 1.
        mic: u32,
    },
    /// Desautenticación; 15 = el saludo de cuatro vías falló (clave errónea).
    Deauth {
        reason: u16,
    },
}

impl Wlan {
    pub fn is_eapol(&self) -> bool {
        matches!(self, Self::Eapol { .. })
    }

    pub(crate) fn len(&self) -> u16 {
        match self {
            Self::AssocRequest { ssid, .. } => u16::try_from(28 + ssid.len()).unwrap_or(u16::MAX),
            Self::AssocResponse { .. } | Self::Deauth { .. } => 26,
            Self::Eapol { .. } => 99,
        }
    }

    pub(crate) fn layer(&self) -> Layer {
        let mut fields = Vec::new();
        match self {
            Self::AssocRequest { ssid, wpa2 } => {
                fields.push(("wlanType", "association-request".to_owned()));
                fields.push(("ssid", ssid.clone()));
                fields.push((
                    "wlanSecurity",
                    if *wpa2 { "WPA2-PSK" } else { "open" }.to_owned(),
                ));
            }
            Self::AssocResponse { status } => {
                fields.push(("wlanType", "association-response".to_owned()));
                fields.push(("wlanStatus", status.to_string()));
            }
            Self::Eapol { msg, nonce, mic } => {
                fields.push(("wlanType", format!("EAPOL-Key {msg}/4")));
                fields.push(("eapolNonce", format!("{nonce:08x}")));
                fields.push((
                    "eapolMic",
                    if *mic == 0 {
                        "—".to_owned()
                    } else {
                        format!("{mic:08x}")
                    },
                ));
            }
            Self::Deauth { reason } => {
                fields.push(("wlanType", "deauthentication".to_owned()));
                fields.push(("wlanReason", reason.to_string()));
            }
        }
        Layer {
            osi: 2,
            name: if self.is_eapol() { "EAPOL" } else { "802.11" },
            fields,
        }
    }
}

/// Clave por pares simplificada a partir de la frase de paso y el SSID (no es criptografía:
/// solo distingue claves distintas de forma determinista).
pub fn pairwise_key(passphrase: &str, ssid: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in passphrase.bytes().chain([0]).chain(ssid.bytes()) {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// MIC de un mensaje EAPOL con la clave y los dos nonces.
pub fn eapol_mic(key: u32, anonce: u32, snonce: u32, msg: u8) -> u32 {
    let mut h = key ^ 0x9e37_79b9;
    for x in [anonce, snonce, u32::from(msg)] {
        h ^= x;
        h = h.rotate_left(13).wrapping_mul(0x85eb_ca6b);
    }
    h.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packet::{Frame, L3, Protocol};

    fn frame(payload: L3) -> Frame {
        Frame {
            src: MacAddr([2, 0, 0, 0, 0, 1]),
            dst: MacAddr::BROADCAST,
            vlan: None,
            payload,
        }
    }

    #[test]
    fn ipv6_layers_and_protocols() {
        let ns = frame(L3::Ipv6(Ipv6 {
            src: "fe80::1".parse().expect("ip"),
            dst: "ff02::1:ff00:2".parse().expect("ip"),
            hop_limit: 255,
            payload: Ip6Payload::Icmp6(Icmp6::NeighborSolicit {
                target: "2001:db8::2".parse().expect("ip"),
            }),
        }));
        assert_eq!(ns.protocol(), Protocol::Ndp);
        assert_eq!(ns.ethertype(), ETHERTYPE_IPV6);
        let l = ns.layers();
        assert_eq!(l[1].name, "IPv6");
        assert_eq!(l[2].name, "ICMPv6 (ND)");
        assert!(l[2].fields.iter().any(|f| f.0 == "ndTarget"));
        let echo = frame(L3::Ipv6(Ipv6 {
            src: "2001:db8::1".parse().expect("ip"),
            dst: "2001:db8::2".parse().expect("ip"),
            hop_limit: 64,
            payload: Ip6Payload::Icmp6(Icmp6::EchoRequest { ident: 1, seq: 2 }),
        }));
        assert_eq!(echo.protocol(), Protocol::Icmpv6);
        assert_eq!(echo.wire_len(), 14 + 40 + 40 + 4);
    }

    #[test]
    fn lacp_and_wlan_layers() {
        let info = LacpInfo {
            system: MacAddr([2, 0, 0, 0, 0, 9]),
            key: 1,
            port: 3,
            active: true,
            sync: false,
        };
        let f = frame(L3::Lacp(Lacpdu {
            actor: info,
            partner: None,
        }));
        assert_eq!(f.protocol(), Protocol::Lacp);
        assert_eq!(f.ethertype(), ETHERTYPE_SLOW);
        assert_eq!(f.layers()[1].name, "LACP");
        let w = frame(L3::Wlan(Wlan::Eapol {
            msg: 2,
            nonce: 7,
            mic: 9,
        }));
        assert_eq!(w.protocol(), Protocol::Wlan);
        assert_eq!(w.ethertype(), ETHERTYPE_EAPOL);
        assert_eq!(w.layers()[1].name, "EAPOL");
    }

    #[test]
    fn keys_depend_on_passphrase_and_ssid() {
        let k = pairwise_key("secreto123", "aula");
        assert_eq!(k, pairwise_key("secreto123", "aula"));
        assert_ne!(k, pairwise_key("secreto124", "aula"));
        assert_ne!(k, pairwise_key("secreto123", "aula2"));
        assert_ne!(eapol_mic(k, 1, 2, 2), eapol_mic(k, 1, 2, 3));
    }
}
