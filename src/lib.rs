//! Biblioteca interna do `ditar`.
//!
//! O mesmo binário é o app de barra de menu (`NSStatusItem`) **e** o daemon:
//! event tap, microfone e Whisper rodam neste processo. É o que faz o TCC
//! (privacidade do macOS) conceder as permissões ao Ditar — antes o pedido
//! saía do Terminal ou de um binário de `target/release/examples`, e a
//! permissão ia para o Terminal (ou para o nome do exemplo).

pub mod app;
pub mod audio;
pub mod autoteste;
pub mod captura;
pub mod config;
pub mod diagnostico;
pub mod estado;
pub mod eventos;
pub mod gaia;
pub mod hotkey;
pub mod instalar;
pub mod paste;
pub mod permissoes;
pub mod som;
pub mod teclas;
pub mod whisper;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use config::Config;
use whisper::{Transcriber, Shared};

/// O modelo é carregado uma vez e reaproveitado por todos os ditados.
static MOTOR: OnceLock<Shared> = OnceLock::new();
/// O event tap está aberto? (só um por processo)
static ATALHO_ATIVO: AtomicBool = AtomicBool::new(false);
/// Uma tentativa de abrir o tap falhou por falta de permissão? O timer da UI
/// tenta de novo quando o usuário libera em Ajustes.
static FALHOU_PERMISSAO: AtomicBool = AtomicBool::new(false);

pub fn atalho_ativo() -> bool {
    ATALHO_ATIVO.load(Ordering::SeqCst)
}

/// Sobe o modelo e o atalho. Chamado uma vez, do `applicationDidFinishLaunching`.
pub fn iniciar(estado: Arc<estado::Estado>) {
    if MOTOR.get().is_some() {
        return;
    }
    estado.definir(estado::Status::Iniciando);
    let mut cfg = estado.config();

    // Primeiro uso: o app baixa o modelo sozinho em vez de mandar o usuário
    // para o terminal.
    if !cfg.model.is_file() {
        let nome = cfg
            .model
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "ggml-base-q5_1.bin".into());
        estado.definir(estado::Status::Baixando(nome.clone()));
        match diagnostico::garantir_modelo(&nome) {
            Ok(caminho) => {
                cfg.model = caminho.clone();
                estado.trocar_config(cfg.clone());
                let _ = config::salvar(&cfg);
            }
            Err(e) => {
                estado.erro(format!("modelo: {e}"));
                return;
            }
        }
    }

    if cfg.verbose {
        eprintln!("ditar: carregando {}", cfg.model.display());
    }
    match Transcriber::new(&cfg.model, &cfg.language, cfg.threads) {
        Ok(motor) => {
            let _ = MOTOR.set(Arc::new(Mutex::new(motor)));
        }
        Err(e) => {
            estado.erro(e.0);
            return;
        }
    }
    abrir_atalho(&estado);
}

/// Abre (ou tenta abrir) o event tap. Idempotente: com o tap já aberto, não
/// faz nada. É chamado de novo pelo timer da UI quando o usuário libera
/// "Monitoramento de Entrada" sem reiniciar o app.
pub fn abrir_atalho(estado: &Arc<estado::Estado>) {
    if atalho_ativo() {
        return;
    }
    let Some(motor) = MOTOR.get().cloned() else {
        return;
    };
    let cfg = estado.config();
    match hotkey::abrir(cfg, motor) {
        Ok(()) => {
            ATALHO_ATIVO.store(true, Ordering::SeqCst);
            FALHOU_PERMISSAO.store(false, Ordering::SeqCst);
            if !permissoes::acessibilidade_liberada() {
                estado.definir(estado::Status::Pronto);
                eventos::erro(
                    "Monitoramento ok, mas falta Acessibilidade: o texto fica no clipboard",
                );
            }
        }
        Err(e) => {
            // Só insistimos quando o motivo é permissão (tem solução em
            // Ajustes). Outro erro é bug e não melhora com retry.
            if !permissoes::entrada_liberada() {
                FALHOU_PERMISSAO.store(true, Ordering::SeqCst);
            }
            estado.erro(e);
        }
    }
}

/// Chamado pelo timer da UI: dá uma nova chance ao atalho quando a permissão
/// acabou de ser liberada.
pub fn tentar_de_novo(estado: &Arc<estado::Estado>) {
    if atalho_ativo() || !FALHOU_PERMISSAO.load(Ordering::SeqCst) {
        return;
    }
    if permissoes::entrada_liberada() {
        abrir_atalho(estado);
    }
}

/// Recarrega a config do disco, do jeito que "Reiniciar o ditado" faz, e
/// aplica no tap já aberto.
///
/// O tap **não** é reaberto: o menu acabou de gravar a config; aqui as teclas
/// que ele compara são refeitas no lugar e a troca vale na hora (antes, cada
/// clique no menu custava um relaunch e ~1 s recarregando o modelo).
///
/// Microfone novo entra na próxima captura (o `Recorder` é aberto em
/// `hotkey::iniciar`), então também não precisa reabrir nada.
pub fn trocar(cfg: &Config) {
    if let Some(estado) = estado::global() {
        estado.trocar_config(cfg.clone());
    }
    if atalho_ativo() {
        if let Some(descricao) = hotkey::trocar_teclas(cfg) {
            eventos::atalho(&descricao);
        }
    } else if let Some(estado) = estado::global() {
        // Sem tap aberto não há o que trocar: o próximo `abrir_atalho` já
        // nasce com a config nova.
        abrir_atalho(&estado);
    }
    eventos::ocioso();
}

/// Reabre o app (recarrega config e modelo).
///
/// Tem que ser "mate o que está rodando e abra de novo", não "suba outro":
/// um segundo processo fica com o ícone duplicado na barra, dois event taps
/// disputando a mesma tecla e o dobro de memória. O `open -a` sozinho também
/// não resolve — o LaunchServices só ativa o app que já está aberto.
pub fn reiniciar() {
    ATALHO_ATIVO.store(false, Ordering::SeqCst);
    let exe = std::env::current_exe().ok();
    let no_bundle = exe
        .as_ref()
        .map(|e| e.starts_with(diagnostico::APP))
        .unwrap_or(false);

    // Encerra as outras instâncias do Ditar (a nossa inclusive, se formos o app).
    let mut esperou = 0;
    for pid in instancias() {
        if pid == std::process::id() {
            continue;
        }
        unsafe { libc::kill(pid as i32, libc::SIGTERM) };
        while esperou < 20 && existe(pid) {
            std::thread::sleep(std::time::Duration::from_millis(100));
            esperou += 1;
        }
    }

    // Sobe de novo pelo bundle (o caminho que o TCC conhece).
    if no_bundle {
        let _ = std::process::Command::new("/usr/bin/open")
            .args(["-a", diagnostico::APP])
            .status();
    } else if let Some(exe) = exe {
        let _ = std::process::Command::new(exe).spawn();
    }
    std::thread::sleep(std::time::Duration::from_millis(400));
    std::process::exit(0);
}

/// PIDs do Ditar rodando (bundle ou cópia em `target/release`).
fn instancias() -> Vec<u32> {
    let saida = std::process::Command::new("/usr/bin/pgrep")
        .arg("-f")
        .arg("MacOS/ditar")
        .output();
    let mut pids = Vec::new();
    if let Ok(saida) = saida {
        for linha in String::from_utf8_lossy(&saida.stdout).lines() {
            if let Ok(pid) = linha.trim().parse::<u32>() {
                pids.push(pid);
            }
        }
    }
    pids
}

fn existe(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

/// Encerramento: o `NSApplication` já vai sair; nada a fazer além de deixar o
/// tap cair com o processo.
pub fn parar() {
    ATALHO_ATIVO.store(false, Ordering::SeqCst);
}

/// `ditar --check`: diagnóstico legível, com o que fazer em cada item que
/// falhou. Sai com código 1 se algo obrigatório falta (serve para script).
pub fn diagnostico_cli(cfg: &Config) {
    let itens = diagnostico::verificar(cfg);
    println!("ditar {} — diagnóstico\n", env!("CARGO_PKG_VERSION"));
    for item in &itens {
        println!("{}", item.linha());
    }
    let faltando: Vec<_> = itens.iter().filter(|i| !i.ok && !i.opcional).collect();
    if faltando.is_empty() {
        println!("\nTudo pronto. Segure a tecla do atalho e fale.");
        return;
    }
    println!("\nPra resolver:");
    for item in faltando {
        println!("  {}: {}", item.nome, item.conserto);
    }
    std::process::exit(1);
}
