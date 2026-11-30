//! Captura de microfone (cpal) e preparo do audio para o Whisper.
//!
//! Tudo em memoria: nenhum audio toca o disco no caminho normal. O arquivo
//! WAV so existe no modo `transcribe`, para testar sem microfone.

use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, Stream, StreamConfig};

pub const WHISPER_RATE: u32 = 16_000;

pub struct AudioError(pub String);

impl std::fmt::Display for AudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<String> for AudioError {
    fn from(v: String) -> Self {
        AudioError(v)
    }
}

type Buffer = Arc<Mutex<Vec<f32>>>;

/// Um microfone de entrada, do jeito que o menu mostra e o config guarda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Microfone {
    /// Id estavel do CoreAudio (`coreaudio:<uid>`), o que vai para o config.
    pub id: String,
    pub nome: String,
    /// É o dispositivo de entrada padrão do sistema agora?
    pub padrao: bool,
}

/// Lista os microfones disponiveis. O menu chama isto a cada abertura —
/// plugar um headset precisa aparecer sem reiniciar o app.
pub fn microfones() -> Vec<Microfone> {
    let host = cpal::default_host();
    let padrao = host
        .default_input_device()
        .and_then(|d| d.id().ok())
        .map(|id| id.to_string());
    let Ok(dispositivos) = host.input_devices() else {
        return Vec::new();
    };
    let mut lista: Vec<Microfone> = Vec::new();
    for dispositivo in dispositivos {
        let Ok(id) = dispositivo.id() else {
            continue;
        };
        let id = id.to_string();
        // O CoreAudio as vezes lista o mesmo dispositivo duas vezes (entrada
        // agregada, agregado do sistema): fica so a primeira ocorrencia.
        if lista.iter().any(|m| m.id == id) {
            continue;
        }
        let nome = dispositivo
            .description()
            .map(|d| d.name().to_string())
            .unwrap_or_else(|_| dispositivo.to_string());
        lista.push(Microfone {
            padrao: padrao.as_deref() == Some(id.as_str()),
            id,
            nome,
        });
    }
    lista
}

/// Nome legivel de um id guardado no config (o menu mostra o nome, nao o UID).
pub fn nome_do_microfone(id: &str) -> Option<String> {
    microfones().into_iter().find(|m| m.id == id).map(|m| m.nome)
}

enum Fonte {
    Microfone {
        _stream: Stream,
        buffer: Buffer,
        rate: u32,
        /// Nome do dispositivo escolhido, para o menu dizer o que esta em uso.
        nome: String,
        /// Aviso quando o microfone do config sumiu (caiu para o padrao).
        aviso: Option<String>,
    },
    /// `DITAR_FAKE_MIC=arquivo.wav`: o atalho inteiro roda sem microfone.
    /// Existe para testar o caminho tap -> transcricao -> colagem sem falar.
    Arquivo { audio: Vec<f32>, caminho: String },
}

pub struct Recorder {
    fonte: Fonte,
}

impl Recorder {
    /// Abre o microfone e comeca a acumular amostras.
    ///
    /// `escolha` é o id guardado no config (vazio = padrao do sistema). Um id
    /// explicito **vence** o `DITAR_FAKE_MIC`: era essa a armadilha que fazia
    /// todo ditado transcrever o mesmo WAV — a variavel ficava no ambiente do
    /// app (herdada do shell que o abriu) e nao havia como sair dela pelo menu.
    pub fn start(escolha: &str) -> Result<Self, AudioError> {
        if escolha.trim().is_empty() {
            if let Some(caminho) = audio_simulado() {
                let audio = read_wav(std::path::Path::new(&caminho))?;
                return Ok(Self {
                    fonte: Fonte::Arquivo { audio, caminho },
                });
            }
        }
        let host = cpal::default_host();
        let (device, nome, aviso) = escolher_dispositivo(&host, escolha)?;
        let supported = device
            .default_input_config()
            .map_err(|e| AudioError(format!("config de entrada indisponivel: {e}")))?;
        let rate = supported.sample_rate();
        let canais = supported.channels() as usize;
        let formato = supported.sample_format();
        let config: StreamConfig = supported.into();

        let buffer: Buffer = Arc::new(Mutex::new(Vec::with_capacity(rate as usize * 30)));
        let erro = |e: cpal::Error| eprintln!("ditar: erro no microfone: {e}");

        // A callback roda no thread de audio do CoreAudio: nada de alocar
        // muito nem bloquear. Mono: se o dispositivo for estereo, soma-se.
        let stream = match formato {
            SampleFormat::F32 => build::<f32>(&device, &config, buffer.clone(), canais, erro)?,
            SampleFormat::I16 => build::<i16>(&device, &config, buffer.clone(), canais, erro)?,
            SampleFormat::I32 => build::<i32>(&device, &config, buffer.clone(), canais, erro)?,
            SampleFormat::I8 => build::<i8>(&device, &config, buffer.clone(), canais, erro)?,
            SampleFormat::U16 => build::<u16>(&device, &config, buffer.clone(), canais, erro)?,
            SampleFormat::U8 => build::<u8>(&device, &config, buffer.clone(), canais, erro)?,
            outro => {
                return Err(AudioError(format!(
                    "formato de amostra nao suportado: {outro}"
                )))
            }
        };
        stream
            .play()
            .map_err(|e| AudioError(format!("nao foi possivel iniciar o stream: {e}")))?;
        Ok(Self {
            fonte: Fonte::Microfone {
                _stream: stream,
                buffer,
                rate,
                nome,
                aviso,
            },
        })
    }

    pub fn sample_rate(&self) -> u32 {
        match &self.fonte {
            Fonte::Microfone { rate, .. } => *rate,
            Fonte::Arquivo { .. } => WHISPER_RATE,
        }
    }

    /// De onde o audio esta vindo, para o menu e para o `-v`.
    pub fn descricao(&self) -> String {
        match &self.fonte {
            Fonte::Microfone {
                nome, rate, aviso, ..
            } => match aviso {
                Some(aviso) => format!("{nome} ({rate} Hz) — {aviso}"),
                None => format!("{nome} ({rate} Hz)"),
            },
            Fonte::Arquivo { caminho, .. } => format!("áudio simulado: {caminho}"),
        }
    }

    /// Fecha o stream e devolve o audio ja em 16 kHz mono, sem silencio nas pontas.
    pub fn stop(self) -> Vec<f32> {
        match self.fonte {
            Fonte::Arquivo { audio, .. } => audio,
            Fonte::Microfone {
                _stream,
                buffer,
                rate,
                ..
            } => {
                let mut guard = buffer.lock().unwrap();
                let bruto = std::mem::take(&mut *guard);
                drop(guard);
                trim_silence(resample(&bruto, rate, WHISPER_RATE))
            }
        }
    }
}

/// O `DITAR_FAKE_MIC` so vale para quem pediu explicitamente um arquivo: um
/// microfone escolhido no config desliga o modo simulado.
fn audio_simulado() -> Option<String> {
    let caminho = std::env::var("DITAR_FAKE_MIC").ok()?;
    if caminho.trim().is_empty() {
        return None;
    }
    if !std::path::Path::new(&caminho).is_file() {
        eprintln!("ditar: DITAR_FAKE_MIC aponta para {caminho}, que nao existe; usando o microfone");
        return None;
    }
    eprintln!("ditar: DITAR_FAKE_MIC={caminho} — microfone simulado, nao e a sua voz");
    Some(caminho)
}

/// Resolve o dispositivo de entrada: o escolhido no config, ou o padrao do
/// sistema. Se o escolhido sumiu (headset desconectado), cai para o padrao com
/// um aviso visivel em vez de ficar mudo em silencio.
fn escolher_dispositivo(
    host: &cpal::Host,
    escolha: &str,
) -> Result<(cpal::Device, String, Option<String>), AudioError> {
    let sem_microfone = || AudioError("nenhum microfone de entrada encontrado".into());
    let escolha = escolha.trim();
    if !escolha.is_empty() {
        if let Ok(dispositivos) = host.input_devices() {
            for dispositivo in dispositivos {
                if dispositivo.id().map(|i| i.to_string()).as_deref() == Ok(escolha) {
                    let nome = nome_do_dispositivo(&dispositivo);
                    return Ok((dispositivo, nome, None));
                }
            }
        }
        let padrao = host.default_input_device().ok_or_else(sem_microfone)?;
        let nome = nome_do_dispositivo(&padrao);
        return Ok((
            padrao,
            nome,
            Some("o microfone escolhido não está disponível; usando o padrão".into()),
        ));
    }
    let padrao = host.default_input_device().ok_or_else(sem_microfone)?;
    let nome = nome_do_dispositivo(&padrao);
    Ok((padrao, nome, None))
}

fn nome_do_dispositivo(dispositivo: &cpal::Device) -> String {
    dispositivo
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|_| dispositivo.to_string())
}

fn build<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    buffer: Buffer,
    canais: usize,
    erro: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<Stream, AudioError>
where
    T: Sample + cpal::SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    device
        .build_input_stream::<T, _, _>(
            *config,
            move |dados: &[T], _| {
                let mut guard = buffer.lock().unwrap();
                if canais <= 1 {
                    guard.extend(dados.iter().map(|s| f32::from_sample(*s)));
                } else {
                    for quadro in dados.chunks(canais) {
                        let soma: f32 = quadro.iter().map(|s| f32::from_sample(*s)).sum();
                        guard.push(soma / quadro.len() as f32);
                    }
                }
            },
            erro,
            None,
        )
        .map_err(|e| AudioError(format!("nao foi possivel abrir o microfone: {e}")))
}

/// Reamostragem linear. Suficiente para fala: o Whisper faz o mel depois e
/// pequenas diferencas de fase nao mudam a transcricao.
pub fn resample(dados: &[f32], de: u32, para: u32) -> Vec<f32> {
    if de == para || dados.is_empty() {
        return dados.to_vec();
    }
    let razao = de as f64 / para as f64;
    let saida_len = ((dados.len() as f64) / razao).round() as usize;
    let mut saida = Vec::with_capacity(saida_len);
    for i in 0..saida_len {
        let pos = i as f64 * razao;
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;
        let a = dados[idx.min(dados.len() - 1)];
        let b = dados[(idx + 1).min(dados.len() - 1)];
        saida.push(a + (b - a) * frac);
    }
    saida
}

/// Corta silencio nas pontas e devolve nada se a fala for curta demais.
///
/// Limiar em RMS (-45 dBFS) e uma folga de 200 ms de cada lado: segurar a
/// tecla antes de falar nao pode virar 3 s de chiado no inicio (o Whisper
/// alucina em cima disso).
pub fn trim_silence(dados: Vec<f32>) -> Vec<f32> {
    const LIMIAR: f32 = 0.0056; // ~ -45 dBFS
    const JANELA: usize = 320; // 20 ms @ 16 kHz
    const FOLGA: usize = 3_200; // 200 ms

    let Some(inicio) = dados
        .chunks(JANELA)
        .position(|c| rms(c) > LIMIAR)
        .map(|i| i * JANELA)
    else {
        return Vec::new();
    };
    let fim = dados
        .rchunks(JANELA)
        .position(|c| rms(c) > LIMIAR)
        .map(|i| dados.len() - i * JANELA)
        .unwrap_or(dados.len());

    let inicio = inicio.saturating_sub(FOLGA);
    let fim = (fim + FOLGA).min(dados.len());
    if fim <= inicio {
        return Vec::new();
    }
    dados[inicio..fim].to_vec()
}

fn rms(bloco: &[f32]) -> f32 {
    if bloco.is_empty() {
        return 0.0;
    }
    let soma: f32 = bloco.iter().map(|s| s * s).sum();
    (soma / bloco.len() as f32).sqrt()
}

/// Le um WAV (PCM 8/16/24/32 ou float 32) para `f32` mono em 16 kHz.
pub fn read_wav(path: &std::path::Path) -> Result<Vec<f32>, AudioError> {
    let bytes = std::fs::read(path).map_err(|e| AudioError(format!("{path:?}: {e}")))?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(AudioError(format!("{path:?} nao e um WAV valido")));
    }
    let mut pos = 12usize;
    let mut canais = 1u16;
    let mut taxa = WHISPER_RATE;
    let mut bits = 16u16;
    let mut float = false;
    let mut dados: &[u8] = &[];

    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let tamanho = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let corpo = &bytes[pos + 8..(pos + 8 + tamanho).min(bytes.len())];
        match id {
            b"fmt " => {
                if corpo.len() >= 16 {
                    canais = u16::from_le_bytes(corpo[2..4].try_into().unwrap()).max(1);
                    taxa = u32::from_le_bytes(corpo[4..8].try_into().unwrap()).max(1);
                    bits = u16::from_le_bytes(corpo[14..16].try_into().unwrap());
                    let formato = u16::from_le_bytes(corpo[0..2].try_into().unwrap());
                    float = formato == 3;
                }
            }
            b"data" => dados = corpo,
            _ => {}
        }
        pos += 8 + tamanho + (tamanho & 1);
    }
    if dados.is_empty() {
        return Err(AudioError(format!("{path:?}: WAV sem bloco de dados")));
    }

    let mut mono: Vec<f32> = Vec::new();
    match (float, bits) {
        (true, 32) => {
            for quadro in dados.chunks_exact(4 * canais as usize) {
                let mut soma = 0.0;
                for i in 0..canais as usize {
                    let off = i * 4;
                    soma += f32::from_le_bytes(quadro[off..off + 4].try_into().unwrap());
                }
                mono.push(soma / canais as f32);
            }
        }
        (false, 16) => {
            for quadro in dados.chunks_exact(2 * canais as usize) {
                let mut soma = 0.0;
                for i in 0..canais as usize {
                    let off = i * 2;
                    let v = i16::from_le_bytes(quadro[off..off + 2].try_into().unwrap());
                    soma += v as f32 / 32768.0;
                }
                mono.push(soma / canais as f32);
            }
        }
        (false, 8) => {
            for quadro in dados.chunks_exact(canais as usize) {
                let soma: f32 = quadro
                    .iter()
                    .map(|b| (*b as f32 - 128.0) / 128.0)
                    .sum::<f32>();
                mono.push(soma / canais as f32);
            }
        }
        (false, 24) => {
            let passo = 3 * canais as usize;
            for quadro in dados.chunks_exact(passo) {
                let mut soma = 0.0;
                for i in 0..canais as usize {
                    let off = i * 3;
                    let v =
                        i32::from_le_bytes([0, quadro[off], quadro[off + 1], quadro[off + 2]]) >> 8;
                    soma += v as f32 / 8_388_608.0;
                }
                mono.push(soma / canais as f32);
            }
        }
        (false, 32) => {
            for quadro in dados.chunks_exact(4 * canais as usize) {
                let mut soma = 0.0;
                for i in 0..canais as usize {
                    let off = i * 4;
                    let v = i32::from_le_bytes(quadro[off..off + 4].try_into().unwrap());
                    soma += v as f32 / 2_147_483_648.0;
                }
                mono.push(soma / canais as f32);
            }
        }
        _ => {
            return Err(AudioError(format!(
                "{path:?}: WAV de {bits} bits nao suportado (use 16/24/32 ou float32)"
            )))
        }
    }
    Ok(resample(&mono, taxa, WHISPER_RATE))
}

/// Grava WAV 16-bit mono 16 kHz (usado pelo `--save` para depurar e testar).
pub fn write_wav(path: &std::path::Path, dados: &[f32]) -> Result<(), AudioError> {
    let mut bytes = Vec::with_capacity(44 + dados.len() * 2);
    let tamanho = (dados.len() * 2) as u32;
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + tamanho).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&WHISPER_RATE.to_le_bytes());
    bytes.extend_from_slice(&(WHISPER_RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&tamanho.to_le_bytes());
    for amostra in dados {
        let v = (amostra.clamp(-1.0, 1.0) * 32767.0) as i16;
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(path, bytes).map_err(|e| AudioError(format!("{path:?}: {e}")))
}
