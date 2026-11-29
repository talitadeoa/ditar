//! Dois toques curtos numa tecla modificadora (para testar o modo toggle).
//! `cargo run --release --example fake_toggle -- 2.5` (2.5 s entre os toques)

use std::time::Duration;

use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGEventType};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

const CAMPO_KEYCODE: u32 = 9;

fn main() {
    let mut args = std::env::args().skip(1);
    let pausa: f64 = args.next().and_then(|v| v.parse().ok()).unwrap_or(2.5);
    let nome = args.next().unwrap_or_else(|| "option_right".into());
    let (keycode, bandeira) = match nome.as_str() {
        "option_right" => (0x3Du16, CGEventFlags::CGEventFlagAlternate),
        "fn" => (0x3F, CGEventFlags::CGEventFlagSecondaryFn),
        "cmd_right" => (0x36, CGEventFlags::CGEventFlagCommand),
        "ctrl_right" => (0x3E, CGEventFlags::CGEventFlagControl),
        outro => {
            eprintln!("tecla nao suportada: {outro}");
            return;
        }
    };
    let fonte = CGEventSource::new(CGEventSourceStateID::Private).unwrap();
    tocar(&fonte, keycode, bandeira);
    std::thread::sleep(Duration::from_secs_f64(pausa));
    tocar(&fonte, keycode, bandeira);
    println!("fake_toggle: {nome} tocada 2x com {pausa}s de pausa");
}

fn tocar(fonte: &CGEventSource, keycode: u16, bandeira: CGEventFlags) {
    for apertada in [true, false] {
        let evento = CGEvent::new_keyboard_event(fonte.clone(), keycode, apertada).unwrap();
        evento.set_type(CGEventType::FlagsChanged);
        evento.set_flags(if apertada {
            bandeira
        } else {
            CGEventFlags::empty()
        });
        evento.set_integer_value_field(CAMPO_KEYCODE, keycode as i64);
        evento.post(CGEventTapLocation::HID);
        std::thread::sleep(Duration::from_millis(120));
    }
}
