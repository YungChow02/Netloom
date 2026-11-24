//! Motor de simulación de Netloom.
//!
//! Reglas de diseño (ver `docs/00-arquitectura.md`, sección 2.3):
//! - Sin E/S, sin reloj del sistema y sin azar no sembrado: misma entrada, mismo resultado.
//! - El tiempo es virtual ([`SimTime`], nanosegundos en `u64`).
//! - Todos los eventos pasan por un único [`Scheduler`] ordenado por
//!   `(tiempo, prioridad, secuencia)`.
//! - Las colecciones con iteración observable son ordenadas (`BTreeMap`).

mod acl;
pub mod addr;
pub mod addr6;
pub mod api;
mod cli;
mod cli_ext;
mod core;
mod device;
mod engine;
mod ipv6;
pub mod lab;
mod lacp;
mod nat;
mod ospf;
pub mod packet;
pub mod packet5;
mod pcshell;
mod rng;
mod routing;
mod sched;
mod services;
mod stp;
mod time;
mod wifi;

pub use api::{Command, Completion, DeviceTables, Out};
pub use engine::{Engine, EngineError, LoadSummary};
pub use rng::SimRng;
pub use sched::{Priority, ScheduledEvent, Scheduler};
pub use time::SimTime;

/// Versión del formato de archivo que entiende este motor.
pub use netsim_schema::CURRENT_SCHEMA_VERSION;

/// Versión del motor, igual a la del crate.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Retardo de propagación de cada cable.
pub use crate::core::LINK_DELAY;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tests_phase2;

#[cfg(test)]
mod tests_phase3;

#[cfg(test)]
mod tests_phase4;

#[cfg(test)]
mod tests_phase5;
