// Ponte em C para a libcdr (C++). Só o que o Rust não consegue chamar direto: classes virtuais e std::string.
// .cc de propósito: o pré-teste do C++ cobra que todo .cpp do repositório entre no Vizu.exe em C++.
// Dono: agente A (acrescente aqui o RVNGDrawingInterface que repassa cada comando para o Rust).
#include <libcdr/libcdr.h>
#include <librevenge-stream/librevenge-stream.h>

// 0: não é CorelDRAW; 1: CDR; 2: CMX. Exceção de C++ nunca atravessa para o Rust.
extern "C" int vizu_cdr_tipo(const unsigned char* dados, unsigned long tam) {
    try {
        librevenge::RVNGStringStream s(dados, tam);
        if (libcdr::CDRDocument::isSupported(&s)) return 1;
        s.seek(0, librevenge::RVNG_SEEK_SET);
        return libcdr::CMXDocument::isSupported(&s) ? 2 : 0;
    } catch (...) { return 0; }
}
