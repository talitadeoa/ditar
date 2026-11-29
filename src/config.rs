//! Config minima em TOML (`~/.config/ditar/config.toml`).
//!
//! O parser e de proposito caseiro: so `chave = "valor"`, `chave = 123` e
//! `chave = true`, sem tabelas. Um TOML completo custaria uma dependencia
//! (e ~1 min de build) por seis campos.

use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Segura a tecla enquanto fala (push-to-talk).
    Hold,
    /// Aperta uma vez para comecar, aperta de novo para parar.
    Toggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteMode {
    /// Copia para o clipboard e manda Cmd+V (funciona em quase tudo).
    Clipboard,
    /// Digita o texto como eventos de teclado (nao mexe no clipboard).
    Type,
    /// Nao entrega nada (so `gaia` ou `once`, util para depurar).
    None,
}

#[derive(Debug, Clone)]
pub struct Config {
    /// Caminho do modelo ggml do whisper.cpp.
    pub model: PathBuf,
    pub language: String,
    pub threads: i32,
    /// Tecla principal (padrao `option_right`) e o modo dela.
    pub key: String,
    pub mode: Mode,
    /// Segunda tecla, com modo proprio. Vazio = desligada.
    ///
    /// O padrao e `option_left` em toggle: a mao esquerda segura o ritmo do
    /// ditado longo (aperta uma vez, fala, aperta de novo) enquanto o
    /// `option_right` continua sendo o modificador de acento/atalho (`Option+e`
    /// e digitado com a direita, entao nao dispara o ditado).
    ///
    /// Em teclado externo com F13/F14, elas sao a melhor escolha: nao sao
    /// modificador nenhum. O teclado interno do MacBook Air nao as tem.
    pub key2: String,
    pub mode2: Mode,
    pub paste: PasteMode,
    /// Se definido, o texto tambem vai para `POST /turn` do `gaia serve`.
    pub gaia_url: String,
    pub gaia_token: String,
    /// Bipe curto ao comecar e ao terminar a captura.
    pub sound: bool,
    pub verbose: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            model: default_model_path(),
            language: "pt".to_string(),
            // MacBook Air fanless: 4 threads ja saturam a CPU e 2 costumam
            // ter a mesma latencia sem esquentar a maquina.
            threads: 4,
            key: "option_right".to_string(),
            mode: Mode::Hold,
            key2: "option_left".to_string(),
            mode2: Mode::Toggle,
            paste: PasteMode::Clipboard,
            gaia_url: String::new(),
            gaia_token: String::new(),
            sound: true,
            verbose: false,
        }
    }
}

/// Onde o modelo mora. Ordem: `$DITAR_MODEL`, `~/.config/ditar/model`,
/// o modelo que a Gaia ja baixou (faster-whisper != ggml, mas o `small` da
/// Gaia costuma estar em `~/.local/share/gaia/models`) e o diretorio padrao.
pub fn default_model_path() -> PathBuf {
    if let Ok(path) = std::env::var("DITAR_MODEL") {
        if !path.is_empty() {
            return expand(&path);
        }
    }
    // O `base-q5_1` e o melhor custo/qualidade neste Mac (Intel, 2 nucleos):
    // ~1.5-4 s por frase e acerta mais que o `small` quantizado, que leva
    // 4-15 s. Quem quiser qualidade maxima troca `model` no config.
    let candidatos = [
        "~/.local/share/ditar/models/ggml-base-q5_1.bin",
        "~/.local/share/gaia/models/ggml-base-q5_1.bin",
        "~/.local/share/ditar/ggml-base-q5_1.bin",
        "~/Library/Application Support/ditar/ggml-base-q5_1.bin",
    ];
    for caminho in candidatos {
        let p = expand(caminho);
        if p.is_file() {
            return p;
        }
    }
    expand(candidatos[1])
}

pub fn expand(path: &str) -> PathBuf {
    if let Some(resto) = path.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(resto);
        }
    }
    PathBuf::from(path)
}

pub fn config_path() -> PathBuf {
    if let Ok(path) = std::env::var("DITAR_CONFIG") {
        if !path.is_empty() {
            return expand(&path);
        }
    }
    expand("~/.config/ditar/config.toml")
}

impl Config {
    pub fn load() -> Self {
        let mut cfg = Config::default();
        let caminho = config_path();
        let Ok(texto) = std::fs::read_to_string(&caminho) else {
            return cfg;
        };
        let valores = parse(&texto);
        let get = |chave: &str| valores.get(chave).cloned();

        if let Some(v) = get("model").or_else(|| get("modelo")) {
            cfg.model = expand(&v);
        }
        if let Some(v) = get("language").or_else(|| get("idioma")) {
            cfg.language = v;
        }
        if let Some(v) = get("threads") {
            if let Ok(n) = v.parse::<i32>() {
                cfg.threads = n.max(1);
            }
        }
        if let Some(v) = get("key").or_else(|| get("tecla")) {
            cfg.key = v;
        }
        if let Some(v) = get("mode").or_else(|| get("modo")) {
            cfg.mode = ler_modo(&v);
        }
        // `key2` vazia no TOML desliga a segunda tecla de proposito.
        if let Some(v) = get("key2").or_else(|| get("tecla2")) {
            cfg.key2 = v;
        }
        if let Some(v) = get("mode2").or_else(|| get("modo2")) {
            cfg.mode2 = ler_modo(&v);
        } else if valores.contains_key("key2") && !cfg.key2.trim().is_empty() {
            // `key2` definida sem `mode2`: tecla comum nao tem "soltar" util,
            // entao o padrao dela e toggle; modificador segue hold.
            cfg.mode2 = match cfg.key2.as_str() {
                "option_right" | "option_left" | "cmd_right" | "ctrl_right" | "fn" => Mode::Hold,
                _ => Mode::Toggle,
            };
        }
        if let Some(v) = get("paste") {
            cfg.paste = match v.as_str() {
                "type" => PasteMode::Type,
                "none" => PasteMode::None,
                _ => PasteMode::Clipboard,
            };
        }
        if let Some(v) = get("gaia_url") {
            cfg.gaia_url = v;
        }
        if let Some(v) = get("gaia_token") {
            cfg.gaia_token = v;
        }
        if let Some(v) = get("sound") {
            cfg.sound = v == "true" || v == "1";
        }
        if let Some(v) = get("verbose") {
            cfg.verbose = v == "true" || v == "1";
        }
        cfg
    }

    /// Nome da tecla a partir do keycode (para a linha de status do daemon).
    pub fn key_para(&self, keycode: u16) -> Option<&'static str> {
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
}

fn ler_modo(valor: &str) -> Mode {
    match valor.trim() {
        "toggle" => Mode::Toggle,
        _ => Mode::Hold,
    }
}

fn parse(texto: &str) -> HashMap<String, String> {
    let mut mapa = HashMap::new();
    for linha in texto.lines() {
        let linha = linha.split('#').next().unwrap_or("").trim();
        if linha.is_empty() || linha.starts_with('[') {
            continue;
        }
        let Some((chave, valor)) = linha.split_once('=') else {
            continue;
        };
        let valor = valor
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .to_string();
        mapa.insert(chave.trim().to_string(), valor);
    }
    mapa
}

/// Escreve um config comentado, se ainda nao existir.
pub fn write_example() -> std::io::Result<PathBuf> {
    let caminho = config_path();
    if caminho.is_file() {
        return Ok(caminho);
    }
    if let Some(pai) = caminho.parent() {
        std::fs::create_dir_all(pai)?;
    }
    let modelo = default_model_path();
    let texto = format!(
        r#"# ditar — segure a tecla, fale, o texto cai onde o cursor estiver.
model     = "{}"
language  = "pt"
threads   = 4

# Tecla principal: option_right | option_left | cmd_right | ctrl_right | fn |
#                  f5 | f6 | f8 | fn | f13 | f14
key       = "option_right"
# hold = segura enquanto fala (padrao); toggle = aperta para comecar/parar
mode      = "hold"

# Segunda tecla, com modo proprio. As duas funcionam ao mesmo tempo.
# `option_left` em toggle: aperta uma vez, fala, aperta de novo para parar.
# A Option DIREITA continua sendo o modificador (Option+e para acento sai com a
# mao direita, entao nao dispara o ditado). Em teclado externo, F13/F14 sao
# melhores: nao sao modificador nenhum.
# Deixe key2 = "" para desligar.
key2      = "option_left"
mode2     = "toggle"

# clipboard = copia e cola (padrao); type = digita; none = nao entrega
paste     = "clipboard"

# Bipes curtos ao comecar/terminar a captura.
sound     = true

# Opcional: manda o texto tambem para o `gaia serve` (sem TLS; use o
# tailnet/IP local). Vazio = desligado.
gaia_url   = ""
gaia_token = ""
"#,
        modelo.display()
    );
    std::fs::write(&caminho, texto)?;
    Ok(caminho)
}
