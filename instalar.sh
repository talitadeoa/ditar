#!/bin/bash
# Instala o Ditar.app — sem terminal, sem sudo, sem launchctl.
#
# Uso normal: clique duas vezes neste arquivo no Finder. Ele compila (se
# preciso), monta /Applications/Ditar.app, assina com o identificador estável
# e abre o app. É idempotente: rodar de novo atualiza o app no lugar.
#
# Atalho: se preferir o terminal, `./instalar.sh` faz o mesmo.

set -euo pipefail

RAIZ="$(cd "$(dirname "$0")" && pwd)"
APP="/Applications/Ditar.app"
BIN="$RAIZ/target/release/ditar"
ID="br.com.ditar"

log() { printf '%s\n' "$*"; }
erro() {
  printf '\n%s\n' "$*" >&2
  # Em duplo-clique não há terminal: mostra também numa janela.
  osascript -e "display alert \"Ditar\" message \"${*//\"/\\\"}\" as critical" >/dev/null 2>&1 || true
  exit 1
}

cd "$RAIZ"

# 1) Compilar, se preciso.
if [ ! -x "$BIN" ]; then
  command -v cargo >/dev/null 2>&1 || erro \
    "O cargo (Rust) não está instalado. Instale com: brew install rust
     Depois rode este instalador de novo."
  log "==> compilando (a primeira vez leva alguns minutos)…"
  cargo build --release || erro "falhou a compilação — veja o erro acima"
fi

# 2) Montar o bundle.
log "==> criando $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/ditar"
chmod 755 "$APP/Contents/MacOS/ditar"

VERSION="$(grep -m1 '^version' "$RAIZ/Cargo.toml" | cut -d'"' -f2)"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Ditar</string>
  <key>CFBundleDisplayName</key><string>Ditar</string>
  <key>CFBundleIdentifier</key><string>${ID}</string>
  <key>CFBundleExecutable</key><string>ditar</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
  <key>NSMicrophoneUsageDescription</key>
  <string>O Ditar grava a sua fala para transcrever localmente (Whisper). Nada sai do Mac.</string>
  <key>NSHumanReadableCopyright</key><string>Ditado local com Whisper</string>
</dict>
</plist>
PLIST

# 3) Assinar. O requisito designado é o **identificador**, não o cdhash:
#    assim um build novo continua sendo "o mesmo app" para o TCC e mantém as
#    permissões. (A assinatura ad-hoc padrão usa o cdhash, e cada instalação
#    pedia as permissões de novo — foi o que encheu Acessibilidade de "ditar".)
log "==> assinando (ad-hoc, requisito estável por identificador)"
codesign --force --sign - --identifier "$ID" \
  --requirements "=designated => identifier \"$ID\"" \
  "$APP" >/dev/null 2>&1 || codesign --force --sign - --identifier "$ID" "$APP"

codesign --verify --strict "$APP" || erro "a assinatura do app falhou"

# 4) Registrar no LaunchServices para o ícone/nome aparecerem certo.
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister \
  -f "$APP" >/dev/null 2>&1 || true

# 5) Abrir. O app pede as permissões na primeira vez, com o próprio nome.
log "==> abrindo o Ditar"
open "$APP"
log ""
log "Pronto. O ícone do microfone está na barra de menu."
log "Se o macOS pedir permissões, aceite — e depois use o menu para conferir."
