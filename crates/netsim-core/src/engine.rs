//! Fachada pública del motor.
//!
//! Además de delegar en el núcleo, implementa el retroceso en la línea de tiempo: al
//! entrar en modo simulación se guarda un punto de control y se graban los comandos del
//! usuario con el paso en el que ocurrieron. Retroceder es restaurar el punto de control y
//! re-simular hasta el paso pedido; como el motor es determinista, el resultado es exacto.

use netsim_schema::{ProjectFile, SchemaError, ValidationIssue, parse_project, validate};
use serde::Serialize;
use thiserror::Error;

use crate::api::{Command, Completion, DeviceTables, Hop, Out};
use crate::core::{Core, tr};
use crate::device::Role;
use crate::{SimRng, SimTime};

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

#[derive(Clone, Debug)]
struct Recorded {
    processed: u64,
    now: SimTime,
    cmd: Command,
}

#[derive(Debug)]
pub struct Engine {
    core: Core,
    checkpoint: Option<Core>,
    history: Vec<Recorded>,
    /// Siguiente entrada de `history` por aplicar al avanzar tras retroceder.
    replay_idx: usize,
}

impl Engine {
    pub fn new(seed: &str) -> Self {
        Self {
            core: Core::new(seed),
            checkpoint: None,
            history: Vec::new(),
            replay_idx: 0,
        }
    }

    /// Carga un documento desde JSON. Si falla, el motor conserva el estado anterior.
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
        Ok(self.load_project(&project))
    }

    pub fn load_project(&mut self, project: &ProjectFile) -> LoadSummary {
        let lang = self.core.lang;
        self.core = Core::from_project(project);
        self.core.lang = lang;
        self.checkpoint = None;
        self.history.clear();
        self.replay_idx = 0;
        LoadSummary {
            schema_version: project.schema_version,
            devices: project.devices.len(),
            links: project.links.len(),
        }
    }

    pub fn now(&self) -> SimTime {
        self.core.now()
    }

    /// Eventos procesados desde la última carga (posición en la línea de tiempo).
    pub fn processed(&self) -> u64 {
        self.core.processed
    }

    pub fn next_event_time(&self) -> Option<SimTime> {
        self.core.sched.peek_time()
    }

    /// Tramas en vuelo por algún cable.
    pub fn inflight(&self) -> Vec<Hop> {
        self.core.inflight.values().cloned().collect()
    }

    pub fn has_inflight(&self) -> bool {
        !self.core.inflight.is_empty()
    }

    pub fn is_recording(&self) -> bool {
        self.checkpoint.is_some()
    }

    /// Primer paso al que se puede retroceder.
    pub fn recording_start(&self) -> Option<u64> {
        self.checkpoint.as_ref().map(|c| c.processed)
    }

    /// Aplica un comando de la UI.
    pub fn apply(&mut self, cmd: Command) {
        let recording = self.checkpoint.is_some();
        if recording {
            self.apply_due_history();
            // Un comando nuevo "en el pasado" crea una rama: el futuro grabado se descarta.
            self.history.truncate(self.replay_idx);
        }
        let (processed, now) = (self.core.processed, self.core.now());
        Self::apply_to(&mut self.core, &cmd);
        if recording {
            self.history.push(Recorded {
                processed,
                now,
                cmd,
            });
            self.replay_idx = self.history.len();
        }
    }

    fn apply_to(core: &mut Core, cmd: &Command) {
        match cmd {
            Command::SetLocale { locale } => core.lang = *locale,
            Command::UpsertDevice { device } => core.upsert_device(device),
            Command::RemoveDevice { id } => core.remove_device(id),
            Command::UpsertLink { link } => core.upsert_link(link),
            Command::RemoveLink { id } => core.remove_link(id),
            Command::TerminalOpen { device } => {
                let lang = core.lang;
                if let Some(d) = core.devices.get(device) {
                    let banner = match d.role {
                        Role::Host | Role::Ap | Role::Inert => format!(
                            "{} — {}\n",
                            d.hostname(),
                            tr(
                                lang,
                                "símbolo del sistema. Escribe help para ver los comandos.",
                                "command prompt. Type help for the commands."
                            )
                        ),
                        Role::Switch { .. } | Role::Router => format!(
                            "{} — {}\n",
                            d.hostname(),
                            tr(
                                lang,
                                "consola del dispositivo. Escribe ? para ver la ayuda.",
                                "device console. Type ? for help."
                            )
                        ),
                    };
                    core.out(device, banner);
                }
                core.emit_prompt(device);
            }
            Command::TerminalInput { device, line } => {
                let role = core.devices.get(device).map(|d| d.role);
                match role {
                    Some(Role::Host) => core.pc_input(device, line),
                    Some(Role::Router | Role::Switch { .. }) => core.cli_input(device, line),
                    Some(Role::Ap | Role::Inert) => {
                        let lang = core.lang;
                        core.out(
                            device,
                            format!(
                                "{}\n",
                                tr(
                                    lang,
                                    "Este dispositivo aún no tiene consola.",
                                    "This device has no console yet."
                                )
                            ),
                        );
                        core.emit_prompt(device);
                    }
                    None => {}
                }
            }
            Command::TerminalInterrupt { device } => {
                let busy = core.devices.get(device).is_some_and(|d| d.ping.is_some());
                if busy {
                    core.finish_ping(device, true);
                } else {
                    // Cancela resoluciones de consola y esperas de DHCP; el navegador sigue.
                    if let Some(d) = core.devices.get_mut(device) {
                        d.resolves.retain(|_, r| {
                            matches!(r.then, crate::device::AfterResolve::Browse { .. })
                        });
                        for c in d.dhcp_clients.values_mut() {
                            c.notify = false;
                        }
                    }
                    core.out(device, "^C\n");
                    core.emit_prompt(device);
                }
            }
            Command::Browse { device, url } => core.browse(device, url),
        }
    }

    /// Aplica los comandos grabados que tocan antes del siguiente evento.
    fn apply_due_history(&mut self) {
        while let Some(r) = self.history.get(self.replay_idx) {
            if r.processed != self.core.processed {
                break;
            }
            self.core.sched.advance_to(r.now);
            let cmd = r.cmd.clone();
            Self::apply_to(&mut self.core, &cmd);
            self.replay_idx += 1;
        }
    }

    /// Procesa un evento. Devuelve false si no queda ninguno.
    pub fn step(&mut self) -> bool {
        self.apply_due_history();
        self.core.step()
    }

    /// Avanza el reloj `delta` procesando los eventos que caigan dentro.
    pub fn advance(&mut self, delta: SimTime) -> usize {
        let until = self.core.now() + delta;
        let mut n = 0;
        loop {
            self.apply_due_history();
            if self.core.sched.peek_time().is_none_or(|t| t > until) {
                break;
            }
            self.core.step();
            n += 1;
        }
        self.core.sched.advance_to(until);
        n
    }

    /// Entra en modo grabación (simulación): guarda el punto de control.
    pub fn begin_recording(&mut self) {
        let mut cp = self.core.clone();
        cp.outbox.clear();
        self.checkpoint = Some(cp);
        self.history.clear();
        self.replay_idx = 0;
    }

    pub fn end_recording(&mut self) {
        self.checkpoint = None;
        self.history.clear();
        self.replay_idx = 0;
    }

    /// Lleva la simulación al estado inmediatamente posterior al paso `target`.
    /// Devuelve el paso alcanzado y emite un [`Out::Sync`].
    pub fn seek(&mut self, target: u64) -> u64 {
        if let Some(cp) = &self.checkpoint {
            let target = target.max(cp.processed);
            if target < self.core.processed {
                let mut c = cp.clone();
                c.mute = true;
                c.outbox.clear();
                let pending = std::mem::take(&mut self.core.outbox);
                self.core = c;
                self.replay_idx = 0;
                while self.core.processed < target && self.step() {}
                self.core.mute = false;
                self.core.outbox = pending;
            } else {
                while self.core.processed < target && self.step() {}
            }
        }
        let sync = Out::Sync {
            now_ns: self.core.now().as_nanos(),
            processed: self.core.processed,
            inflight: self.inflight(),
            links: self.core.link_infos(),
            wireless: self.core.wifi_infos(),
        };
        self.core.outbox.push(sync);
        self.core.processed
    }

    /// Eventos pendientes para la UI.
    pub fn drain(&mut self) -> Vec<Out> {
        std::mem::take(&mut self.core.outbox)
    }

    pub fn complete(&self, device: &str, line: &str) -> Completion {
        match self.core.devices.get(device).map(|d| d.role) {
            Some(Role::Host) => Core::pc_complete(line),
            Some(Role::Router | Role::Switch { .. }) => self.core.cli_complete(device, line),
            _ => Completion {
                line: line.to_owned(),
                options: Vec::new(),
            },
        }
    }

    pub fn tables(&self, device: &str) -> Option<DeviceTables> {
        self.core.tables(device)
    }

    /// Comprueba los objetivos de una actividad sin alterar la simulación.
    /// Descripción actual de un dispositivo (con la configuración hecha por consola).
    #[cfg(test)]
    pub(crate) fn device(&self, id: &str) -> Option<netsim_schema::Device> {
        self.core.devices.get(id).map(|d| d.schema.clone())
    }

    pub fn check_lab(&self, lab: &netsim_schema::LabDefinition) -> crate::lab::LabReport {
        self.core.check_lab(lab)
    }

    /// Estado actual de todos los enlaces.
    pub fn link_infos(&self) -> Vec<crate::api::LinkInfo> {
        self.core.link_infos()
    }

    /// Acceso al generador para los modelos de dispositivo.
    pub fn rng_mut(&mut self) -> &mut SimRng {
        &mut self.core.rng
    }
}
