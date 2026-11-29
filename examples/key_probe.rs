//! Mostra qual tecla realmente chega no event tap, com keycode e nome.
//!
//! `cargo run --release --example key_probe`
//!
//! Use isto para descobrir o nome de uma tecla que existe no SEU teclado
//! (o MacBook Air interno nao tem F13 — quem tem teclado externo sim).

use std::time::Duration;

use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop};
use core_graphics::event::{
    CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    CallbackResult,
};

const CAMPO_KEYCODE: u32 = 9;
const CAMPO_USER_DATA: u32 = 42;

fn main() {
    println!("aperte as teclas (Ctrl+C para sair)");
    let tap = CGEventTap::new(
        CGEventTapLocation::HID,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::ListenOnly,
        vec![
            CGEventType::FlagsChanged,
            CGEventType::KeyDown,
            CGEventType::KeyUp,
        ],
        |_proxy, tipo, evento| {
            if evento.get_integer_value_field(CAMPO_USER_DATA) == ditar::paste::MARCA_DITAR {
                return CallbackResult::Keep;
            }
            let kc = evento.get_integer_value_field(CAMPO_KEYCODE) as u16;
            let nome = ditar::config::Config::default().key_para(kc);
            println!(
                "tipo={} keycode={kc} (0x{kc:02X}) nome={} flags={:?}",
                tipo as u32,
                nome.unwrap_or("nao mapeada"),
                evento.get_flags()
            );
            CallbackResult::Keep
        },
    )
    .expect("CGEventTapCreate falhou: falta Acessibilidade");

    let origem = tap.mach_port().create_runloop_source(0).unwrap();
    let runloop = CFRunLoop::get_current();
    runloop.add_source(&origem, unsafe { kCFRunLoopCommonModes });
    tap.enable();
    let _ = Duration::from_secs(1);
    CFRunLoop::run_current();
}
