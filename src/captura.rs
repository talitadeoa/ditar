//! "Escolher tecla": depois de clicar no item do menu, a **próxima** tecla
//! apertada vira o atalho.
//!
//! Quem escuta é o mesmo `CGEventTap` do atalho (`hotkey.rs`), então não há
//! permissão nova nem uma segunda via para o teclado — e o pedido não depende
//! de o menu continuar aberto (o menu fecha ao clicar, como em qualquer item).
//!
//! O estado é global e pequeno de propósito: o callback do tap roda no runloop
//! principal e só pode gravar um keycode (bloquear ali faz o macOS desativar o
//! tap). Quem transforma keycode em config é o timer da UI (`app.rs`), que já
//! roda a cada 0,5 s.
//!
//! A tecla capturada é **descartada** (`CallbackResult::Drop`): quem escolhe
//! Page Down para ditar não quer rolar a página a cada frase. O soltar dela
//! também é descartado, senão o app em foco receberia uma tecla solta que
//! nunca viu apertar (modificador ficaria travado).

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// De quem é a tecla que está sendo escolhida.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Alvo {
    Principal,
    Segunda,
}

/// Quanto tempo o pedido fica de pé. Generoso: dá tempo de decidir a tecla,
/// e o silêncio de um pedido esquecido não incomoda ninguém.
pub const VALIDADE: Duration = Duration::from_secs(15);

/// Pedido em andamento (alvo + instante do clique).
static PEDIDO: Mutex<Option<(Alvo, Instant)>> = Mutex::new(None);
/// Keycode capturado, à espera do timer da UI.
static RESULTADO: Mutex<Option<(Alvo, u16)>> = Mutex::new(None);
/// Keycode cujo **soltar** ainda tem que ser engolido. O apertar foi
/// descartado; se o soltar passasse adiante, o sistema veria uma tecla solta
/// que nunca foi apertada (e um modificador ficaria travado no app em foco).
static SOLTAR: Mutex<Option<u16>> = Mutex::new(None);

/// Começa a escutar a próxima tecla.
pub fn pedir(alvo: Alvo) {
    *RESULTADO.lock().unwrap() = None;
    *PEDIDO.lock().unwrap() = Some((alvo, Instant::now()));
    // O bipe é o aviso de "estou ouvindo" para quem não está olhando o ícone.
    crate::som::tocar("Tink");
}

/// Há um pedido de pé? (o callback do tap pergunta isto a cada evento)
pub fn ativo() -> Option<Alvo> {
    let pedido = PEDIDO.lock().unwrap();
    let (alvo, inicio) = (*pedido)?;
    drop(pedido);
    if inicio.elapsed() > VALIDADE {
        *PEDIDO.lock().unwrap() = None;
        return None;
    }
    Some(alvo)
}

/// Cancelamento explícito (Esc durante a captura, ou o app reiniciando).
pub fn cancelar() {
    *PEDIDO.lock().unwrap() = None;
    *RESULTADO.lock().unwrap() = None;
    *SOLTAR.lock().unwrap() = None;
}

/// Este evento é o soltar da tecla que acabou de ser capturada? Então também
/// tem que ser descartado — e a espera acaba aqui.
pub fn soltar(keycode: u16) -> bool {
    let mut pendente = SOLTAR.lock().unwrap();
    if *pendente == Some(keycode) {
        *pendente = None;
        return true;
    }
    false
}

/// Chamado do callback do tap com o keycode do evento. Idempotente: o primeiro
/// evento vale, os seguintes caem no vazio (o pedido já foi consumido).
pub fn entregar(keycode: u16) {
    let Some(alvo) = ativo() else {
        return;
    };
    *PEDIDO.lock().unwrap() = None;
    *RESULTADO.lock().unwrap() = Some((alvo, keycode));
    *SOLTAR.lock().unwrap() = Some(keycode);
}

/// O que a UI encontra no próximo tique (e apaga).
pub fn pegar() -> Option<(Alvo, u16)> {
    RESULTADO.lock().unwrap().take()
}
