//! Simula segurar e soltar a Option direita (keycode 61) pelo tempo dado.
//! `cargo run --release --example fake_hold -- 3.5`
//!
//! Serve para testar o daemon sem teclado: `say -o /tmp/x.aiff ... &` +
//! este exemplo + o `ditar -v` rodando.

use std::time::Duration;

use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGEventType};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

const CAMPO_KEYCODE: u32 = 9;
const OPTION_RIGHT: u16 = 0x3D;

fn main() {
    let segundos: f64 = std::env::args()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(3.0);
    let fonte = CGEventSource::new(CGEventSourceStateID::Private).unwrap();
    enviar(&fonte, OPTION_RIGHT, true);
    std::thread::sleep(Duration::from_secs_f64(segundos));
    enviar(&fonte, OPTION_RIGHT, false);
    println!("fake_hold: segurou {segundos}s");
}

fn enviar(fonte: &CGEventSource, tecla: u16, apertada: bool) {
    let evento = CGEvent::new_keyboard_event(fonte.clone(), tecla, apertada).unwrap();
    evento.set_type(CGEventType::FlagsChanged);
    evento.set_integer_value_field(CAMPO_KEYCODE, tecla as i64);
    evento.set_flags(if apertada {
        CGEventFlags::CGEventFlagAlternate
    } else {
        CGEventFlags::empty()
    });
    evento.post(CGEventTapLocation::HID);
}
