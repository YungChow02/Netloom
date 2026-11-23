//! Lectura y escritura de proyectos con escritura atómica, y autoguardado para
//! recuperar el trabajo tras un cierre inesperado.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Tamaño máximo aceptado al abrir un archivo (evita cargar basura enorme por error).
pub const MAX_PROJECT_BYTES: u64 = 64 * 1024 * 1024;

const AUTOSAVE_FILE: &str = "current.nlt";
const AUTOSAVE_META: &str = "current.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutosaveMeta {
    /// Archivo del que procede el trabajo, si ya se había guardado alguna vez.
    pub source: Option<String>,
    /// Milisegundos desde la época Unix.
    pub saved_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Autosave {
    pub contents: String,
    pub source: Option<String>,
    pub saved_at: u64,
}

/// Escribe `contents` en `path` de forma atómica: archivo temporal en la misma carpeta,
/// `fsync` y renombrado. Si algo falla a mitad, el archivo original queda intacto.
pub fn write_atomic(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .map_or_else(|| "project".into(), |n| n.to_string_lossy().into_owned());
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    {
        let mut f = File::create(&tmp)?;
        f.write_all(contents)?;
        f.sync_all()?;
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

pub fn read_project(path: &Path) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_PROJECT_BYTES {
        return Err(format!("file-too-large:{}", meta.len()));
    }
    fs::read_to_string(path).map_err(|e| e.to_string())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

pub fn autosave_write(dir: &Path, contents: &str, source: Option<String>) -> Result<(), String> {
    write_atomic(&dir.join(AUTOSAVE_FILE), contents.as_bytes()).map_err(|e| e.to_string())?;
    let meta = AutosaveMeta {
        source,
        saved_at: now_ms(),
    };
    let json = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
    write_atomic(&dir.join(AUTOSAVE_META), &json).map_err(|e| e.to_string())
}

pub fn autosave_read(dir: &Path) -> Result<Option<Autosave>, String> {
    let file = dir.join(AUTOSAVE_FILE);
    if !file.exists() {
        return Ok(None);
    }
    let contents = read_project(&file)?;
    let meta: AutosaveMeta = fs::read(dir.join(AUTOSAVE_META))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(AutosaveMeta {
            source: None,
            saved_at: 0,
        });
    Ok(Some(Autosave {
        contents,
        source: meta.source,
        saved_at: meta.saved_at,
    }))
}

pub fn autosave_clear(dir: &Path) -> Result<(), String> {
    for f in [AUTOSAVE_FILE, AUTOSAVE_META] {
        match fs::remove_file(dir.join(f)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

/// Carpeta de autoguardado dentro de los datos de la app.
pub fn autosave_dir(app_data: &Path) -> PathBuf {
    app_data.join("autosave")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "netloom-test-{name}-{}-{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir_all(&d).expect("tmp");
        d
    }

    #[test]
    fn atomic_write_creates_and_replaces() {
        let d = temp_dir("atomic");
        let p = d.join("sub").join("red.nlt");
        write_atomic(&p, b"uno").expect("write");
        assert_eq!(fs::read_to_string(&p).expect("read"), "uno");
        write_atomic(&p, b"dos").expect("rewrite");
        assert_eq!(read_project(&p).expect("read"), "dos");
        // No quedan temporales.
        let leftovers: Vec<_> = fs::read_dir(p.parent().expect("dir"))
            .expect("ls")
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn reading_a_missing_file_fails_cleanly() {
        assert!(read_project(Path::new("no/existe/x.nlt")).is_err());
    }

    #[test]
    fn autosave_roundtrip_and_clear() {
        let d = autosave_dir(&temp_dir("autosave"));
        assert_eq!(autosave_read(&d).expect("read"), None);
        autosave_write(&d, "{\"a\":1}", Some("C:/red.nlt".into())).expect("write");
        let a = autosave_read(&d).expect("read").expect("some");
        assert_eq!(a.contents, "{\"a\":1}");
        assert_eq!(a.source.as_deref(), Some("C:/red.nlt"));
        assert!(a.saved_at > 0);
        autosave_clear(&d).expect("clear");
        autosave_clear(&d).expect("clear twice is fine");
        assert_eq!(autosave_read(&d).expect("read"), None);
        let _ = fs::remove_dir_all(d.parent().expect("parent"));
    }

    #[test]
    fn autosave_without_meta_still_recovers() {
        let d = temp_dir("nometa");
        write_atomic(&d.join(AUTOSAVE_FILE), b"x").expect("write");
        let a = autosave_read(&d).expect("read").expect("some");
        assert_eq!(a.saved_at, 0);
        assert_eq!(a.source, None);
        let _ = fs::remove_dir_all(d);
    }
}
