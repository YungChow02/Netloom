//! Superficie WebAssembly del motor. Los datos viajan como texto JSON para que el
//! contrato con TypeScript sea explícito y fácil de probar en ambos lados.

use netsim_core::{CURRENT_SCHEMA_VERSION, Command, ENGINE_VERSION, Engine, EngineError, SimTime};
use serde::Serialize;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(js_name = engineVersion)]
pub fn engine_version() -> String {
    ENGINE_VERSION.to_owned()
}

#[wasm_bindgen(js_name = schemaVersion)]
pub fn schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

/// Lee, migra a la versión actual y valida un documento; devuelve el JSON normalizado
/// (con todos los campos de la versión actual), listo para la interfaz.
///
/// # Errors
/// Lanza `JsError` con `{ code, message, issues }` si el documento no es válido.
#[wasm_bindgen(js_name = normalizeJson)]
pub fn normalize_json(json: &str) -> Result<String, JsError> {
    let project = netsim_schema::parse_project(json)
        .map_err(|e| JsError::new(&error_json(&EngineError::Schema(e))))?;
    let issues = netsim_schema::validate(&project);
    if !issues.is_empty() {
        return Err(JsError::new(&error_json(&EngineError::Invalid(issues))));
    }
    netsim_schema::to_json_pretty(&project).map_err(|e| JsError::new(&e.to_string()))
}

/// Error estructurado que el Worker reenvía a la interfaz.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ErrorPayload {
    code: &'static str,
    message: String,
    issues: Vec<IssuePayload>,
}

#[derive(Serialize)]
struct IssuePayload {
    code: &'static str,
    subject: String,
}

fn error_json(err: &EngineError) -> String {
    let (code, issues) = match err {
        EngineError::Schema(_) => ("schema", Vec::new()),
        EngineError::Invalid(list) => (
            "invalid",
            list.iter()
                .map(|i| IssuePayload {
                    code: i.code,
                    subject: i.subject.clone(),
                })
                .collect(),
        ),
    };
    let payload = ErrorPayload {
        code,
        message: err.to_string(),
        issues,
    };
    serde_json::to_string(&payload).unwrap_or_else(|_| format!(r#"{{"code":"{code}"}}"#))
}

fn to_json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "null".to_owned())
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn ms_to_time(ms: f64) -> SimTime {
    if ms.is_finite() && ms > 0.0 {
        SimTime::from_nanos((ms * 1_000_000.0) as u64)
    } else {
        SimTime::ZERO
    }
}

#[allow(clippy::cast_precision_loss)]
fn as_f64(v: u64) -> f64 {
    v as f64
}

/// Instancia del motor que vive dentro del Worker.
#[wasm_bindgen(js_name = Engine)]
#[derive(Debug)]
pub struct WasmEngine {
    inner: Engine,
}

#[wasm_bindgen(js_class = Engine)]
impl WasmEngine {
    #[wasm_bindgen(constructor)]
    pub fn new(seed: &str) -> Self {
        Self {
            inner: Engine::new(seed),
        }
    }

    /// Carga un documento. Devuelve el resumen en JSON o lanza un error cuyo mensaje es
    /// un JSON `{ code, message, issues }`.
    ///
    /// # Errors
    /// Lanza `JsError` si el documento no es válido.
    #[wasm_bindgen(js_name = loadJson)]
    pub fn load_json(&mut self, json: &str) -> Result<String, JsError> {
        self.inner
            .load_json(json)
            .map(|s| to_json(&s))
            .map_err(|e| JsError::new(&error_json(&e)))
    }

    /// Aplica un comando JSON (ver `api::Command`).
    ///
    /// # Errors
    /// Lanza `JsError` si el comando no tiene el formato esperado.
    pub fn apply(&mut self, json: &str) -> Result<(), JsError> {
        let cmd: Command = serde_json::from_str(json).map_err(|e| {
            JsError::new(&format!(
                r#"{{"code":"bad-command","message":{}}}"#,
                to_json(&e.to_string())
            ))
        })?;
        self.inner.apply(cmd);
        Ok(())
    }

    /// Avanza el reloj virtual `delta_ms` milisegundos (admite fracciones).
    pub fn advance(&mut self, delta_ms: f64) -> u32 {
        u32::try_from(self.inner.advance(ms_to_time(delta_ms))).unwrap_or(u32::MAX)
    }

    /// Procesa un único evento.
    pub fn step(&mut self) -> bool {
        self.inner.step()
    }

    /// Instante del próximo evento en ns, o -1 si no hay.
    #[wasm_bindgen(js_name = nextEventNs)]
    pub fn next_event_ns(&self) -> f64 {
        self.inner
            .next_event_time()
            .map_or(-1.0, |t| as_f64(t.as_nanos()))
    }

    #[wasm_bindgen(js_name = hasInflight)]
    pub fn has_inflight(&self) -> bool {
        self.inner.has_inflight()
    }

    #[wasm_bindgen(js_name = nowNs)]
    pub fn now_ns(&self) -> f64 {
        as_f64(self.inner.now().as_nanos())
    }

    pub fn processed(&self) -> f64 {
        as_f64(self.inner.processed())
    }

    #[wasm_bindgen(js_name = beginRecording)]
    pub fn begin_recording(&mut self) {
        self.inner.begin_recording();
    }

    #[wasm_bindgen(js_name = endRecording)]
    pub fn end_recording(&mut self) {
        self.inner.end_recording();
    }

    /// Primer paso al que se puede retroceder, o -1 si no se está grabando.
    #[wasm_bindgen(js_name = recordingStart)]
    pub fn recording_start(&self) -> f64 {
        self.inner.recording_start().map_or(-1.0, as_f64)
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn seek(&mut self, target: f64) -> f64 {
        as_f64(self.inner.seek(target.max(0.0) as u64))
    }

    /// Eventos pendientes para la UI, como array JSON.
    pub fn drain(&mut self) -> String {
        to_json(&self.inner.drain())
    }

    pub fn complete(&self, device: &str, line: &str) -> String {
        to_json(&self.inner.complete(device, line))
    }

    pub fn tables(&self, device: &str) -> String {
        to_json(&self.inner.tables(device))
    }

    /// Comprueba los objetivos de una actividad (`LabDefinition` en JSON) sin alterar la
    /// simulación.
    ///
    /// # Errors
    /// Lanza `JsError` si el JSON no es una actividad válida.
    #[wasm_bindgen(js_name = checkLab)]
    pub fn check_lab(&self, lab_json: &str) -> Result<String, JsError> {
        let lab: netsim_schema::LabDefinition =
            serde_json::from_str(lab_json).map_err(|e| JsError::new(&e.to_string()))?;
        Ok(to_json(&self.inner.check_lab(&lab)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_exposed() {
        assert_eq!(engine_version(), ENGINE_VERSION);
        assert_eq!(schema_version(), 5);
    }

    #[test]
    fn invalid_error_payload_lists_issues() {
        let err = EngineError::Invalid(vec![]);
        let v: serde_json::Value = serde_json::from_str(&error_json(&err)).expect("json");
        assert_eq!(v["code"], "invalid");
        assert!(v["issues"].as_array().is_some_and(Vec::is_empty));
    }

    #[test]
    fn clock_and_commands() {
        let mut e = WasmEngine::new("s");
        assert_eq!(e.advance(250.5), 0);
        assert!((e.now_ns() - 250_500_000.0).abs() < 1.0);
        assert!(!e.step());
        assert!((e.next_event_ns() + 1.0).abs() < f64::EPSILON);
        assert!(!e.has_inflight());
        assert!(e.apply(r#"{"t":"set-locale","locale":"en"}"#).is_ok());
        assert!((e.recording_start() + 1.0).abs() < f64::EPSILON);
        e.begin_recording();
        assert!((e.recording_start()).abs() < f64::EPSILON);
        assert!((e.seek(5.0)).abs() < f64::EPSILON);
        let drained: serde_json::Value = serde_json::from_str(&e.drain()).expect("json");
        assert_eq!(drained[0]["t"], "sync");
        e.end_recording();
        assert_eq!(e.tables("x"), "null");
        let c: serde_json::Value = serde_json::from_str(&e.complete("x", "sh")).expect("json");
        assert_eq!(c["line"], "sh");
        assert_eq!(ms_to_time(f64::NAN), SimTime::ZERO);
        assert!((e.processed()).abs() < f64::EPSILON);
    }
}
