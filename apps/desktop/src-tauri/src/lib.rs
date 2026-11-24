//! Proceso nativo de Netloom.
//!
//! Responsabilidades:
//! - registro de errores en archivo con rotación (plugin de log), compartido con la UI;
//! - un gancho de pánico que registra el fallo antes de que el proceso termine;
//! - abrir y guardar proyectos con escritura atómica, y el autoguardado de recuperación.
//!
//! El cálculo de la simulación no vive aquí: corre en un Web Worker (WASM).

mod files;

use std::path::PathBuf;

use serde::Serialize;
use tauri::Manager;
use tauri_plugin_log::{RotationStrategy, Target, TargetKind};

fn autosave_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|p| files::autosave_dir(&p))
        .map_err(|e| e.to_string())
}

// Tauri deserializa los argumentos en valores propios: no pueden ser referencias.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
fn read_project(path: String) -> Result<String, String> {
    files::read_project(&PathBuf::from(path))
}

// Tauri deserializa los argumentos en valores propios: no pueden ser referencias.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
fn write_project(path: String, contents: String) -> Result<(), String> {
    files::write_atomic(&PathBuf::from(&path), contents.as_bytes()).map_err(|e| {
        log::error!("no se pudo guardar {path}: {e}");
        e.to_string()
    })
}

/// Formatos que la UI puede exportar (la ruta viene del diálogo de guardar).
const EXPORT_EXTENSIONS: [&str; 3] = ["png", "svg", "pdf"];

// Tauri deserializa los argumentos en valores propios: no pueden ser referencias.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
fn write_export(path: String, contents: Vec<u8>) -> Result<(), String> {
    let p = PathBuf::from(&path);
    let ok = p
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXPORT_EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)));
    if !ok {
        return Err("extensión no permitida".into());
    }
    files::write_atomic(&p, &contents).map_err(|e| {
        log::error!("no se pudo exportar {path}: {e}");
        e.to_string()
    })
}

// Tauri deserializa los argumentos en valores propios: no pueden ser referencias.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
fn autosave_write(
    app: tauri::AppHandle,
    contents: String,
    source: Option<String>,
) -> Result<(), String> {
    files::autosave_write(&autosave_dir(&app)?, &contents, source)
}

// Tauri deserializa los argumentos en valores propios: no pueden ser referencias.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
fn autosave_read(app: tauri::AppHandle) -> Result<Option<files::Autosave>, String> {
    files::autosave_read(&autosave_dir(&app)?)
}

// Tauri deserializa los argumentos en valores propios: no pueden ser referencias.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
fn autosave_clear(app: tauri::AppHandle) -> Result<(), String> {
    files::autosave_clear(&autosave_dir(&app)?)
}

/// Información que la UI muestra en "Diagnóstico".
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: &'static str,
    os: &'static str,
    arch: &'static str,
    debug: bool,
}

#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        debug: cfg!(debug_assertions),
    }
}

/// Convierte la carga de un pánico en texto legible.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "pánico sin mensaje".to_owned())
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map_or_else(String::new, |l| format!(" en {}:{}", l.file(), l.line()));
        log::error!(target: "panic", "{}{location}", panic_message(info.payload()));
        previous(info);
    }));
}

/// Punto de entrada compartido por escritorio (y móvil en el futuro).
pub fn run() {
    install_panic_hook();

    let log_plugin = tauri_plugin_log::Builder::new()
        .clear_targets()
        .target(Target::new(TargetKind::LogDir {
            file_name: Some("netloom".into()),
        }))
        .target(Target::new(TargetKind::Stdout))
        .max_file_size(5_000_000)
        .rotation_strategy(RotationStrategy::KeepSome(5))
        .level(log::LevelFilter::Info)
        .build();

    let result = tauri::Builder::default()
        .plugin(log_plugin)
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            app_info,
            read_project,
            write_project,
            write_export,
            autosave_write,
            autosave_read,
            autosave_clear
        ])
        .run(tauri::generate_context!());

    if let Err(err) = result {
        log::error!("la aplicación no pudo iniciarse: {err}");
        eprintln!("Netloom no pudo iniciarse: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panic_message_handles_common_payloads() {
        let s: Box<dyn std::any::Any + Send> = Box::new("boom");
        assert_eq!(panic_message(s.as_ref()), "boom");
        let s: Box<dyn std::any::Any + Send> = Box::new(String::from("kaput"));
        assert_eq!(panic_message(s.as_ref()), "kaput");
        let s: Box<dyn std::any::Any + Send> = Box::new(42_u8);
        assert_eq!(panic_message(s.as_ref()), "pánico sin mensaje");
    }

    #[test]
    fn app_info_reports_version() {
        assert_eq!(app_info().version, env!("CARGO_PKG_VERSION"));
    }
}
