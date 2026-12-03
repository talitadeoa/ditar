//! Publicação de estado do daemon para a interface.
//!
//! Antes isto era um pipe de texto (`@ditar ...` no stdout) lido por um app
//! Swift separado. A UI agora vive no mesmo processo, então o canal é o
//! `Estado` compartilhado — sem pipe, sem parser, sem processo filho.

use crate::estado::{global, Status};

/// Estado do atalho: ocioso, gravando ou transcrevendo.
pub fn estado(novo: Status) {
    if let Some(e) = global() {
        e.definir(novo);
    }
}

pub fn gravando() {
    estado(Status::Gravando);
}

pub fn pensando() {
    estado(Status::Transcrevendo);
}

pub fn ocioso() {
    estado(Status::Pronto);
}

/// Texto reconhecido (ou vazio, quando nada foi entendido).
pub fn texto(t: &str) {
    if let Some(e) = global() {
        *e.ultimo_texto.lock().unwrap() = t.trim().to_string();
    }
}

/// Aviso/erro visível no menu.
pub fn erro(msg: &str) {
    if let Some(e) = global() {
        e.erro(msg);
    }
}

/// Descrição do atalho montado, para o menu mostrar o que está ativo.
pub fn atalho(descricao: &str) {
    if let Some(e) = global() {
        *e.atalho.lock().unwrap() = descricao.to_string();
    }
}

/// "Aperte a tecla…": `None` volta ao estado normal.
pub fn captura(qual: Option<&str>) {
    match qual {
        Some(qual) => estado(Status::Escolhendo(qual.to_string())),
        None => ocioso(),
    }
}
