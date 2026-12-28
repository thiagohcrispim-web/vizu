#!/bin/sh
# Bibliotecas nativas que continuam em C/C++ (libwebp, libcdr, pdfium), nas mesmas versões e com os mesmos SHA-256 do C++.
# Não repete a receita: executa o trecho do ../build.sh que as compila, com saída em ../build/rust-nativas e sem -flto
# (o bytecode de LTO do GCC não liga com o rustc). Fontes baixadas e pdfium.dll.gz são os mesmos de ../build.
set -e
cd "$(dirname "$0")/.."
N=build/rust-nativas
if [ -f $N/webp/libwebp.a ] && [ -f $N/cdr/libvizucdr.a ] && [ -f build/pdfium.dll.gz ]; then exit 0; fi
trecho=$(sed -n '/^# libwebp (só o codificador)/,/^CDR_FLAGS=/p' build.sh | sed "s#-flto ##g; s#build/webp#$N/webp#g; s#build/cdr/#$N/cdr/#g")
case "$trecho" in *libwebp.a*pdfium.dll.gz*libvizucdr.a*) ;; *) echo "nativas.sh: não achei o trecho das bibliotecas no build.sh" >&2; exit 1;; esac
sh -ec "$trecho"
