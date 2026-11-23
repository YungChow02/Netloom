//! Superficie WebAssembly del motor. Los resultados viajan como texto JSON para que el
//! contrato con TypeScript sea explícito y fácil de probar en ambos lados.

use netsim_core::{CURRENT_SCHEMA_VERSION, ENGINE_VERSION, Engine, EngineError, SimTime};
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
        match self.inner.load_json(json) {
            Ok(summary) => {
                serde_json::to_string(&summary).map_err(|e| JsError::new(&e.to_string()))
            }
            Err(err) => Err(JsError::new(&error_json(&err))),
        }
    }

    /// Avanza el reloj virtual `delta_ms` milisegundos. Devuelve los eventos procesados.
    pub fn advance(&mut self, delta_ms: u32) -> u32 {
        let n = self
            .inner
            .advance(SimTime::from_millis(u64::from(delta_ms)));
        u32::try_from(n).unwrap_or(u32::MAX)
    }

    /// Reloj virtual en milisegundos (con decimales).
    #[wasm_bindgen(js_name = nowMs)]
    #[allow(clippy::cast_precision_loss)]
    pub fn now_ms(&self) -> f64 {
        self.inner.now().as_nanos() as f64 / 1_000_000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_exposed() {
        assert_eq!(engine_version(), ENGINE_VERSION);
        assert_eq!(schema_version(), 1);
    }

    #[test]
    fn invalid_error_payload_lists_issues() {
        let err = EngineError::Invalid(vec![]);
        let v: serde_json::Value = serde_json::from_str(&error_json(&err)).expect("json");
        assert_eq!(v["code"], "invalid");
        assert!(v["issues"].as_array().is_some_and(Vec::is_empty));
    }

    #[test]
    fn engine_clock_in_millis() {
        let mut e = WasmEngine::new("s");
        assert_eq!(e.advance(250), 1);
        assert!((e.now_ms() - 250.0).abs() < f64::EPSILON);
    }
}
