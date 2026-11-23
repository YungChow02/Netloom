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
    SetLocale { locale: Locale },
    UpsertDevice { device: Device },
    RemoveDevice { id: String },
    UpsertLink { link: Link },
    RemoveLink { id: String },
    TerminalOpen { device: String },
    TerminalInput { device: String, line: String },
    TerminalInterrupt { device: String },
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
    /// Motivo si está caído: "admin-down", "powered-off", "wrong-cable", "media-mismatch".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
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
        config: DeviceConfig,
    },
    /// Estado completo tras retroceder en la línea de tiempo.
    Sync {
        now_ns: u64,
        processed: u64,
        inflight: Vec<Hop>,
        links: Vec<LinkInfo>,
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
}

/// Tablas para el panel de inspección.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceTables {
    pub mac_table: Vec<MacRow>,
    pub arp: Vec<ArpRow>,
    pub routes: Vec<RouteRow>,
}
