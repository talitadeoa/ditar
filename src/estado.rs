//! Estado compartilhado entre o daemon (threads) e a interface.
//!
//! Sem AppKit aqui de propósito: `hotkey`, `whisper` e o modo headless
//! (`--once`, `--file`) não devem depender da UI para compilar nem para rodar.

use std::sync::{Arc, Mutex, OnceLock};

use crate::config::Config;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Iniciando,
    Pronto,
    Gravando,
    Transcrevendo,
    Baixando(String),
    Erro(String),
    Parado,
    /// Esperando a próxima tecla (menu → "Escolher tecla…").
    Escolhendo(String),
}

impl Status {
    pub fn texto(&self) -> String {
        match self {
            Status::Iniciando => "Iniciando…".into(),
            Status::Pronto => "Pronto para ditar".into(),
            Status::Gravando => "Gravando — solte a tecla".into(),
            Status::Transcrevendo => "Transcrevendo…".into(),
            Status::Baixando(qual) => format!("Baixando {qual}…"),
            Status::Erro(e) => format!("Erro: {e}"),
            Status::Parado => "Parado".into(),
            Status::Escolhendo(qual) => {
                format!("Aperte a tecla para {qual} (Esc cancela)")
            }
        }
    }

    /// Símbolo SF e descrição curta para o ícone da barra.
    pub fn simbolo(&self) -> (&'static str, String) {
        match self {
            Status::Gravando => ("waveform", "gravando".into()),
            Status::Transcrevendo => ("waveform.badge.magnifyingglass", "transcrevendo".into()),
            Status::Baixando(_) => ("arrow.down.circle", "baixando modelo".into()),
            Status::Iniciando => ("hourglass", "iniciando".into()),
            Status::Parado => ("mic.slash", "parado".into()),
            Status::Erro(e) => ("exclamationmark.triangle.fill", format!("erro: {e}")),
            Status::Escolhendo(_) => ("keyboard", "escolhendo tecla".into()),
            Status::Pronto => ("mic", "pronto".into()),
        }
    }
}

pub struct Estado {
    pub status: Mutex<Status>,
    pub atalho: Mutex<String>,
    pub ultimo_texto: Mutex<String>,
    pub ultimo_erro: Mutex<String>,
    pub config: Mutex<Config>,
    /// O event tap está aberto?
    pub daemon_ativo: Mutex<bool>,
}

impl Estado {
    pub fn novo(cfg: Config) -> Arc<Self> {
        Arc::new(Self {
            status: Mutex::new(Status::Iniciando),
            atalho: Mutex::new(String::new()),
            ultimo_texto: Mutex::new(String::new()),
            ultimo_erro: Mutex::new(String::new()),
            config: Mutex::new(cfg),
            daemon_ativo: Mutex::new(false),
        })
    }

    pub fn definir(&self, novo: Status) {
        *self.status.lock().unwrap() = novo;
    }

    pub fn erro(&self, msg: impl Into<String>) {
        let msg = msg.into();
        *self.ultimo_erro.lock().unwrap() = msg.clone();
        self.definir(Status::Erro(msg));
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    pub fn atalho(&self) -> String {
        self.atalho.lock().unwrap().clone()
    }

    pub fn ultimo_texto(&self) -> String {
        self.ultimo_texto.lock().unwrap().clone()
    }

    pub fn config(&self) -> Config {
        self.config.lock().unwrap().clone()
    }

    pub fn trocar_config(&self, cfg: Config) {
        *self.config.lock().unwrap() = cfg;
    }

    pub fn ativo(&self) -> bool {
        *self.daemon_ativo.lock().unwrap()
    }
}

/// Instância global do estado: o daemon escreve, a UI lê. `None` quando o
/// binário roda como CLI pura (`--once`, `--file`), que não tem UI.
static GLOBAL: OnceLock<Arc<Estado>> = OnceLock::new();

pub fn instalar(cfg: Config) -> Arc<Estado> {
    let estado = Estado::novo(cfg);
    let _ = GLOBAL.set(estado.clone());
    estado
}

pub fn global() -> Option<Arc<Estado>> {
    GLOBAL.get().cloned()
}
