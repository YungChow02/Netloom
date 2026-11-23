//! Motor de simulación de Netloom.
//!
//! Reglas de diseño (ver `docs/00-arquitectura.md`, sección 2.3):
//! - Sin E/S, sin reloj del sistema y sin azar no sembrado: misma entrada, mismo resultado.
//! - El tiempo es virtual ([`SimTime`], nanosegundos en `u64`).
//! - Todos los eventos pasan por un único [`Scheduler`] ordenado por
//!   `(tiempo, prioridad, secuencia)`.
//! - Las colecciones con iteración observable son ordenadas (`BTreeMap`).

pub mod addr;
pub mod api;
mod cli;
mod core;
mod device;
mod engine;
pub mod packet;
mod pcshell;
mod rng;
mod sched;
mod services;
mod time;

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
