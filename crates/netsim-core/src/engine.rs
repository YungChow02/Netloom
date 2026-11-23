//! Fachada del motor. En la Fase 0 carga y valida documentos y gestiona el reloj;
//! los protocolos se añaden en la Fase 1 sobre esta misma estructura.

use netsim_schema::{ProjectFile, SchemaError, ValidationIssue, parse_project, validate};
use serde::Serialize;
use thiserror::Error;

use crate::{Priority, Scheduler, SimRng, SimTime};

#[derive(Debug, Error, PartialEq, Eq)]
pub enum EngineError {
    #[error(transparent)]
    Schema(#[from] SchemaError),
    #[error("el documento tiene {} problema(s) de integridad", .0.len())]
    Invalid(Vec<ValidationIssue>),
}

/// Resumen que el motor devuelve a la interfaz tras cargar un documento.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadSummary {
    pub schema_version: u32,
    pub devices: usize,
    pub links: usize,
}

/// Eventos internos del motor. Crecerá con cada protocolo.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    /// Marca de paso usada por el modo "tiempo real" para avanzar el reloj.
    Tick,
}

#[derive(Debug)]
pub struct Engine {
    sched: Scheduler<Event>,
    rng: SimRng,
    project: Option<ProjectFile>,
    processed: u64,
}

impl Engine {
    pub fn new(seed: &str) -> Self {
        Self {
            sched: Scheduler::new(),
            rng: SimRng::from_seed_str(seed),
            project: None,
            processed: 0,
        }
    }

    /// Carga un documento desde JSON. Si falla, el motor conserva el documento anterior.
    ///
    /// # Errors
    /// [`EngineError::Schema`] si el JSON no se puede leer o migrar, y
    /// [`EngineError::Invalid`] si tiene referencias rotas.
    pub fn load_json(&mut self, json: &str) -> Result<LoadSummary, EngineError> {
        let project = parse_project(json)?;
        let issues = validate(&project);
        if !issues.is_empty() {
            return Err(EngineError::Invalid(issues));
        }
        let summary = LoadSummary {
            schema_version: project.schema_version,
            devices: project.devices.len(),
            links: project.links.len(),
        };
        self.rng = SimRng::from_seed_str(&project.sim.seed);
        self.sched = Scheduler::new();
        self.processed = 0;
        self.project = Some(project);
        Ok(summary)
    }

    pub fn project(&self) -> Option<&ProjectFile> {
        self.project.as_ref()
    }

    pub fn now(&self) -> SimTime {
        self.sched.now()
    }

    /// Eventos procesados desde la última carga.
    pub fn processed(&self) -> u64 {
        self.processed
    }

    /// Avanza el reloj `delta` procesando todos los eventos que caigan dentro.
    pub fn advance(&mut self, delta: SimTime) -> usize {
        let until = self.sched.now() + delta;
        self.sched.schedule_at(until, Priority::User, Event::Tick);
        let n = self.sched.run_until(until, |_, ev| match ev.event {
            Event::Tick => {}
        });
        self.processed += n as u64;
        n
    }

    /// Acceso al generador para los modelos de dispositivo.
    pub fn rng_mut(&mut self) -> &mut SimRng {
        &mut self.rng
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use netsim_schema::{Locale, NewProject, to_json_pretty};

    fn doc(seed: &str) -> String {
        let p = ProjectFile::new_empty(&NewProject {
            id: "p".into(),
            title: "t".into(),
            now_iso: "2026-11-23T00:00:00Z".into(),
            locale: Locale::Es,
            seed: seed.into(),
            app_version: crate::ENGINE_VERSION.into(),
        });
        to_json_pretty(&p).expect("serializa")
    }

    #[test]
    fn loads_valid_document() {
        let mut e = Engine::new("x");
        let s = e.load_json(&doc("s")).expect("carga");
        assert_eq!(
            s,
            LoadSummary {
                schema_version: 1,
                devices: 0,
                links: 0
            }
        );
        assert!(e.project().is_some());
    }

    #[test]
    fn failed_load_keeps_previous_document() {
        let mut e = Engine::new("x");
        e.load_json(&doc("s")).expect("carga");
        let err = e.load_json("{}").expect_err("debe fallar");
        assert_eq!(err, EngineError::Schema(SchemaError::WrongFormat));
        assert!(e.project().is_some());
    }

    #[test]
    fn rejects_broken_references() {
        let mut v: serde_json::Value = serde_json::from_str(&doc("s")).expect("json");
        v["groups"]["g"] = serde_json::json!({"id": "g", "name": "G", "members": ["ghost"]});
        let err = Engine::new("x")
            .load_json(&v.to_string())
            .expect_err("debe fallar");
        assert!(matches!(err, EngineError::Invalid(ref i) if i[0].code == "group-unknown-device"));
        assert!(err.to_string().contains("1 problema"));
    }

    #[test]
    fn advance_moves_clock_and_counts_events() {
        let mut e = Engine::new("x");
        assert_eq!(e.advance(SimTime::from_millis(16)), 1);
        assert_eq!(e.advance(SimTime::from_millis(16)), 1);
        assert_eq!(e.now(), SimTime::from_millis(32));
        assert_eq!(e.processed(), 2);
    }

    #[test]
    fn loading_resets_clock_and_reseeds() {
        let mut a = Engine::new("ignored");
        a.advance(SimTime::from_secs(1));
        a.load_json(&doc("same")).expect("carga");
        let mut b = Engine::new("other");
        b.load_json(&doc("same")).expect("carga");
        assert_eq!(a.now(), SimTime::ZERO);
        assert_eq!(a.processed(), 0);
        assert_eq!(a.rng_mut().next_u64(), b.rng_mut().next_u64());
    }
}
