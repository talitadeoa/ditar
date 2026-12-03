//! `ditar`: ditado global para macOS com Whisper local.
//!
//! Rodar sem argumentos (ou pelo Finder, dentro do `Ditar.app`) abre o app de
//! barra de menu — que também é o daemon. Os subcomandos existem para
//! diagnóstico e para quem quiser usar pelo terminal:
//!
//! ```text
//! ditar                 app + atalho (é o que o Ditar.app faz)
//! ditar --check         diagnóstico do ambiente
//! ditar --once          grava 3 s e transcreve
//! ditar --file fala.wav transcreve um WAV
//! ditar --setup         cria o config.toml e baixa o modelo
//! ```

use std::path::PathBuf;

use ditar::audio;
use ditar::config::{self, Config, PasteMode};
use ditar::{diagnostico, estado, eventos, gaia, paste, whisper};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut cfg = Config::load();
    let mut uma_vez = false;
    let mut arquivo: Option<PathBuf> = None;
    let mut salvar: Option<PathBuf> = None;
    let mut audio_ctx: Option<i32> = None;
    let mut baixar: Option<String> = None;
    let mut setup = false;
    let mut sem_ui = false;
    let mut i = 0;

    while i < args.len() {
        match args[i].as_str() {
            // O bundle abre o app sem argumento; `--ui` é o mesmo caminho e
            // existe para quem chamar explicitamente (e para o `reiniciar`).
            "--ui" => {}
            "--cli" | "--headless" => sem_ui = true,
            "--once" => uma_vez = true,
            "--check" | "--doctor" => {
                ditar::diagnostico_cli(&cfg);
                return;
            }
            "--permissoes" | "--trust" => {
                // Aberto como app, o macOS mostra os diálogos com o nome
                // Ditar. Pelo Terminal, funciona também (a permissão fica com
                // o Ditar se o processo tiver bundle).
                ditar::permissoes::pedir(ditar::permissoes::Qual::Tudo);
                let estado = ditar::permissoes::estado();
                imprimir_permissoes(estado);
                return;
            }
            "--setup" => setup = true,
            "--mics" | "--microfones" => {
                let microfones = ditar::audio::microfones();
                if microfones.is_empty() {
                    println!("ditar: nenhum microfone de entrada encontrado");
                    std::process::exit(1);
                }
                println!("ditar — microfones de entrada\n");
                for mic in &microfones {
                    let marcas = [
                        if mic.id == cfg.microphone.trim() { "← escolhido" } else { "" },
                        if mic.padrao { "(padrão do sistema)" } else { "" },
                    ]
                    .into_iter()
                    .filter(|m| !m.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                    println!("  {:<40} {marcas}", mic.nome);
                    println!("  {:<40} {}", "", mic.id);
                }
                return;
            }
            "--download" => {
                let padrao = args
                    .get(i + 1)
                    .filter(|v| !v.starts_with('-'))
                    .cloned()
                    .unwrap_or_else(|| "ggml-base-q5_1.bin".to_string());
                if args.get(i + 1).map(|v| !v.starts_with('-')).unwrap_or(false) {
                    i += 1;
                }
                baixar = Some(padrao);
            }
            "--file" => {
                let Some(valor) = args.get(i + 1) else {
                    eprintln!("ditar: --file precisa de um caminho .wav");
                    std::process::exit(2);
                };
                arquivo = Some(PathBuf::from(valor));
                uma_vez = true;
                i += 1;
            }
            "--save" => {
                let Some(valor) = args.get(i + 1) else {
                    eprintln!("ditar: --save precisa de um caminho .wav");
                    std::process::exit(2);
                };
                salvar = Some(PathBuf::from(valor));
                i += 1;
            }
            "--verbose" | "-v" => cfg.verbose = true,
            "--model" | "--modelo" => {
                let Some(valor) = args.get(i + 1) else {
                    eprintln!("ditar: --model precisa de um caminho");
                    std::process::exit(2);
                };
                cfg.model = config::expand(valor);
                i += 1;
            }
            "--language" | "--idioma" => {
                let Some(valor) = args.get(i + 1) else {
                    eprintln!("ditar: --language precisa de um código (pt, en, ...)");
                    std::process::exit(2);
                };
                cfg.language = valor.clone();
                i += 1;
            }
            "--key" => {
                let Some(valor) = args.get(i + 1) else {
                    eprintln!("ditar: --key precisa de uma tecla");
                    std::process::exit(2);
                };
                cfg.key = valor.clone();
                i += 1;
            }
            "--key2" => {
                let Some(valor) = args.get(i + 1) else {
                    eprintln!("ditar: --key2 precisa de uma tecla");
                    std::process::exit(2);
                };
                cfg.key2 = valor.clone();
                cfg.mode2 = if ditar::teclas::modificador(valor) {
                    config::Mode::Hold
                } else {
                    config::Mode::Toggle
                };
                i += 1;
            }
            // Id do CoreAudio (o `--mics` mostra). Vazio = padrao do sistema.
            "--mic" | "--microfone" => {
                let Some(valor) = args.get(i + 1) else {
                    eprintln!("ditar: --mic precisa do id do aparelho (veja `ditar --mics`)");
                    std::process::exit(2);
                };
                cfg.microphone = valor.clone();
                i += 1;
            }
            "--no-key2" => cfg.key2 = String::new(),
            "--toggle" => cfg.mode = config::Mode::Toggle,
            "--hold" => cfg.mode = config::Mode::Hold,
            "--type" => cfg.paste = PasteMode::Type,
            "--clipboard" => cfg.paste = PasteMode::Clipboard,
            "--no-paste" => cfg.paste = PasteMode::None,
            "--no-sound" => cfg.sound = false,
            "--audio-ctx" => {
                let Some(valor) = args.get(i + 1) else {
                    eprintln!("ditar: --audio-ctx precisa de um número de frames");
                    std::process::exit(2);
                };
                audio_ctx = valor.parse::<i32>().ok();
                i += 1;
            }
            // Compatibilidade: estes dois viraram item de login do macOS.
            "--install-agent" => {
                match ditar::instalar::definir_inicio_no_login(true) {
                    Ok(()) => println!("ditar: vai abrir no login (Itens de Login do macOS)"),
                    Err(e) => {
                        eprintln!("ditar: {e}");
                        std::process::exit(1);
                    }
                }
                return;
            }
            "--restart" => {
                ditar::reiniciar();
            }
            // Autoteste do atalho: posta a tecla configurada como se fosse o
            // usuário. Serve para conferir o caminho inteiro (tap -> microfone
            // -> Whisper -> colagem) sem precisar segurar a tecla — e sem
            // criar nenhuma permissão nova: quem posta é o próprio Ditar.
            "--testar" | "--test" => {
                let segundos = args
                    .get(i + 1)
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or(2.0);
                match ditar::autoteste::simular_atalho(&cfg, segundos) {
                    Ok(()) => println!("ditar: atalho simulado por {segundos:.1}s"),
                    Err(e) => {
                        eprintln!("ditar: {e}");
                        std::process::exit(1);
                    }
                }
                return;
            }
            "--help" | "-h" => {
                uso();
                return;
            }
            "--version" | "-V" => {
                println!("ditar {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            outro if outro.starts_with('-') => {
                eprintln!("ditar: argumento desconhecido: {outro}");
                uso();
                std::process::exit(2);
            }
            // Arquivo posicional: `ditar fala.wav`.
            caminho => {
                arquivo = Some(PathBuf::from(caminho));
                uma_vez = true;
            }
        }
        i += 1;
    }

    if let Some(modelo) = baixar {
        match diagnostico::garantir_modelo(&modelo) {
            Ok(caminho) => println!("ditar: modelo em {}", caminho.display()),
            Err(e) => {
                eprintln!("ditar: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if setup {
        match config::write_example() {
            Ok(caminho) => println!("ditar: config em {}", caminho.display()),
            Err(e) => {
                eprintln!("ditar: {e}");
                std::process::exit(1);
            }
        }
        match diagnostico::garantir_modelo("ggml-base-q5_1.bin") {
            Ok(caminho) => println!("ditar: modelo em {}", caminho.display()),
            Err(e) => eprintln!("ditar: modelo: {e}"),
        }
        if ditar::permissoes::estado().completo() {
            println!("ditar: permissões ok — abra o Ditar.app");
        } else {
            println!("ditar: abra o Ditar.app uma vez para liberar as permissões");
        }
        return;
    }

    ditar::eventos::estado(estado::Status::Iniciando);
    let global = estado::instalar(cfg.clone());

    if uma_vez {
        // Caminho de terminal: sem UI, sem atalho.
        let motor = match whisper::Transcriber::new(&cfg.model, &cfg.language, cfg.threads) {
            Ok(m) => m.with_audio_ctx(audio_ctx),
            Err(e) => {
                eprintln!("ditar: {e}");
                std::process::exit(1);
            }
        };
        if let Err(codigo) = rodar_uma_vez(&cfg, motor, arquivo, salvar) {
            std::process::exit(codigo);
        }
        return;
    }

    if sem_ui {
        eprintln!("ditar: --cli sem --once/--file não tem o que fazer (o atalho mora no app)");
        std::process::exit(2);
    }

    // App de barra de menu. `rodar` bloqueia no runloop do AppKit e só volta
    // quando o usuário sai pelo menu.
    ditar::app::rodar(global);
}

fn rodar_uma_vez(
    cfg: &Config,
    motor: whisper::Transcriber,
    arquivo: Option<PathBuf>,
    salvar: Option<PathBuf>,
) -> Result<(), i32> {
    let audio = match arquivo {
        Some(caminho) => match audio::read_wav(&caminho) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("ditar: {e}");
                return Err(1);
            }
        },
        None => {
            println!("ditar: fale (3 s)…");
            let rec = match audio::Recorder::start(&cfg.microphone) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("ditar: {e}");
                    return Err(1);
                }
            };
            std::thread::sleep(std::time::Duration::from_secs(3));
            rec.stop()
        }
    };
    if let Some(caminho) = salvar {
        if let Err(e) = audio::write_wav(&caminho, &audio) {
            eprintln!("ditar: {e}");
        }
    }
    eventos::estado(estado::Status::Transcrevendo);
    match motor.transcribe(&audio) {
        Ok(texto) if texto.is_empty() => {
            println!("ditar: (nada reconhecido)");
            eventos::estado(estado::Status::Pronto);
            Ok(())
        }
        Ok(texto) => {
            println!("{texto}");
            if let Err(e) = paste::deliver(&texto, cfg.paste) {
                eprintln!("ditar: {e}");
            }
            if !cfg.gaia_url.is_empty() {
                let _ = gaia::enviar(cfg, &texto);
            }
            eventos::texto(&texto);
            eventos::estado(estado::Status::Pronto);
            Ok(())
        }
        Err(e) => {
            eprintln!("ditar: {e}");
            Err(1)
        }
    }
}

fn imprimir_permissoes(p: ditar::permissoes::Estado) {
    println!("ditar — permissões");
    for (nome, ok, _) in p.linhas() {
        println!("  {}", ditar::permissoes::linha(nome, ok));
    }
    if p.completo() {
        println!("\nTudo liberado. Abra o Ditar.app.");
    } else {
        println!("\nSem diálogo? Abra o Ditar.app — o macOS mostra os pedidos com o nome Ditar.");
    }
}

fn uso() {
    println!(
        "ditar {}\n\
         \n\
         Uso:\n  \
         ditar                 app de barra de menu (atalho global, é o Ditar.app)\n  \
         ditar --check         diagnóstico: modelo, permissões, microfone\n  \
         ditar --mics          lista os microfones de entrada (e o escolhido)\n  \
         ditar --setup         cria o config e baixa o modelo padrão\n  \
         ditar --download [nome]  baixa um modelo ggml (padrão: base-q5_1)\n  \
         ditar --once          grava 3 s e transcreve (teste do microfone)\n  \
         ditar --file f.wav    transcreve um WAV\n  \
         ditar --permissoes    pede as permissões do macOS\n  \
         ditar --restart       reabre o app (recarrega config e modelo)\n  \
         ditar --testar [s]    simula o atalho (autoteste do caminho inteiro)\n\
         \n\
         Opções:\n  \
         --model PATH     modelo ggml (padrão: ~/.local/share/ditar/models/ggml-base-q5_1.bin)\n  \
         --language pt    idioma (padrão: pt)\n  \
         --key NOME       tecla principal (option_right, page_down, keycode:0x4A…)\n  \
         --hold | --toggle                   modo da tecla principal\n  \
         --key2 TECLA | --no-key2            segunda tecla\n  \
         --clipboard | --type | --no-paste   entrega do texto\n  \
         --mic ID         microfone de entrada (padrão: do sistema)\n  \
         --no-sound       sem bipes\n  \
         --audio-ctx N    frames do encoder (padrão: calculado do áudio)\n  \
         -v, --verbose    mostra o que está acontecendo\n",
        env!("CARGO_PKG_VERSION")
    );
}
