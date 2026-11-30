//! Autoteste do atalho: posta a tecla configurada como se fosse o usuário.
//!
//! O daemon escuta o teclado por um `CGEventTap`. Para testar o caminho
//! inteiro (tap → microfone → Whisper → colagem) sem depender de dedo humano,
//! este módulo posta os mesmos eventos que o macOS entregaria. Quem posta é o
//! próprio Ditar, então não há permissão nova envolvida — e o evento **não**
//! leva `MARCA_DITAR`, senão o tap o descartaria como se fosse a colagem.
//!
//! Uso: `ditar --testar [segundos]` com o app já aberto.

use core_graphics::event::{CGEvent, CGEventFlags};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use foreign_types::ForeignType;

use crate::config::{Config, Mode};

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
    let (keycode, bandeira) = tabela(nome)?;

    let apertar = |ligado: bool| -> Result<(), String> {
        let evento = CGEvent::new_keyboard_event(
            CGEventSource::new(CGEventSourceStateID::HIDSystemState)
                .map_err(|_| "não foi possível criar o CGEventSource".to_string())?,
            keycode,
            ligado,
        )
        .map_err(|_| "falha ao criar evento de teclado".to_string())?;
        let bruto = evento.as_ptr() as *mut std::ffi::c_void;
        unsafe {
            if let Some(bandeira) = bandeira {
                // Modificador chega no tap como `FlagsChanged`, com a bandeira
                // ligada (apertar) ou desligada (soltar).
                CGEventSetType(bruto, FLAGS_CHANGED);
                CGEventSetIntegerValueField(bruto, CAMPO_KEYCODE, keycode as i64);
                CGEventSetFlags(bruto, if ligado { bandeira } else { 0 });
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

fn tabela(nome: &str) -> Result<(u16, Option<u64>), String> {
    let tecla = match nome {
        "option_right" => (0x3D, Some(CGEventFlags::CGEventFlagAlternate.bits())),
        "option_left" => (0x3A, Some(CGEventFlags::CGEventFlagAlternate.bits())),
        "cmd_right" => (0x36, Some(CGEventFlags::CGEventFlagCommand.bits())),
        "ctrl_right" => (0x3E, Some(CGEventFlags::CGEventFlagControl.bits())),
        "fn" => (0x3F, Some(CGEventFlags::CGEventFlagSecondaryFn.bits())),
        "f5" => (0x60, None),
        "f6" => (0x61, None),
        "f8" => (0x64, None),
        "f13" => (0x69, None),
        "f14" => (0x6B, None),
        outro => return Err(format!("tecla sem autoteste: {outro}")),
    };
    Ok(tecla)
}
