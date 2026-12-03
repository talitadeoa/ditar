//! Autoteste do atalho: posta a tecla configurada como se fosse o usuário.
//!
//! O tap escuta o teclado por um `CGEventTap`. Para testar o caminho
//! inteiro (tap → microfone → Whisper → colagem) sem depender de dedo humano,
//! este módulo posta os mesmos eventos que o macOS entregaria. Quem posta é o
//! próprio Ditar, então não há permissão nova envolvida — e o evento **não**
//! leva `MARCA_DITAR`, senão o tap o descartaria como se fosse a colagem.
//!
//! Qualquer tecla da tabela (`teclas::CONHECIDAS`) serve, inclusive uma
//! capturada com `keycode:0xNN`: a tecla comum é só `KeyDown`/`KeyUp`.
//!
//! Uso: `ditar --testar [segundos]` com o app já aberto.

use core_graphics::event::CGEvent;
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use foreign_types::ForeignType;

use crate::config::{Config, Mode};
use crate::teclas::Tecla;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSetType(evento: *mut std::ffi::c_void, tipo: u32);
    fn CGEventSetIntegerValueField(evento: *mut std::ffi::c_void, campo: u32, valor: i64);
    fn CGEventSetFlags(evento: *mut std::ffi::c_void, flags: u64);
    fn CGEventPost(tap: u32, evento: *mut std::ffi::c_void);
}

/// `kCGEventFlagsChanged` e `kCGHIDEventTap`.
const FLAGS_CHANGED: u32 = 12;
const HID_TAP: u32 = 0;
/// `kCGEventKeyCode`.
const CAMPO_KEYCODE: u32 = 9;

/// Tecla que o autoteste aperta: a principal do config.
pub fn simular_atalho(cfg: &Config, segundos: f64) -> Result<(), String> {
    let nome = if cfg.key.trim().is_empty() {
        "option_right"
    } else {
        cfg.key.as_str()
    };
    let (tecla, bandeira) = tabela(nome)?;

    let apertar = |ligado: bool| -> Result<(), String> {
        let evento = CGEvent::new_keyboard_event(
            CGEventSource::new(CGEventSourceStateID::HIDSystemState)
                .map_err(|_| "não foi possível criar o CGEventSource".to_string())?,
            tecla.keycode(),
            ligado,
        )
        .map_err(|_| "falha ao criar evento de teclado".to_string())?;
        let bruto = evento.as_ptr() as *mut std::ffi::c_void;
        unsafe {
            if let Tecla::Modificador { .. } = tecla {
                // Modificador chega no tap como `FlagsChanged`, com a bandeira
                // ligada (apertar) ou desligada (soltar).
                let bits = bandeira.unwrap_or(0);
                CGEventSetType(bruto, FLAGS_CHANGED);
                CGEventSetIntegerValueField(bruto, CAMPO_KEYCODE, tecla.keycode() as i64);
                CGEventSetFlags(bruto, if ligado { bits } else { 0 });
            }
            CGEventPost(HID_TAP, bruto);
        }
        Ok(())
    };

    match cfg.mode {
        Mode::Hold => {
            apertar(true)?;
            std::thread::sleep(std::time::Duration::from_secs_f64(segundos));
            apertar(false)?;
        }
        Mode::Toggle => {
            apertar(true)?;
            std::thread::sleep(std::time::Duration::from_millis(150));
            apertar(false)?;
            std::thread::sleep(std::time::Duration::from_secs_f64(segundos));
            apertar(true)?;
            std::thread::sleep(std::time::Duration::from_millis(150));
            apertar(false)?;
        }
    }
    Ok(())
}

fn tabela(nome: &str) -> Result<(Tecla, Option<u64>), String> {
    let tecla = crate::teclas::resolver(nome)
        .map_err(|e| format!("tecla sem autoteste: {e}"))?;
    let bandeira = match tecla {
        Tecla::Modificador { bandeira: b, .. } => Some(b.bits()),
        // Caps Lock só sai como `FlagsChanged`; as outras teclas comuns são
        // `KeyDown`/`KeyUp` como qualquer letra.
        Tecla::Comum { .. } => None,
    };
    Ok((tecla, bandeira))
}
