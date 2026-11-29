# Prompt para a proxima sessao — projeto `ditar`

Use este texto como primeira mensagem em uma sessao nova (o agente nao tem
memoria entre sessoes; este arquivo e o contexto).

---

## Contexto

O projeto `~/Projects/ditar` e um utilitario de **ditado global para macOS em
Rust**, feito do zero nesta sessao. Ele usa **Whisper local** (whisper.cpp via
crate `whisper-rs`), nao a Gaia. A motivacao: a usuaria usa o STT local da Gaia
(`gaia/stt/faster_whisper.py`, Python) e pediu a mesma coisa como funcao global
do sistema — segurar uma tecla, falar, e o texto cair no app em foco.

Nao tem relacao de codigo com o repo `~/GitHub/gaia`; e projeto independente,
com git proprio e ja com 3 commits.

## Estado atual: funciona ponta a ponta

Validado nesta maquina (MacBook Air **Intel i5-8210Y, 2 nucleos, macOS 14.8.9**):

- event tap recebe a Option direita (keycode 61) — `examples/tap_probe.rs`
- microfone entrega 48 kHz com sinal — `examples/mic_probe.rs`
- transcricao em pt-BR correta com acento — `ditar --file x.wav`
- colagem no app em foco com clipboard preservado — `examples/paste_probe.rs`
- fluxo completo sem tocar no teclado: `DITAR_FAKE_MIC=... ditar -v` + `examples/fake_key`
- **duas teclas simultaneas**: `option_right` em `hold` e `f13` em `toggle`,
  cada uma com o seu modo, testadas nos dois sentidos da mesma sessao
- cancelamento do `hold` quando outra tecla aparece (`Option+e` para acento
  continua funcionando)

## O que a usuaria pediu (ja implementado)

1. `toggle` na **F13** e `option_right` em **hold** — feito, e os dois
   funcionam ao mesmo tempo (`key`/`mode` e `key2`/`mode2` no config).
2. **hold como padrao** — feito (`mode = "hold"`).
3. Modelo: ficou `ggml-base-q5_1` por padrao, com dados de comparacao no README.

## O que falta (em ordem de prioridade)

1. **Instalar e validar no uso real** — ninguem ainda usou com o teclado de
   verdade. Falta:
   - `sudo install -m 755 target/release/ditar /usr/local/bin/ditar`
   - rodar `/usr/local/bin/ditar -v` **pelo Terminal** uma vez (o prompt de
     Microfone so aparece assim; via launchd nao aparece) e conceder
     Microfone + Acessibilidade + Monitoramento de Entrada **para esse caminho**
   - `launchd/br.com.ditar.plist` -> `~/Library/LaunchAgents/` (trocar
     `SEU_USUARIO`), `launchctl load -w`
   - **atencao**: o MacBook Air interno nao tem tecla F13 fisica. A F13 esta
     configurada mas so e utilizavel com teclado externo. Perguntar a usuaria
     se ela tem um; se nao, sugerir trocar `key2` para `fn` (keycode 63) ou
     desligar (`key2 = ""`).
2. **Decidir sobre F13 sem teclado externo** — alternativa: `key2 = "fn"`
   (modificador, mas nao colide com acento) ou `f8`.
3. **Teste com fala real** — todos os testes usaram audio sintetico do `say`.
   Gravar 10 frases da usuaria e comparar `base-q5_1` vs `small-q5_1` as cegas;
   so entao decidir se troca o modelo padrao.
4. **Limpeza pendente**:
   - `examples/fake_toggle.rs` foi escrito mas **nao compilado/validado** (o
     `fake_key` ja cobre o caso; provavelmente da para apagar)
   - `som.rs` toca via `afplay` (processo por bipe) — funciona, mas avaliar
   - README ainda descreve so uma tecla; atualizar para key/key2

## Arquitetura (mapa rapido)

| Arquivo | Papel |
|---|---|
| `src/main.rs` | CLI (args), `--setup`, `--once`, `--file` |
| `src/config.rs` | TOML caseiro (`~/.config/ditar/config.toml`), `key`/`mode` + `key2`/`mode2` |
| `src/hotkey.rs` | `CGEventTap` (HID, head insert), estado por atalho, cancelamento do hold |
| `src/audio.rs` | cpal -> f32 mono, reamostragem para 16 kHz, `trim_silence`, leitura/escrita WAV, `DITAR_FAKE_MIC` |
| `src/whisper.rs` | whisper-rs: modelo carregado uma vez, `auto_audio_ctx`, `pos_processar` |
| `src/paste.rs` | entrega: `Cmd+V` via clipboard (devolve o anterior) ou digitacao; marca os proprios eventos com `MARCA_DITAR` |
| `src/gaia.rs` | opcional: `POST /turn` do `gaia serve` (HTTP minimo, sem TLS) |
| `src/som.rs` | bipes via `afplay` |
| `examples/` | `tap_probe`, `mic_probe`, `paste_probe`, `key_probe`, `fake_key` |

## Armadilhas ja resolvidas (nao repetir)

- **`CGEventTap` callback nao pode bloquear** — o macOS desativa por timeout;
  todo trabalho pesado vai para thread, e `TapDisabledByTimeout` religa o tap.
- **Sem Acessibilidade o `Cmd+V` some em silencio** (`CGEventPost` retorna ok):
  o binario checa `AXIsProcessTrusted` e avisa.
- **O proprio `Cmd+V` da colagem chega no tap** como "outra tecla" e podia
  cancelar a captura -> eventos do ditar levam `MARCA_DITAR` no campo 42
  (`kCGEventSourceUserData`) e sao ignorados pelo tap.
- **`IsSecureEventInputEnabled` esta no Carbon**, nao em ApplicationServices.
- **`CGEventType` nao implementa `PartialEq`** — comparar com `as u32`.
- **`SampleRate` do cpal 0.18 e `u32`**, nao struct (`sample_rate().0` quebra);
  o tipo de erro do stream e `cpal::Error`.
- **whisper-rs 0.16**: `FullParams::new(SamplingStrategy::Greedy{best_of})`,
  `ctx.create_state()`, `state.get_segment(i).to_str()`; sem `Mutex` o
  `WhisperContext` nao e usavel de duas threads.
- **`audio_ctx` e o maior ganho de CPU**: o whisper.cpp sempre processa 30 s;
  cortar para o tamanho real levou a frase de ~11 s para ~1,5 s.
- **Auto-repeat de modificador** chega como `FlagsChanged` repetido: o estado
  `gravando` e a comparacao `alvo == gravando` absorvem.
- **Permissao do macOS e por caminho de binario** — mover o executavel pede
  concessao de novo (`tccutil reset Accessiblity` limpa a entrada velha).

## Comandos

```bash
cd ~/Projects/ditar
~/.cargo/bin/cargo build --release          # ~1 min incremental, ~8 min do zero
~/.cargo/bin/cargo clippy --release --all-targets
./target/release/ditar --file /tmp/f1.wav --no-paste -v
DITAR_FAKE_MIC=/tmp/f2.wav ./target/release/ditar --no-sound -v &
./target/release/examples/fake_key f13 1.5       # 2 toques (toggle)
./target/release/examples/fake_key option_right 1.5  # segura (hold)
./target/release/examples/fake_key 14            # "outra tecla" (keycode cru)
```

Toolchain instalada nesta sessao: rustup em `~/.cargo/bin` (o rustc **nao** esta
no PATH do shell — use `~/.cargo/bin/cargo`), cmake copiado em `/usr/local/bin`,
modelos em `~/.local/share/ditar/models/` (`base-q5_1`, `small-q5_1`, `small`).

## Estilo

Responder em portugues, direto, sem encher. A usuaria gosta de saber **o que foi
medido** e **onde o agente esta chutando** — separar fato de suposicao. Nao
afirmar que "funciona" sem ter rodado.
