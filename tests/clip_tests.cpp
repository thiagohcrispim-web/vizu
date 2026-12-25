// Histórico da área de transferência: o que nunca pode ser guardado, o limite de 200 e a gravação cifrada.
#define NOMINMAX
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include "../ClipStore.h"
#include <iostream>
#include <stdexcept>

static int checks = 0;
static void Check(bool ok, const char* message) { ++checks; if (!ok) throw std::runtime_error(message); }
static clip::Item Text(const std::wstring& t) { clip::Item i; i.type = clip::TypeOf(t); i.text = t; i.when = clip::Now(); i.app = L"notepad"; return i; }
static bool Exists(const std::wstring& p) { return GetFileAttributesW(p.c_str()) != INVALID_FILE_ATTRIBUTES; }
static bool Has(const std::vector<BYTE>& v, const void* p, size_t n) { return std::search(v.begin(), v.end(), (const BYTE*)p, (const BYTE*)p + n) != v.end(); }
static void Wipe(const std::wstring& dir) {
    WIN32_FIND_DATAW fd; HANDLE h = FindFirstFileW((dir + L"\\*").c_str(), &fd);
    if (h != INVALID_HANDLE_VALUE) { do DeleteFileW((dir + L"\\" + fd.cFileName).c_str()); while (FindNextFileW(h, &fd)); FindClose(h); }
    RemoveDirectoryW(dir.c_str());
}

static void Privacy() {
    clip::Marks m;
    Check(clip::MayStore(m), "sem marca: pode guardar");
    m.exclude = true; Check(!clip::MayStore(m), "ExcludeClipboardContentFromMonitorProcessing não entra");
    m = {}; m.viewerIgnore = true; Check(!clip::MayStore(m), "Clipboard Viewer Ignore não entra");
    m = {}; m.hasHistory = true; m.history = 0; Check(!clip::MayStore(m), "CanIncludeInClipboardHistory = 0 não entra");
    m.history = 1; Check(clip::MayStore(m), "CanIncludeInClipboardHistory = 1 pode");
    m.exclude = true; Check(!clip::MayStore(m), "a exclusão vence o 1");
    for (const wchar_t* e : {L"C:\\Program Files\\KeePass\\KeePass.exe", L"KEEPASSXC.EXE", L"1Password.exe", L"bitwarden.exe", L"1Password-BrowserSupport.exe", L"keepassxc-proxy.exe"})
        Check(clip::Ignored(e, L""), "gerenciador de senhas ignorado");
    for (const wchar_t* e : {L"notepad.exe", L"chrome.exe", L"", L"pass.exe"}) Check(!clip::Ignored(e, L""), "programa comum não é ignorado");
    Check(clip::Ignored(L"C:\\x\\Banco.exe", L" banco.exe ; \"Outro\""), "app da pessoa, com .exe");
    Check(clip::Ignored(L"outro.EXE", L"banco.exe;\"Outro\""), "app da pessoa, sem .exe");
    Check(!clip::Ignored(L"bancodobrasil.exe", L"banco"), "app da pessoa: nome exato");
    Check(!clip::Ignored(L"notepad.exe", L" ; ,"), "lista vazia não ignora tudo");
    Check(clip::SourceOk(true, L"notepad.exe", L"explorer.exe", L"") && clip::SourceOk(false, L"", L"notepad.exe", L""), "origem comum entra");
    Check(!clip::SourceOk(true, L"KeePassXC.exe", L"chrome.exe", L"") && !clip::SourceOk(true, L"x.exe", L"KeePass.exe", L"") && !clip::SourceOk(false, L"", L"Bitwarden.exe", L""), "gerenciador como dono ou na frente não entra");
    Check(!clip::SourceOk(true, L"", L"notepad.exe", L"") && !clip::SourceOk(false, L"", L"", L""), "origem desconhecida não entra");
    Check(clip::SecretLink(L"veja https://calendar.google.com/calendar/ical/eu%40gmail.com/private-0a1b/basic.ics") && !clip::SecretLink(L"https://calendar.google.com/calendar/u/0/r"), "link secreto do Google Agenda não entra");
}
static void Types() {
    using namespace clip;
    UINT c = 0;
    Check(TypeOf(L"#FF6633") == kColor && HexColor(L"#FF6633", &c) && c == 0xFF6633, "cor de 6");
    Check(HexColor(L"#f63", &c) && c == 0xFF6633, "cor de 3");
    Check(HexColor(L"#ff6633cc", &c) && c == 0xFF6633, "cor de 8 (com transparência)");
    Check(TypeOf(L" ff6633\r\n") == kColor, "cor sem # com espaço em volta");
    Check(TypeOf(L"123456") == kText && TypeOf(L"facade") == kText && TypeOf(L"#12345") == kText && TypeOf(L"#gggggg") == kText, "número e palavra não são cor");
    Check(TypeOf(L"https://a.com/x?y=1") == kLink && TypeOf(L"WWW.a.com") == kLink && TypeOf(L"mailto:a@b.c") == kLink, "links");
    Check(TypeOf(L"veja https://a.com") == kText && TypeOf(L"https://") == kText && TypeOf(L"https://a.com\nhttps://b.com") == kText, "texto com link é texto");
}
static void Limits(const std::wstring& dir) {
    clip::Store s(dir);
    Check(!s.Add(Text(L" \r\n ")), "texto em branco não entra");
    Check(!s.Add(Text(std::wstring(clip::kMaxText + 1, L'a'))) && s.items.empty(), "texto grande demais não entra nem cortado");
    Check(s.Add(Text(L"primeiro")), "primeiro");
    const DWORD first = s.items[0].id;
    s.Pin(first, true);
    for (int i = 0; i < 250; ++i) s.Add(Text(L"item " + std::to_wstring(i)));
    Check(s.items.size() == clip::kMaxItems, "limite de 200");
    Check(s.items[0].text == L"item 249", "o mais novo no topo");
    Check(s.Find(first) != nullptr, "fixado não sai pelo limite");
    Check(s.items[clip::kMaxItems - 2].text == L"item 51", "saíram os mais antigos");
    Check(s.View(-1, L"")[0] == clip::kMaxItems - 1, "fixado aparece primeiro");
    Check(s.Add(Text(L"item 100")) && s.items.size() == clip::kMaxItems && s.items[0].text == L"item 100", "repetido volta ao topo sem duplicar");
    Check(s.Add(Text(L"primeiro")) && s.items[0].id == first && s.items[0].pin, "repetido continua fixado");
    for (auto& i : s.items) i.pin = true;
    Check(!s.Add(Text(L"novo")) && s.items.size() == clip::kMaxItems, "200 fixados: não entra e nada some");
    s.items[5].pin = false; const DWORD loose = s.items[5].id;
    Check(s.Add(Text(L"novo")) && s.items.size() == clip::kMaxItems && !s.Find(loose), "sai só o que não está fixado");
    s.Clear();
    for (int i = 0; i < 40; ++i) s.Add(Text(std::to_wstring(i) + std::wstring(clip::kMaxText - 10, L'x')));
    size_t total = 0; for (auto& i : s.items) total += i.text.size();
    Check(total <= clip::kMaxTextTotal && s.items.size() > 20 && s.items[0].text.rfind(L"39", 0) == 0, "limite do texto todo");
    s.Clear();
}
static void Search(const std::wstring& dir) {
    clip::Store s(dir);
    s.Add(Text(L"Reunião de criação")); s.Add(Text(L"#00FF88")); s.Add(Text(L"https://vizu.app")); s.Add(Text(L"Lista de compras"));
    Check(s.View(-1, L"").size() == 4 && s.View(clip::kColor, L"").size() == 1 && s.View(clip::kImage, L"").empty(), "filtro por tipo");
    Check(s.View(-1, L"LISTA").size() == 1, "busca sem diferenciar maiúscula");
    Check(s.View(-1, L"criacao").size() == 1, "busca sem acento");
    Check(s.View(clip::kLink, L"lista").empty() && s.View(-1, L"zzz").empty(), "busca e filtro juntos");
    Check(s.View(-1, L"notepad").size() == 4, "busca pelo programa");
    s.Remove(s.items[0].id); Check(s.items.size() == 3 && s.items[0].text == L"https://vizu.app", "apagar um");
    clip::Item late = Text(L"atrasado"); late.when = s.items[0].when - 1; s.Add(late);
    Check(s.items[0].text == L"https://vizu.app" && s.Find(late.id) == nullptr && s.items.size() == 4, "o que atrasou entra na ordem da cópia");
}
static void Disk(const std::wstring& dir) {
    const std::wstring secret = L"texto-reservado-ação-123";
    std::vector<BYTE> raw;
    {
        clip::Store s(dir);
        Check(s.Load() && s.items.empty(), "sem arquivo começa vazio");
        s.Add(Text(secret)); s.Pin(s.items[0].id, true); s.Add(Text(L"#ABCDEF"));
        // DIB 24 bits de 300 x 20
        BITMAPINFOHEADER b = {sizeof(b), 300, 20, 1, 24, BI_RGB, 0, 0, 0, 0, 0};
        std::vector<BYTE> dib(sizeof(b) + 900 * 20, 0x40); memcpy(dib.data(), &b, sizeof(b));
        clip::Item it; it.when = clip::Now(); std::vector<BYTE> png;
        Check(clip::MakeImage(clip::DibToBmp(dib.data(), dib.size()), false, it, png) && it.w == 300 && it.h == 20 && !it.thumb.empty(), "imagem vira PNG com miniatura");
        Check(s.Add(it, &png) && s.items[0].type == clip::kImage, "imagem entra");
        Check(s.Add(it, &png) && s.items.size() == 3, "imagem repetida não duplica");
        std::vector<BYTE> back;
        Check(s.Image(s.items[0].id, back) && back == png, "imagem volta igual");
        Check(clip::ReadAll(s.ImagePath(s.items[0].id), raw) && !Has(raw, "PNG", 3) && !Has(raw, "IHDR", 4), "imagem cifrada no disco");
        std::vector<BYTE> big(clip::kMaxImage + 1); clip::Item g = it; g.hash = 1;
        Check(!s.Add(g, &big) && s.items.size() == 3, "imagem acima do limite não entra");
        Check(s.Save(), "gravar");
        Check(clip::ReadAll(s.ListPath(), raw) && !Has(raw, secret.data(), secret.size() * 2) && !Has(raw, "texto-reservado", 15), "lista cifrada no disco");
        Check(!Exists(s.ListPath() + L".tmp"), "sem temporário para trás");
    }
    clip::Store s(dir);
    Check(s.Load() && s.items.size() == 3 && s.items[2].text == secret && s.items[2].pin && s.items[2].app == L"notepad", "abre como estava");
    const DWORD img = s.items[0].id;
    s.Add(Text(L"depois")); Check(s.items[0].id > img, "número novo não repete");
    { HANDLE h = CreateFileW((dir + L"\\999.img").c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, 0, nullptr); CloseHandle(h); }
    clip::Store t(dir); t.Load(); Check(!Exists(dir + L"\\999.img") && Exists(t.ImagePath(img)), "imagem perdida é apagada; a da lista fica");
    // Arquivo mexido: não abre e não cai.
    std::vector<BYTE> bad = raw; bad[bad.size() / 2] ^= 0xFF;
    { HANDLE h = CreateFileW(s.ListPath().c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, 0, nullptr); DWORD w; WriteFile(h, bad.data(), (DWORD)bad.size(), &w, nullptr); CloseHandle(h); }
    clip::Store u(dir); Check(!u.Load() && u.items.empty(), "arquivo estragado começa vazio");
    // Cifrado, mas com tamanho mentiroso por dentro.
    std::vector<BYTE> fake(64, 0xFF); const DWORD head[3] = {0x314C4356, 5, 1}; memcpy(fake.data(), head, 12);
    Check(clip::WriteSealed(s.ListPath(), fake), "gravar lista falsa");
    clip::Store v(dir); Check(!v.Load() && v.items.empty(), "tamanho mentiroso é recusado");
    s.Clear(); Check(s.Save() && !Exists(s.ListPath()) && !Exists(s.ImagePath(img)), "apagar tudo tira a lista e as imagens do disco");
    std::vector<BYTE> x;
    Check(clip::DibToBmp((const BYTE*)"abc", 3).empty(), "DIB curto");
    clip::Item it; Check(!clip::MakeImage(std::vector<BYTE>(100, 7), true, it, x), "PNG falso recusado");
}

int wmain() {
    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    wchar_t tmp[MAX_PATH]; GetTempPathW(MAX_PATH, tmp);
    const std::wstring dir = std::wstring(tmp) + L"vizu-clip-tests-" + std::to_wstring(GetCurrentProcessId());
    int code = 0;
    try { Wipe(dir); Privacy(); Types(); Limits(dir); Search(dir); Disk(dir); std::cout << "clip: " << checks << " testes OK\n"; }
    catch (const std::exception& e) { std::cerr << "FALHOU: " << e.what() << "\n"; code = 1; }
    Wipe(dir);
    return code;
}
