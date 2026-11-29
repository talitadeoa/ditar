//! Bipes opcionais (`NSSound`), para saber que a tecla pegou sem olhar a tela.

//! `afplay` do sistema em vez de `NSSound`: um processo por bipe e barato e
//! nao obriga o binario a linkar AppKit/ObjC so por causa de um "tec".

/// Toca um som de sistema ("Tink" ao comecar, "Pop" ao parar). Falha silenciosa:
/// som e feedback, nao funcionalidade.
pub fn tocar(nome: &str) {
    let caminho = match nome {
        "Tink" => "/System/Library/Sounds/Tink.aiff",
        "Pop" => "/System/Library/Sounds/Pop.aiff",
        _ => "/System/Library/Sounds/Tink.aiff",
    };
    let _ = std::process::Command::new("/usr/bin/afplay")
        .arg(caminho)
        .arg("-v")
        .arg("0.15")
        .spawn();
}

