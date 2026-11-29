# ditar

Ditado global para macOS que usa **Whisper local** (whisper.cpp) — sem nuvem,
sem assinatura e sem servidor. Segura a **Option direita**, fala, solta: o texto
aparece no app em foco, com acentuação.

É a mesma ideia do STT da Gaia (faster-whisper local em pt-BR), mas como
utilitário de sistema: funciona no navegador, no Slack, no editor, no terminal,
em qualquer campo de texto — não só dentro da Gaia.

```
Option direita (segura) ──► microfone ──► Whisper (base-q5_1, pt) ──► cola no app
                                                                            ▲
                                              opcional: POST /turn do gaia serve ┘
```

## Instalação

```bash
brew install cmake                 # só no build
cargo build --release
sudo install -m 755 target/release/ditar /usr/local/bin/ditar
ditar --setup                      # cria ~/.config/ditar/config.toml
```

Baixe um modelo ggml do whisper.cpp:

```bash
mkdir -p ~/.local/share/ditar/models
curl -L -o ~/.local/share/ditar/models/ggml-base-q5_1.bin \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin
```

Rode uma vez pelo Terminal (`/usr/local/bin/ditar -v`) para o macOS mostrar o
pedido de **Microfone**, e libere em Ajustes do Sistema → Privacidade e Segurança:

| Permissão | Para quê | Sem ela |
|---|---|---|
| **Microfone** | capturar a fala | áudio chega zerado (sem erro) |
| **Acessibilidade** | colar o texto e ver a tecla | o `Cmd+V` é aceito e descartado |
| **Monitoramento de Entrada** | ver o evento da Option | o atalho não dispara |

A permissão é por **caminho do binário**. Mover o executável exige conceder de
novo (`tccutil reset Accessiblity` se o macOS insistir no caminho antigo).

Para deixar sempre no ar, use o agente de `launchd/br.com.ditar.plist`.

## Uso

```bash
ditar                      # daemon: hold Option direita -> fala -> solta
ditar --toggle             # aperta para começar, aperta de novo para parar
ditar --once               # grava 3 s e transcreve (testa microfone)
ditar --file fala.wav      # transcreve um WAV (testa o modelo)
ditar --type               # digita o texto em vez de colar
ditar --no-paste           # só imprime (não entrega em app nenhum)
ditar --key f13 --toggle   # troca a primeira tecla
```

Debug de cada camada, sem microfone e sem teclado:

```bash
cargo run --release --example tap_probe     # a tecla chega no event tap?
cargo run --release --example mic_probe     # o microfone entrega áudio?
cargo run --release --example paste_probe -- "texto" clipboard
cargo run --release --example fake_hold -- 3   # simula segurar a Option direita
DITAR_FAKE_MIC=/tmp/fala.wav ditar -v          # atalho inteiro, áudio de arquivo
```

## Config (`~/.config/ditar/config.toml`)

```toml
model     = "~/.local/share/ditar/models/ggml-base-q5_1.bin"
language  = "pt"
threads   = 4

# Duas teclas, cada uma com o seu modo. As duas funcionam ao mesmo tempo.
key       = "option_right"   # padrao
mode      = "hold"           # hold = segura enquanto fala
key2      = "option_left"    # padrao ("" desliga)
mode2     = "toggle"         # toggle = aperta para comecar/parar

paste     = "clipboard"    # clipboard | type | none
sound     = true           # bipes de início/fim
gaia_url  = ""             # opcional: manda o texto também para o gaia serve
gaia_token = ""
```

O par padrão é `Option direita` em **hold** + `Option esquerda` em **toggle**:
a direita é a tecla de frases curtas (segura, fala, solta) e continua servindo
de modificador — com `hold`, outra tecla durante a captura cancela, então
`Option+e` para acento continua funcionando. A esquerda é a tecla de ditado
longo (aperta uma vez, fala, aperta de novo). Como o acento é digitado com a
direita, as duas não brigam.

Em teclado externo, `f13`/`f14` são melhores que a Option esquerda: não são
modificador nenhum. O teclado interno do MacBook Air não tem essas teclas.

## Modelo: o que coube neste Mac

Medido num MacBook Air Intel i5-8210Y (2 núcleos), frases de 3 a 6 s:

| Modelo | Tam. | Latência | Qualidade em pt |
|---|---|---|---|
| `ggml-base-q5_1` | 60 MB | **1,5 – 4 s** | boa; erra palavra rara |
| `ggml-small-q5_1` | 190 MB | 4 – 15 s | melhor, mas a espera incomoda |
| `ggml-small` | 490 MB | 6 – 65 s | igual ao q5_1, 3x mais lento |

O padrão é o `base-q5_1`. O ganho grande veio de duas coisas, não do modelo:
carregar o modelo **uma vez** (fica ~180 ms) e cortar o encoder para o tamanho
real do áudio (`audio_ctx`) em vez dos 30 s fixos do whisper.cpp — de ~11 s para
~1,5 s na mesma frase.

## Como funciona (e as armadilhas que já custaram tempo)

- **`CGEventTap` em `HeadInsertEventTap`** vê `FlagsChanged`. Só o evento de
  flags, sem tecla extra: nada de registrar `Option` como hotkey combinada.
  O callback **não pode bloquear** — o macOS desativa o tap por timeout e o
  atalho morre calado. Todo trabalho pesado vai para uma thread.
- **Option direita como modificador continua funcionando no modo `hold`**: se
  outra tecla for pressionada durante a captura, a sessão é cancelada e nada é
  colado. Sem isso, `Option+e` para digitar acento dispararia um ditado vazio.
- **Colar > digitar.** `CGEventKeyboardSetUnicodeString` é ignorado por alguns
  apps (VSCode, Terminal com bracketed paste) e perde acento em outros. O
  caminho padrão copia, manda `Cmd+V` e **devolve o clipboard anterior**.
- **Sem Acessibilidade o `Cmd+V` some em silêncio** (`CGEventPost` retorna ok).
  O binário checa `AXIsProcessTrusted` e avisa em vez de falhar mudo.
- **Entrada segura** (`IsSecureEventInputEnabled`, do Carbon): em campo de senha
  ou Terminal com "Secure Keyboard Entry" o tap nem abre a captura.
- **Microfone a 48 kHz**: o CoreAudio entrega o que o dispositivo quiser; o
  reamostreio para 16 kHz e o corte de silêncio nas pontas acontecem antes do
  Whisper (silêncio nas pontas é o que faz o modelo alucinar "Obrigado.").
- **`audio_ctx`**: o whisper.cpp sempre processa 30 s de encoder. Para um ditado
  de 4 s, cortar o contexto é o maior ganho de CPU disponível — e não mudou
  nenhuma palavra nos testes.

## Ponte com a Gaia (opcional)

Com `gaia_url` preenchido, cada ditado também vira um turno:

```toml
gaia_url   = "http://100.x.y.z:8787"
gaia_token = "..."   # GAIA_SERVE_TOKEN
```

O `POST /turn` responde `202` na hora (o turno roda no motor); a resposta da
Gaia aparece no painel/TUI via SSE, não na tela onde você ditou. Isso evita
duas interfaces disputando o foco. O cliente é HTTP mínimo (sem TLS — o caso de
uso é tailnet/loopback).

## Limites conhecidos

- **Só macOS** (usa `CGEventTap`, Carbon e CoreAudio via `cpal`).
- **Sem TLS** na ponte com a Gaia.
- **Sem streaming**: transcreve quando você solta a tecla. Para texto parcial
  ao vivo seria preciso um segundo caminho com janela deslizante.
- **CPU**: em Mac Intel o `base` é o teto confortável. Em Apple Silicon, use
  `ggml-small` ou `large-v3-turbo` e o Metal (`--features metal`), que aqui não
  foi usado porque o alvo é Intel.
- **Primeiro build**: ~8 min (compila o whisper.cpp + ggml). Depois, incremental.
