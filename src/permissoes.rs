//! Pedido e leitura das três permissões do macOS — sem Terminal.
//!
//! O TCC (privacidade do macOS) concede por **processo responsável**. Um app
//! com bundle aberto pelo Finder/LaunchServices é o próprio responsável, então
//! os diálogos aparecem com o nome **Ditar**. Os mesmos pedidos feitos por um
//! binário dentro do Terminal viram permissão do Terminal, e por um processo
//! do `launchd` não aparecem (não há app para perguntar).
//!
//! Por isso o caminho é: o app pede na primeira abertura, e o menu mostra o
//! estado e leva ao painel certo quando algo falta.

use std::ffi::c_void;

use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightListenEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
    fn CGPreflightPostEventAccess() -> bool;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    static kAXTrustedCheckOptionPrompt: *const c_void;
}

/// Estado das três permissões.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Estado {
    pub microfone: bool,
    pub acessibilidade: bool,
    pub entrada: bool,
}

impl Estado {
    pub fn completo(self) -> bool {
        self.microfone && self.acessibilidade && self.entrada
    }

    /// Nome, ok, e o painel de Ajustes que resolve (`None` = não há painel).
    pub fn linhas(self) -> [(&'static str, bool, Option<&'static str>); 3] {
        [
            ("Microfone", self.microfone, Some(PAINEL_MICROFONE)),
            ("Acessibilidade", self.acessibilidade, Some(PAINEL_ACESSIBILIDADE)),
            (
                "Monitoramento de Entrada",
                self.entrada,
                Some(PAINEL_ENTRADA),
            ),
        ]
    }
}

pub const PAINEL_MICROFONE: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone";
pub const PAINEL_ACESSIBILIDADE: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
pub const PAINEL_ENTRADA: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent";

/// Consulta, sem mostrar diálogo nenhum.
///
/// O microfone agora tem preflight de verdade (`AVCaptureDevice`): antes, o
/// teste era abrir o stream de áudio, que acendia o microfone do sistema a
/// cada checagem de menu.
pub fn estado() -> Estado {
    Estado {
        microfone: microfone_autorizado(),
        acessibilidade: unsafe { AXIsProcessTrusted() },
        entrada: unsafe { CGPreflightListenEventAccess() },
    }
}

pub fn microfone_autorizado() -> bool {
    let Some(tipo) = (unsafe { AVMediaTypeAudio }) else {
        return false;
    };
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(tipo) };
    status == AVAuthorizationStatus::Authorized
}

/// `true` quando este processo pode **ver** os eventos de teclado.
pub fn entrada_liberada() -> bool {
    unsafe { CGPreflightListenEventAccess() }
}

/// `true` quando este processo pode **postar** eventos (colar o texto).
pub fn acessibilidade_liberada() -> bool {
    unsafe { CGPreflightPostEventAccess() }
}

/// Próximo pedido que falta, na ordem em que o macOS aceita mostrar.
///
/// Três diálogos de uma vez empilham janelas e o usuário não sabe qual
/// respondeu. O app chama `proximo_pedido` a cada tique e pede **um** de cada
/// vez; quando o anterior é concedido, o seguinte aparece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pendente {
    Microfone,
    Acessibilidade,
    Entrada,
    Nada,
}

pub fn proximo_pedido() -> Pendente {
    let e = estado();
    if !e.microfone {
        // Se já foi negado, o macOS não pergunta de novo: não insiste.
        let tipo = unsafe { AVMediaTypeAudio };
        let status = tipo.map(|t| unsafe { AVCaptureDevice::authorizationStatusForMediaType(t) });
        if status == Some(AVAuthorizationStatus::NotDetermined) {
            return Pendente::Microfone;
        }
    }
    if !e.acessibilidade {
        return Pendente::Acessibilidade;
    }
    if !e.entrada {
        return Pendente::Entrada;
    }
    Pendente::Nada
}

/// Texto curto do que está faltando e por quê (para o menu e para o alerta).
pub fn explicacao(p: Pendente) -> (&'static str, &'static str) {
    match p {
        Pendente::Microfone => (
            "Microfone",
            "O Ditar precisa gravar a sua fala para transcrever. O áudio é \
             processado no próprio Mac e não sai daqui.",
        ),
        Pendente::Acessibilidade => (
            "Acessibilidade",
            "Para colar o texto no app em foco, o Ditar precisa deste controle. \
             Sem isso o texto é copiado, mas não aparece.",
        ),
        Pendente::Entrada => (
            "Monitoramento de Entrada",
            "É assim que o Ditar percebe a tecla do atalho. Sem isso o \
             ditado não começa.",
        ),
        Pendente::Nada => ("Tudo pronto", "As três permissões estão liberadas."),
    }
}

/// Pede exatamente um dos pendentes (é o que o app usa no guiado).
pub fn pedir_pendente(p: Pendente) {
    match p {
        Pendente::Microfone => pedir_microfone(),
        Pendente::Acessibilidade => pedir_acessibilidade(),
        Pendente::Entrada => {
            if !unsafe { CGPreflightListenEventAccess() } {
                unsafe { CGRequestListenEventAccess() };
            }
        }
        Pendente::Nada => {}
    }
}

/// Mostra os diálogos do sistema para o que ainda falta.
pub fn pedir(qual: Qual) {
    match qual {
        Qual::Microfone => pedir_microfone(),
        Qual::Acessibilidade => pedir_acessibilidade(),
        Qual::Entrada => {
            if !unsafe { CGPreflightListenEventAccess() } {
                unsafe { CGRequestListenEventAccess() };
            }
        }
        Qual::Tudo => {
            pedir_acessibilidade();
            if !unsafe { CGPreflightListenEventAccess() } {
                unsafe { CGRequestListenEventAccess() };
            }
            pedir_microfone();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Qual {
    Microfone,
    Acessibilidade,
    Entrada,
    Tudo,
}

fn pedir_acessibilidade() {
    if unsafe { AXIsProcessTrusted() } {
        return;
    }
    // O único jeito de pedir Acessibilidade é este dicionário com a chave de
    // prompt; sem ela o macOS responde `false` calado.
    let chave = unsafe { kAXTrustedCheckOptionPrompt };
    if chave.is_null() {
        return;
    }
    // CFDictionary com uma entrada { kAXTrustedCheckOptionPrompt: true }.
    // Montado à mão para não arrastar `core-foundation` para dentro da UI.
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFDictionaryCreate(
            allocator: *const c_void,
            keys: *const *const c_void,
            values: *const *const c_void,
            num_values: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> *const c_void;
        static kCFBooleanTrue: *const c_void;
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        fn CFRelease(cf: *const c_void);
    }
    unsafe {
        let chaves = [chave];
        let valores = [kCFBooleanTrue];
        let dicionario = CFDictionaryCreate(
            std::ptr::null(),
            chaves.as_ptr(),
            valores.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks as *const c_void,
            &kCFTypeDictionaryValueCallBacks as *const c_void,
        );
        if !dicionario.is_null() {
            AXIsProcessTrustedWithOptions(dicionario);
            CFRelease(dicionario);
        }
    }
}

fn pedir_microfone() {
    let Some(tipo) = (unsafe { AVMediaTypeAudio }) else {
        return;
    };
    if unsafe { AVCaptureDevice::authorizationStatusForMediaType(tipo) }
        != AVAuthorizationStatus::NotDetermined
    {
        // Já foi negado: o macOS não pergunta de novo; só Ajustes resolve.
        return;
    }
    // O handler é obrigatório e é chamado numa fila qualquer; aqui só
    // queremos que o diálogo apareça. Sem guardar o bloco vivo, ele morreria
    // antes da resposta do TCC.
    let bloco: block2::RcBlock<dyn Fn(objc2::runtime::Bool)> =
        block2::RcBlock::new(|_ok: objc2::runtime::Bool| {});
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(tipo, &bloco) };
    std::mem::forget(bloco);
}

/// Abre o painel de Privacidade que o usuário precisa ver.
pub fn abrir_ajustes(painel: &str) {
    use objc2_foundation::{NSURL, NSString};
    let Some(url) = NSURL::URLWithString(&NSString::from_str(painel)) else {
        return;
    };
    let _ = objc2_app_kit::NSWorkspace::new().openURL(&url);
}

/// Descrição de uma linha do menu: `✓ Microfone` / `✗ Microfone — liberar`.
pub fn linha(nome: &str, ok: bool) -> String {
    if ok {
        format!("✓ {nome}")
    } else {
        format!("✗ {nome} — liberar")
    }
}
