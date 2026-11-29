//! Testa a entrega do texto no app em foco sem microfone:
//! `cargo run --release --example paste_probe -- "texto com acento" clipboard`

use ditar::config::PasteMode;
use ditar::paste;

fn main() {
    let texto = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "texto de teste".into());
    let modo = match std::env::args().nth(2).as_deref() {
        Some("type") => PasteMode::Type,
        _ => PasteMode::Clipboard,
    };
    eprintln!("AXIsProcessTrusted={:?}", paste::confiavel());
    let antes = paste::Clipboard::ler();
    eprintln!(
        "antes={:?}",
        antes.as_deref().map(|s| &s[..s.len().min(20)])
    );
    match paste::deliver(&texto, modo) {
        Ok(()) => println!("entregue: {texto}"),
        Err(e) => println!("falhou: {e}"),
    }
    paste::checar_acessibilidade();
    let depois = paste::Clipboard::ler();
    println!("clipboard preservado: {}", antes == depois);
}
