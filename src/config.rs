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
    /// Id do microfone escolhido (`coreaudio:<uid>`). Vazio = o padrao do
    /// sistema. Guardar o **id** e nao o nome importa: o nome muda com o
    /// idioma do macOS e dois headsets podem se chamar "Microfone externo".
    pub microphone: String,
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
            microphone: String::new(),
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
        // Tecla que não existe (config editado à mão, `keycode:` com dígito
        // errado) não pode deixar o app sem atalho nem o `hotkey` sem saber o
        // que fazer: cai para o padrão e avisa, em vez de falhar em silêncio.
        if !crate::teclas::valida(&cfg.key) {
            eprintln!(
                "ditar: tecla inválida no config ({}); usando option_right.\n\
                 aceitas: {} ou keycode:0xNN",
                cfg.key,
                crate::teclas::nomes().join(", ")
            );
            cfg.key = "option_right".to_string();
            cfg.mode = Mode::Hold;
        }
        if let Some(v) = get("mode").or_else(|| get("modo")) {
            cfg.mode = ler_modo(&v);
        }
        // `key2` vazia no TOML desliga a segunda tecla de proposito.
        if let Some(v) = get("key2").or_else(|| get("tecla2")) {
            cfg.key2 = v;
        }
        if !cfg.key2.trim().is_empty() && !crate::teclas::valida(&cfg.key2) {
            eprintln!(
                "ditar: segunda tecla inválida no config ({}); desligando a segunda tecla",
                cfg.key2
            );
            cfg.key2.clear();
        }
        if let Some(v) = get("mode2").or_else(|| get("modo2")) {
            cfg.mode2 = ler_modo(&v);
        } else if valores.contains_key("key2") && !cfg.key2.trim().is_empty() {
            // `key2` definida sem `mode2`: tecla comum nao tem "soltar" util,
            // entao o padrao dela e toggle; modificador segue hold.
            cfg.mode2 = if crate::teclas::modificador(&cfg.key2) {
                Mode::Hold
            } else {
                Mode::Toggle
            };
        }
        if let Some(v) = get("paste") {
            cfg.paste = match v.as_str() {
                "type" => PasteMode::Type,
                "none" => PasteMode::None,
                _ => PasteMode::Clipboard,
            };
        }
        if let Some(v) = get("mic").or_else(|| get("microphone")).or_else(|| get("microfone")) {
            cfg.microphone = v;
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
        // `DITAR_VERBOSE=1` evita editar o config só para ver o que acontece.
        if std::env::var_os("DITAR_VERBOSE").is_some() {
            cfg.verbose = true;
        }
        cfg
    }

    /// Nome da tecla a partir do keycode (linha de status do daemon).
    pub fn key_para(&self, keycode: u16) -> String {
        crate::teclas::nome_de(keycode)
    }

    /// Grava `chave = valor`, mantendo comentários e as outras linhas.
    pub fn definir(&self, chave: &str, valor: &str) -> std::io::Result<()> {
        let caminho = config_path();
        let atual = std::fs::read_to_string(&caminho).unwrap_or_default();
        let mut linhas: Vec<String> = atual.lines().map(String::from).collect();
        let mut escreveu = false;
        for linha in linhas.iter_mut() {
            let sem_comentario = linha.split('#').next().unwrap_or("").trim();
            let Some((nome, _)) = sem_comentario.split_once('=') else {
                continue;
            };
            if nome.trim() != chave {
                continue;
            }
            let sufixo = linha
                .find('#')
                .map(|i| format!("  {}", &linha[i..]))
                .unwrap_or_default();
            *linha = format!("{:<10}= {valor}{sufixo}", chave);
            escreveu = true;
            break;
        }
        if !escreveu {
            linhas.push(format!("{chave} = {valor}"));
        }
        if let Some(pai) = caminho.parent() {
            std::fs::create_dir_all(pai)?;
        }
        std::fs::write(&caminho, linhas.join("\n") + "\n")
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

/// Escreve o `config.toml` inteiro a partir de um `Config`, preservando os
/// comentários existentes linha a linha (as chaves conhecidas são trocadas no
/// lugar; as desconhecidas ficam). É o caminho que a janela de ajustes usa.
pub fn salvar(cfg: &Config) -> std::io::Result<()> {
    let caminho = config_path();
    let atual = std::fs::read_to_string(&caminho).unwrap_or_default();
    let mut valores: Vec<(&str, String)> = vec![
        ("model", format!("\"{}\"", cfg.model.display())),
        ("language", format!("\"{}\"", cfg.language)),
        ("threads", cfg.threads.to_string()),
        ("key", format!("\"{}\"", cfg.key)),
        (
            "mode",
            format!(
                "\"{}\"",
                if cfg.mode == Mode::Hold { "hold" } else { "toggle" }
            ),
        ),
        ("key2", format!("\"{}\"", cfg.key2)),
        (
            "mode2",
            format!(
                "\"{}\"",
                if cfg.mode2 == Mode::Hold { "hold" } else { "toggle" }
            ),
        ),
        (
            "paste",
            format!(
                "\"{}\"",
                match cfg.paste {
                    PasteMode::Clipboard => "clipboard",
                    PasteMode::Type => "type",
                    PasteMode::None => "none",
                }
            ),
        ),
        ("sound", cfg.sound.to_string()),
        ("mic", format!("\"{}\"", cfg.microphone)),
        ("gaia_url", format!("\"{}\"", cfg.gaia_url)),
        ("gaia_token", format!("\"{}\"", cfg.gaia_token)),
    ];
    let mut linhas: Vec<String> = atual.lines().map(String::from).collect();
    if linhas.is_empty() {
        linhas = exemplo_texto(&cfg.model).lines().map(String::from).collect();
    }
    for (chave, valor) in valores.drain(..) {
        let mut achou = false;
        for linha in linhas.iter_mut() {
            let sem_comentario = linha.split('#').next().unwrap_or("").trim();
            let Some((nome, _)) = sem_comentario.split_once('=') else {
                continue;
            };
            if nome.trim() != chave {
                continue;
            }
            let sufixo = linha
                .find('#')
                .map(|i| format!("  {}", &linha[i..]))
                .unwrap_or_default();
            *linha = format!("{:<10}= {valor}{sufixo}", chave);
            achou = true;
            break;
        }
        if !achou {
            linhas.push(format!("{chave:<10}= {valor}"));
        }
    }
    if let Some(pai) = caminho.parent() {
        std::fs::create_dir_all(pai)?;
    }
    std::fs::write(&caminho, linhas.join("\n") + "\n")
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
    let texto = exemplo_texto(&default_model_path());
    std::fs::write(&caminho, texto)?;
    Ok(caminho)
}

fn exemplo_texto(modelo: &std::path::Path) -> String {
    format!(
        r#"# ditar — segure a tecla, fale, o texto cai onde o cursor estiver.
# Este arquivo é opcional: o app abre com os valores abaixo. Mudar pelo menu
# do Ditar é mais fácil; editar aqui vale depois de "Reiniciar o ditado".
modelo_ou_model = "{}"

# Tecla principal: option_right | option_left | cmd_right | ctrl_right | fn |
# shift_left | caps_lock | f5 | f6 | f8 | f13 | f14 | page_down | page_up |
# home | end | escape — ou keycode:0x4A, para o teclado inteiro.
# O menu (Tecla do ditado > Escolher tecla…) grava qualquer uma sem você editar
# nada: clique e aperte a tecla.
key       = "option_right"
# hold = segura enquanto fala (padrão); toggle = aperta para começar/parar
mode      = "hold"

# Segunda tecla, com modo próprio. As duas funcionam ao mesmo tempo.
# option_left em toggle: aperta uma vez, fala, aperta de novo para parar.
# A Option DIREITA continua sendo o modificador (Option+e para acento sai com a
# mão direita, então não dispara o ditado). Em teclado externo, F13/F14 são
# melhores: não são modificador nenhum.
# Deixe key2 = "" para desligar.
key2      = "option_left"
mode2     = "toggle"

# clipboard = copia e cola (padrão); type = digita; none = não entrega
paste     = "clipboard"

# Microfone pelo id do CoreAudio (o menu do Ditar preenche). Vazio = o padrão
# do sistema; escolher um id aqui também desliga o DITAR_FAKE_MIC.
mic       = ""

# Bipes curtos ao começar/terminar a captura.
sound     = true

# Opcional: manda o texto também para o `gaia serve` (sem TLS; use o
# tailnet/IP local). Vazio = desligado.
gaia_url   = ""
gaia_token = ""
"#,
        modelo.display()
    )
    .replace("modelo_ou_model", "model")
}
