// Search.h - comparação de texto da busca das Configurações: ignora acentos e maiúsculas.
#pragma once
#include <windows.h>
#include <string>

namespace srch {

// "Relógio" -> "relogio": separa cada letra do acento (é -> e + ´), tira os acentos e passa para minúsculas.
inline std::wstring Fold(const std::wstring& t) {
    std::wstring d, out;
    int n = t.empty() ? 0 : FoldStringW(MAP_COMPOSITE, t.c_str(), (int)t.size(), nullptr, 0);
    if (n > 0) { d.resize((size_t)n); n = FoldStringW(MAP_COMPOSITE, t.c_str(), (int)t.size(), &d[0], n); }
    if (n > 0) d.resize((size_t)n); else d = t; // sem a tabela do Windows: compara como está
    for (wchar_t c : d) if (c < 0x0300 || c > 0x036F) out += c;
    if (!out.empty()) CharLowerBuffW(&out[0], (DWORD)out.size());
    return out;
}
inline bool Match(const std::wstring& text, const std::wstring& query) { return Fold(text).find(Fold(query)) != std::wstring::npos; }

} // namespace srch
