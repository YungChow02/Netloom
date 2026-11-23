//! Cadena de migraciones del formato.
//!
//! Para subir de versión: incrementa [`CURRENT_SCHEMA_VERSION`], añade una función
//! `vN_to_vN1(Value) -> Result<Value, SchemaError>` a [`MIGRATIONS`] y una prueba con un
//! archivo real de la versión anterior.

use serde_json::Value;

use crate::SchemaError;

/// Valor fijo del campo `format`.
pub const FORMAT_ID: &str = "netloom-topology";
/// Versión del formato que escribe esta aplicación.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

type Migration = fn(Value) -> Result<Value, SchemaError>;

/// `MIGRATIONS[i]` convierte de la versión `i + 1` a la `i + 2`.
/// La versión 1 es la primera, así que todavía no hay ninguna.
const MIGRATIONS: &[Migration] = &[];

// Garantiza en compilación que cada versión anterior a la actual tiene su migración.
const _: () = assert!(MIGRATIONS.len() + 1 == CURRENT_SCHEMA_VERSION as usize);

/// Comprueba el formato y lleva el documento a [`CURRENT_SCHEMA_VERSION`].
///
/// # Errors
/// Ver [`SchemaError`].
pub fn migrate_value(mut value: Value) -> Result<Value, SchemaError> {
    let obj = value.as_object().ok_or(SchemaError::WrongFormat)?;
    if obj.get("format").and_then(Value::as_str) != Some(FORMAT_ID) {
        return Err(SchemaError::WrongFormat);
    }
    let version = obj
        .get("schemaVersion")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .filter(|v| *v >= 1)
        .ok_or(SchemaError::MissingVersion)?;
    if version > CURRENT_SCHEMA_VERSION {
        return Err(SchemaError::NewerVersion {
            found: version,
            supported: CURRENT_SCHEMA_VERSION,
        });
    }
    for step in &MIGRATIONS[(version as usize - 1)..] {
        value = step(value)?;
    }
    if let Some(obj) = value.as_object_mut() {
        obj.insert("schemaVersion".into(), Value::from(CURRENT_SCHEMA_VERSION));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn current_version_passes_through_unchanged() {
        let v = json!({"format": FORMAT_ID, "schemaVersion": 1, "extra": [1, 2]});
        assert_eq!(migrate_value(v.clone()), Ok(v));
    }

    #[test]
    fn non_object_is_wrong_format() {
        assert_eq!(
            migrate_value(json!([1, 2, 3])),
            Err(SchemaError::WrongFormat)
        );
        assert_eq!(migrate_value(json!(null)), Err(SchemaError::WrongFormat));
    }

    #[test]
    fn huge_version_does_not_overflow() {
        let v = json!({"format": FORMAT_ID, "schemaVersion": u64::MAX});
        assert_eq!(migrate_value(v), Err(SchemaError::MissingVersion));
    }
}
