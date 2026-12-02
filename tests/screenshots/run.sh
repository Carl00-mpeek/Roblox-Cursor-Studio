#!/usr/bin/env bash
# Uygulamayı Linux'ta Wine ile açıp her sayfanın ekran görüntüsünü alır (CI ve yerel deneme).
#
#   tests/screenshots/run.sh <rbx-cursor-studio.exe> <çıktı klasörü>
#
# Gerekenler: wine64, Xvfb, ImageMagick (import), xdotool, fonts-inter, fonts-dejavu.
# Gerçek Roblox yerine sahte bir sürüm klasörü (varsayılan imleçler + font aileleri) ve örnek bir
# font kütüphanesi hazırlanır. Segoe UI yerine Inter kullanıldığı için yazılar Windows'takinden
# biraz farklı görünür; düzen ve renkler aynıdır.
set -euo pipefail

EXE=$(readlink -f "$1")
OUT=$(mkdir -p "$2" && readlink -f "$2")
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
WORK=$(mktemp -d)
export WINEPREFIX="$WORK/prefix"
WINE64=/usr/lib/wine/wine64
[ -x "$WINE64" ] || WINE64=$(command -v wine64 || command -v wine)
WINESERVER=/usr/lib/wine/wineserver
[ -x "$WINESERVER" ] || WINESERVER=$(command -v wineserver)

# Wine bazı ortam değişkenleriyle başlarken çöküyor; her çağrı yalın bir ortamla yapılır.
wine_env() {
  env -i HOME="$HOME" PATH=/usr/bin:/bin DISPLAY="$DISPLAY" WINEPREFIX="$WINEPREFIX" WINEDEBUG=-all "$@"
}

if [ -z "${DISPLAY:-}" ]; then
  export DISPLAY=:97
  Xvfb "$DISPLAY" -screen 0 1400x900x24 >/dev/null 2>&1 &
  XVFB_PID=$!
  trap 'kill $XVFB_PID 2>/dev/null || true; wine_env "$WINESERVER" -k 2>/dev/null || true; rm -rf "$WORK"' EXIT
  sleep 2
else
  trap 'wine_env "$WINESERVER" -k 2>/dev/null || true; rm -rf "$WORK"' EXIT
fi

wine_env "$WINE64" wineboot -i >/dev/null 2>&1 || true
wine_env "$WINESERVER" -w || true

U="$WINEPREFIX/drive_c/users/$(whoami)/AppData"
FONTS="$WINEPREFIX/drive_c/windows/Fonts"
INTER=$(dirname "$(fc-match -f '%{file}' 'Inter:style=Regular')")
DEJAVU=$(dirname "$(fc-match -f '%{file}' 'DejaVu Sans')")

# Segoe UI yerine Inter, sembol fontu yerine DejaVu Sans.
cp "$INTER/Inter-Regular.otf" "$FONTS/segoeui.ttf"
cp "$INTER/Inter-Bold.otf" "$FONTS/segoeuib.ttf"
cp "$INTER/Inter-SemiBold.otf" "$FONTS/seguisb.ttf"
cp "$DEJAVU/DejaVuSans.ttf" "$FONTS/seguisym.ttf"

# Sahte Roblox sürümü: varsayılan imleçler (biri özel/mavi) ve birkaç font ailesi.
V="$U/Local/Roblox/Versions/version-0123456789abcdef"
mkdir -p "$V/content/textures/Cursors/KeyboardMouse" "$V/content/fonts/families"
cp "$ROOT/assets/originals/ArrowCursor.png" "$ROOT/assets/originals/IBeamCursor.png" "$V/content/textures/Cursors/KeyboardMouse/"
convert "$ROOT/assets/originals/ArrowFarCursor.png" -fill '#3B82F6' -colorize 70% "$V/content/textures/Cursors/KeyboardMouse/ArrowFarCursor.png"
cp "$ROOT/assets/originals/MouseLockedCursor.png" "$V/content/textures/"
touch "$V/RobloxPlayerBeta.exe"
for f in "BuilderSans:Builder Sans" "GothamSSm:Gotham SSm" "SourceSansPro:Source Sans Pro" "Roboto:Roboto" "Arial:Arial" "TwemojiMozilla:Twemoji Mozilla"; do
  id=${f%%:*}; name=${f#*:}
  printf '{"name":"%s","faces":[{"name":"Regular","weight":400,"style":"normal","assetId":"rbxasset://fonts/%s-Regular.ttf"},{"name":"Bold","weight":700,"style":"normal","assetId":"rbxasset://fonts/%s-Bold.ttf"}]}' \
    "$name" "$id" "$id" > "$V/content/fonts/families/$id.json"
done

# Uygulama verisi: Türkçe, örnek font kütüphanesi ve uygulanmış bir font seçimi.
C="$U/Roaming/RBXCursorStudio"
mkdir -p "$C/fonts"
cp "$DEJAVU/DejaVuSerif.ttf" "$DEJAVU/DejaVuSerif-Bold.ttf" "$INTER/Inter-Regular.otf" "$C/fonts/"
cat > "$C/config.json" <<'JSON'
{"language":"tr","robloxFont":"DejaVuSerif.ttf","robloxFontBold":"DejaVuSerif-Bold.ttf","robloxFontFamilies":["BuilderSans","GothamSSm"]}
JSON

# Windows vurgu rengi (Ayarlar > Görünüm'deki "Sistem rengi" seçeneği için).
wine_env "$WINE64" reg add 'HKCU\Software\Microsoft\Windows\DWM' /v AccentColor /t REG_DWORD /d 0xffd77800 /f >/dev/null 2>&1 || true

cp "$EXE" "$WINEPREFIX/drive_c/rbxcs.exe"

shoot() {
  local view=$1 name=$2
  wine_env RBXCS_START_VIEW="$view" "$WINE64" explorer /desktop=shot,1200x760 'C:\rbxcs.exe' >/dev/null 2>&1 &
  local pid=$!
  sleep "${SHOT_WAIT:-12}"
  local win
  if xdotool search --name 'RBX Cursor Studio' >/dev/null 2>&1; then
    read -r sw sh < <(xdotool getdisplaygeometry)
    xdotool mousemove "$((sw - 1))" "$((sh - 1))" || true
    sleep 1
    # Wine sanal masaüstü (1200x760 = uygulama penceresi) ekranın ortasına yerleşir.
    import -window root -crop "1200x760+$(((sw - 1200) / 2))+$(((sh - 760) / 2))" +repage "$OUT/$name.png"
    echo "ekran görüntüsü: $name.png"
  else
    echo "UYARI: $view için pencere bulunamadı" >&2
  fi
  wine_env "$WINESERVER" -k 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  sleep 1
}

shoot home            01-ana-sayfa
shoot packs           02-paketler
shoot anim            03-animasyon
shoot fonts           04-font
shoot settings:general     05-ayarlar-genel
shoot settings:appearance  06-ayarlar-gorunum
shoot settings:effects     07-ayarlar-efektler
shoot settings:automation  08-ayarlar-otomasyon
shoot color           09-renk-degistirici
shoot editor          10-imlec-duzenleyici
