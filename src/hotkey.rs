//! Atalho global via `CGEventTap` (flagsChanged, sem tecla extra no caminho).
//!
//! Modo `hold`: apertar a tecla comeca a gravar, soltar transcreve.
//! Modo `toggle`: cada apertar troca o estado.
//!
//! Regra que evita o pior efeito colateral (so no modo `hold`): se outra tecla
//! for pressionada durante a captura, a sessao e **cancelada**. Assim a Option
//! direita continua servindo como modificador (Option+letra para acento ou
//! atalho) e nunca cola um ditado pela metade.
//!
//! O callback roda no runloop principal: ele so mexe em estado e joga o
//! trabalho pesado (fechar microfone, transcrever, colar) para uma thread.
//! Bloquear o runloop aqui faz o macOS desativar o tap por timeout.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use core_foundation::base::TCFType;
use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop};
use core_graphics::event::{
    CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventType, CallbackResult,
};

use crate::audio;
use crate::config::{Config, Mode};
use crate::paste;
use crate::whisper;

/// `kCGEventKeyCode` no `CGEventField`.
const CAMPO_KEYCODE: u32 = 9;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn CGEventTapEnable(tap: *mut std::ffi::c_void, enable: bool);
}

// `IsSecureEventInputEnabled` mora no Carbon (antigo, mas e o unico que expoe
// a flag de "entrada segura" — campos de senha, Terminal com Secure Keyboard).
#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> bool;
}

/// Um push-to-talk em andamento. `None` = microfone fechado.
type Sessao = Arc<Mutex<Option<audio::Recorder>>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tecla {
    /// Modificador: chega em `FlagsChanged`.
    Modificador { keycode: u16, bandeira: CGEventFlags },
    /// Tecla comum: chega em `KeyDown`/`KeyUp`.
    Comum(u16),
}

fn resolver(nome: &str) -> Result<Tecla, String> {
    let tecla = match nome {
        "option_right" => Tecla::Modificador {
            keycode: 0x3D,
            bandeira: CGEventFlags::CGEventFlagAlternate,
        },
        "option_left" => Tecla::Modificador {
            keycode: 0x3A,
            bandeira: CGEventFlags::CGEventFlagAlternate,
        },
        "cmd_right" => Tecla::Modificador {
            keycode: 0x36,
            bandeira: CGEventFlags::CGEventFlagCommand,
        },
        "ctrl_right" => Tecla::Modificador {
            keycode: 0x3E,
            bandeira: CGEventFlags::CGEventFlagControl,
        },
        "fn" => Tecla::Modificador {
            keycode: 0x3F,
            bandeira: CGEventFlags::CGEventFlagSecondaryFn,
        },
        "f5" => Tecla::Comum(0x60),
        "f6" => Tecla::Comum(0x61),
        "f13" => Tecla::Comum(0x69),
        "f14" => Tecla::Comum(0x6B),
        outro => {
            return Err(format!(
                "tecla desconhecida no config: {outro} \
                 (use option_right, option_left, cmd_right, ctrl_right, fn, f5, f6, f13 ou f14)"
            ))
        }
    };
    Ok(tecla)
}

struct Estado {
    sessao: Sessao,
    gravando: Arc<AtomicBool>,
    /// Outra tecla foi pressionada durante a captura: descartar no final.
    cancelada: Arc<AtomicBool>,
}

impl Estado {
    fn novo() -> Self {
        Self {
            sessao: Arc::new(Mutex::new(None)),
            gravando: Arc::new(AtomicBool::new(false)),
            cancelada: Arc::new(AtomicBool::new(false)),
        }
    }

    fn clonar(&self) -> Self {
        Self {
            sessao: self.sessao.clone(),
            gravando: self.gravando.clone(),
            cancelada: self.cancelada.clone(),
        }
    }

    fn iniciar(&self, cfg: &Config) -> Result<(), String> {
        match audio::Recorder::start() {
            Ok(rec) => {
                if cfg.verbose {
                    println!("ditar: gravando ({} Hz)", rec.sample_rate());
                }
                *self.sessao.lock().unwrap() = Some(rec);
                self.cancelada.store(false, Ordering::SeqCst);
                self.gravando.store(true, Ordering::SeqCst);
                if cfg.sound {
                    crate::som::tocar("Tink");
                }
                Ok(())
            }
            Err(e) => {
                self.gravando.store(false, Ordering::SeqCst);
                Err(e.0)
            }
        }
    }
}

pub fn run(cfg: Config, motor: whisper::Shared) -> Result<(), String> {
    let tecla = resolver(&cfg.key)?;
    let estado = Estado::novo();
    let cfg = Arc::new(cfg);
    let porta = Arc::new(AtomicUsize::new(0));

    let estado_cb = estado.clonar();
    let cfg_cb = cfg.clone();
    let motor_cb = motor.clone();
    let porta_cb = porta.clone();

    let tap = CGEventTap::new(
        CGEventTapLocation::HID,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::Default,
        vec![
            CGEventType::FlagsChanged,
            CGEventType::KeyDown,
            CGEventType::KeyUp,
        ],
        move |_proxy, tipo, evento| {
            if matches!(
                tipo,
                CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput
            ) {
                // O sistema desliga o tap quando o callback demora. Sem religar,
                // o atalho morre em silencio e o usuario acha que quebrou.
                let p = porta_cb.load(Ordering::SeqCst);
                if p != 0 {
                    eprintln!("ditar: tap desativado pelo sistema; religando");
                    unsafe { CGEventTapEnable(p as *mut std::ffi::c_void, true) };
                }
                return CallbackResult::Keep;
            }
            let kc = evento.get_integer_value_field(CAMPO_KEYCODE) as u16;
            let apertada = match (tecla, tipo) {
                (Tecla::Modificador { keycode, bandeira }, CGEventType::FlagsChanged) => {
                    if kc == keycode {
                        Some(evento.get_flags().contains(bandeira))
                    } else {
                        None
                    }
                }
                (Tecla::Comum(keycode), CGEventType::KeyDown) => (kc == keycode).then_some(true),
                (Tecla::Comum(keycode), CGEventType::KeyUp) => (kc == keycode).then_some(false),
                _ => {
                    // Outra tecla com a captura aberta: e o modificador sendo
                    // usado como modificador (Option+letra). Cancela.
                    if cfg_cb.mode == Mode::Hold
                        && tipo as u32 == CGEventType::KeyDown as u32
                        && estado_cb.gravando.load(Ordering::SeqCst)
                    {
                        if cfg_cb.verbose {
                            eprintln!("ditar: cancelando (keycode {kc} durante a captura)");
                        }
                        estado_cb.cancelada.store(true, Ordering::SeqCst);
                    }
                    None
                }
            };
            let Some(apertada) = apertada else {
                return CallbackResult::Keep;
            };

            let estava = estado_cb.gravando.load(Ordering::SeqCst);
            if apertada == estava {
                // `hold`: soltar sem captura, ou apertar quando ja esta
                // gravando (auto-repeat). `toggle`: soltar nao faz nada.
                return CallbackResult::Keep;
            }
            // Campo de senha / Terminal com entrada segura: nada e entregue,
            // entao nem adianta gravar.
            if !estava && unsafe { IsSecureEventInputEnabled() } {
                return CallbackResult::Keep;
            }
            if !estava {
                if let Err(e) = estado_cb.iniciar(&cfg_cb) {
                    eprintln!("ditar: {e}");
                }
            } else {
                encerrar(
                    cfg_cb.clone(),
                    estado_cb.gravando.clone(),
                    estado_cb.cancelada.clone(),
                    estado_cb.sessao.clone(),
                    motor_cb.clone(),
                );
            }
            CallbackResult::Keep
        },
    )
    .map_err(|_| {
        "nao foi possivel criar o event tap: autorize 'Acessibilidade' e \
         'Monitoramento de Entrada' em Ajustes do Sistema > Privacidade e Seguranca \
         para o binario do ditar"
            .to_string()
    })?;

    porta.store(
        tap.mach_port().as_concrete_TypeRef() as usize,
        Ordering::SeqCst,
    );
    let origem = tap
        .mach_port()
        .create_runloop_source(0)
        .map_err(|_| "falha ao criar o runloop source do tap".to_string())?;
    let runloop = CFRunLoop::get_current();
    runloop.add_source(&origem, unsafe { kCFRunLoopCommonModes });
    tap.enable();

    println!(
        "ditar ouvindo: {} em modo {}",
        cfg.key,
        match cfg.mode {
            Mode::Hold => "hold (segure para falar)",
            Mode::Toggle => "toggle (aperte para comecar/parar)",
        }
    );
    CFRunLoop::run_current();
    drop(tap);
    Ok(())
}

/// Fecha o microfone e manda o resto para uma thread propria.
fn encerrar(
    cfg: Arc<Config>,
    gravando: Arc<AtomicBool>,
    cancelada: Arc<AtomicBool>,
    sessao: Sessao,
    motor: whisper::Shared,
) {
    // Troca o estado ANTES de soltar a thread: um segundo press nao deve
    // encontrar o microfone ainda aberto.
    gravando.store(false, Ordering::SeqCst);
    let rec = sessao.lock().unwrap().take();
    let Some(rec) = rec else { return };
    let descartar = cancelada.swap(false, Ordering::SeqCst);
    if cfg.sound && !descartar {
        crate::som::tocar("Pop");
    }
    thread::spawn(move || {
        let audio = rec.stop();
        if descartar {
            if cfg.verbose {
                println!("ditar: cancelado (outra tecla durante a captura)");
            }
            return;
        }
        let segundos = audio.len() as f32 / audio::WHISPER_RATE as f32;
        if cfg.verbose {
            println!("ditar: {segundos:.1}s de audio; transcrevendo");
        }
        if audio.is_empty() {
            return;
        }
        let texto = {
            let guard = motor.lock().unwrap();
            guard.transcribe(&audio)
        };
        match texto {
            Ok(texto) if texto.is_empty() => {}
            Ok(texto) => {
                if cfg.verbose {
                    println!("ditar: {texto}");
                }
                if let Err(e) = paste::deliver(&texto, cfg.paste) {
                    eprintln!("ditar: {e}");
                }
                if !cfg.gaia_url.is_empty() {
                    if let Err(e) = crate::gaia::enviar(&cfg, &texto) {
                        eprintln!("ditar: gaia: {e}");
                    }
                }
            }
            Err(e) => eprintln!("ditar: {e}"),
        }
    });
}
