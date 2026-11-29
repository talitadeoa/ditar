//! Sonda: confirma que o tap ve eventos de tecla (permissao de Acessibilidade)
//! e que "Option direita" chega com o keycode 61.
//!
//! `cargo run --release --example tap_probe`

use std::time::{Duration, Instant};

use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop};
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventType, CallbackResult, KeyCode,
};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

const CAMPO_KEYCODE: u32 = 9;
const OPTION_RIGHT: u16 = 0x3D;

fn main() {
    let visto = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let visto_cb = visto.clone();
    let tap = CGEventTap::new(
        CGEventTapLocation::HID,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::Default,
        vec![CGEventType::FlagsChanged, CGEventType::KeyDown],
        move |_proxy, tipo, evento| {
            let kc = evento.get_integer_value_field(CAMPO_KEYCODE) as u16;
            println!(
                "tap: tipo={} keycode={kc} flags={:?}",
                tipo as u32,
                evento.get_flags()
            );
            if modulo_alt(kc) {
                visto_cb.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            CallbackResult::Keep
        },
    )
    .expect("CGEventTapCreate falhou: falta Acessibilidade/Monitoramento de Entrada");

    let origem = tap.mach_port().create_runloop_source(0).unwrap();
    let runloop = CFRunLoop::get_current();
    runloop.add_source(&origem, unsafe { kCFRunLoopCommonModes });
    tap.enable();

    // Evento sintetico: Option direita pressionada e solta.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(300));
        let fonte = CGEventSource::new(CGEventSourceStateID::Private).unwrap();
        for apertada in [true, false] {
            let evento =
                CGEvent::new_keyboard_event(fonte.clone(), OPTION_RIGHT, apertada).unwrap();
            evento.set_type(CGEventType::FlagsChanged);
            evento.set_integer_value_field(CAMPO_KEYCODE, OPTION_RIGHT as i64);
            evento.set_flags(if apertada {
                CGEventFlags::CGEventFlagAlternate
            } else {
                CGEventFlags::empty()
            });
            evento.post(CGEventTapLocation::HID);
            std::thread::sleep(Duration::from_millis(120));
        }
        // Tecla comum, para provar que o tap recebe KeyDown tambem.
        let tecla = CGEvent::new_keyboard_event(fonte, KeyCode::ANSI_A, true).unwrap();
        tecla.set_integer_value_field(CAMPO_KEYCODE, KeyCode::ANSI_A as i64);
        tecla.post(CGEventTapLocation::HID);
    });

    let limite = Instant::now() + Duration::from_secs(2);
    while Instant::now() < limite {
        CFRunLoop::run_in_mode(
            unsafe { core_foundation::runloop::kCFRunLoopDefaultMode },
            Duration::from_millis(100),
            false,
        );
    }
    println!(
        "resultado: {}",
        if visto.load(std::sync::atomic::Ordering::SeqCst) {
            "OK — o tap recebeu a Option direita"
        } else {
            "NAO recebeu: conceda Acessibilidade + Monitoramento de Entrada ao binario"
        }
    );
}

fn modulo_alt(kc: u16) -> bool {
    kc == 0x3D || kc == 0x3E
}
