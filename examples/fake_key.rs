//! Aperta/solta uma tecla sintetica pelo nome do config.
//! `cargo run --release --example fake_key -- f13 0.2` (toggle: 2 toques)
//! `cargo run --release --example fake_key -- option_right 3` (hold: segura 3 s)

use std::time::Duration;

use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGEventType};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

const CAMPO_KEYCODE: u32 = 9;

fn main() {
    let mut args = std::env::args().skip(1);
    let nome = args.next().unwrap_or_else(|| "f13".into());
    let valor: f64 = args.next().and_then(|v| v.parse().ok()).unwrap_or(0.2);
    // "toggle" = dois toques curtos (para modificador em modo toggle).
    let dois_toques = args.next().as_deref() == Some("toggle");
    // Numero (ex.: "14") = keycode cru, para simular "outra tecla".
    if let Ok(cru) = nome.parse::<u16>() {
        let fonte = CGEventSource::new(CGEventSourceStateID::Private).unwrap();
        enviar(&fonte, cru, None, true);
        std::thread::sleep(Duration::from_millis(80));
        enviar(&fonte, cru, None, false);
        println!("fake_key: keycode {cru} apertado e solto");
        return;
    }
    let (keycode, bandeira, modificador) = match nome.as_str() {
        "option_right" => (0x3Du16, Some(CGEventFlags::CGEventFlagAlternate), true),
        "option_left" => (0x3A, Some(CGEventFlags::CGEventFlagAlternate), true),
        "cmd_right" => (0x36, Some(CGEventFlags::CGEventFlagCommand), true),
        "ctrl_right" => (0x3E, Some(CGEventFlags::CGEventFlagControl), true),
        "fn" => (0x3F, Some(CGEventFlags::CGEventFlagSecondaryFn), true),
        "f5" => (0x60, None, false),
        "f6" => (0x61, None, false),
        "f8" => (0x64, None, false),
        "f13" => (0x69, None, false),
        "f14" => (0x6B, None, false),
        outro => {
            eprintln!("tecla desconhecida: {outro}");
            return;
        }
    };
    let fonte = CGEventSource::new(CGEventSourceStateID::Private).unwrap();

    if modificador && dois_toques {
        // toggle com modificador: dois toques curtos, `valor` de pausa no meio.
        tocar(&fonte, keycode, bandeira);
        std::thread::sleep(Duration::from_secs_f64(valor));
        tocar(&fonte, keycode, bandeira);
        println!("fake_key: {nome} tocada 2x com {valor}s entre elas");
    } else if modificador {
        // hold: aperta, espera `valor` segundos, solta.
        enviar(&fonte, keycode, bandeira, true);
        std::thread::sleep(Duration::from_secs_f64(valor));
        enviar(&fonte, keycode, bandeira, false);
        println!("fake_key: {nome} segurada {valor}s");
    } else {
        // toggle: aperta e solta duas vezes, com `valor` de pausa no meio.
        enviar(&fonte, keycode, bandeira, true);
        std::thread::sleep(Duration::from_millis(120));
        enviar(&fonte, keycode, bandeira, false);
        std::thread::sleep(Duration::from_secs_f64(valor));
        enviar(&fonte, keycode, bandeira, true);
        std::thread::sleep(Duration::from_millis(120));
        enviar(&fonte, keycode, bandeira, false);
        println!("fake_key: {nome} apertada 2x com {valor}s entre elas");
    }
}

/// Um toque completo (aperta e solta), para o modo toggle.
fn tocar(fonte: &CGEventSource, keycode: u16, bandeira: Option<CGEventFlags>) {
    enviar(fonte, keycode, bandeira, true);
    std::thread::sleep(Duration::from_millis(120));
    enviar(fonte, keycode, bandeira, false);
    std::thread::sleep(Duration::from_millis(120));
}

fn enviar(fonte: &CGEventSource, keycode: u16, bandeira: Option<CGEventFlags>, apertada: bool) {
    let evento = match bandeira {
        Some(b) => {
            let e = CGEvent::new_keyboard_event(fonte.clone(), keycode, apertada).unwrap();
            e.set_type(CGEventType::FlagsChanged);
            e.set_flags(if apertada { b } else { CGEventFlags::empty() });
            e
        }
        None => CGEvent::new_keyboard_event(fonte.clone(), keycode, apertada).unwrap(),
    };
    evento.set_integer_value_field(CAMPO_KEYCODE, keycode as i64);
    evento.post(CGEventTapLocation::HID);
}
