//! Whisper local (whisper.cpp via whisper-rs).
//!
//! O modelo e carregado uma vez e reaproveitado: carregar o `small` leva ~1 s
//! e e o que separa "apertei e saiu na hora" de "apertei e esperei".

use std::path::Path;
use std::sync::Mutex;

use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::audio::WHISPER_RATE;

pub struct WhisperError(pub String);

impl std::fmt::Display for WhisperError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

pub struct Transcriber {
    ctx: WhisperContext,
    language: String,
    threads: i32,
    /// Teto do encoder em frames de 10 ms (o padrao do whisper.cpp e 1500 =
    /// os 30 s que ele sempre processa). Como o ditado e curto, encurtar aqui
    /// e o maior ganho de velocidade disponivel na CPU.
    audio_ctx: Option<i32>,
}

impl Transcriber {
    pub fn new(modelo: &Path, language: &str, threads: i32) -> Result<Self, WhisperError> {
        if !modelo.is_file() {
            return Err(WhisperError(format!(
                "modelo nao encontrado em {} (baixe com `ditar --setup` ou aponte `model` no config)",
                modelo.display()
            )));
        }
        let mut params = WhisperContextParameters::default();
        // Mac Intel: sem GPU no whisper.cpp; `use_gpu(false)` evita o aviso.
        params.use_gpu(false);
        // Logs do ggml so atrapalham no terminal do agente de launchd.
        whisper_rs::install_logging_hooks();
        let ctx = WhisperContext::new_with_params(modelo, params).map_err(|e| {
            WhisperError(format!(
                "nao foi possivel carregar {}: {e}",
                modelo.display()
            ))
        })?;
        // Contexto do whisper.cpp NAO e `Sync`; um Mutex garante um turno por vez
        // (dois push-to-talk simultaneos seriam impossiveis de qualquer forma).
        Ok(Self {
            ctx,
            language: language.to_string(),
            threads: threads.max(1),
            audio_ctx: None,
        })
    }

    pub fn with_audio_ctx(mut self, frames: Option<i32>) -> Self {
        self.audio_ctx = frames.map(|f| f.clamp(64, 1500));
        self
    }

    pub fn transcribe(&self, audio: &[f32]) -> Result<String, WhisperError> {
        if audio.len() < (WHISPER_RATE as usize) / 10 {
            // Menos de 100 ms: VAD/trim achou que nao tinha fala.
            return Ok(String::new());
        }
        // O contexto e `&self`, mas `full` precisa de `&mut`; um Mutex externo
        // (no daemon) serializa. Aqui usamos o estado por chamada do whisper-rs.
        let mut state = self
            .ctx
            .create_state()
            .map_err(|e| WhisperError(format!("estado do whisper: {e}")))?;
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_n_threads(self.threads);
        params.set_translate(false);
        params.set_language(Some(&self.language));
        // Sem contexto entre chamadas: cada falha e independente e o modelo
        // nao "lembra" da frase anterior (que seria de outro app).
        params.set_no_context(true);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        // Uma fala curta = um segmento so; evita quebrar em varias frases.
        params.set_single_segment(false);
        // O modelo tende a abrir em minuscula e sem pontuacao final; um
        // ditado de uma frase so deve comecar como frase.
        params.set_initial_prompt("Frase em português com pontuação normal.");
        // Encoder so sobre os 30 s fixos do whisper.cpp quando pedido, ou
        // quando o audio e curto (o ditado sempre e): encurtar o contexto de
        // audio e o maior ganho de CPU disponivel sem perder qualidade.
        let ctx = self
            .audio_ctx
            .unwrap_or_else(|| auto_audio_ctx(audio.len()));
        params.set_audio_ctx(ctx);

        state
            .full(params, audio)
            .map_err(|e| WhisperError(format!("falha na transcricao: {e}")))?;

        let n = state.full_n_segments();
        let mut texto = String::new();
        for i in 0..n {
            if let Some(seg) = state.get_segment(i) {
                if let Ok(s) = seg.to_str() {
                    texto.push_str(s.trim());
                    texto.push(' ');
                }
            }
        }
        Ok(pos_processar(&texto))
    }
}

/// Frames de 10 ms necessarios para o audio + folga de 50 ms, em multiplos de
/// 64 (o encoder trabalha em blocos). Piso de 128: abaixo disso a atencao tem
/// menos contexto do que uma palavra.
pub fn auto_audio_ctx(amostras: usize) -> i32 {
    let frames = (amostras as f32 / (crate::audio::WHISPER_RATE as f32 / 100.0)).ceil() as i32 + 50;
    let arredondado = ((frames as f32 / 64.0).ceil() as i32) * 64;
    arredondado.clamp(128, 1500)
}

/// Limpeza leve: espacos, pontuacao solta e as alucinacoes classicas do
/// Whisper em silencio ("[MÚSICA]", "Obrigado.", "Legendas pela comunidade").
pub fn pos_processar(texto: &str) -> String {
    let mut t = texto.trim().to_string();
    for lixo in [
        "[MÚSICA]",
        "[Música]",
        "[MUSICA]",
        "[Music]",
        "[Aplausos]",
        "(silêncio)",
        "Legendas pela comunidade Amara.org",
        "Legendas pela comunidade",
    ] {
        t = t.replace(lixo, "");
    }
    let t = t
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string();
    if t.is_empty() || t.chars().all(|c| !c.is_alphanumeric()) {
        return String::new();
    }
    // Fala de uma frase: sobe a inicial. Minuscula no inicio e o padrao do
    // whisper quando o audio nao tem muita pista; quem ditou espera frase.
    let mut chars = t.chars();
    match chars.next() {
        Some(primeiro) if primeiro.is_alphabetic() && primeiro.is_lowercase() => {
            let resto: String = chars.collect();
            format!("{}{}", primeiro.to_uppercase(), resto)
        }
        _ => t,
    }
}

/// `Mutex<Transcriber>` compartilhado pelo loop de eventos e pelo atalho.
pub type Shared = std::sync::Arc<Mutex<Transcriber>>;
