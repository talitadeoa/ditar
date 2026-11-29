//! `ditar`: ditado global para macOS usando Whisper local (whisper.cpp).
//!
//! Duas formas de usar:
//!
//! * `ditar` — daemon: instala o atalho (Option direita por padrao), segura a
//!   tecla para falar, o texto e colado no app em foco.
//! * `ditar --once` / `ditar --file x.wav` — um turno e sai (sem atalho, bom
//!   para testar o modelo e o microfone).
//!
//! Ver `README.md` para o passo de permissoes do macOS.

use std::path::PathBuf;

use ditar::audio;
use ditar::config::{self, Config, PasteMode};
use ditar::{gaia, hotkey, paste, whisper};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut cfg = Config::load();
    let mut uma_vez = false;
    let mut arquivo: Option<PathBuf> = None;
    let mut setup = false;
    let mut salvar: Option<PathBuf> = None;
    let mut audio_ctx: Option<i32> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--once" => uma_vez = true,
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
            "--setup" => setup = true,
            "--verbose" | "-v" => cfg.verbose = true,
            "--model" => {
                let Some(valor) = args.get(i + 1) else {
                    eprintln!("ditar: --model precisa de um caminho");
                    std::process::exit(2);
                };
                cfg.model = config::expand(valor);
                i += 1;
            }
            "--language" | "--idioma" => {
                let Some(valor) = args.get(i + 1) else {
                    eprintln!("ditar: --language precisa de um codigo (pt, en, ...)");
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
            "--audio-ctx" => {
                let Some(valor) = args.get(i + 1) else {
                    eprintln!("ditar: --audio-ctx precisa de um numero de frames (ex.: 512)");
                    std::process::exit(2);
                };
                audio_ctx = valor.parse::<i32>().ok();
                i += 1;
            }
            "--no-sound" => cfg.sound = false,
            "--toggle" => cfg.mode = config::Mode::Toggle,
            "--hold" => cfg.mode = config::Mode::Hold,
            "--key2" => {
                let Some(valor) = args.get(i + 1) else {
                    eprintln!("ditar: --key2 precisa de uma tecla");
                    std::process::exit(2);
                };
                cfg.key2 = valor.clone();
                cfg.mode2 = if matches!(
                    valor.as_str(),
                    "option_right" | "option_left" | "cmd_right" | "ctrl_right" | "fn"
                ) {
                    config::Mode::Hold
                } else {
                    config::Mode::Toggle
                };
                i += 1;
            }
            "--no-key2" => cfg.key2 = String::new(),
            "--type" => cfg.paste = PasteMode::Type,
            "--clipboard" => cfg.paste = PasteMode::Clipboard,
            "--no-paste" => cfg.paste = PasteMode::None,
            "--help" | "-h" => {
                uso();
                return;
            }
            "--version" | "-V" => {
                println!("ditar {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            outro => {
                eprintln!("ditar: argumento desconhecido: {outro}");
                uso();
                std::process::exit(2);
            }
        }
        i += 1;
    }
    args.clear();

    if setup {
        if let Err(e) = config::write_example() {
            eprintln!("ditar: {e}");
            std::process::exit(1);
        }
        println!("ditar: config em {}", config::config_path().display());
        println!("ditar: modelo esperado em {}", cfg.model.display());
        if !cfg.model.is_file() {
            println!(
                "ditar: baixe o modelo com\n  mkdir -p \"$(dirname {})\"\n  \
                 curl -L -o {} \\\n    \
                 https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin",
                cfg.model.display(),
                cfg.model.display()
            );
        }
        return;
    }

    let t0 = std::time::Instant::now();
    let motor = match whisper::Transcriber::new(&cfg.model, &cfg.language, cfg.threads) {
        Ok(m) => m.with_audio_ctx(audio_ctx),
        Err(e) => {
            eprintln!("ditar: {e}");
            std::process::exit(1);
        }
    };

    if cfg.verbose {
        eprintln!("ditar: modelo carregado em {:?}", t0.elapsed());
    }
    if uma_vez {
        let audio = match arquivo {
            Some(caminho) => match audio::read_wav(&caminho) {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("ditar: {e}");
                    std::process::exit(1);
                }
            },
            None => {
                println!("ditar: fale (Ctrl+C para cancelar) ...");
                let rec = match audio::Recorder::start() {
                    Ok(r) => r,
                    Err(e) => {
                        eprintln!("ditar: {e}");
                        std::process::exit(1);
                    }
                };
                // 3 s de espera + 8 s de teto: `--once` e para testar, nao para
                // ditado longo (para isso existe o atalho com VAD/tecla).
                std::thread::sleep(std::time::Duration::from_secs(3));
                rec.stop()
            }
        };
        if let Some(caminho) = salvar {
            if let Err(e) = audio::write_wav(&caminho, &audio) {
                eprintln!("ditar: {e}");
            }
        }
        let t1 = std::time::Instant::now();
        let resultado = motor.transcribe(&audio);
        if cfg.verbose {
            eprintln!("ditar: transcrito em {:?}", t1.elapsed());
        }
        match resultado {
            Ok(texto) if texto.is_empty() => {
                println!("ditar: (nada reconhecido)");
            }
            Ok(texto) => {
                println!("{texto}");
                if let Err(e) = paste::deliver(&texto, cfg.paste) {
                    eprintln!("ditar: {e}");
                }
                if !cfg.gaia_url.is_empty() {
                    let _ = gaia::enviar(&cfg, &texto);
                }
            }
            Err(e) => {
                eprintln!("ditar: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    let motor = std::sync::Arc::new(std::sync::Mutex::new(motor));
    if let Err(e) = hotkey::run(cfg, motor) {
        eprintln!("ditar: {e}");
        std::process::exit(1);
    }
}

fn uso() {
    println!(
        "ditar {}\n\
         \n\
         Uso:\n  \
         ditar                 daemon: atalho global (Option direita), cola no app em foco\n  \
         ditar --once          grava 3 s e transcreve (teste do microfone)\n  \
         ditar --file f.wav    transcreve um WAV (16/24/32 bits ou float)\n  \
         ditar --setup         cria ~/.config/ditar/config.toml\n\
         \n\
         Opcoes:\n  \
         --model PATH     modelo ggml (padrao: ~/.local/share/ditar/models/ggml-base-q5_1.bin)\n  \
         --language pt    idioma (padrao: pt)\n  \
         --key option_right|option_left|cmd_right|ctrl_right|fn|f5|f6|f8|f13|f14\n  \
         --toggle         key em toggle (aperta para comecar/parar)\n  \
         --hold           key em hold (segura para falar) — padrao\n  \
         --key2 TECLA     segunda tecla (padrao: option_left em toggle)\n  \
         --no-key2        desliga a segunda tecla\n  \
         --type           digita o texto em vez de colar\n  \
         --clipboard      cola via clipboard (padrao)\n  \
         --no-paste       nao entrega nada (so imprime)\n  \
         --no-sound       sem bipes de inicio/fim\n  \
         --audio-ctx N    frames do encoder (padrao: calculado do audio)\n  \
         -v, --verbose    mostra o que esta acontecendo\n",
        env!("CARGO_PKG_VERSION")
    );
}
