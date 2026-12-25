// ClipStore.h - histórico da área de transferência: o que pode entrar, limites, busca e gravação cifrada.
// Sem janela e sem ler a área de transferência (isso fica no Clipboard.inc.h): tudo aqui é testado em tests/clip_tests.cpp.
// Nada sai deste PC. A lista e cada imagem são gravadas com a DPAPI: só este usuário do Windows consegue abrir.
#pragma once
#include <windows.h>
#include <objbase.h>
#include <wincrypt.h>
#include <wincodec.h>
#include <shlwapi.h>
#include <algorithm>
#include <string>
#include <vector>

namespace clip {

enum Type : BYTE { kText, kLink, kColor, kImage, kFiles, kTypes };
constexpr size_t kMaxItems = 200;
constexpr size_t kMaxText = 256 * 1024;            // letras num item; texto maior não entra (cortar estragaria o colar)
constexpr size_t kMaxTextTotal = 8 * 1024 * 1024;  // letras na lista toda
constexpr size_t kMaxRaw = 128u << 20;             // imagem ainda crua, como o outro programa entregou
constexpr size_t kMaxImage = 10u << 20;            // imagem já em PNG
constexpr ULONGLONG kMaxImages = 200ull << 20;     // todas as imagens guardadas
constexpr UINT kThumb = 96;

struct Item {
    DWORD id = 0;
    Type type = kText;
    bool pin = false;
    ULONGLONG when = 0;        // FILETIME
    std::wstring text;         // texto, link, cor ou um caminho por linha
    std::wstring app;          // programa de onde veio, sem ".exe"
    ULONGLONG hash = 0;        // imagens: para reconhecer a repetida
    DWORD w = 0, h = 0, bytes = 0;
    std::vector<BYTE> thumb;   // imagens: miniatura em PNG
};

// ---------- privacidade ----------

// O que o programa de origem marcou junto do conteúdo.
struct Marks {
    bool exclude = false;      // ExcludeClipboardContentFromMonitorProcessing (basta existir)
    bool viewerIgnore = false; // "Clipboard Viewer Ignore", a marca antiga dos gerenciadores de senha
    bool hasHistory = false;   // CanIncludeInClipboardHistory existe...
    DWORD history = 0;         // ...e o valor dela (0 = não guardar)
};
inline bool MayStore(const Marks& m) { return !m.exclude && !m.viewerIgnore && !(m.hasHistory && m.history == 0); }

inline std::wstring Lower(std::wstring s) { if (!s.empty()) CharLowerBuffW(&s[0], (DWORD)s.size()); return s; }
// "C:\x\KeePass.exe" -> "KeePass"
inline std::wstring Stem(const std::wstring& exe) {
    size_t a = exe.find_last_of(L"\\/");
    std::wstring s = a == std::wstring::npos ? exe : exe.substr(a + 1);
    if (s.size() > 4 && Lower(s.substr(s.size() - 4)) == L".exe") s.resize(s.size() - 4);
    return s;
}
inline const wchar_t* const kIgnored[] = {L"KeePass", L"KeePassXC", L"1Password", L"Bitwarden"}; // sempre ignorados
inline std::vector<std::wstring> SplitApps(const std::wstring& list) { // "a.exe; b" -> a, b
    std::vector<std::wstring> out;
    std::wstring cur;
    for (size_t i = 0; i <= list.size(); ++i) {
        if (i < list.size() && !wcschr(L";,\r\n", list[i])) { cur += list[i]; continue; }
        cur.erase(0, cur.find_first_not_of(L" \t\"")); cur.erase(cur.find_last_not_of(L" \t\"") + 1);
        cur = Stem(cur);
        if (!cur.empty()) out.push_back(cur);
        cur.clear();
    }
    return out;
}
// Os quatro da lista valem também para os auxiliares ("1Password-BrowserSupport"); os da pessoa, pelo nome exato.
inline bool Ignored(const std::wstring& exe, const std::wstring& extra) {
    const std::wstring s = Lower(Stem(exe));
    if (s.empty()) return false;
    for (const wchar_t* k : kIgnored) if (s.rfind(Lower(k), 0) == 0) return true;
    for (const std::wstring& e : SplitApps(extra)) if (s == Lower(e)) return true;
    return false;
}
// De onde veio: o dono da cópia e o programa da frente não podem estar na lista. Dono que não deu para identificar não entra.
inline bool SourceOk(bool hasOwner, const std::wstring& owner, const std::wstring& front, const std::wstring& extra) {
    if (hasOwner ? owner.empty() : front.empty()) return false;
    return !Ignored(owner, extra) && !Ignored(front, extra);
}

// ---------- tipo do texto ----------

inline std::wstring Trim(const std::wstring& s) {
    size_t a = s.find_first_not_of(L" \t\r\n"), b = s.find_last_not_of(L" \t\r\n");
    return a == std::wstring::npos ? L"" : s.substr(a, b - a + 1);
}
// "#F63", "#FF6633", "#FF6633CC" ou "FF6633" (sem #, só com letra e número juntos: "123456" é número e "facade" é palavra).
inline bool HexColor(const std::wstring& t, UINT* rgb) {
    const bool sharp = !t.empty() && t[0] == L'#';
    const std::wstring h = sharp ? t.substr(1) : t;
    if (!(h.size() == 6 || (sharp && (h.size() == 3 || h.size() == 8)))) return false;
    bool digit = false, letter = false;
    for (wchar_t c : h) { if (c >= L'0' && c <= L'9') digit = true; else if ((c >= L'a' && c <= L'f') || (c >= L'A' && c <= L'F')) letter = true; else return false; }
    if (!sharp && !(digit && letter)) return false;
    std::wstring f = h.size() == 3 ? std::wstring{h[0], h[0], h[1], h[1], h[2], h[2]} : h.substr(0, 6);
    if (rgb) *rgb = (UINT)wcstoul(f.c_str(), nullptr, 16);
    return true;
}
inline Type TypeOf(const std::wstring& text) {
    const std::wstring t = Trim(text);
    if (HexColor(t, nullptr)) return kColor;
    if (t.size() <= 4096 && t.find_first_of(L" \t\r\n") == std::wstring::npos) {
        const std::wstring l = Lower(t);
        for (const wchar_t* p : {L"https://", L"http://", L"www.", L"mailto:"}) if (l.rfind(p, 0) == 0 && l.size() > wcslen(p)) return kLink;
    }
    return kText;
}
// O link secreto do Google Agenda abre a agenda inteira: vale como senha e não entra no histórico.
inline bool SecretLink(const std::wstring& text) {
    const std::wstring l = Lower(text);
    return l.find(L"calendar.google.com/calendar/ical/") != std::wstring::npos && l.find(L"/private-") != std::wstring::npos;
}
inline ULONGLONG Hash(const void* p, size_t n) { // FNV-1a
    ULONGLONG h = 1469598103934665603ull;
    for (size_t i = 0; i < n; ++i) h = (h ^ ((const BYTE*)p)[i]) * 1099511628211ull;
    return h;
}
inline ULONGLONG Now() { FILETIME f; GetSystemTimeAsFileTime(&f); return (ULONGLONG)f.dwHighDateTime << 32 | f.dwLowDateTime; }

// ---------- cifra ----------

inline bool Crypt(bool protect, const std::vector<BYTE>& in, std::vector<BYTE>& out) {
    static BYTE salt[] = "Vizu.Clip.1";
    DATA_BLOB i = {(DWORD)in.size(), (BYTE*)in.data()}, e = {sizeof(salt) - 1, salt}, o = {};
    if (in.empty() || !(protect ? CryptProtectData(&i, nullptr, &e, nullptr, nullptr, CRYPTPROTECT_UI_FORBIDDEN, &o)
                                : CryptUnprotectData(&i, nullptr, &e, nullptr, nullptr, CRYPTPROTECT_UI_FORBIDDEN, &o))) return false;
    out.assign(o.pbData, o.pbData + o.cbData);
    SecureZeroMemory(o.pbData, o.cbData);
    LocalFree(o.pbData);
    return true;
}
inline bool ReadAll(const std::wstring& path, std::vector<BYTE>& out) {
    HANDLE f = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, 0, nullptr);
    if (f == INVALID_HANDLE_VALUE) return false;
    LARGE_INTEGER n = {}; DWORD got = 0;
    bool ok = GetFileSizeEx(f, &n) && n.QuadPart > 0 && n.QuadPart < (64 << 20);
    if (ok) { out.resize((size_t)n.QuadPart); ok = ReadFile(f, out.data(), (DWORD)out.size(), &got, nullptr) && got == out.size(); }
    CloseHandle(f);
    return ok;
}
// Cifra e grava num temporário, trocando no fim. Sem cifra não grava: o conteúdo nunca vai em claro para o disco.
inline bool WriteSealed(const std::wstring& path, const std::vector<BYTE>& plain) {
    std::vector<BYTE> sealed;
    if (!Crypt(true, plain, sealed)) return false;
    const std::wstring tmp = path + L".tmp";
    HANDLE f = CreateFileW(tmp.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f == INVALID_HANDLE_VALUE) return false;
    DWORD w = 0;
    bool ok = WriteFile(f, sealed.data(), (DWORD)sealed.size(), &w, nullptr) && w == sealed.size();
    CloseHandle(f);
    ok = ok && MoveFileExW(tmp.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH);
    if (!ok) DeleteFileW(tmp.c_str());
    return ok;
}
inline bool ReadSealed(const std::wstring& path, std::vector<BYTE>& plain) {
    std::vector<BYTE> sealed;
    return ReadAll(path, sealed) && Crypt(false, sealed, plain);
}

// ---------- a lista ----------

class Store {
public:
    std::vector<Item> items; // o mais novo primeiro

    explicit Store(std::wstring folder = L"") : dir(std::move(folder)) {}

    std::wstring ListPath() const { return dir + L"\\lista.dat"; }
    std::wstring ImagePath(DWORD id) const { return dir + L"\\" + std::to_wstring(id) + L".img"; }

    // Guarda um item (png: a imagem, se for uma). Repetido volta para o topo e continua fixado. false = não entrou.
    bool Add(Item it, const std::vector<BYTE>* png = nullptr) {
        if (it.type == kImage) {
            if (!png || png->empty() || png->size() > kMaxImage) return false;
            it.bytes = (DWORD)png->size();
        } else if (Trim(it.text).empty() || it.text.size() > kMaxText) return false;
        for (size_t i = 0; i < items.size(); ++i) {
            const Item& o = items[i];
            if (it.type == kImage ? o.type != kImage || o.hash != it.hash || o.w != it.w || o.h != it.h
                                  : o.type != it.type || o.text != it.text) continue;
            Item keep = o; keep.when = it.when; keep.app = it.app;
            items.erase(items.begin() + (ptrdiff_t)i);
            Insert(std::move(keep));
            return true;
        }
        if (Pinned() >= kMaxItems) return false; // tudo fixado: não há o que tirar para dar lugar
        it.id = ++last;
        if (it.type == kImage && !(MakeDir() && WriteSealed(ImagePath(it.id), *png))) return false;
        Insert(std::move(it));
        Shrink();
        return true;
    }
    void Remove(DWORD id) {
        for (size_t i = 0; i < items.size(); ++i) if (items[i].id == id) { Drop(i); return; }
    }
    void Clear() { while (!items.empty()) Drop(items.size() - 1); }
    void Pin(DWORD id, bool on) { if (Item* it = Find(id)) it->pin = on; }
    Item* Find(DWORD id) { for (Item& it : items) if (it.id == id) return &it; return nullptr; }
    size_t Pinned() const { return (size_t)std::count_if(items.begin(), items.end(), [](const Item& i) { return i.pin; }); }

    // Índices do que aparece: fixados primeiro, depois do mais novo ao mais antigo. type < 0 = todos.
    std::vector<size_t> View(int type, const std::wstring& query) const {
        std::vector<size_t> out;
        const std::wstring q = Trim(query);
        for (int pass = 1; pass >= 0; --pass)
            for (size_t i = 0; i < items.size(); ++i)
                if (items[i].pin == (pass == 1) && (type < 0 || items[i].type == type) && Match(items[i], q)) out.push_back(i);
        return out;
    }

    // Lista vazia apaga o arquivo: "apagar tudo" não deixa nada para trás.
    bool Save() const {
        if (items.empty()) return DeleteFileW(ListPath().c_str()) || GetLastError() == ERROR_FILE_NOT_FOUND || GetLastError() == ERROR_PATH_NOT_FOUND;
        std::vector<BYTE> b;
        Put(b, kMagic); Put(b, last); Put(b, (DWORD)items.size());
        for (const Item& it : items) {
            Put(b, it.id); Put(b, (DWORD)it.type | (it.pin ? 0x100u : 0u)); Put(b, it.when); Put(b, it.hash); Put(b, it.w); Put(b, it.h); Put(b, it.bytes);
            PutBytes(b, it.text.data(), it.text.size() * sizeof(wchar_t)); PutBytes(b, it.app.data(), it.app.size() * sizeof(wchar_t));
            PutBytes(b, it.thumb.data(), it.thumb.size());
        }
        const bool ok = MakeDir() && WriteSealed(ListPath(), b);
        SecureZeroMemory(b.data(), b.size());
        return ok;
    }
    // Arquivo estragado ou de outro usuário: começa vazio, sem cair.
    bool Load() {
        items.clear(); last = 0;
        std::vector<BYTE> b;
        if (GetFileAttributesW(ListPath().c_str()) == INVALID_FILE_ATTRIBUTES) { Sweep(); return true; }
        if (!ReadSealed(ListPath(), b)) { last = HighestImage(); return false; }
        size_t at = 0; DWORD magic = 0, n = 0;
        bool ok = Get(b, at, magic) && magic == kMagic && Get(b, at, last) && Get(b, at, n) && n <= kMaxItems;
        for (DWORD i = 0; ok && i < n; ++i) {
            Item it; DWORD t = 0; std::vector<BYTE> s, a;
            ok = Get(b, at, it.id) && Get(b, at, t) && (t & 0xFF) < kTypes && Get(b, at, it.when) && Get(b, at, it.hash) && Get(b, at, it.w) && Get(b, at, it.h) &&
                 Get(b, at, it.bytes) && GetBytes(b, at, s) && GetBytes(b, at, a) && GetBytes(b, at, it.thumb) && it.id <= last;
            if (!ok) break;
            it.type = (Type)(t & 0xFF); it.pin = (t & 0x100) != 0;
            it.text.assign((const wchar_t*)s.data(), s.size() / sizeof(wchar_t)); it.app.assign((const wchar_t*)a.data(), a.size() / sizeof(wchar_t));
            if (it.type != kImage || GetFileAttributesW(ImagePath(it.id).c_str()) != INVALID_FILE_ATTRIBUTES) items.push_back(std::move(it));
        }
        SecureZeroMemory(b.data(), b.size());
        if (!ok) { items.clear(); last = HighestImage(); return false; }
        Sweep();
        return true;
    }
    bool Image(DWORD id, std::vector<BYTE>& png) const { return ReadSealed(ImagePath(id), png); }

private:
    static constexpr DWORD kMagic = 0x314C4356; // "VCL1"
    std::wstring dir;
    DWORD last = 0;

    template <class T> static void Put(std::vector<BYTE>& b, const T& v) { const BYTE* p = (const BYTE*)&v; b.insert(b.end(), p, p + sizeof(T)); }
    static void PutBytes(std::vector<BYTE>& b, const void* p, size_t n) { Put(b, (DWORD)n); if (n) b.insert(b.end(), (const BYTE*)p, (const BYTE*)p + n); }
    template <class T> static bool Get(const std::vector<BYTE>& b, size_t& at, T& v) {
        if (b.size() - at < sizeof(T)) return false;
        memcpy(&v, &b[at], sizeof(T)); at += sizeof(T); return true;
    }
    static bool GetBytes(const std::vector<BYTE>& b, size_t& at, std::vector<BYTE>& out) {
        DWORD n = 0;
        if (!Get(b, at, n) || b.size() - at < n) return false;
        out.assign(b.begin() + (ptrdiff_t)at, b.begin() + (ptrdiff_t)(at + n)); at += n; return true;
    }
    static bool Match(const Item& it, const std::wstring& q) {
        if (q.empty()) return true;
        if (StrStrIW(it.text.c_str(), q.c_str()) || StrStrIW(it.app.c_str(), q.c_str())) return true;
        const int n = (int)std::min<size_t>(it.text.size(), 4096); // sem acento ("acao" acha "ação"): só no começo, porque é lento
        return n && FindNLSStringEx(LOCALE_NAME_USER_DEFAULT, FIND_FROMSTART | LINGUISTIC_IGNORECASE | LINGUISTIC_IGNOREDIACRITIC, it.text.c_str(), n, q.c_str(), (int)q.size(),
                                    nullptr, nullptr, nullptr, 0) >= 0;
    }
    void Insert(Item it) { // por hora: uma imagem fica pronta depois do texto copiado em seguida
        size_t i = 0;
        while (i < items.size() && items[i].when > it.when) ++i;
        items.insert(items.begin() + (ptrdiff_t)i, std::move(it));
    }
    bool MakeDir() const { return CreateDirectoryW(dir.c_str(), nullptr) || GetLastError() == ERROR_ALREADY_EXISTS; }
    void Drop(size_t i) {
        if (items[i].type == kImage) DeleteFileW(ImagePath(items[i].id).c_str());
        items.erase(items.begin() + (ptrdiff_t)i);
    }
    // Passou do limite: sai o mais antigo que não está fixado. O que acabou de entrar fica.
    void Shrink() {
        for (;;) {
            size_t text = 0; ULONGLONG img = 0;
            for (const Item& it : items) { text += it.text.size(); img += it.bytes; }
            const bool many = items.size() > kMaxItems, longText = text > kMaxTextTotal, bigImages = img > kMaxImages;
            if (!many && !longText && !bigImages) return;
            size_t i = items.size() - 1; // o 0 é o que acabou de entrar
            while (i > 0 && (items[i].pin || !(many || (items[i].type == kImage) == !longText))) --i;
            if (i == 0) return;
            Drop(i);
        }
    }
    template <class F> void EachImage(F f) const {
        WIN32_FIND_DATAW fd; HANDLE h = FindFirstFileW((dir + L"\\*.img").c_str(), &fd);
        if (h == INVALID_HANDLE_VALUE) return;
        do f((DWORD)wcstoul(fd.cFileName, nullptr, 10), dir + L"\\" + fd.cFileName); while (FindNextFileW(h, &fd));
        FindClose(h);
    }
    DWORD HighestImage() const { DWORD m = 0; EachImage([&](DWORD id, const std::wstring&) { m = std::max(m, id); }); return m; }
    void Sweep() { // imagem que não está mais na lista (o Vizu fechou no meio)
        EachImage([&](DWORD id, const std::wstring& path) { if (!Find(id)) DeleteFileW(path.c_str()); });
        DeleteFileW((ListPath() + L".tmp").c_str());
    }
};

// ---------- imagens (WIC) ----------

// CF_DIB -> arquivo BMP na memória, para o WIC abrir. Vazio = cabeçalho estranho.
inline std::vector<BYTE> DibToBmp(const BYTE* p, size_t n) {
    if (n < sizeof(BITMAPINFOHEADER)) return {};
    BITMAPINFOHEADER b; memcpy(&b, p, sizeof(b));
    if (b.biSize < sizeof(b) || b.biSize > n || b.biClrUsed > 256) return {};
    size_t off = b.biSize;
    if (b.biSize == sizeof(b) && b.biCompression == BI_BITFIELDS) off += 12;
    if (b.biBitCount <= 8) off += (b.biClrUsed ? b.biClrUsed : (size_t)1 << b.biBitCount) * 4; else off += (size_t)b.biClrUsed * 4;
    if (off >= n) return {};
    BITMAPFILEHEADER f = {}; f.bfType = 0x4D42; f.bfSize = (DWORD)(n + sizeof(f)); f.bfOffBits = (DWORD)(off + sizeof(f));
    std::vector<BYTE> out(sizeof(f) + n);
    memcpy(out.data(), &f, sizeof(f)); memcpy(out.data() + sizeof(f), p, n);
    return out;
}
struct Pixels { UINT w = 0, h = 0; std::vector<BYTE> bgra; }; // pré-multiplicado
template <class T> inline void Rel(T*& p) { if (p) { p->Release(); p = nullptr; } }
// Abre PNG/BMP; w0 e h0: tamanho original; maxSide > 0 reduz.
inline bool Decode(const std::vector<BYTE>& in, UINT maxSide, Pixels& out, DWORD* w0 = nullptr, DWORD* h0 = nullptr) {
    IWICImagingFactory* f = nullptr; IWICStream* s = nullptr; IWICBitmapDecoder* d = nullptr; IWICBitmapFrameDecode* fr = nullptr; IWICBitmapScaler* sc = nullptr; IWICFormatConverter* cv = nullptr;
    UINT w = 0, h = 0;
    bool ok = SUCCEEDED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&f))) && SUCCEEDED(f->CreateStream(&s)) &&
              SUCCEEDED(s->InitializeFromMemory((BYTE*)in.data(), (DWORD)in.size())) && SUCCEEDED(f->CreateDecoderFromStream(s, nullptr, WICDecodeMetadataCacheOnDemand, &d)) &&
              SUCCEEDED(d->GetFrame(0, &fr)) && SUCCEEDED(fr->GetSize(&w, &h)) && w && h && (ULONGLONG)w * h <= 100000000ull;
    if (ok) {
        if (w0) *w0 = w;
        if (h0) *h0 = h;
        IWICBitmapSource* src = fr;
        const UINT side = std::max(w, h);
        if (maxSide && side > maxSide) {
            const UINT tw = std::max(1u, (UINT)((ULONGLONG)w * maxSide / side)), th = std::max(1u, (UINT)((ULONGLONG)h * maxSide / side));
            if (SUCCEEDED(f->CreateBitmapScaler(&sc)) && SUCCEEDED(sc->Initialize(fr, tw, th, WICBitmapInterpolationModeFant))) { src = sc; w = tw; h = th; } else ok = false;
        }
        ok = ok && SUCCEEDED(f->CreateFormatConverter(&cv)) && SUCCEEDED(cv->Initialize(src, GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, nullptr, 0, WICBitmapPaletteTypeCustom));
        if (ok) { out.w = w; out.h = h; out.bgra.resize((size_t)w * h * 4); ok = SUCCEEDED(cv->CopyPixels(nullptr, w * 4, (UINT)out.bgra.size(), out.bgra.data())); }
    }
    Rel(cv); Rel(sc); Rel(fr); Rel(d); Rel(s); Rel(f);
    return ok;
}
inline bool ToPng(const Pixels& p, std::vector<BYTE>& out) {
    IWICImagingFactory* f = nullptr; IWICBitmap* b = nullptr; IWICBitmapEncoder* e = nullptr; IWICBitmapFrameEncode* fr = nullptr; IStream* st = nullptr;
    bool ok = SUCCEEDED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&f))) &&
              SUCCEEDED(f->CreateBitmapFromMemory(p.w, p.h, GUID_WICPixelFormat32bppPBGRA, p.w * 4, (UINT)p.bgra.size(), (BYTE*)p.bgra.data(), &b)) &&
              SUCCEEDED(CreateStreamOnHGlobal(nullptr, TRUE, &st)) && SUCCEEDED(f->CreateEncoder(GUID_ContainerFormatPng, nullptr, &e)) &&
              SUCCEEDED(e->Initialize(st, WICBitmapEncoderNoCache)) && SUCCEEDED(e->CreateNewFrame(&fr, nullptr)) && SUCCEEDED(fr->Initialize(nullptr)) &&
              SUCCEEDED(fr->WriteSource(b, nullptr)) && SUCCEEDED(fr->Commit()) && SUCCEEDED(e->Commit());
    if (ok) {
        STATSTG ss = {}; HGLOBAL g = nullptr;
        ok = SUCCEEDED(st->Stat(&ss, STATFLAG_NONAME)) && SUCCEEDED(GetHGlobalFromStream(st, &g));
        const BYTE* q = ok ? (const BYTE*)GlobalLock(g) : nullptr;
        if (q) { out.assign(q, q + (size_t)ss.cbSize.QuadPart); GlobalUnlock(g); } else ok = false;
    }
    Rel(fr); Rel(e); Rel(b); Rel(st); Rel(f);
    return ok;
}
// Prepara uma imagem copiada: PNG para guardar, tamanho e miniatura. raw já é PNG ou BMP.
inline bool MakeImage(const std::vector<BYTE>& raw, bool isPng, Item& it, std::vector<BYTE>& png) {
    Pixels full, small;
    if (raw.empty() || raw.size() > kMaxRaw) return false;
    if (isPng) { if (!Decode(raw, kThumb, small, &it.w, &it.h)) return false; png = raw; }
    else if (!Decode(raw, 0, full, &it.w, &it.h) || !ToPng(full, png) || !Decode(png, kThumb, small)) return false;
    it.type = kImage;
    it.hash = Hash(raw.data(), raw.size());
    return png.size() <= kMaxImage && ToPng(small, it.thumb);
}

} // namespace clip
