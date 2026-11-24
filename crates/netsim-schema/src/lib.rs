//! Formato de archivo de Netloom (`.nlt`).
//!
//! El documento es JSON con un campo `schemaVersion` entero. Al abrir un archivo:
//! 1. se comprueba el campo `format`;
//! 2. se aplican, en orden, las migraciones desde su versión hasta [`CURRENT_SCHEMA_VERSION`];
//! 3. se deserializa a [`ProjectFile`] y se valida la integridad referencial.
//!
//! Un archivo de una versión futura se rechaza con [`SchemaError::NewerVersion`]
//! para que la interfaz lo abra en solo lectura en lugar de corromperlo.

mod migrate;
mod model;
mod validate;

pub use migrate::{CURRENT_SCHEMA_VERSION, FORMAT_ID, migrate_value};
pub use model::*;
pub use validate::{ValidationIssue, validate};

use thiserror::Error;

/// Errores al leer un documento.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum SchemaError {
    #[error("el archivo no es JSON válido: {0}")]
    InvalidJson(String),
    #[error("el archivo no es un proyecto de Netloom")]
    WrongFormat,
    #[error("falta el campo schemaVersion o no es un entero positivo")]
    MissingVersion,
    #[error(
        "el archivo usa la versión {found} del formato y esta aplicación solo entiende hasta la {supported}"
    )]
    NewerVersion { found: u32, supported: u32 },
    #[error("estructura no válida: {0}")]
    InvalidStructure(String),
}

/// Lee, migra y deserializa un documento. No valida referencias: usa [`validate`] después.
///
/// # Errors
/// Devuelve [`SchemaError`] si el texto no es JSON, no es de Netloom, es de una versión
/// futura o no encaja con el modelo.
pub fn parse_project(json: &str) -> Result<ProjectFile, SchemaError> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| SchemaError::InvalidJson(e.to_string()))?;
    let migrated = migrate_value(value)?;
    serde_json::from_value(migrated).map_err(|e| SchemaError::InvalidStructure(e.to_string()))
}

/// Serializa el documento con formato legible y orden de claves estable.
///
/// # Errors
/// Solo falla si un valor no es representable en JSON (por ejemplo, un `f64` no finito).
pub fn to_json_pretty(project: &ProjectFile) -> Result<String, SchemaError> {
    serde_json::to_string_pretty(project).map_err(|e| SchemaError::InvalidStructure(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ProjectFile {
        ProjectFile::new_empty(&NewProject {
            id: "01JABCDEF".into(),
            title: "Demo".into(),
            now_iso: "2026-11-23T10:00:00Z".into(),
            locale: Locale::Es,
            seed: "seed-1".into(),
            app_version: "0.1.0".into(),
        })
    }

    #[test]
    fn roundtrip_empty_project() {
        let p = sample();
        let json = to_json_pretty(&p).expect("serializa");
        let back = parse_project(&json).expect("parsea");
        assert_eq!(p, back);
    }

    #[test]
    fn lab_roundtrips_with_tagged_checks() {
        let mut p = sample();
        p.lab = Some(LabDefinition {
            title: "LAN".into(),
            instructions: "Conecta los dos PC.".into(),
            objectives: vec![
                LabObjective {
                    id: "a".into(),
                    description: "Dos PC".into(),
                    points: 1,
                    check: LabCheck::DeviceCount {
                        kind: DeviceKind::Pc,
                        min: 2,
                    },
                },
                LabObjective {
                    id: "b".into(),
                    description: "Web".into(),
                    points: 2,
                    check: LabCheck::Web {
                        from: "PC1".into(),
                        url: "http://web.lab".into(),
                        contains: None,
                    },
                },
            ],
        });
        let json = to_json_pretty(&p).expect("serializa");
        assert!(json.contains("\"type\": \"device-count\""));
        assert!(!json.contains("contains"));
        assert_eq!(parse_project(&json).expect("parsea"), p);
        let mut dup = p.clone();
        if let Some(l) = dup.lab.as_mut() {
            l.objectives[1].id = "a".into();
        }
        assert_eq!(
            validate(&dup).iter().map(|i| i.code).collect::<Vec<_>>(),
            ["duplicate-objective"]
        );
    }

    #[test]
    fn serialized_keys_are_camel_case() {
        let json = to_json_pretty(&sample()).expect("serializa");
        assert!(json.contains(&format!("\"schemaVersion\": {CURRENT_SCHEMA_VERSION}")));
        assert!(json.contains("\"appVersion\""));
        assert!(json.contains("\"createdAt\""));
    }

    #[test]
    fn ipv4_config_fields_are_camel_case() {
        let v = serde_json::to_value(Ipv4Config::Static {
            address: "10.0.0.1".into(),
            prefix_length: 24,
        })
        .expect("serializa");
        assert_eq!(
            v,
            serde_json::json!({"mode": "static", "address": "10.0.0.1", "prefixLength": 24})
        );
        let dhcp = serde_json::to_value(Ipv4Config::Dhcp).expect("serializa");
        assert_eq!(dhcp, serde_json::json!({"mode": "dhcp"}));
    }

    #[test]
    fn rejects_invalid_json() {
        assert!(matches!(
            parse_project("{"),
            Err(SchemaError::InvalidJson(_))
        ));
    }

    #[test]
    fn rejects_wrong_format() {
        let err = parse_project(r#"{"format":"otra-cosa","schemaVersion":1}"#);
        assert_eq!(err, Err(SchemaError::WrongFormat));
    }

    #[test]
    fn rejects_missing_version() {
        let err = parse_project(r#"{"format":"netloom-topology"}"#);
        assert_eq!(err, Err(SchemaError::MissingVersion));
        let err = parse_project(r#"{"format":"netloom-topology","schemaVersion":0}"#);
        assert_eq!(err, Err(SchemaError::MissingVersion));
        let err = parse_project(r#"{"format":"netloom-topology","schemaVersion":"1"}"#);
        assert_eq!(err, Err(SchemaError::MissingVersion));
    }

    #[test]
    fn rejects_newer_version() {
        let err = parse_project(r#"{"format":"netloom-topology","schemaVersion":999}"#);
        assert_eq!(
            err,
            Err(SchemaError::NewerVersion {
                found: 999,
                supported: CURRENT_SCHEMA_VERSION
            })
        );
    }

    #[test]
    fn rejects_bad_structure() {
        let err = parse_project(r#"{"format":"netloom-topology","schemaVersion":1}"#);
        assert!(matches!(err, Err(SchemaError::InvalidStructure(_))));
    }

    #[test]
    fn error_messages_are_human_readable() {
        let msg = SchemaError::NewerVersion {
            found: 3,
            supported: 1,
        }
        .to_string();
        assert!(msg.contains("versión 3"));
    }
}
