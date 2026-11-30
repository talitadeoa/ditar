//! Teclas que o `ditar` aceita, num lugar só.
//!
//! O `hotkey` resolve o nome para um keycode + modo de escuta; a janela de
//! ajustes e o menu listam `NOMES`; o `config` valida ao carregar. Antes esses
//! três tinham listas próprias — e uma delas mostrava `f13` num teclado que
//! não tem F13.

/// Nomes aceitos no `config.toml` e no menu. `desligada` só faz sentido para
/// a segunda tecla.
pub const NOMES: &[&str] = &[
    "option_right",
    "option_left",
    "cmd_right",
    "ctrl_right",
    "fn",
    "f5",
    "f6",
    "f8",
    "f13",
    "f14",
    "desligada",
];

/// Modificador de verdade (chega em `FlagsChanged` e pode ser usado como
/// modificador de acento/atalho).
pub fn modificador(nome: &str) -> bool {
    matches!(
        nome,
        "option_right" | "option_left" | "cmd_right" | "ctrl_right" | "fn"
    )
}

/// Nome legível para o menu (o config usa snake_case para não ter surpresa).
pub fn legivel(nome: &str) -> &'static str {
    match nome {
        "option_right" => "Option direita",
        "option_left" => "Option esquerda",
        "cmd_right" => "Command direita",
        "ctrl_right" => "Control direita",
        "fn" => "fn",
        "f5" => "F5",
        "f6" => "F6",
        "f8" => "F8",
        "f13" => "F13",
        "f14" => "F14",
        "desligada" | "" => "desligada",
        outro => {
            if outro.is_empty() {
                "desligada"
            } else {
                "?"
            }
        }
    }
}

/// Nome de config a partir do keycode (linha de status do daemon).
pub fn nome(keycode: u16) -> Option<&'static str> {
    let nome = match keycode {
        0x3D => "option_right",
        0x3A => "option_left",
        0x36 => "cmd_right",
        0x3E => "ctrl_right",
        0x3F => "fn",
        0x60 => "f5",
        0x61 => "f6",
        0x64 => "f8",
        0x69 => "f13",
        0x6B => "f14",
        _ => return None,
    };
    Some(nome)
}

/// Tecla é válida para `key` (não pode ser `desligada`).
pub fn valida(nome: &str) -> bool {
    nome != "desligada" && nome != "" && NOMES.contains(&nome)
}

/// Chave de um mapa de nomes para exibição, com o modificador reconhecido.
pub fn descricao(nome: &str, modo: crate::config::Mode) -> String {
    format!(
        "{} ({})",
        legivel(nome),
        if modo == crate::config::Mode::Hold {
            "segure"
        } else {
            "aperte"
        }
    )
}
