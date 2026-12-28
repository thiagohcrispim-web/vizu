#!/bin/sh
# Abre o Vizu de verdade no wine e confere: sobe, a segunda instância sai na hora, /quit encerra com código 0 e não houve panic.
# Uso: ./fumaca.sh Vizu.exe [arquivo.png]     Com o segundo argumento, guarda uma foto da tela.
[ -n "$DISPLAY" ] || exec xvfb-run -a -s "-screen 0 1280x800x24" "$0" "$@"
aqui=$(cd "$(dirname "$0")" && pwd); exe=$1
falha() { echo "FALHOU: $1"; "$aqui/wine-run.sh" "$exe" /quit >/dev/null 2>&1; exit 1; }
export WINEPREFIX="${WINEPREFIX:-$aqui/../build/wine-rust}"
"$aqui/wine-run.sh" cmd /c exit >/dev/null 2>&1 # garante o prefixo pronto
log=$(find "$WINEPREFIX" -path '*Local/DesignThumbs/erros.log' 2>/dev/null | head -1)
antes=0; [ -f "$log" ] && antes=$(wc -c < "$log")
"$aqui/wine-run.sh" "$exe" /settings & um=$!
sleep 8
kill -0 $um 2>/dev/null || falha "o Vizu fechou logo depois de abrir"
timeout 20 "$aqui/wine-run.sh" "$exe" /settings || falha "a segunda instância não saiu com código 0"
[ -z "$2" ] || { sleep 1; import -window root "$2" 2>/dev/null || xwd -root -silent > "$2.xwd"; }
kill -0 $um 2>/dev/null || falha "a primeira instância caiu"
timeout 20 "$aqui/wine-run.sh" "$exe" /quit || falha "/quit"
n=0; while kill -0 $um 2>/dev/null; do n=$((n+1)); [ $n -lt 40 ] || falha "não encerrou em 10 s"; sleep 0.25; done
wait $um || falha "a primeira instância saiu com código $?"
log=$(find "$WINEPREFIX" -path '*Local/DesignThumbs/erros.log' 2>/dev/null | head -1)
[ -f "$log" ] || falha "sem erros.log"
novo=$(tail -c +$((antes + 1)) "$log")
echo "$novo"
echo "$novo" | grep -q "panic em" && { echo "FALHOU: panic no erros.log"; exit 1; }
echo "fumaça: ok"
