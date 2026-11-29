//! Grava 4 s do microfone e mostra o pico/RMS, para confirmar permissao.
//! Rode com um som tocando (ou fale) — sem permissao o macOS entrega zeros.

fn main() {
    let rec = match ditar::audio::Recorder::start() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("mic: {}", e.0);
            return;
        }
    };
    println!("gravando em {} Hz por 4 s ...", rec.sample_rate());
    std::thread::sleep(std::time::Duration::from_secs(4));
    let audio = rec.stop();
    let pico = audio.iter().fold(0f32, |a, s| a.max(s.abs()));
    let rms = (audio.iter().map(|s| s * s).sum::<f32>() / audio.len().max(1) as f32).sqrt();
    println!(
        "{} amostras @16k ({:.2}s) pico={pico:.4} rms={rms:.4}",
        audio.len(),
        audio.len() as f32 / 16000.0
    );
    if pico < 0.001 {
        println!("silencio total: provavel falta de permissao de Microfone para este binario");
    }
}
