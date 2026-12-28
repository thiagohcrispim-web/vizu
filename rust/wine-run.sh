#!/bin/sh
# Roda um .exe do Windows no wine, num prefixo só do Vizu em Rust (nunca o ~/.wine), sem rede e sem relatórios de erro.
# Uso: ./wine-run.sh programa.exe [argumentos]      É também o "runner" do cargo (cargo test, cargo run).
aqui=$(cd "$(dirname "$0")" && pwd)
export WINEPREFIX="${WINEPREFIX:-${aqui%/*}/build/wine-rust}" WINEDEBUG="${WINEDEBUG:--all}" WINEDLLOVERRIDES="${WINEDLLOVERRIDES:-mscoree,mshtml=;winemenubuilder.exe,winedbg.exe=d}"
export LC_ALL=C.UTF-8 # sem um locale UTF-8 o wine não cria arquivos com acento
export HOME="$WINEPREFIX/casa" # o wine liga Documentos e Área de Trabalho ao HOME: o seu fica fora disto
mkdir -p "$HOME" "$WINEPREFIX/run/$(id -u)"; chmod 700 "$WINEPREFIX/run/$(id -u)"
# Espaço próprio, só deste processo (nada muda na máquina): sem rede, para nenhum teste falar com o servidor de relatórios
# ou de atualização (VIZU_REDE=1 libera; o 127.0.0.1 continua valendo, só para os servidores de mentira dos testes), e com /run/user/<uid>, sem o qual o wineserver do Ubuntu 24.04 cai com "free(): invalid pointer".
if [ -z "$VIZU_WINE_NS" ] && unshare -mn true 2>/dev/null; then
  rede=n; [ -z "$VIZU_REDE" ] || rede=
  VIZU_WINE_NS=1 exec unshare -m$rede sh -c '[ -z "$1" ] || ip link set lo up 2>/dev/null || python3 -c "import fcntl,socket,struct; fcntl.ioctl(socket.socket(), 0x8914, struct.pack(\"16sH22x\", b\"lo\", 1))"; shift; [ -d "/run/user/$(id -u)" ] || [ ! -d /run/user ] || mount --bind "$WINEPREFIX/run" /run/user; exec "$0" "$@"' "$0" "$rede" "$@"
fi
if [ ! -f "$WINEPREFIX/.vizu-pronto" ]; then
  timeout 120 wineboot -i >/dev/null 2>&1 || { echo "wine-run.sh: o wineboot falhou" >&2; exit 1; }
  for v in SendReports AutoUpdate; do wine reg add 'HKCU\Software\DesignThumbs' /v $v /t REG_DWORD /d 0 /f >/dev/null 2>&1; done
  wineserver -w; touch "$WINEPREFIX/.vizu-pronto"
fi
if [ -z "$DISPLAY" ] && command -v xvfb-run >/dev/null; then exec xvfb-run -a wine "$@"; fi
exec wine "$@"
