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
pub const CURRENT_SCHEMA_VERSION: u32 = 5;

type Migration = fn(Value) -> Result<Value, SchemaError>;

/// `MIGRATIONS[i]` convierte de la versión `i + 1` a la `i + 2`.
const MIGRATIONS: &[Migration] = &[v1_to_v2, v2_to_v3, v3_to_v4, v4_to_v5];

/// v2 (Fase 2) añade VLAN, subinterfaces, SVI, DHCP, DNS y HTTP a la configuración de cada
/// dispositivo. Los documentos v1 no tienen nada de eso: se añaden vacíos.
fn v1_to_v2(mut v: Value) -> Result<Value, SchemaError> {
    let Some(devices) = v.get_mut("devices").and_then(Value::as_object_mut) else {
        return Ok(v);
    };
    for dev in devices.values_mut() {
        let Some(cfg) = dev.get_mut("config").and_then(Value::as_object_mut) else {
            return Err(SchemaError::InvalidStructure(
                "device without config".into(),
            ));
        };
        cfg.entry("ipRouting").or_insert(Value::Bool(false));
        for key in [
            "vlans",
            "subinterfaces",
            "vlanInterfaces",
            "dhcpPools",
            "dhcpExcluded",
            "dnsRecords",
            "httpPages",
        ] {
            cfg.entry(key).or_insert_with(|| Value::Array(Vec::new()));
        }
    }
    Ok(v)
}

/// v3 (Fase 3) añade árbol de expansión, ACL y NAT con sus valores por defecto. RIP y OSPF
/// son opcionales (sin ellos, desactivados) y no necesitan nada.
fn v2_to_v3(mut v: Value) -> Result<Value, SchemaError> {
    let Some(devices) = v.get_mut("devices").and_then(Value::as_object_mut) else {
        return Ok(v);
    };
    for dev in devices.values_mut() {
        let Some(cfg) = dev.get_mut("config").and_then(Value::as_object_mut) else {
            return Err(SchemaError::InvalidStructure(
                "device without config".into(),
            ));
        };
        cfg.entry("stp")
            .or_insert_with(|| serde_json::json!({"mode": "rstp", "priority": 32768}));
        cfg.entry("acls")
            .or_insert_with(|| Value::Array(Vec::new()));
        cfg.entry("nat")
            .or_insert_with(|| serde_json::json!({"statics": [], "pools": [], "dynamics": []}));
    }
    Ok(v)
}

/// v4 (Fase 4) añade la actividad opcional `lab`. Un documento v3 no tiene ninguna y no
/// necesita cambios.
#[allow(clippy::unnecessary_wraps)]
fn v3_to_v4(v: Value) -> Result<Value, SchemaError> {
    Ok(v)
}

/// v5 (Fase 5) añade IPv6, OSPFv3, EtherChannel e inalámbrico. Todo es opcional o tiene
/// valor por defecto, así que un documento v4 se abre sin cambios.
#[allow(clippy::unnecessary_wraps)]
fn v4_to_v5(v: Value) -> Result<Value, SchemaError> {
    Ok(v)
}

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
        let v = json!({"format": FORMAT_ID, "schemaVersion": 5, "extra": [1, 2]});
        assert_eq!(migrate_value(v.clone()), Ok(v));
    }

    /// Un archivo real de la Fase 1 (v1) se abre en la versión actual con los campos nuevos
    /// vacíos o con sus valores por defecto.
    #[test]
    fn v1_file_migrates_to_current() {
        let v1 = json!({
            "format": FORMAT_ID, "schemaVersion": 1, "appVersion": "0.1.0",
            "meta": {"id": "p", "title": "", "createdAt": "x", "updatedAt": "x", "locale": "es"},
            "sim": {"seed": "s", "speed": 1.0},
            "devices": {"d": {
                "id": "d", "kind": "pc", "model": "PC-1", "name": "PC1",
                "position": {"x": 0.0, "y": 0.0},
                "ports": [{"id": "eth0", "name": "eth0", "media": "copper", "mac": "02:00:00:00:00:01", "speedMbps": 1000}],
                "config": {"hostname": "PC1", "interfaces": {"eth0": {"shutdown": false}}, "staticRoutes": []},
                "powered": true
            }},
            "links": {}, "annotations": {}, "groups": {}
        });
        let v2 = migrate_value(v1).expect("migra");
        assert_eq!(v2["schemaVersion"], CURRENT_SCHEMA_VERSION);
        let cfg = &v2["devices"]["d"]["config"];
        assert_eq!(cfg["ipRouting"], false);
        assert_eq!(cfg["vlans"], json!([]));
        assert_eq!(cfg["httpPages"], json!([]));
        let p = crate::parse_project(&v2.to_string()).expect("parsea");
        assert_eq!(p.devices["d"].config.dhcp_pools, Vec::new());
        assert_eq!(p.devices["d"].config.stp, crate::StpConfig::default());
    }

    /// Un archivo real de la Fase 2 (v2) gana STP por defecto, ACL y NAT vacíos.
    #[test]
    fn v2_file_migrates_to_current() {
        let v2 = json!({
            "format": FORMAT_ID, "schemaVersion": 2, "appVersion": "0.2.0",
            "meta": {"id": "p", "title": "", "createdAt": "x", "updatedAt": "x", "locale": "es"},
            "sim": {"seed": "s", "speed": 1.0},
            "devices": {"s": {
                "id": "s", "kind": "switch-l2", "model": "S-24", "name": "SW1",
                "position": {"x": 0.0, "y": 0.0},
                "ports": [{"id": "f0/1", "name": "f0/1", "media": "copper", "mac": "02:00:00:00:00:01", "speedMbps": 100}],
                "config": {"hostname": "SW1", "interfaces": {}, "staticRoutes": [], "ipRouting": false,
                    "vlans": [{"id": 10, "name": "A"}], "subinterfaces": [], "vlanInterfaces": [],
                    "dhcpPools": [], "dhcpExcluded": [], "dnsRecords": [], "httpPages": []},
                "powered": true
            }},
            "links": {}, "annotations": {}, "groups": {}
        });
        let v3 = migrate_value(v2).expect("migra");
        assert_eq!(v3["schemaVersion"], CURRENT_SCHEMA_VERSION);
        let cfg = &v3["devices"]["s"]["config"];
        assert_eq!(cfg["stp"], json!({"mode": "rstp", "priority": 32768}));
        assert_eq!(cfg["acls"], json!([]));
        let p = crate::parse_project(&v3.to_string()).expect("parsea");
        let c = &p.devices["s"].config;
        assert_eq!(c.vlans.len(), 1);
        assert_eq!(c.nat, crate::NatConfig::default());
        assert!(c.rip.is_none() && c.ospf.is_none());
    }

    /// Un archivo real de la Fase 3 (v3, el ejemplo del triángulo STP) se abre sin cambios
    /// de contenido y sin actividad.
    #[test]
    fn v3_file_migrates_to_v4() {
        let text = include_str!("../../../examples/fase3-stp.nlt");
        let mut v3: Value = serde_json::from_str(text).expect("json");
        v3["schemaVersion"] = json!(3);
        let v4 = migrate_value(v3.clone()).expect("migra");
        assert_eq!(v4["schemaVersion"], CURRENT_SCHEMA_VERSION);
        v3["schemaVersion"] = json!(CURRENT_SCHEMA_VERSION);
        assert_eq!(v4, v3);
        let p = crate::parse_project(&v4.to_string()).expect("parsea");
        assert!(p.lab.is_none());
    }

    /// Un archivo real de la Fase 4 (v4, el laboratorio de OSPF) se abre igual y sin nada
    /// de la Fase 5 activado.
    #[test]
    fn v4_file_migrates_to_v5() {
        let text = include_str!("../../../examples/lab-ospf.nlt");
        let mut v4: Value = serde_json::from_str(text).expect("json");
        v4["schemaVersion"] = json!(4);
        let v5 = migrate_value(v4.clone()).expect("migra");
        assert_eq!(v5["schemaVersion"], 5);
        v4["schemaVersion"] = json!(5);
        assert_eq!(v5, v4);
        let p = crate::parse_project(&v5.to_string()).expect("parsea");
        assert!(p.lab.is_some());
        for d in p.devices.values() {
            assert!(
                !d.config.ipv6_routing && d.config.ospfv3.is_none() && d.config.wireless.is_none()
            );
            assert!(
                d.config
                    .interfaces
                    .values()
                    .all(|i| i.ipv6.is_none() && i.channel_group.is_none())
            );
        }
    }

    #[test]
    fn v2_device_without_config_is_rejected() {
        let v = json!({"format": FORMAT_ID, "schemaVersion": 2, "devices": {"d": {"id": "d"}}});
        assert!(matches!(
            migrate_value(v),
            Err(SchemaError::InvalidStructure(_))
        ));
    }

    #[test]
    fn v1_device_without_config_is_rejected() {
        let v = json!({"format": FORMAT_ID, "schemaVersion": 1, "devices": {"d": {"id": "d"}}});
        assert!(matches!(
            migrate_value(v),
            Err(SchemaError::InvalidStructure(_))
        ));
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
