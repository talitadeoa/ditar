# ditar

Ditado por voz para macOS com **Whisper local**. Segura a **Option direita**,
fala, solta: o texto aparece no app em foco. Sem nuvem, sem assinatura, sem
servidor — o áudio não sai do Mac.

```
Option direita (segura) ─► microfone ─► Whisper (base-q5_1, pt) ─► cola no app
```

O app mora na **barra de menu**: o ícone de microfone é o estado (ocioso,
gravando, transcrevendo) e também os ajustes.

## Instalar

1. Abra **`instalar.sh`** no Finder (duplo clique). Ele compila se preciso,
   monta `/Applications/Ditar.app`, assina e abre.
2. Na primeira abertura o app explica as três permissões e **pede uma por
   vez**, com o próprio nome:

| Permissão | Para quê | Sem ela |
|---|---|---|
| **Microfone** | capturar a fala | áudio chega mudo |
| **Acessibilidade** | colar o texto | o `Cmd+V` é descartado em silêncio |
| **Monitoramento de Entrada** | perceber a tecla | o atalho não dispara |

Nada de terminal, `--trust`, `launchctl` ou `sudo`. Se alguma permissão for
negada por engano, o menu mostra o item em vermelho e leva direto ao painel
certo dos Ajustes.

**Não abra o binário de `target/release`.** A permissão do macOS é dada ao
*app* (`br.com.ditar` + caminho); um binário solto não tem permissão, e é isso
que enchia a lista de Acessibilidade com `ditar`, `perm_probe` e `paste_probe`.

### Por que a permissão sobrevive a um build novo

O `instalar.sh` assina com um requisito designado **por identificador**:

```bash
codesign --force --sign - --identifier br.com.ditar \
  --requirements '=designated => identifier "br.com.ditar"' /Applications/Ditar.app
```

A assinatura ad-hoc padrão usa o *cdhash* do binário, então cada rebuild virava
"outro app" e pedia as permissões de novo. Com o requisito por identificador, o
macOS continua vendo o mesmo Ditar.

## Usar

| Ação | Como |
|---|---|
| Ditar uma frase | segure **Option direita**, fale, solte |
| Ditar um texto longo | aperte **Option esquerda**, fale, aperte de novo |
| Trocar a tecla / o modo | menu do ícone → **Tecla do ditado** / **Modo da tecla** |
| Usar **qualquer** tecla | menu → **Tecla do ditado** → **Escolher tecla…** e aperte a tecla |
| Trocar o microfone | menu do ícone → **Microfone** (padrão = o do sistema) |
| Desligar a segunda tecla | menu → **Segunda tecla** → desligada |
| Copiar o último texto | menu → **Copiar último** |
| Abrir no login | menu → **Abrir no login** (item de login do macOS) |
| Ver o que falta | clique no ícone: cada permissão aparece com ✓ ou ✗ |

O par padrão é Option direita em **hold** + Option esquerda em **toggle**. A
direita continua servindo de modificador: se outra tecla for pressionada
durante a captura, o ditado é cancelado — então `Option+e` para acento continua
funcionando. Em teclado externo, F13/F14 são melhores (não são modificador).

### Escolher tecla pelo menu (sem editar config)

**Tecla do ditado → Escolher tecla…** (e o mesmo na **Segunda tecla**): o menu
fecha, o ícone vira um teclado e a **próxima tecla apertada** vira o atalho.
Esc cancela. A tecla é descartada — escolher Page Down para ditar não rola a
página a cada frase — e o modo é ajustado sozinho: modificador vira `hold`,
tecla comum vira `toggle`.

Teclas fora da lista curta viram `keycode:0xNN` no config, então funciona para
o teclado inteiro. Se a tecla escreve um caractere (A, espaço, Delete), o app
avisa: o ditado vai disparar junto com a digitação. As boas são as que não
escrevem nada: **Page Up, Page Down**, Home, End, F13–F20.

A troca vale na hora, sem reiniciar o app: as teclas que o tap compara vivem
num `RwLock` compartilhado (`hotkey::ATUAIS`), trocado por `trocar_teclas` no
evento seguinte. Microfone e modo também entram sem relaunch — o `Recorder` é
aberto a cada captura. "Reiniciar o ditado" continua no menu para recarregar
**este arquivo** depois de editado à mão.

> Precisa do **Monitoramento de Entrada** liberado: é o mesmo event tap do
> atalho que lê a tecla. Sem ele o menu avisa em vez de ficar esperando.

## Linha de comando

O app é o caminho normal; a CLI existe para diagnóstico e scripts.

```bash
ditar --check          # diagnóstico completo (o mesmo do menu)
ditar --mics           # lista os microfones de entrada e o escolhido
ditar --testar [s]     # simula o atalho por s segundos (autoteste do fluxo)
ditar --once           # grava 3 s e transcreve
ditar --file fala.wav  # transcreve um WAV
ditar --setup          # cria o config e baixa o modelo
ditar --restart        # reabre o app (recarrega config e modelo)
ditar --permissoes     # pede as três permissões
ditar -v               # mostra o que está acontecendo
```

`--testar` é o teste que não depende de dedo humano: ele posta a mesma tecla no
tap, e o caminho inteiro (tap → microfone → Whisper → colagem) roda de verdade.
Para testar sem falar, `DITAR_FAKE_MIC=/tmp/fala.wav` troca o microfone por um
WAV. Um microfone escolhido (menu ou `mic` no config) **vence** a variável — é
assim que se sai do modo simulado sem reiniciar nada.

## Config (`~/.config/ditar/config.toml`)

Opcional — o app abre com os valores padrão, e o menu escreve nele sem apagar
os comentários.

```toml
model     = "~/.local/share/ditar/models/ggml-base-q5_1.bin"
language  = "pt"
threads   = 4
key       = "option_right"   # qualquer nome abaixo, ou keycode:0xNN
mode      = "hold"           # hold (segura) | toggle (aperta)
key2      = "option_left"    # "" desliga
mode2     = "toggle"
paste     = "clipboard"      # clipboard | type | none
mic       = ""               # id do CoreAudio; "" = padrao do sistema
sound     = true
gaia_url  = ""               # opcional: manda o texto também para o gaia serve
gaia_token = ""
```

## Modelo

O padrão é `ggml-base-q5_1` (60 MB) e o app baixa sozinho no primeiro uso.
Medido num MacBook Air Intel i5-8210Y, frases de 3–6 s:

| Modelo | Tamanho | Latência | Qualidade em pt |
|---|---|---|---|
| `ggml-base-q5_1` | 60 MB | **1,5 – 4 s** | boa; erra palavra rara |
| `ggml-small-q5_1` | 190 MB | 4 – 15 s | melhor, mas a espera incomoda |
| `ggml-small` | 490 MB | 6 – 65 s | igual ao q5_1, 3× mais lento |

O ganho grande não veio do modelo: carregar **uma vez** (~180 ms) e cortar o
encoder para o tamanho real do áudio (`audio_ctx`) em vez dos 30 s fixos do
whisper.cpp — de ~11 s para ~1,5 s na mesma frase.

## Como funciona

- **Um processo.** `NSStatusItem` (AppKit, via `objc2`) + `CGEventTap` +
  Whisper no mesmo binário. Antes havia um app Swift separado conversando por
  pipe; as duas metades nunca foram compiladas juntas, e o TCC via dois
  programas diferentes.
- **`CGEventTap` em `HeadInsertEventTap`** vê `FlagsChanged`. O callback **não
  pode bloquear** (o macOS desativa o tap por timeout); trabalho pesado vai
  para thread, e `TapDisabledByTimeout` religa o tap.
- **Segunda chance sem reiniciar**: um timer de 0,5 s tenta reabrir o tap
  quando o usuário concede Monitoramento de Entrada em Ajustes.
- **Colar > digitar.** O padrão copia, manda `Cmd+V` e devolve o clipboard
  anterior. Eventos do próprio ditar levam `MARCA_DITAR` (`kCGEventSourceUserData`)
  para o tap não confundir a colagem com "outra tecla".
- **Microfone a 48 kHz**: reamostragem para 16 kHz e corte de silêncio nas
  pontas antes do Whisper (silêncio nas pontas faz o modelo alucinar
  "Obrigado.").
- **Microfone escolhível por id** (`coreaudio:<uid>`), não por nome: o nome
  muda com o idioma do macOS e dois headsets podem se chamar igual. Se o
  aparelho some (headset desconectado), o ditado cai para o padrão do sistema e
  o menu avisa — em vez de ficar mudo em silêncio.
- **Entrada segura** (`IsSecureEventInputEnabled`): em campo de senha o tap
  nem abre a captura.
- **Início no login** por `SMAppService.mainAppService`, sem `.plist` nem
  `launchctl`.

## Limites conhecidos

- **Só macOS 13+** (usa `SMAppService`; o resto funciona em 12).
- **Sem TLS** na ponte com a Gaia.
- **Sem streaming**: transcreve quando você solta a tecla.
- **CPU**: em Mac Intel o `base` é o teto confortável. Em Apple Silicon use
  `ggml-small` ou `large-v3-turbo`.
- **Primeiro build**: ~8 min (compila whisper.cpp + ggml). Depois, incremental.

## Mapa do código

| Arquivo | Papel |
|---|---|
| `src/app.rs` | barra de menu, ícone, menu, permissões guiadas |
| `src/lib.rs` | orquestra: carrega modelo, abre atalho, reinicia |
| `src/main.rs` | CLI e entrada do app |
| `src/estado.rs` | estado compartilhado entre threads e UI |
| `src/hotkey.rs` | `CGEventTap`, estado por atalho, cancelamento do hold |
| `src/audio.rs` | cpal → f32 mono, 16 kHz, `trim_silence`, WAV |
| `src/whisper.rs` | whisper-rs: modelo carregado uma vez, `auto_audio_ctx` |
| `src/paste.rs` | entrega: `Cmd+V` via clipboard ou digitação |
| `src/permissoes.rs` | preflight e pedido sequencial das três permissões |
| `src/instalar.rs` | início no login (`SMAppService`) |
| `src/diagnostico.rs` | itens do `--check` |
| `src/teclas.rs` | tabela única de teclas (menu, config, autoteste) |
| `src/captura.rs` | "Escolher tecla…": a próxima tecla apertada vira o atalho |
| `src/autoteste.rs` | `--testar`: simula o atalho |
