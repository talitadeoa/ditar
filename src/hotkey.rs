//! Atalho global via `CGEventTap` (flagsChanged/teclas comuns), rodando no
//! runloop principal do app.
//!
//! Cada tecla tem o seu modo, e as duas convivem:
//!
//! * `option_right` em **hold** (padrao) — segura enquanto fala, solta e
//!   transcreve. Soltar a tecla e o fim natural da captura.
//! * `f13` em **toggle** — aperta para comecar, aperta de novo para parar.
//!   F13 nao e modificador, entao nao atrapalha acento nem atalho.
//!
//! Usar a Option direita como modificador continua funcionando: se outra tecla
//! for pressionada durante uma captura iniciada em modo `hold`, a sessao e
//! **cancelada**. No modo `toggle` nao se cancela (o ditado pode ser longo e a
//! pessoa pode digitar/corrigir no meio), mas tambem nao ha risco de acidente:
//! F13 nao faz parte de combinacao nenhuma.
//!
//! O callback roda no runloop principal: ele só mexe em estado e joga o
//! trabalho pesado (fechar microfone, transcrever, colar) para uma thread.
//! Bloquear o runloop aqui faz o macOS desativar o tap por timeout.
//!
//! O tap é criado aqui mas **não** chama `CFRunLoop::run`: quem roda o loop é
//! o AppKit (`NSApplication::run`). Antes existia um `run_current` neste
//! módulo, o que impedia UI e atalho de viverem no mesmo processo.
//!
//! As teclas ficam num `RwLock` compartilhado (`ATUAIS`), e não congeladas na
//! criação do tap: o menu troca a tecla com `trocar_teclas` e a mudança vale
//! no evento seguinte, sem reiniciar o app (antes, cada escolha no menu
//! custava um relaunch e ~1 s recarregando o modelo). Trocar de microfone
//! também não reabre nada: o `Config` atrás do mesmo `RwLock` é lido na hora
//! de abrir o `Recorder`.

use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;

use core_foundation::base::TCFType;
use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop};
use core_graphics::event::{
    CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventType, CallbackResult,
};

use crate::audio;
use crate::captura;
use crate::config::{Config, Mode};
use crate::paste;
use crate::teclas::{Bandeira, Tecla};
use crate::whisper;
/// `kCGEventKeyCode` no `CGEventField`.
const CAMPO_KEYCODE: u32 = 9;
/// `kCGEventSourceUserData` no `CGEventField`.
const CAMPO_USER_DATA: u32 = 42;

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

#[derive(Clone, Copy)]
struct Atalho {
    tecla: Tecla,
    modo: Mode,
}

/// As teclas que o tap escuta.
///
/// Fica atrás de um `RwLock` **compartilhado** (e não congelado na criação do
/// tap) para o menu poder trocar a tecla sem reiniciar o app. Quem escreve é a
/// UI e quem lê é o callback do tap — os dois no runloop principal, então o
/// lock nunca disputa de fato; ele existe para o compilador, não para o
/// escalonador.
type Atalhos = Arc<RwLock<Vec<Atalho>>>;

/// Opções que o callback consulta a cada evento (microfone, bipes, entrega).
type Runtime = Arc<Mutex<Config>>;

/// Erro de config que impede de abrir o atalho (tecla inexistente).
fn montar_atalhos(cfg: &Config) -> Result<Vec<Atalho>, String> {
    let mut atalhos: Vec<Atalho> = Vec::new();
    atalhos.push(Atalho {
        tecla: crate::teclas::resolver(&cfg.key)?,
        modo: cfg.mode,
    });
    if !cfg.key2.trim().is_empty() {
        let tecla2 = crate::teclas::resolver(&cfg.key2)?;
        // Duas entradas para a mesma tecla so confundiriam: a segunda vence.
        if atalhos
            .iter()
            .any(|a| a.tecla.keycode() == tecla2.keycode())
        {
            eprintln!("ditar: key2 igual a key; ignorando key2");
        } else {
            atalhos.push(Atalho {
                tecla: tecla2,
                modo: cfg.mode2,
            });
        }
    }
    Ok(atalhos)
}

/// Descrição curta o bastante para caber num item de menu: o nome técnico do
/// config (`option_right`) não diz nada a quem está usando.
fn descricao(cfg: &Config, atalhos: &[Atalho]) -> String {
    let nomes = std::iter::once(cfg.key.as_str())
        .chain((!cfg.key2.trim().is_empty()).then_some(cfg.key2.as_str()));
    atalhos
        .iter()
        .zip(nomes)
        .map(|(a, nome)| crate::teclas::descricao(nome, a.modo))
        .collect::<Vec<_>>()
        .join("  ·  ")
}

/// O `RwLock` do tap aberto neste processo. O `hotkey` guarda o tap para si
/// (`mem::forget`), então o único jeito de alcançar as teclas de fora é por
/// aqui — e é o que permite trocar o atalho sem reabrir o app.
///
/// Junto vão as opções que o callback usa (microfone, bipes, entrega): trocar
/// de microfone pelo menu também não precisa reiniciar nada.
static ATUAIS: Mutex<Option<(Atalhos, Runtime)>> = Mutex::new(None);

fn guardar(atalhos: Atalhos, cfg: Runtime) {
    *ATUAIS.lock().unwrap() = Some((atalhos, cfg));
}

/// O tap aberto, se houver.
fn atuais() -> Option<(Atalhos, Runtime)> {
    ATUAIS.lock().unwrap().clone()
}

/// Troca a tecla do atalho **sem** reiniciar o app: o menu já gravou o
/// config e o estado; aqui só as teclas que o tap compara são refeitas.
///
/// Quem chama é a UI, no runloop principal; o callback do tap só lê. Devolve
/// a descrição para o menu mostrar o par novo.
pub fn trocar_teclas(cfg: &Config) -> Option<String> {
    let (atalhos, atual) = atuais()?;
    let novas = montar_atalhos(cfg).ok()?;
    let descricao = descricao(cfg, &novas);
    *atalhos.write().unwrap() = novas;
    *atual.lock().unwrap() = cfg.clone();
    Some(descricao)
}

/// Bits de `CGEventFlags` da família do modificador.
fn bandeira(bandeira: Bandeira) -> CGEventFlags {
    CGEventFlags::from_bits_truncate(bandeira.bits())
}

struct Estado {
    sessao: Sessao,
    gravando: Arc<AtomicBool>,
    /// Outra tecla foi pressionada durante uma captura `hold`: descartar.
    cancelada: Arc<AtomicBool>,
    /// Keycode do atalho que abriu a captura atual (0 = nenhum).
    ativa: Arc<AtomicU16>,
}

impl Estado {
    fn novo() -> Self {
        Self {
            sessao: Arc::new(Mutex::new(None)),
            gravando: Arc::new(AtomicBool::new(false)),
            cancelada: Arc::new(AtomicBool::new(false)),
            ativa: Arc::new(AtomicU16::new(0)),
        }
    }

    fn clonar(&self) -> Self {
        Self {
            sessao: self.sessao.clone(),
            gravando: self.gravando.clone(),
            cancelada: self.cancelada.clone(),
            ativa: self.ativa.clone(),
        }
    }

    fn iniciar(&self, cfg: &Config, atalho: Atalho) -> Result<(), String> {
        match audio::Recorder::start(&cfg.microphone) {
            Ok(rec) => {
                if cfg.verbose {
                    println!(
                        "ditar: gravando via {} — {} em {:?}",
                        rec.descricao(),
                        cfg.key_para(atalho.tecla.keycode()),
                        atalho.modo
                    );
                }
                *self.sessao.lock().unwrap() = Some(rec);
                self.cancelada.store(false, Ordering::SeqCst);
                self.ativa.store(atalho.tecla.keycode(), Ordering::SeqCst);
                self.gravando.store(true, Ordering::SeqCst);
                if cfg.sound {
                    crate::som::tocar("Tink");
                }
                crate::eventos::gravando();
                Ok(())
            }
            Err(e) => {
                self.gravando.store(false, Ordering::SeqCst);
                self.ativa.store(0, Ordering::SeqCst);
                Err(e.0)
            }
        }
    }
}

/// Abre o tap e o pendura no runloop do chamador (o do AppKit).
pub fn abrir(cfg: Config, motor: whisper::Shared) -> Result<(), String> {
    let atalhos: Atalhos = Arc::new(RwLock::new(montar_atalhos(&cfg)?));

    let estado = Estado::novo();
    let cfg: Runtime = Arc::new(Mutex::new(cfg));
    let porta = Arc::new(AtomicUsize::new(0));

    let estado_cb = estado.clonar();
    let atalhos_cb = atalhos.clone();
    // Clonado duas vezes de proposito: um `Arc` vai para o callback e o outro
    // fica guardado para o menu trocar a tecla depois.
    let cfg_cb = cfg.clone();
    let cfg_guardado = cfg.clone();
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
            // Evento postado pelo proprio ditar (Cmd+V da colagem, digitacao):
            // nao e o usuario, ignora.
            if evento.get_integer_value_field(CAMPO_USER_DATA) == paste::MARCA_DITAR {
                return CallbackResult::Keep;
            }
            let kc = evento.get_integer_value_field(CAMPO_KEYCODE) as u16;

            // "Escolher tecla" no menu: a proxima tecla apertada e a resposta.
            // O evento e descartado (Drop) — quem escolhe Page Down para ditar
            // nao quer rolar a pagina junto. Esc cancela, porque escolher Esc
            // como atalho e mais engano do que intencao.
            // `FlagsChanged` conta: metade dos atalhos bons e modificador, e
            // eles nunca chegam como `KeyDown`.
            //
            // O *soltar* da tecla capturada tambem e descartado: o apertar ja
            // foi engolido, entao deixar o soltar passar entregaria ao app em
            // foco uma tecla solta que ele nunca viu apertar (modificador fica
            // travado, letra pode nao repetir).
            if matches!(
                tipo,
                CGEventType::KeyUp | CGEventType::FlagsChanged
            ) && captura::soltar(kc)
            {
                return CallbackResult::Drop;
            }
            if matches!(tipo, CGEventType::KeyDown | CGEventType::FlagsChanged)
                && captura::ativo().is_some()
            {
                if kc == 0x35 {
                    captura::cancelar();
                    crate::eventos::captura(None);
                } else {
                    captura::entregar(kc);
                }
                return CallbackResult::Drop;
            }

            let gravando = estado_cb.gravando.load(Ordering::SeqCst);

            // 1) O evento e de algum atalho configurado? A lista e relida a
            // cada evento: o menu pode te-la trocado (sem reiniciar o app).
            let atalhos = atalhos_cb.read().unwrap();
            let mut casou: Option<(Atalho, bool)> = None;
            for atalho in atalhos.iter() {
                let apertada = match (atalho.tecla, tipo) {
                    (Tecla::Modificador { keycode, bandeira: b }, CGEventType::FlagsChanged) => {
                        if kc == keycode {
                            // Caps Lock inverte a bandeira em vez de seguir o
                            // dedo: a primeira vez liga, a segunda desliga.
                            if b == Bandeira::AlphaShift {
                                Some(true)
                            } else {
                                Some(evento.get_flags().contains(bandeira(b)))
                            }
                        } else {
                            None
                        }
                    }
                    (Tecla::Comum { keycode }, CGEventType::KeyDown) => {
                        (kc == keycode).then_some(true)
                    }
                    // Toggle so reage ao apertar: soltar nao interessa.
                    (Tecla::Comum { keycode }, CGEventType::KeyUp) => {
                        if kc == keycode && atalho.modo == Mode::Hold {
                            Some(false)
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                if let Some(apertada) = apertada {
                    casou = Some((*atalho, apertada));
                    break;
                }
            }

            let Some((atalho, apertada)) = casou else {
                // 2) Nao e atalho. Se a captura atual e `hold`, outra tecla
                // significa que o modificador esta sendo usado como modificador
                // (Option+letra para acento): cancela e nao cola nada.
                if gravando && tipo as u32 == CGEventType::KeyDown as u32 {
                    // Clona o que interessa antes de soltar o lock: o cancelamento
                    // nao precisa dele.
                    let cfg_aqui = cfg_cb.lock().unwrap().verbose;
                    let ativa = estado_cb.ativa.load(Ordering::SeqCst);
                    let era_hold = atalhos
                        .iter()
                        .any(|a| a.tecla.keycode() == ativa && a.modo == Mode::Hold);
                    if era_hold {
                        if cfg_aqui {
                            eprintln!("ditar: cancelando (keycode {kc} durante a captura)");
                        }
                        estado_cb.cancelada.store(true, Ordering::SeqCst);
                    }
                }
                return CallbackResult::Keep;
            };

            // 3) Este evento deixa a captura ligada ou desligada?
            // `Config` e clonado aqui (e nao lido dentro de `iniciar`) porque o
            // lock do `RwLock` acima nao pode ficar preso enquanto o microfone
            // abre — quem abrir o menu no meio nao pode travar no lock.
            let cfg_aqui = cfg_cb.lock().unwrap().clone();
            drop(atalhos);
            let ativa = estado_cb.ativa.load(Ordering::SeqCst);
            let alvo = if !gravando {
                // Fechado so abre quando a tecla e apertada (soltar algo que
                // nao estava gravando nao e um comando).
                apertada
            } else if ativa != atalho.tecla.keycode() {
                // Outra tecla do par apertada com a captura aberta. Em `hold`
                // isso e bug/corrida e nao pode travar a sessao; em `toggle`
                // abre uma segunda sessao so depois que a primeira fechar.
                atalho.modo == Mode::Hold
            } else {
                match atalho.modo {
                    // `hold`: continua enquanto a tecla estiver apertada.
                    Mode::Hold => apertada,
                    // `toggle`: o proximo apertar e o comando de parar.
                    Mode::Toggle => !apertada,
                }
            };
            if alvo == gravando {
                return CallbackResult::Keep;
            }
            if alvo {
                if !unsafe { IsSecureEventInputEnabled() } {
                    if let Err(e) = estado_cb.iniciar(&cfg_aqui, atalho) {
                        eprintln!("ditar: {e}");
                    }
                }
            } else {
                encerrar(
                    cfg_aqui,
                    estado_cb.gravando.clone(),
                    estado_cb.cancelada.clone(),
                    estado_cb.ativa.clone(),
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

    // Descrição curta o bastante para caber num item de menu: o nome técnico
    // do config (`option_right`) não diz nada a quem está usando.
    let cfg = cfg.lock().unwrap().clone();
    let descricao = descricao(&cfg, &atalhos.read().unwrap());
    if cfg.verbose {
        println!("ditar ouvindo: {descricao}");
    }
    crate::eventos::atalho(&descricao);
    crate::eventos::ocioso();
    // Guarda as teclas para o menu poder trocá-las sem reabrir o tap.
    guardar(atalhos.clone(), cfg_guardado);
    // O tap fica vivo no runloop; o guardiao abaixo só impede que ele seja
    // liberado ao sair desta função.
    std::mem::forget(tap);
    Ok(())
}

/// Fecha o microfone e manda o resto para uma thread propria.
fn encerrar(
    cfg: Config,
    gravando: Arc<AtomicBool>,
    cancelada: Arc<AtomicBool>,
    ativa: Arc<AtomicU16>,
    sessao: Sessao,
    motor: whisper::Shared,
) {
    // Troca o estado ANTES de soltar a thread: uma segunda tecla nao deve
    // encontrar o microfone ainda aberto.
    gravando.store(false, Ordering::SeqCst);
    ativa.store(0, Ordering::SeqCst);
    let rec = sessao.lock().unwrap().take();
    let Some(rec) = rec else {
        // Sem microfone (o stream morreu no meio): nao deixa o estado preso em
        // "gravando", senao o atalho para de responder ate reiniciar.
        cancelada.store(false, Ordering::SeqCst);
        crate::eventos::ocioso();
        return;
    };
    let descartar = cancelada.swap(false, Ordering::SeqCst);
    if cfg.sound && !descartar {
        crate::som::tocar("Pop");
    }
    // A UI acende "transcrevendo" aqui, nao depois: o silencio entre soltar a
    // tecla e o texto aparecer e o unico momento em que o usuario duvida.
    if descartar {
        crate::eventos::ocioso();
    } else {
        crate::eventos::pensando();
    }
    thread::spawn(move || {
        let audio = rec.stop();
        if descartar {
            if cfg.verbose {
                println!("ditar: cancelado (outra tecla durante a captura)");
            }
            crate::eventos::ocioso();
            return;
        }
        let segundos = audio.len() as f32 / audio::WHISPER_RATE as f32;
        if cfg.verbose {
            println!("ditar: {segundos:.1}s de audio; transcrevendo");
        }
        if audio.is_empty() {
            crate::eventos::ocioso();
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
                crate::eventos::texto(&texto);
                if let Err(e) = paste::deliver(&texto, cfg.paste) {
                    eprintln!("ditar: {e}");
                    crate::eventos::erro(&e);
                }
                if !cfg.gaia_url.is_empty() {
                    if let Err(e) = crate::gaia::enviar(&cfg, &texto) {
                        eprintln!("ditar: gaia: {e}");
                    }
                }
            }
            Err(e) => {
                eprintln!("ditar: {e}");
                crate::eventos::erro(&e.0);
            }
        }
        crate::eventos::ocioso();
    });
}

/// Existe um event tap que este binario consegue abrir? (diagnostico)
pub fn tap_disponivel() -> bool {
    CGEventTap::new(
        CGEventTapLocation::HID,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::ListenOnly,
        vec![CGEventType::FlagsChanged],
        |_, _, _| CallbackResult::Keep,
    )
    .map(|tap| {
        tap.enable();
        true
    })
    .unwrap_or(false)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn cfg(key: &str, mode: Mode, key2: &str, mode2: Mode) -> Config {
        Config {
            key: key.to_string(),
            mode,
            key2: key2.to_string(),
            mode2,
            ..Config::default()
        }
    }

    #[test]
    fn duas_teclas_viram_duas_entradas() {
        let a = montar_atalhos(&cfg("option_right", Mode::Hold, "page_down", Mode::Toggle)).unwrap();
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].tecla.keycode(), 0x3D);
        assert_eq!(a[0].modo, Mode::Hold);
        assert_eq!(a[1].tecla.keycode(), 0x79);
        assert_eq!(a[1].modo, Mode::Toggle);
    }

    #[test]
    fn segunda_tecla_vazia_fica_so_uma() {
        let a = montar_atalhos(&cfg("option_right", Mode::Hold, "  ", Mode::Toggle)).unwrap();
        assert_eq!(a.len(), 1);
    }

    #[test]
    fn tecla_repetida_nao_duplica() {
        let a = montar_atalhos(&cfg("option_right", Mode::Hold, "option_right", Mode::Toggle)).unwrap();
        assert_eq!(a.len(), 1, "a segunda igual a primeira e ignorada");
    }

    #[test]
    fn keycode_capturado_entra_como_tecla_comum() {
        let a = montar_atalhos(&cfg("keycode:0x4A", Mode::Toggle, "", Mode::Toggle)).unwrap();
        assert_eq!(a[0].tecla.keycode(), 0x4A);
        assert!(!a[0].tecla.modificador());
    }

    #[test]
    fn tecla_invalida_e_erro() {
        assert!(montar_atalhos(&cfg("nao_existe", Mode::Hold, "", Mode::Toggle)).is_err());
        assert!(montar_atalhos(&cfg("", Mode::Hold, "", Mode::Toggle)).is_err());
    }

    #[test]
    fn descricao_mostra_tecla_e_modo() {
        let c = cfg("option_right", Mode::Hold, "page_down", Mode::Toggle);
        let a = montar_atalhos(&c).unwrap();
        let d = descricao(&c, &a);
        assert_eq!(d, "Option direita (segure)  ·  Page Down (aperte)");
    }

    /// O que o menu faz: trocar a tecla no tap aberto muda o que ele compara,
    /// sem recriar nada. A UI e o callback rodam na mesma thread, entao o
    /// teste pode escrever e ler direto.
    #[test]
    fn trocar_teclas_reflete_a_config_nova() {
        let antes = cfg("option_right", Mode::Hold, "option_left", Mode::Toggle);
        let atalhos: Atalhos = Arc::new(RwLock::new(montar_atalhos(&antes).unwrap()));
        let runtime: Runtime = Arc::new(Mutex::new(antes));
        guardar(atalhos.clone(), runtime.clone());

        let depois = cfg("page_down", Mode::Toggle, "page_up", Mode::Toggle);
        let d = trocar_teclas(&depois).expect("com tap registrado a troca funciona");
        assert_eq!(d, "Page Down (aperte)  ·  Page Up (aperte)");

        let lidos: Vec<u16> = atalhos.read().unwrap().iter().map(|a| a.tecla.keycode()).collect();
        assert_eq!(lidos, vec![0x79, 0x74]);
        assert_eq!(runtime.lock().unwrap().key, "page_down");
    }

    /// Sem tap aberto a troca nao explode: o menu pode ser clicado antes de o
    /// atalho subir (ou depois de uma falha de permissao).
    #[test]
    fn trocar_sem_tap_nao_falha() {
        *ATUAIS.lock().unwrap() = None;
        assert!(trocar_teclas(&cfg("page_down", Mode::Toggle, "", Mode::Toggle)).is_none());
    }
}
