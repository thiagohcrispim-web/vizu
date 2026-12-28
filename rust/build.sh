#!/bin/sh
# Compila o Vizu em Rust: build/rust-saida/Vizu.exe e DesignThumbs.dll. Não toca no Vizu.exe do C++, que continua sendo o publicado.
# ./build.sh          compila (release)
# ./build.sh testes   compila, roda os testes no wine e abre o programa de verdade (abrir, segunda instância, /quit)
# Para trabalhar no dia a dia: cargo build, cargo test -p vizu-core. Dois agentes na mesma máquina: cada um com seu CARGO_TARGET_DIR.
set -e
aqui=$(cd "$(dirname "$0")" && pwd); raiz=${aqui%/*}; saida="$raiz/build/rust-saida"
alvo="${CARGO_TARGET_DIR:-$raiz/build/rust}/x86_64-pc-windows-gnu/release"
cd "$aqui"
[ -f "$raiz/build/pdfium.dll.gz" ] || { echo "falta build/pdfium.dll.gz: rode ./build.sh (o do C++) uma vez, ele baixa e confere o pdfium"; exit 1; }
[ -f "$raiz/build/rust-nativas/cdr/libvizucdr.a" ] && [ -f "$raiz/build/rust-nativas/webp/libwebp.a" ] || ./nativas.sh
mkdir -p "$saida"
cargo build --release --locked -p design_thumbs
cp "$alvo/design_thumbs.dll" "$saida/DesignThumbs.dll"
VIZU_DLL="$saida/DesignThumbs.dll" cargo build --release --locked -p vizu
cp "$alvo/vizu.exe" "$saida/Vizu.exe"

# Só DLLs do Windows: nada do MinGW pode faltar no PC da pessoa.
for f in Vizu.exe DesignThumbs.dll; do
  x86_64-w64-mingw32-objdump -p "$saida/$f" | sed -n 's/.*DLL Name: //p' | grep -iE 'libstdc|libgcc|winpthread' && { echo "$f depende de DLL do MinGW"; exit 1; } || true
done
for n in DllGetClassObject DllCanUnloadNow DllRegisterServer DllUnregisterServer; do
  x86_64-w64-mingw32-objdump -p "$saida/DesignThumbs.dll" | grep -qw "$n" || { echo "a DLL não exporta $n"; exit 1; }
done
ls -l "$saida/Vizu.exe" "$saida/DesignThumbs.dll"
[ "$1" = testes ] || exit 0

cargo test --locked --workspace
exec ./fumaca.sh "$saida/Vizu.exe"
