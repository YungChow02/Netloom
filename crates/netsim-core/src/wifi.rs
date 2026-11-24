//! Red inalámbrica simplificada: puntos de acceso, asociación y WPA2-PSK.
//!
//! - Un cliente (equipo con puerto inalámbrico y red configurada) se asocia al punto de
//!   acceso más cercano que emita su SSID dentro del alcance. No hace falta cable: el motor
//!   crea un enlace de radio entre los dos, que la interfaz dibuja discontinuo.
//! - Asociación: petición y respuesta. Con WPA2-PSK sigue el saludo de cuatro vías: el
//!   punto de acceso comprueba en el mensaje 2 que el cliente deriva la misma clave de la
//!   frase de paso; si no, lo desautentica. Una seguridad distinta se rechaza en la
//!   respuesta de asociación.
//! - El punto de acceso puentea la radio con su puerto Ethernet y entre clientes.
//! - Sin canales, interferencias, potencia ni itinerancia: el alcance es una distancia fija
//!   en el lienzo.

use std::collections::BTreeMap;

use netsim_schema::{WirelessConfig, WirelessSecurity};

use crate::addr::MacAddr;
use crate::api::{Direction, LinkStatus, Out, WifiClientRow, WifiLinkInfo, WirelessView};
use crate::core::{Core, Ev, LinkRt, WifiState};
use crate::device::Role;
use crate::packet::{Frame, L3};
use crate::packet5::{Wlan, eapol_mic, pairwise_key};
use crate::{Priority, SimTime};

/// Alcance de un punto de acceso, en unidades del lienzo.
pub const WIFI_RANGE: f64 = 400.0;
/// Tiempo de búsqueda antes de pedir la asociación.
pub const SCAN_DELAY: SimTime = SimTime::from_millis(100);
pub const WIFI_PREFIX: &str = "wifi:";
const STATUS_SECURITY: u16 = 43;
const REASON_4WAY: u16 = 15;

fn wifi_key(w: &WirelessConfig) -> u32 {
    pairwise_key(w.passphrase.as_deref().unwrap_or(""), &w.ssid)
}

fn security_text(w: &WirelessConfig) -> &'static str {
    match w.security {
        WirelessSecurity::Open => "open",
        WirelessSecurity::Wpa2Psk => "wpa2-psk",
    }
}

/// Resultado directo de unir un cliente a un punto de acceso (al abrir un archivo).
fn join_result(st: &WirelessConfig, ap: &WirelessConfig) -> Result<(), &'static str> {
    if st.security != ap.security {
        return Err("wifi-security-mismatch");
    }
    if ap.security == WirelessSecurity::Wpa2Psk && wifi_key(st) != wifi_key(ap) {
        return Err("wifi-auth-failed");
    }
    Ok(())
}

impl Core {
    fn radio_port(&self, dev: &str) -> Option<usize> {
        let d = self.devices.get(dev)?;
        d.ports
            .iter()
            .position(|p| p.media == netsim_schema::PortMedia::Wireless && !p.shutdown)
    }

    fn wireless_cfg(&self, dev: &str) -> Option<&WirelessConfig> {
        self.devices
            .get(dev)
            .and_then(|d| d.config().wireless.as_ref())
            .filter(|w| !w.ssid.is_empty())
    }

    /// Crea, conserva o quita los enlaces de radio según la configuración y las posiciones.
    /// Con `initial`, los válidos quedan asociados al momento (al abrir un archivo).
    pub(crate) fn wifi_refresh(&mut self, initial: bool) {
        let mut desired = self.wifi_desired();
        let mut changed = false;
        let existing: Vec<String> = self
            .links
            .keys()
            .filter(|k| k.starts_with(WIFI_PREFIX))
            .cloned()
            .collect();
        for id in existing {
            let keep = desired.get(&id).is_some_and(|want| {
                self.links
                    .get(&id)
                    .and_then(|l| l.wifi.as_ref())
                    .is_some_and(|w| w.key == want.4 && self.links[&id].a.1 == want.1)
            });
            if keep {
                desired.remove(&id);
            } else {
                self.links.remove(&id);
                changed = true;
            }
        }
        for (id, (st, sp, ap, r, key)) in desired {
            self.wifi_create(initial, id, (st, sp), (ap, r), key);
            changed = true;
        }
        if changed {
            self.reindex_links();
            self.emit_wireless();
        }
    }

    /// Enlace de radio que debería existir para cada estación: id → (estación, puerto,
    /// AP, radio, clave de configuración).
    fn wifi_desired(&self) -> BTreeMap<String, (String, usize, String, usize, String)> {
        let aps: Vec<(String, usize, f64, f64)> = self
            .devices
            .values()
            .filter(|d| d.role == Role::Ap && d.powered)
            .filter_map(|d| {
                let r = self.radio_port(&d.id)?;
                self.wireless_cfg(&d.id)?;
                Some((d.id.clone(), r, d.schema.position.x, d.schema.position.y))
            })
            .collect();
        let mut desired: BTreeMap<String, (String, usize, String, usize, String)> = BTreeMap::new();
        for d in self
            .devices
            .values()
            .filter(|d| d.role == Role::Host && d.powered)
        {
            let (Some(sp), Some(sw)) = (self.radio_port(&d.id), self.wireless_cfg(&d.id)) else {
                continue;
            };
            let (x, y) = (d.schema.position.x, d.schema.position.y);
            let best = aps
                .iter()
                .filter(|(ap, ..)| self.wireless_cfg(ap).is_some_and(|w| w.ssid == sw.ssid))
                .map(|(ap, r, ax, ay)| ((ax - x).hypot(ay - y), ap, *r))
                .filter(|(dist, ..)| *dist <= WIFI_RANGE)
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
            let Some((_, ap, r)) = best else { continue };
            let Some(aw) = self.wireless_cfg(ap) else {
                continue;
            };
            let key = format!(
                "{ap}|{}|{}|{:08x}|{}|{:08x}",
                sw.ssid,
                security_text(sw),
                wifi_key(sw),
                security_text(aw),
                wifi_key(aw)
            );
            desired.insert(
                format!("{WIFI_PREFIX}{}", d.id),
                (d.id.clone(), sp, ap.clone(), r, key),
            );
        }
        desired
    }

    fn wifi_create(
        &mut self,
        initial: bool,
        id: String,
        (st, sp): (String, usize),
        (ap, r): (String, usize),
        key: String,
    ) {
        let generation = self.fresh_gen();
        let verdict = match (self.wireless_cfg(&st), self.wireless_cfg(&ap)) {
            (Some(s), Some(a)) => join_result(s, a),
            _ => Err("wifi-auth-failed"),
        };
        let (state, reason) = match (initial, verdict) {
            (true, Ok(())) => (LinkStatus::Up, None),
            (true, Err(r)) => (LinkStatus::Down, Some(r)),
            (false, _) => (LinkStatus::Negotiating, None),
        };
        self.links.insert(
            id.clone(),
            LinkRt {
                id: id.clone(),
                a: (st, sp),
                b: (ap, r),
                cable: netsim_schema::CableKind::Wireless,
                state,
                reason,
                generation,
                wifi: Some(WifiState {
                    key,
                    anonce: 0,
                    snonce: 0,
                }),
            },
        );
        if !initial {
            self.sched.schedule_in(
                SCAN_DELAY,
                Priority::Physical,
                Ev::WifiJoin {
                    link: id,
                    generation,
                },
            );
        }
    }

    pub(crate) fn wifi_infos(&self) -> Vec<WifiLinkInfo> {
        self.links
            .values()
            .filter(|l| l.wifi.is_some())
            .map(|l| WifiLinkInfo {
                link: l.id.clone(),
                station: l.a.0.clone(),
                ap: l.b.0.clone(),
                state: l.state,
                reason: l.reason,
            })
            .collect()
    }

    pub(crate) fn emit_wireless(&mut self) {
        let links = self.wifi_infos();
        self.emit(Out::Wireless { links });
    }

    fn wifi_set_state(&mut self, link: &str, state: LinkStatus, reason: Option<&'static str>) {
        let Some(l) = self.links.get_mut(link) else {
            return;
        };
        if l.state == state && l.reason == reason {
            return;
        }
        l.state = state;
        l.reason = reason;
        if let Some(l) = self.links.get(link) {
            let info = self.link_info(l);
            self.emit(Out::LinkState(info));
        }
        self.emit_wireless();
        if state == LinkStatus::Up {
            self.link_came_up();
        }
    }

    pub(crate) fn on_wifi_join(&mut self, link: &str, generation: u64) {
        let Some(l) = self
            .links
            .get(link)
            .filter(|l| l.generation == generation && l.state == LinkStatus::Negotiating)
        else {
            return;
        };
        let (st, sp) = l.a.clone();
        let Some(w) = self.wireless_cfg(&st).cloned() else {
            return;
        };
        let req = Wlan::AssocRequest {
            ssid: w.ssid,
            wpa2: w.security == WirelessSecurity::Wpa2Psk,
        };
        self.wifi_send(link, &st, sp, req, "wifi-assoc-request");
    }

    /// Transmite una trama de gestión por el enlace de radio.
    fn wifi_send(&mut self, link: &str, dev: &str, port: usize, w: Wlan, code: &'static str) {
        let Some(l) = self.links.get(link) else {
            return;
        };
        let peer = if l.a.0 == dev { &l.b } else { &l.a };
        let dst = self
            .devices
            .get(&peer.0)
            .and_then(|d| d.ports.get(peer.1))
            .map_or(MacAddr::BROADCAST, |p| p.mac);
        let src = self
            .devices
            .get(dev)
            .and_then(|d| d.ports.get(port))
            .map_or(MacAddr::ZERO, |p| p.mac);
        let frame = Frame {
            src,
            dst,
            vlan: None,
            payload: L3::Wlan(w),
        };
        let pname = Some(self.port_name(dev, port));
        let args = match &frame.payload {
            L3::Wlan(Wlan::Eapol { msg, .. }) => vec![msg.to_string()],
            _ => vec![],
        };
        self.trace(dev, pname, Direction::Out, &frame, code, args);
        let _ = self.transmit(link, dev, port, frame);
    }

    /// Enlace de radio de un punto de acceso cuyo cliente tiene esa MAC.
    fn wifi_link_by_mac(&self, ap: &str, mac: MacAddr) -> Option<String> {
        self.links
            .values()
            .filter(|l| l.wifi.is_some() && l.b.0 == ap)
            .find(|l| {
                self.devices
                    .get(&l.a.0)
                    .and_then(|d| d.ports.get(l.a.1))
                    .is_some_and(|p| p.mac == mac)
            })
            .map(|l| l.id.clone())
    }

    /// Trama de gestión recibida por un punto de acceso.
    pub(crate) fn on_wlan_ap(&mut self, dev: &str, port: usize, frame: &Frame, w: &Wlan) {
        let pname = Some(self.port_name(dev, port));
        let Some(link) = self.wifi_link_by_mac(dev, frame.src) else {
            self.trace(
                dev,
                pname,
                Direction::Drop,
                frame,
                "wifi-unknown-station",
                vec![],
            );
            return;
        };
        let Some(aw) = self.wireless_cfg(dev).cloned() else {
            return;
        };
        let wpa2 = aw.security == WirelessSecurity::Wpa2Psk;
        match *w {
            Wlan::AssocRequest { wpa2: theirs, .. } => {
                if theirs != wpa2 {
                    self.trace(
                        dev,
                        pname,
                        Direction::In,
                        frame,
                        "wifi-security-mismatch",
                        vec![],
                    );
                    let resp = Wlan::AssocResponse {
                        status: STATUS_SECURITY,
                    };
                    self.wifi_send(&link, dev, port, resp, "wifi-assoc-refused");
                    return;
                }
                self.trace(
                    dev,
                    pname,
                    Direction::In,
                    frame,
                    "wifi-assoc-received",
                    vec![],
                );
                self.wifi_send(
                    &link,
                    dev,
                    port,
                    Wlan::AssocResponse { status: 0 },
                    "wifi-assoc-accepted",
                );
                if wpa2 {
                    let anonce =
                        u32::try_from(self.rng.below(u64::from(u32::MAX))).unwrap_or(1) | 1;
                    if let Some(s) = self.links.get_mut(&link).and_then(|l| l.wifi.as_mut()) {
                        s.anonce = anonce;
                    }
                    let m1 = Wlan::Eapol {
                        msg: 1,
                        nonce: anonce,
                        mic: 0,
                    };
                    self.wifi_send(&link, dev, port, m1, "wifi-eapol-sent");
                }
            }
            Wlan::Eapol { msg: 2, nonce, mic } => {
                self.ap_eapol2(dev, port, frame, &link, wifi_key(&aw), (nonce, mic));
            }
            Wlan::Eapol { msg: 4, .. } => {
                self.trace(dev, pname, Direction::In, frame, "wifi-associated", vec![]);
                self.wifi_set_state(&link, LinkStatus::Up, None);
            }
            _ => {
                self.trace(
                    dev,
                    pname,
                    Direction::Drop,
                    frame,
                    "wifi-unexpected",
                    vec![],
                );
            }
        }
    }

    /// Mensaje 2 del saludo de cuatro vías: comprueba el MIC y responde con el 3.
    fn ap_eapol2(
        &mut self,
        dev: &str,
        port: usize,
        frame: &Frame,
        link: &str,
        key: u32,
        (nonce, mic): (u32, u32),
    ) {
        let pname = Some(self.port_name(dev, port));
        let anonce = self
            .links
            .get(link)
            .and_then(|l| l.wifi.as_ref())
            .map_or(0, |s| s.anonce);
        if eapol_mic(key, anonce, nonce, 2) != mic {
            self.trace(
                dev,
                pname,
                Direction::Drop,
                frame,
                "wifi-mic-failed",
                vec![],
            );
            let deauth = Wlan::Deauth {
                reason: REASON_4WAY,
            };
            self.wifi_send(link, dev, port, deauth, "wifi-deauth-sent");
            return;
        }
        if let Some(s) = self.links.get_mut(link).and_then(|l| l.wifi.as_mut()) {
            s.snonce = nonce;
        }
        self.trace(
            dev,
            pname,
            Direction::In,
            frame,
            "wifi-eapol-received",
            vec!["2".into()],
        );
        let m3 = Wlan::Eapol {
            msg: 3,
            nonce: anonce,
            mic: eapol_mic(key, anonce, nonce, 3),
        };
        self.wifi_send(link, dev, port, m3, "wifi-eapol-sent");
    }

    /// Mensaje 3 recibido por la estación: comprueba el MIC y cierra con el 4.
    fn station_eapol3(
        &mut self,
        dev: &str,
        port: usize,
        frame: &Frame,
        link: &str,
        key: u32,
        (nonce, mic): (u32, u32),
    ) {
        let pname = Some(self.port_name(dev, port));
        let snonce = self
            .links
            .get(link)
            .and_then(|l| l.wifi.as_ref())
            .map_or(0, |s| s.snonce);
        if eapol_mic(key, nonce, snonce, 3) != mic {
            self.trace(
                dev,
                pname,
                Direction::Drop,
                frame,
                "wifi-mic-failed",
                vec![],
            );
            return;
        }
        self.trace(
            dev,
            pname,
            Direction::In,
            frame,
            "wifi-eapol-received",
            vec!["3".into()],
        );
        let m4 = Wlan::Eapol {
            msg: 4,
            nonce: 0,
            mic: eapol_mic(key, nonce, snonce, 4),
        };
        self.wifi_send(link, dev, port, m4, "wifi-eapol-sent");
    }

    /// Trama de gestión recibida por un cliente.
    pub(crate) fn on_wlan_station(&mut self, dev: &str, port: usize, frame: &Frame, w: &Wlan) {
        let pname = Some(self.port_name(dev, port));
        let link = format!("{WIFI_PREFIX}{dev}");
        if !self.links.contains_key(&link) {
            self.trace(
                dev,
                pname,
                Direction::Drop,
                frame,
                "wifi-unexpected",
                vec![],
            );
            return;
        }
        let Some(sw) = self.wireless_cfg(dev).cloned() else {
            return;
        };
        let key = wifi_key(&sw);
        match *w {
            Wlan::AssocResponse { status } if status != 0 => {
                self.trace(
                    dev,
                    pname,
                    Direction::Drop,
                    frame,
                    "wifi-security-mismatch",
                    vec![],
                );
                self.wifi_set_state(&link, LinkStatus::Down, Some("wifi-security-mismatch"));
            }
            Wlan::AssocResponse { .. } => {
                if sw.security == WirelessSecurity::Open {
                    self.trace(dev, pname, Direction::In, frame, "wifi-associated", vec![]);
                    self.wifi_set_state(&link, LinkStatus::Up, None);
                } else {
                    self.trace(
                        dev,
                        pname,
                        Direction::In,
                        frame,
                        "wifi-assoc-ok-4way",
                        vec![],
                    );
                }
            }
            Wlan::Eapol { msg: 1, nonce, .. } => {
                let snonce = u32::try_from(self.rng.below(u64::from(u32::MAX))).unwrap_or(1) | 1;
                if let Some(s) = self.links.get_mut(&link).and_then(|l| l.wifi.as_mut()) {
                    s.anonce = nonce;
                    s.snonce = snonce;
                }
                self.trace(
                    dev,
                    pname,
                    Direction::In,
                    frame,
                    "wifi-eapol-received",
                    vec!["1".into()],
                );
                let m2 = Wlan::Eapol {
                    msg: 2,
                    nonce: snonce,
                    mic: eapol_mic(key, nonce, snonce, 2),
                };
                self.wifi_send(&link, dev, port, m2, "wifi-eapol-sent");
            }
            Wlan::Eapol { msg: 3, nonce, mic } => {
                self.station_eapol3(dev, port, frame, &link, key, (nonce, mic));
            }
            Wlan::Deauth { .. } => {
                self.trace(
                    dev,
                    pname,
                    Direction::Drop,
                    frame,
                    "wifi-auth-failed",
                    vec![],
                );
                self.wifi_set_state(&link, LinkStatus::Down, Some("wifi-auth-failed"));
            }
            _ => {
                self.trace(
                    dev,
                    pname,
                    Direction::Drop,
                    frame,
                    "wifi-unexpected",
                    vec![],
                );
            }
        }
    }

    /// Puentea una trama de datos en un punto de acceso.
    pub(crate) fn on_ap(&mut self, dev: &str, port: usize, frame: Frame) {
        if let L3::Wlan(w) = &frame.payload {
            let w = w.clone();
            if self.radio_port(dev) == Some(port) {
                self.on_wlan_ap(dev, port, &frame, &w);
            }
            return;
        }
        let pname = Some(self.port_name(dev, port));
        if frame.vlan.is_some() {
            self.trace(
                dev,
                pname,
                Direction::Drop,
                &frame,
                "tagged-on-access",
                vec![],
            );
            return;
        }
        let Some(radio) = self.radio_port(dev) else {
            return;
        };
        let wired = self.devices.get(dev).and_then(|d| {
            d.ports
                .iter()
                .position(|p| p.media != netsim_schema::PortMedia::Wireless)
        });
        let stations: Vec<(String, MacAddr)> = self
            .links
            .values()
            .filter(|l| l.wifi.is_some() && l.b.0 == dev && l.state == LinkStatus::Up)
            .filter_map(|l| {
                let mac = self.devices.get(&l.a.0)?.ports.get(l.a.1)?.mac;
                Some((l.id.clone(), mac))
            })
            .collect();
        let from_radio = port == radio;
        let flood = frame.dst.is_multicast();
        let to_station = stations
            .iter()
            .find(|(_, m)| *m == frame.dst)
            .map(|s| s.0.clone());
        let mut outs: Vec<String> = Vec::new();
        if flood {
            outs = stations
                .iter()
                .filter(|(_, m)| !(from_radio && *m == frame.src))
                .map(|s| s.0.clone())
                .collect();
        } else if let Some(l) = &to_station {
            outs.push(l.clone());
        }
        let to_wire = from_radio && (flood || to_station.is_none());
        if outs.is_empty() && !to_wire {
            self.trace(dev, pname, Direction::Drop, &frame, "ap-filter", vec![]);
            return;
        }
        let args = vec![(outs.len() + usize::from(to_wire)).to_string()];
        self.trace(dev, pname, Direction::In, &frame, "ap-bridge", args);
        for l in outs {
            let _ = self.transmit(&l, dev, radio, frame.clone());
        }
        if to_wire && let Some(w) = wired {
            let _ = self.send(dev, w, frame);
        }
    }

    /// Estado inalámbrico para el inspector.
    pub(crate) fn wireless_view(&self, dev: &str) -> Option<WirelessView> {
        let d = self.devices.get(dev)?;
        let w = self.wireless_cfg(dev)?;
        let name = |id: &str| {
            self.devices
                .get(id)
                .map_or_else(|| id.to_owned(), |d| d.hostname().to_owned())
        };
        match d.role {
            Role::Ap => Some(WirelessView {
                ssid: w.ssid.clone(),
                security: security_text(w),
                ap: None,
                state: None,
                reason: None,
                clients: self
                    .links
                    .values()
                    .filter(|l| l.wifi.is_some() && l.b.0 == dev)
                    .map(|l| WifiClientRow {
                        device: name(&l.a.0),
                        mac: self
                            .devices
                            .get(&l.a.0)
                            .and_then(|d| d.ports.get(l.a.1))
                            .map_or_default(|p| p.mac.to_string()),
                        state: l.state,
                        reason: l.reason,
                    })
                    .collect(),
            }),
            Role::Host => {
                let l = self.links.get(&format!("{WIFI_PREFIX}{dev}"));
                Some(WirelessView {
                    ssid: w.ssid.clone(),
                    security: security_text(w),
                    ap: l.map(|l| name(&l.b.0)),
                    state: Some(l.map_or(LinkStatus::Down, |l| l.state)),
                    reason: match l {
                        Some(l) => l.reason,
                        None => Some("wifi-no-ap"),
                    },
                    clients: Vec::new(),
                })
            }
            _ => None,
        }
    }
}
