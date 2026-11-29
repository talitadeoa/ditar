# Prompt para a proxima sessao — projeto `ditar`

Use este texto como primeira mensagem em uma sessao nova (o agente nao tem
memoria entre sessoes; este arquivo e o contexto).

---

## Contexto

O projeto `~/Projects/ditar` e um utilitario de **ditado global para macOS em
Rust**, feito do zero em duas sessoes. Ele usa **Whisper local** (whisper.cpp
via crate `whisper-rs`), nao a Gaia. A motivacao: a usuaria usa o STT local da
Gaia (`gaia/stt/faster_whisper.py`, Python) e pediu a mesma coisa como funcao
global do sistema — segurar uma tecla, falar, e o texto cair no app em foco.

Nao tem relacao de codigo com o repo `~/GitHub/gaia`; e projeto independente,
com git proprio.

## Estado atual: funciona ponta a ponta (testado com audio sintetico)

Validado nesta maquina (**MacBook Air Intel i5-8210Y, 2 nucleos, macOS 14.8.9**):

- event tap recebe a Option direita (keycode 61) — `examples/tap_probe.rs`
- microfone entrega 48 kHz com sinal — `examples/mic_probe.rs`
- transcricao em pt-BR correta com acento — `ditar --file x.wav`
- colagem no app em foco com clipboard preservado — `examples/paste_probe.rs`
- fluxo completo sem teclado: `DITAR_FAKE_MIC=... ditar -v` + `examples/fake_key`
- **duas teclas simultaneas**, cada uma com o seu modo, nos dois sentidos
- cancelamento do `hold` quando outra tecla aparece (`Option+e` para acento
  continua funcionando)
- **`fn` em toggle testado e funcionando**: `ditar ouvindo: option_right hold ·
  fn toggle`, com os dois disparando na mesma sessao

## Decisoes ja tomadas (nao reabrir sem dado novo)

1. **`option_right` em `hold` e o padrao.** Soltar a tecla e o fim natural da
   captura; e o unico jeito de a Option continuar sendo modificador sem
   acidente.
2. **Segunda tecla em `toggle`**: `key2`/`mode2` no config, com
   `--key2`/`--no-key2`/`--hold`/`--toggle` na CLI.
3. **F13 nao serve para esta maquina.** O teclado interno do MacBook Air nao
   tem F13 fisica; a tecla funciona (keycode 105, com flag `SecondaryFn`) mas
   so com teclado externo. **Recomendacao: trocar o padrao para `fn`**, ja
   testado. Alternativas: `f8` ou desligar (`key2 = ""`).
   *Pendente de confirmacao da usuaria* — ela pode ter teclado externo.
4. **Modelo `ggml-base-q5_1`** por padrao. Comparacao medida nesta maquina
   (frases de 3-6 s): base 1,5-4 s e acertou 4/4; `small-q5_1` 3,7-5,7 s e
   acertou 2/4 (escreveu "pan ou integral" em vez de "pão integral"). Falta
   validar com **fala real** (todos os testes usaram `say`).
5. **Colar em vez de digitar** (`paste = "clipboard"`), devolvendo o clipboard
   anterior. `type` existe mas perde texto em apps com bracketed paste.

## O que falta (em ordem)

1. **Trocar o padrao para `fn`** (ou confirmar teclado externo e manter F13):
   - `src/config.rs`: `key2: "f13"` -> `"fn"` no `Default`
   - `src/config.rs::write_example` (texto do `ditar --setup`)
   - `README.md` e a ajuda de `src/main.rs` se citarem F13
   - `~/.config/ditar/config.toml` da maquina (ja existe, editado a mao)
2. **Instalar e validar no uso real** — ninguem ainda usou com o teclado de
   verdade:
   - `sudo install -m 755 target/release/ditar /usr/local/bin/ditar`
   - rodar `/usr/local/bin/ditar -v` **pelo Terminal** uma vez (o prompt de
     Microfone so aparece assim; via launchd nao aparece) e conceder
     Microfone + Acessibilidade + Monitoramento de Entrada **para esse caminho**
   - `launchd/br.com.ditar.plist` -> `~/Library/LaunchAgents/` (trocar
     `SEU_USUARIO`), `launchctl load -w`
   - **o que e launchd, para explicar se perguntarem**: gerenciador de servicos
     do macOS (equivalente ao systemd). O `.plist` em `~/Library/LaunchAgents/`
     faz o binario subir no login e reiniciar se cair (`KeepAlive` +
     `ThrottleInterval` de 10 s). Sem ele, o ditar so roda enquanto o Terminal
     estiver aberto.
3. **Teste com fala real**: gravar 10 frases da usuaria e comparar
   `base-q5_1` vs `small-q5_1` as cegas; so entao rever o modelo padrao.
4. **Limpeza**: `som.rs` toca via `afplay` (um processo por bipe) — funciona,
   mas avaliar; README precisa citar `fn` como padrao depois do item 1.

## Arquitetura (mapa rapido)

| Arquivo | Papel |
|---|---|
| `src/main.rs` | CLI (args), `--setup`, `--once`, `--file` |
| `src/config.rs` | TOML caseiro (`~/.config/ditar/config.toml`), `key`/`mode` + `key2`/`mode2` |
| `src/hotkey.rs` | `CGEventTap` (HID, head insert), estado por atalho, cancelamento do hold |
| `src/audio.rs` | cpal -> f32 mono, reamostragem 16 kHz, `trim_silence`, WAV, `DITAR_FAKE_MIC` |
| `src/whisper.rs` | whisper-rs: modelo carregado uma vez, `auto_audio_ctx`, `pos_processar` |
| `src/paste.rs` | entrega: `Cmd+V` via clipboard (devolve o anterior) ou digitacao; marca os proprios eventos com `MARCA_DITAR` |
| `src/gaia.rs` | opcional: `POST /turn` do `gaia serve` (HTTP minimo, sem TLS) |
| `src/som.rs` | bipes via `afplay` |
| `examples/` | `tap_probe`, `mic_probe`, `paste_probe`, `key_probe`, `fake_key` |

## Armadilhas ja resolvidas (nao repetir)

- **`CGEventTap` callback nao pode bloquear** — o macOS desativa por timeout;
  trabalho pesado vai para thread, e `TapDisabledByTimeout` religa o tap.
- **Sem Acessibilidade o `Cmd+V` some em silencio** (`CGEventPost` retorna ok):
  o binario checa `AXIsProcessTrusted` e avisa.
- **O proprio `Cmd+V` da colagem chega no tap** como "outra tecla" e podia
  cancelar a captura -> eventos do ditar levam `MARCA_DITAR` no campo 42
  (`kCGEventSourceUserData`) e sao ignorados pelo tap.
- **`IsSecureEventInputEnabled` esta no Carbon**, nao em ApplicationServices.
- **`CGEventType` nao implementa `PartialEq`** — comparar com `as u32`.
- **`SampleRate` do cpal 0.18 e `u32`** (`sample_rate().0` quebra); o tipo de
  erro do stream e `cpal::Error`.
- **whisper-rs 0.16**: `FullParams::new(SamplingStrategy::Greedy{best_of})`,
  `ctx.create_state()`, `state.get_segment(i).to_str()`; o `WhisperContext` nao
  e usavel de duas threads sem `Mutex`.
- **`audio_ctx` e o maior ganho de CPU**: o whisper.cpp sempre processa 30 s;
  cortar para o tamanho real levou a frase de ~11 s para ~1,5 s.
- **Auto-repeat de modificador** chega como `FlagsChanged` repetido: o estado
  `gravando` e a comparacao `alvo == gravando` absorvem.
- **Permissao do macOS e por caminho de binario** — mover o executavel pede
  concessao de novo (`tccutil reset Accessiblity` limpa a entrada velha).
- **`fn` funciona como tecla de atalho** mesmo sendo modificador: chega em
  `FlagsChanged` com keycode 63 e flag `CGEventFlagSecondaryFn`; em `toggle`,
  so o evento de apertar conta.

## Comandos

```bash
cd ~/Projects/ditar
~/.cargo/bin/cargo build --release          # ~1 min incremental, ~8 min do zero
~/.cargo/bin/cargo clippy --release --all-targets
./target/release/ditar --file /tmp/f1.wav --no-paste -v

# fluxo completo sem teclado nem microfone:
DITAR_FAKE_MIC=/tmp/f2.wav ./target/release/ditar --no-sound -v &
./target/release/examples/fake_key f13 1.5          # toggle (2 toques)
./target/release/examples/fake_key option_right 1.5 # hold (segura)
./target/release/examples/fake_key fn 1.5 toggle    # modificador em toggle
./target/release/examples/fake_key 14               # "outra tecla" (keycode cru)

# audio de teste:
say -v Luciana --file-format=WAVE --data-format=LEI16@16000 -o /tmp/f1.wav "texto"
```

Toolchain instalada: rustup em `~/.cargo/bin` (o rustc **nao** esta no PATH do
shell — use `~/.cargo/bin/cargo`), cmake copiado em `/usr/local/bin`, modelos em
`~/.local/share/ditar/models/` (`base-q5_1`, `small-q5_1`, `small`).

## Estilo

Responder em portugues, direto, sem encher. A usuaria quer saber **o que foi
medido** e **onde o agente esta chutando** — separar fato de suposicao. Nao
afirmar que "funciona" sem ter rodado. Ela cobra coerencia: se algo foi
recomendado e nao entrou no plano/handoff, ela percebe e pergunta.
