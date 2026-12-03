//! Teclas que o `ditar` aceita, num lugar só.
//!
//! Esta tabela é a única fonte: o `hotkey` resolve nome → keycode + modo de
//! escuta, o menu lista as entradas com `menu`, o `autoteste` posta a mesma
//! tecla e o `config` valida ao carregar. Antes havia três listas paralelas e
//! uma delas mostrava `f13` num teclado que não tem F13.
//!
//! Além dos nomes da tabela, qualquer tecla pode ser guardada como
//! `keycode:0x4A` — é o que o menu grava quando você escolhe uma tecla que não
//! está aqui (menu → **Escolher tecla…**). Assim "aperte a tecla" funciona
//! para o teclado inteiro, sem uma lista que envelhece.

/// Família do modificador. Guarda só a intenção; o `hotkey` converte para
/// `CGEventFlags` e o `autoteste` para os bits crus (é o mesmo número).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bandeira {
    Alternate,
    Command,
    Control,
    Shift,
    /// `fn` do teclado interno (seta para baixo com globo).
    SecondaryFn,
    /// Caps Lock: a bandeira alterna em vez de seguir o dedo.
    AlphaShift,
}

impl Bandeira {
    /// Bits de `CGEventFlags` (o macOS não muda esses valores).
    pub fn bits(self) -> u64 {
        match self {
            Bandeira::Alternate => 0x0008_0000,
            Bandeira::Command => 0x0010_0000,
            Bandeira::Control => 0x0004_0000,
            Bandeira::Shift => 0x0002_0000,
            Bandeira::SecondaryFn => 0x0080_0000,
            Bandeira::AlphaShift => 0x0001_0000,
        }
    }
}

/// A tecla como o `CGEventTap` a entrega.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tecla {
    /// Modificador de verdade: chega em `FlagsChanged` e pode ser usado como
    /// modificador de acento/atalho.
    Modificador { keycode: u16, bandeira: Bandeira },
    /// Tecla comum: chega em `KeyDown`/`KeyUp`.
    Comum { keycode: u16 },
}

impl Tecla {
    pub fn keycode(&self) -> u16 {
        match self {
            Tecla::Modificador { keycode, .. } => *keycode,
            Tecla::Comum { keycode } => *keycode,
        }
    }

    pub fn modificador(&self) -> bool {
        matches!(self, Tecla::Modificador { .. })
    }
}

/// Uma linha da tabela.
pub struct Conhecida {
    /// Nome gravado no `config.toml`.
    pub nome: &'static str,
    /// Rótulo do menu, na língua de quem usa.
    pub rotulo: &'static str,
    pub tecla: Tecla,
    /// Aparece na lista do menu? (o teclado inteiro cabe no "Escolher tecla…",
    /// mas 60 itens num submenu não cabem)
    pub menu: bool,
    /// A tecla escreve algo quando apertada. Serve para avisar quem escolhe
    /// uma letra: o ditado vai disparar junto com a digitação.
    pub digitavel: bool,
}

const fn modif(
    nome: &'static str,
    rotulo: &'static str,
    keycode: u16,
    bandeira: Bandeira,
) -> Conhecida {
    Conhecida {
        nome,
        rotulo,
        tecla: Tecla::Modificador { keycode, bandeira },
        menu: true,
        digitavel: false,
    }
}

const fn tecla(nome: &'static str, rotulo: &'static str, keycode: u16) -> Conhecida {
    Conhecida {
        nome,
        rotulo,
        tecla: Tecla::Comum { keycode },
        menu: true,
        digitavel: false,
    }
}

const fn tecla_oculta(nome: &'static str, rotulo: &'static str, keycode: u16) -> Conhecida {
    Conhecida {
        menu: false,
        ..tecla(nome, rotulo, keycode)
    }
}

const fn escrita(nome: &'static str, rotulo: &'static str, keycode: u16) -> Conhecida {
    Conhecida {
        menu: false,
        digitavel: true,
        ..tecla(nome, rotulo, keycode)
    }
}

/// Keycodes virtuais do macOS (`kVK_*`). Ordem: o que o menu mostra primeiro.
pub const CONHECIDAS: &[Conhecida] = &[
    // Modificadores
    modif("option_right", "Option direita", 0x3D, Bandeira::Alternate),
    modif("option_left", "Option esquerda", 0x3A, Bandeira::Alternate),
    modif("cmd_right", "Command direita", 0x36, Bandeira::Command),
    modif("cmd_left", "Command esquerda", 0x37, Bandeira::Command),
    modif("ctrl_right", "Control direita", 0x3E, Bandeira::Control),
    modif("ctrl_left", "Control esquerda", 0x3B, Bandeira::Control),
    modif("shift_right", "Shift direita", 0x3C, Bandeira::Shift),
    modif("shift_left", "Shift esquerda", 0x38, Bandeira::Shift),
    modif("fn", "fn (globo)", 0x3F, Bandeira::SecondaryFn),
    modif("caps_lock", "Caps Lock", 0x39, Bandeira::AlphaShift),
    // Teclas de função (não são modificador: não atrapalham acento/atalho)
    tecla("f5", "F5", 0x60),
    tecla("f6", "F6", 0x61),
    tecla("f8", "F8", 0x64),
    tecla("f13", "F13", 0x69),
    tecla("f14", "F14", 0x6B),
    tecla_oculta("f1", "F1", 0x7A),
    tecla_oculta("f2", "F2", 0x78),
    tecla_oculta("f3", "F3", 0x63),
    tecla_oculta("f4", "F4", 0x76),
    tecla_oculta("f7", "F7", 0x62),
    tecla_oculta("f9", "F9", 0x65),
    tecla_oculta("f10", "F10", 0x6D),
    tecla_oculta("f11", "F11", 0x67),
    tecla_oculta("f12", "F12", 0x6F),
    tecla_oculta("f15", "F15", 0x71),
    tecla_oculta("f16", "F16", 0x6A),
    tecla_oculta("f17", "F17", 0x40),
    tecla_oculta("f18", "F18", 0x4F),
    tecla_oculta("f19", "F19", 0x50),
    tecla_oculta("f20", "F20", 0x5A),
    // Navegação: as melhores candidatas no teclado interno, que não tem F13.
    tecla("page_down", "Page Down", 0x79),
    tecla("page_up", "Page Up", 0x74),
    tecla("home", "Home", 0x73),
    tecla("end", "End", 0x77),
    tecla("escape", "Esc", 0x35),
    tecla_oculta("insert", "Insert / Help", 0x72),
    tecla_oculta("forward_delete", "Delete (para frente)", 0x75),
    tecla_oculta("arrow_up", "Seta para cima", 0x7E),
    tecla_oculta("arrow_down", "Seta para baixo", 0x7D),
    tecla_oculta("arrow_left", "Seta para a esquerda", 0x7B),
    tecla_oculta("arrow_right", "Seta para a direita", 0x7C),
    tecla_oculta("return", "Return", 0x24),
    tecla_oculta("keypad_enter", "Enter do teclado numérico", 0x4C),
    // Teclas que digitam: aceitas (o menu escolhe qualquer uma), mas com
    // aviso — o ditado dispara junto com o caractere.
    escrita("tab", "Tab", 0x30),
    escrita("space", "Espaço", 0x31),
    escrita("delete", "Delete (apagar)", 0x33),
    escrita("a", "A", 0x00),
    escrita("s", "S", 0x01),
    escrita("d", "D", 0x02),
    escrita("f", "F", 0x03),
    escrita("h", "H", 0x04),
    escrita("g", "G", 0x05),
    escrita("z", "Z", 0x06),
    escrita("x", "X", 0x07),
    escrita("c", "C", 0x08),
    escrita("v", "V", 0x09),
    escrita("b", "B", 0x0B),
    escrita("q", "Q", 0x0C),
    escrita("w", "W", 0x0D),
    escrita("e", "E", 0x0E),
    escrita("r", "R", 0x0F),
    escrita("y", "Y", 0x10),
    escrita("t", "T", 0x11),
    escrita("1", "1", 0x12),
    escrita("2", "2", 0x13),
    escrita("3", "3", 0x14),
    escrita("4", "4", 0x15),
    escrita("6", "6", 0x16),
    escrita("5", "5", 0x17),
    escrita("equal", "=", 0x18),
    escrita("9", "9", 0x19),
    escrita("7", "7", 0x1A),
    escrita("minus", "-", 0x1B),
    escrita("8", "8", 0x1C),
    escrita("0", "0", 0x1D),
    escrita("bracket_right", "]", 0x1E),
    escrita("o", "O", 0x1F),
    escrita("u", "U", 0x20),
    escrita("bracket_left", "[", 0x21),
    escrita("i", "I", 0x22),
    escrita("p", "P", 0x23),
    escrita("l", "L", 0x25),
    escrita("j", "J", 0x26),
    escrita("quote", "'", 0x27),
    escrita("k", "K", 0x28),
    escrita("semicolon", ";", 0x29),
    escrita("backslash", "\\", 0x2A),
    escrita("comma", ",", 0x2B),
    escrita("slash", "/", 0x2C),
    escrita("n", "N", 0x2D),
    escrita("m", "M", 0x2E),
    escrita("period", ".", 0x2F),
    escrita("grave", "`", 0x32),
];

/// Nomes aceitos no `config.toml` (a lista antiga, para mensagem de erro).
pub fn nomes() -> Vec<&'static str> {
    CONHECIDAS.iter().map(|c| c.nome).collect()
}

/// As teclas que o menu lista, em ordem.
pub fn no_menu() -> impl Iterator<Item = &'static Conhecida> {
    CONHECIDAS.iter().filter(|c| c.menu)
}

fn achar(nome: &str) -> Option<&'static Conhecida> {
    CONHECIDAS.iter().find(|c| c.nome == nome)
}

/// `keycode:0x4A` (o que o menu grava para uma tecla fora da tabela).
fn ler_keycode(nome: &str) -> Option<u16> {
    let resto = nome
        .strip_prefix("keycode:")
        .or_else(|| nome.strip_prefix("tecla:"))?
        .trim();
    let valor = match resto.strip_prefix("0x").or_else(|| resto.strip_prefix("0X")) {
        Some(hex) => u16::from_str_radix(hex, 16).ok()?,
        None => resto.parse::<u16>().ok()?,
    };
    Some(valor)
}

/// Nome do config para uma tecla apertada. Tecla fora da tabela vira
/// `keycode:0xNN` — capturar tem que funcionar no teclado inteiro.
pub fn nome_de(keycode: u16) -> String {
    match CONHECIDAS.iter().find(|c| c.tecla.keycode() == keycode) {
        Some(c) => c.nome.to_string(),
        None => format!("keycode:0x{keycode:02X}"),
    }
}

/// Resolve um nome do config para a tecla que o `hotkey` escuta.
pub fn resolver(nome: &str) -> Result<Tecla, String> {
    let nome = nome.trim();
    if let Some(c) = achar(nome) {
        return Ok(c.tecla);
    }
    if let Some(keycode) = ler_keycode(nome) {
        return Ok(Tecla::Comum { keycode });
    }
    if nome.is_empty() || nome == "desligada" {
        return Err("tecla desligada".to_string());
    }
    Err(format!(
        "tecla desconhecida: {nome} (aceitas: {} ou keycode:0xNN)",
        nomes().join(", ")
    ))
}

/// Nome legível para o menu e para a linha de status.
pub fn rotulo(nome: &str) -> String {
    let nome = nome.trim();
    if nome.is_empty() || nome == "desligada" {
        return "desligada".to_string();
    }
    if let Some(c) = achar(nome) {
        return c.rotulo.to_string();
    }
    if let Some(keycode) = ler_keycode(nome) {
        return format!("tecla 0x{keycode:02X}");
    }
    // Nome que não existe (config editado à mão): mostrar como está é mais
    // útil do que mostrar "?", porque a mensagem de erro já vai aparecer.
    nome.to_string()
}

/// A tecla escreve alguma coisa quando apertada? (aviso ao escolher)
pub fn digitavel(nome: &str) -> bool {
    let nome = nome.trim();
    match achar(nome) {
        Some(c) => c.digitavel,
        // Fora da tabela não dá para saber: avisar é o lado seguro.
        None => !nome.is_empty() && nome != "desligada",
    }
}

/// Modificador de verdade (chega em `FlagsChanged` e pode ser usado como
/// modificador de acento/atalho).
pub fn modificador(nome: &str) -> bool {
    resolver(nome).map(|t| t.modificador()).unwrap_or(false)
}

/// Tecla é válida para `key` (não pode ser `desligada`).
pub fn valida(nome: &str) -> bool {
    let nome = nome.trim();
    !nome.is_empty() && nome != "desligada" && resolver(nome).is_ok()
}

/// `Option direita (segure)` — o par tecla+modo que o menu mostra.
pub fn descricao(nome: &str, modo: crate::config::Mode) -> String {
    format!(
        "{} ({})",
        rotulo(nome),
        if modo == crate::config::Mode::Hold {
            "segure"
        } else {
            "aperte"
        }
    )
}
