//! Diagnostico do ambiente: o que esta instalado, o que falta, o que o macOS
//! esta bloqueando.
//!
//! Existe porque 90% dos "nao funcionou" do `ditar` sao uma de tres coisas:
//! modelo ausente, permissao de Microfone/Acessibilidade/Monitoramento de
//! Entrada negada, ou daemon que nao esta rodando. Cada uma falha **em
//! silencio** no macOS, entao o diagnostico tem que ser explicito.

use std::path::{Path, PathBuf};

use crate::config::{self, Config};

/// Nome do bundle que o `install.sh` cria em `/Applications`.
pub const APP: &str = "/Applications/Ditar.app";
pub const BINARIO_APP: &str = "/Applications/Ditar.app/Contents/MacOS/ditar";
pub const MODELOS: &str = "~/.local/share/ditar/models";

/// Um item verificado, com o comando que resolve.
#[derive(Debug, Clone)]
pub struct Item {
    pub ok: bool,
    pub nome: &'static str,
    pub detalhe: String,
    /// O que fazer quando `ok == false` (vazio quando ja esta ok).
    pub conserto: String,
    /// `true` quando o item e opcional (nao bloqueia o ditado).
    pub opcional: bool,
}

impl Item {
    pub fn novo(ok: bool, nome: &'static str, detalhe: impl Into<String>) -> Self {
        Self {
            ok,
            nome,
            detalhe: detalhe.into(),
            conserto: String::new(),
            opcional: false,
        }
    }

    pub fn conserto(mut self, cmd: impl Into<String>) -> Self {
        self.conserto = cmd.into();
        self
    }

    pub fn opcional(mut self) -> Self {
        self.opcional = true;
        self
    }

    /// `[ok] Modelo   ...` — o formato que o `--check` imprime e a UI mostra.
    pub fn linha(&self) -> String {
        let marca = if self.ok {
            "ok  "
        } else if self.opcional {
            "--  "
        } else {
            "FALTA"
        };
        format!("[{marca}] {:<22} {}", self.nome, self.detalhe)
    }
}

/// Barra de progresso minima para o terminal (o download do modelo leva
/// minutos em conexao lenta e o `curl` nao esta disponivel dentro do crate).
pub fn baixar(url: &str, destino: &Path) -> Result<(), String> {
    if let Some(pai) = destino.parent() {
        std::fs::create_dir_all(pai).map_err(|e| format!("criar {}: {e}", pai.display()))?;
    }
    // Download em `.part` e rename no fim: um download interrompido nao deixa
    // um modelo truncado que so falha na hora de transcrever.
    let temp = destino.with_extension("part");
    let saida = std::process::Command::new("curl")
        .arg("-fL")
        .arg("--progress-bar")
        .arg("-o")
        .arg(&temp)
        .arg(url)
        .status()
        .map_err(|e| format!("curl: {e}"))?;
    if !saida.success() {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("download falhou ({saida})"));
    }
    std::fs::rename(&temp, destino).map_err(|e| format!("renomear: {e}"))?;
    Ok(())
}

/// Modelos conhecidos, com URL e tamanho aproximado em MB.
pub const CATALOGO: &[(&str, u64)] = &[
    ("ggml-base-q5_1.bin", 60),
    ("ggml-small-q5_1.bin", 190),
    ("ggml-small.bin", 490),
];

pub fn url_modelo(nome: &str) -> String {
    format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{nome}")
}

pub fn dir_modelos() -> PathBuf {
    config::expand(MODELOS)
}

/// Baixa (ou confirma) o modelo padrao. Devolve o caminho final.
pub fn garantir_modelo(padrao: &str) -> Result<PathBuf, String> {
    let dir = dir_modelos();
    let destino = dir.join(padrao);
    if destino.is_file() {
        return Ok(destino);
    }
    println!("ditar: baixando {padrao} para {}", destino.display());
    baixar(&url_modelo(padrao), &destino)?;
    Ok(destino)
}

/// Roda o diagnostico inteiro. `cfg` vem do arquivo de config (ou do padrao).
pub fn verificar(cfg: &Config) -> Vec<Item> {
    let mut itens = Vec::new();
    let caminho_bin = binario_atual();

    // 1) De onde o binário roda? A permissão do macOS é dada ao **app**
    // (`br.com.ditar` + caminho). Um binário solto em `target/release` não tem
    // permissão nenhuma e não sobrevive a um restart — é o que fazia o TCC
    // listar `perm_probe` e `ditar` três vezes.
    let instalado = caminho_bin.starts_with(APP);
    itens.push(
        if instalado {
            Item::novo(true, "Aplicativo", format!("{}", caminho_bin.display()))
        } else {
            Item::novo(false, "Aplicativo", format!("rodando de {}", caminho_bin.display()))
                .conserto("abrir /Applications/Ditar.app (o binário precisa estar no bundle)")
        },
    );

    // 2) modelo
    let modelo_ok = cfg.model.is_file();
    itens.push(
        if modelo_ok {
            let mb = std::fs::metadata(&cfg.model)
                .map(|m| m.len() / (1024 * 1024))
                .unwrap_or(0);
            Item::novo(true, "Modelo", format!("{} ({mb} MB)", cfg.model.display()))
        } else {
            Item::novo(false, "Modelo", format!("ausente: {}", cfg.model.display()))
                .conserto("ditar --download (ou abra o app: ele baixa sozinho)")
        },
    );

    // 3) permissões — só preflight, sem acender o microfone a cada checagem.
    let p = crate::permissoes::estado();
    let microfones = crate::audio::microfones();
    let escolhido = cfg.microphone.trim();
    let em_uso = if escolhido.is_empty() {
        microfones
            .iter()
            .find(|m| m.padrao)
            .map(|m| format!("{} (padrão do sistema)", m.nome))
    } else {
        microfones
            .iter()
            .find(|m| m.id == escolhido)
            .map(|m| m.nome.clone())
    };
    itens.push(
        if p.microfone {
            let detalhe = match &em_uso {
                Some(nome) => format!("autorizado · entrada: {nome}"),
                None => "autorizado · aparelho escolhido fora do ar, usando o padrão".to_string(),
            };
            Item::novo(true, "Microfone", detalhe)
        } else {
            Item::novo(false, "Microfone", "não autorizado")
                .conserto("menu do Ditar > Microfone (abre Ajustes > Privacidade)")
        },
    );
    itens.push(
        if p.acessibilidade {
            Item::novo(true, "Acessibilidade", "pode colar no app em foco")
        } else {
            Item::novo(false, "Acessibilidade", "o Cmd+V é descartado em silêncio")
                .conserto("menu do Ditar > Acessibilidade (abre Ajustes > Privacidade)")
        },
    );
    itens.push(
        if p.entrada {
            Item::novo(true, "Monitoramento de Entrada", "pode ver o atalho")
        } else {
            Item::novo(false, "Monitoramento de Entrada", "o atalho não dispara")
                .conserto("menu do Ditar > Monitoramento de Entrada")
        },
    );

    // 4) início no login: agora é item de login do macOS (SMAppService),
    // registrado pelo próprio app — não um plist de launchd escrito à mão.
    let login = crate::instalar::inicio_no_login_ativo();
    let precisa_aprovacao = crate::instalar::precisa_aprovacao();
    itens.push(
        if login {
            Item::novo(true, "Inicia no login", "registrado nos itens de login")
        } else if precisa_aprovacao {
            Item::novo(false, "Inicia no login", "falta aprovar em Itens de Login")
                .conserto("Ajustes > Geral > Itens de Login > permitir Ditar")
                .opcional()
        } else {
            Item::novo(false, "Inicia no login", "não configurado")
                .conserto("menu do Ditar > Abrir no login")
                .opcional()
        },
    );

    // 5) daemon rodando
    let rodando = daemon_rodando();
    itens.push(
        if rodando {
            Item::novo(true, "Daemon", "ditar esta no ar")
        } else {
            Item::novo(false, "Daemon", "ditar nao esta rodando")
                .conserto("abrir /Applications/Ditar.app (o app é o daemon)")
        },
    );

    // 6) opcional: Gaia
    if !cfg.gaia_url.is_empty() {
        let alcanca = alcancavel(&cfg.gaia_url);
        itens.push(
            if alcanca {
                Item::novo(true, "Ponte com a Gaia", cfg.gaia_url.clone())
            } else {
                Item::novo(false, "Ponte com a Gaia", format!("sem resposta: {}", cfg.gaia_url))
                    .conserto("verifique gaia_url/gaia_token em ~/.config/ditar/config.toml")
                    .opcional()
            },
        );
    }
    itens
}

/// `true` quando todos os itens obrigatorios estao ok.
pub fn tudo_ok(itens: &[Item]) -> bool {
    itens.iter().all(|i| i.ok || i.opcional)
}

/// Caminho do binario em execucao (resolvido, para comparar com o bundle).
pub fn binario_atual() -> PathBuf {
    std::env::current_exe()
        .map(|p| p.canonicalize().unwrap_or(p))
        .unwrap_or_else(|_| PathBuf::from("/usr/local/bin/ditar"))
}

fn daemon_rodando() -> bool {
    // O app e o daemon são o mesmo processo: basta haver um
    // `Ditar.app/Contents/MacOS/ditar` vivo.
    std::process::Command::new("pgrep")
        .arg("-f")
        .arg("/Applications/Ditar.app/Contents/MacOS/ditar")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn alcancavel(url: &str) -> bool {
    // Sem cliente HTTP: um HEAD cru em TCP ja diz se o host/porta respondem.
    let resto = url
        .trim_start_matches("http://")
        .trim_start_matches("https://");
    let host_porta = resto.split('/').next().unwrap_or("");
    if host_porta.is_empty() {
        return false;
    }
    let porta = if let Some((_, p)) = host_porta.split_once(':') {
        p.parse::<u16>().unwrap_or(80)
    } else {
        80
    };
    let host = host_porta.split(':').next().unwrap_or("");
    std::net::TcpStream::connect_timeout(
        &match host.parse() {
            Ok(ip) => std::net::SocketAddr::new(ip, porta),
            Err(_) => return false,
        },
        std::time::Duration::from_millis(600),
    )
    .is_ok()
}
