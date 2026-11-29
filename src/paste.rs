//! Entrega do texto no app em foco.
//!
//! Dois caminhos:
//! * `clipboard` (padrao): guarda o clipboard, escreve o texto, manda Cmd+V e
//!   devolve o clipboard anterior. E o que funciona em Electron, Telegram,
//!   navegador e terminal, inclusive com acento.
//! * `type`: emite um evento de teclado com a string Unicode inteira
//!   (`CGEventKeyboardSetUnicodeString`). Nao mexe no clipboard, mas alguns
//!   apps (VSCode/Terminal com "bracketed paste") ignoram teclas coladas assim.

use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, KeyCode};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

use crate::config::PasteMode;

const TECLA_V: u16 = KeyCode::ANSI_V;

/// `kCGEventSourceUserData` no `CGEventField`.
const CAMPO_USER_DATA: u32 = 42;

/// Marca nos eventos que NOS postamos (Cmd+V, digitacao). O event tap do
/// daemon ignora o que leva esta marca: sem isso, o proprio `Cmd+V` da colagem
/// seria visto como "outra tecla" e poderia cancelar uma captura em andamento.
pub const MARCA_DITAR: i64 = 0x0D17_A200;

fn marcar(evento: &CGEvent) {
    evento.set_integer_value_field(CAMPO_USER_DATA, MARCA_DITAR);
}

pub fn deliver(texto: &str, modo: PasteMode) -> Result<(), String> {
    if texto.is_empty() {
        return Ok(());
    }
    match modo {
        PasteMode::None => Ok(()),
        PasteMode::Type => digitar(texto),
        PasteMode::Clipboard => colar(texto),
    }
}

fn fonte() -> Result<CGEventSource, String> {
    CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|_| "nao foi possivel criar um CGEventSource".to_string())
}

fn digitar(texto: &str) -> Result<(), String> {
    let source = fonte()?;
    // 512 e o chunk seguro: o campo Unicode do evento tem limite e dividir em
    // pedacos grandes demais faz o app perder o fim do texto.
    for pedaco in texto.as_bytes().chunks(512) {
        // Cortar bytes pode quebrar um caractere UTF-8: recua ate a borda.
        let pedaco = match std::str::from_utf8(pedaco) {
            Ok(s) => s,
            Err(e) => std::str::from_utf8(&pedaco[..e.valid_up_to()]).unwrap_or(""),
        };
        if pedaco.is_empty() {
            continue;
        }
        let down = CGEvent::new_keyboard_event(source.clone(), 0, true)
            .map_err(|_| "falha ao criar evento de teclado".to_string())?;
        down.set_string(pedaco);
        marcar(&down);
        down.post(CGEventTapLocation::HID);
        let up = CGEvent::new_keyboard_event(source.clone(), 0, false)
            .map_err(|_| "falha ao criar evento de teclado".to_string())?;
        marcar(&up);
        up.post(CGEventTapLocation::HID);
        // Sem pausa, apps que fazem debounce de composicao perdem caracteres.
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    Ok(())
}

fn colar(texto: &str) -> Result<(), String> {
    checar_acessibilidade();
    let anterior = Clipboard::ler();
    Clipboard::escrever(texto)?;
    // O app em foco le o clipboard no Cmd+V. Devolver depois de 400 ms e o
    // intervalo que o Telegram/Safari levaram para consumir aqui.
    // Fonte `Private` num processo sem Acessibilidade faz o macOS descartar o
    // evento em silencio (`CGEventPost` retorna Ok). Por isso o binario precisa
    // de Acessibilidade, e a falha aparece como "nao colou", nao como erro.
    let fonte = fonte()?;
    let v_down = CGEvent::new_keyboard_event(fonte.clone(), TECLA_V, true)
        .map_err(|_| "falha ao criar evento de teclado".to_string())?;
    v_down.set_flags(CGEventFlags::CGEventFlagCommand);
    marcar(&v_down);
    v_down.post(CGEventTapLocation::HID);
    let v_up = CGEvent::new_keyboard_event(fonte, TECLA_V, false)
        .map_err(|_| "falha ao criar evento de teclado".to_string())?;
    v_up.set_flags(CGEventFlags::CGEventFlagCommand);
    marcar(&v_up);
    v_up.post(CGEventTapLocation::HID);
    std::thread::sleep(std::time::Duration::from_millis(400));
    if let Some(anterior) = anterior {
        let _ = Clipboard::escrever(&anterior);
    }
    Ok(())
}

// ------------------------------------------------------------------ clipboard
//
// `pbcopy`/`pbpaste` em vez de NSPasteboard: sem dependencia Objective-C nova
// no binario e o comportamento e identico para texto puro.

/// Avisa (uma vez por processo) quando o binario nao tem Acessibilidade.
/// Sem isso, o `Cmd+V` e aceito pela API e simplesmente nao chega em ninguem.
pub fn checar_acessibilidade() {
    static AVISOU: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if AVISOU.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    if !ax_trusted() {
        eprintln!(
            "ditar: sem permissao de Acessibilidade — o texto vai para o clipboard, mas o \
             Cmd+V nao chega no app. Ajustes do Sistema > Privacidade e Seguranca > \
             Acessibilidade e marque o binario do ditar."
        );
    }
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

/// Exposto para diagnostico (`examples/paste_probe.rs`).
pub fn confiavel() -> bool {
    ax_trusted()
}

fn ax_trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

pub struct Clipboard;

impl Clipboard {
    pub fn ler() -> Option<String> {
        let saida = std::process::Command::new("pbpaste").output().ok()?;
        if !saida.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&saida.stdout).to_string())
    }

    pub fn escrever(texto: &str) -> Result<(), String> {
        use std::io::Write;
        let mut filho = std::process::Command::new("pbcopy")
            .stdin(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("pbcopy: {e}"))?;
        if let Some(mut stdin) = filho.stdin.take() {
            stdin
                .write_all(texto.as_bytes())
                .map_err(|e| format!("pbcopy (escrita): {e}"))?;
        }
        filho.wait().map_err(|e| format!("pbcopy (espera): {e}"))?;
        Ok(())
    }
}
