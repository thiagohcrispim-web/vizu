// GoogleCal.inc.h - Google Agenda só leitura, pelo "endereço secreto no formato iCal".
// Incluído no Vizu.cpp depois do Clock.inc.h (usa AgendaItem, LoadAgenda, DataPath) e do ClipStore.h (cifra DPAPI).
//
// O link vale como uma senha: fica cifrado em google-agenda\link.dat e nunca vai para o log, os relatórios ou uma mensagem.
// Os compromissos entram só na leitura (AgendaAll). A lista que é gravada continua sendo a do LoadAgenda.
#include "Ical.h"

static void WallCalRender();
static void AgendaRepaint();

enum { kGcWait, kGcOk, kGcOffline, kGcRefused, kGcNotCalendar }; // resultado da última tentativa
struct GcalItem { LONGLONG at; AgendaItem a; };
struct GcalShared {
    std::mutex mx;                    // protege tudo abaixo e os dois arquivos
    std::vector<GcalItem> items;      // em ordem
    std::string path;                 // o link, sem o servidor; vazio = não conectado
    ULONGLONG when = 0;               // hora da cópia (FILETIME utc); 0 = ainda sem cópia
    int state = kGcWait;
    unsigned gen = 0;                 // muda ao trocar o link ou desconectar: resposta velha não vale
};
static GcalShared g_gc;
static std::atomic<bool> g_gcBusy{false}, g_gcFresh{false};
static unsigned g_gcRan;              // gen da última busca iniciada
static ULONGLONG g_gcNext;            // GetTickCount64 da próxima busca
static const UINT_PTR kGcTimer = 0x6C41;  // temporizador da janela principal, com função própria
static const DWORD kGcEvery = 15 * 60000, kGcRetry = 5 * 60000;

static std::wstring GcalDir() { return DataPath(L"google-agenda"); }
static std::wstring GcalLinkFile() { return GcalDir() + L"\\link.dat"; }
static std::wstring GcalCopyFile() { return GcalDir() + L"\\copia.dat"; }

static std::wstring GcalWide(const std::string& s) {
    const int n = s.empty() ? 0 : MultiByteToWideChar(CP_UTF8, 0, s.data(), (int)s.size(), nullptr, 0);
    std::wstring w((size_t)max(0, n), L'\0');
    if (n > 0) MultiByteToWideChar(CP_UTF8, 0, s.data(), (int)s.size(), &w[0], n);
    return w;
}
static const LONGLONG kGcEpoch = 11644473600LL; // de 1601 a 1970, em segundos
static SYSTEMTIME GcalSys(LONGLONG t) {
    const ULONGLONG u = (ULONGLONG)(t + kGcEpoch) * 10000000ull;
    FILETIME f = {(DWORD)u, (DWORD)(u >> 32)}; SYSTEMTIME s = {};
    FileTimeToSystemTime(&f, &s);
    return s;
}
static LONGLONG GcalWall(const SYSTEMTIME& s) { FILETIME f = {}; SystemTimeToFileTime(&s, &f); return (LONGLONG)(((ULONGLONG)f.dwHighDateTime << 32 | f.dwLowDateTime) / 10000000ull) - kGcEpoch; }
static SYSTEMTIME GcalLocalSys(const SYSTEMTIME& utc) { // com o horário de verão daquele ano; o Wine não tem a versão Ex
    static const auto ex = (BOOL(WINAPI*)(const DYNAMIC_TIME_ZONE_INFORMATION*, const SYSTEMTIME*, SYSTEMTIME*))(void*)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "SystemTimeToTzSpecificLocalTimeEx");
    SYSTEMTIME l;
    return (ex ? ex(nullptr, &utc, &l) : SystemTimeToTzSpecificLocalTime(nullptr, &utc, &l)) ? l : utc;
}
static LONGLONG GcalLocal(LONGLONG utc) { return GcalWall(GcalLocalSys(GcalSys(utc))); }

// Um GET por https, sem seguir redirecionamento: o link não vai para nenhum outro endereço. 0 = sem internet ou resposta cortada.
static DWORD GcalGet(const std::string& path, std::string& body) {
    DWORD status = 0;
    HINTERNET s = WinHttpOpen(L"Vizu", WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_NO_PROXY_NAME, WINHTTP_NO_PROXY_BYPASS, 0);
    if (!s) return 0;
    WinHttpSetTimeouts(s, 8000, 8000, 15000, 20000);
    HINTERNET c = WinHttpConnect(s, GcalWide(ical::kHost).c_str(), INTERNET_DEFAULT_HTTPS_PORT, 0);
    HINTERNET r = c ? WinHttpOpenRequest(c, L"GET", GcalWide(path).c_str(), nullptr, WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES, WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE) : nullptr;
    DWORD never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
    if (r && WinHttpSetOption(r, WINHTTP_OPTION_REDIRECT_POLICY, &never, sizeof(never)) &&
        WinHttpSendRequest(r, WINHTTP_NO_ADDITIONAL_HEADERS, 0, WINHTTP_NO_REQUEST_DATA, 0, 0, 0) && WinHttpReceiveResponse(r, nullptr)) {
        DWORD sz = sizeof(status), avail = 0;
        WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_HEADER_NAME_BY_INDEX, &status, &sz, WINHTTP_NO_HEADER_INDEX);
        bool whole = false;
        while (status == 200 && body.size() <= ical::kMaxFeed && WinHttpQueryDataAvailable(r, &avail)) {
            if (!avail) { whole = true; break; }
            const size_t at = body.size(); DWORD got = 0;
            body.resize(at + avail);
            const bool ok = WinHttpReadData(r, &body[at], avail, &got) != FALSE;
            body.resize(at + got);
            if (!ok || !got) break;
        }
        if (status == 200 && !whole && body.size() <= ical::kMaxFeed) status = 0;
    }
    if (r) WinHttpCloseHandle(r);
    if (c) WinHttpCloseHandle(c);
    WinHttpCloseHandle(s);
    return status;
}

// Monta os compromissos de um ano atrás até dois anos à frente e entrega à tela.
static void GcalPublish(const ical::Feed& feed, unsigned gen) {
    SYSTEMTIME now; GetLocalTime(&now);
    const LONGLONG today = ical::DayOf(GcalWall(now)) * ical::kDay;
    std::vector<GcalItem> v;
    for (const ical::Piece& p : ical::Expand(feed, today - 366 * ical::kDay, today + 731 * ical::kDay, GcalLocal)) {
        GcalItem g; AgendaItem& a = g.a;
        a.when = GcalSys(p.start); a.title = GcalWide(p.title); a.dur = p.mins;
        a.google = true; a.allDay = p.allDay; a.cont = p.cont;
        a.alerts = p.allDay || p.cont ? 0 : kAlert10 | kAlert5;
        if (a.title.empty()) a.title = T(L"(sem título)", L"(untitled)", L"(sin título)");
        g.at = Minutes(a.when);
        v.push_back(std::move(g));
    }
    std::lock_guard<std::mutex> lk(g_gc.mx);
    if (gen == g_gc.gen) { g_gc.items.swap(v); g_gcFresh = true; }
}
static void GcalWork(std::string path, unsigned gen) { // fora da tela; uma de cada vez (g_gcBusy)
    static ical::Feed feed; static unsigned feedGen = 0; static bool have = false;
    if (!have || feedGen != gen) { // a última cópia aparece antes de a internet responder
        std::vector<BYTE> b; ULONGLONG when = 0;
        bool read;
        { std::lock_guard<std::mutex> lk(g_gc.mx); read = gen == g_gc.gen && clip::ReadSealed(GcalCopyFile(), b) && b.size() > sizeof(when); }
        feed = {}; feedGen = gen; have = true;
        if (read) {
            memcpy(&when, b.data(), sizeof(when));
            feed = ical::Parse(std::string((const char*)b.data() + sizeof(when), b.size() - sizeof(when)));
            if (feed.ok) { { std::lock_guard<std::mutex> lk(g_gc.mx); if (gen == g_gc.gen) g_gc.when = when; } GcalPublish(feed, gen); }
        }
    }
    std::string body;
    const DWORD status = GcalGet(path, body);
    int state = status == 200 ? kGcOk : !status || status >= 500 || status == 429 ? kGcOffline : kGcRefused;
    if (state == kGcOk) {
        ical::Feed got = ical::Parse(body);
        if (!got.ok) state = kGcNotCalendar; // a cópia boa fica
        else {
            feed = std::move(got);
            const ULONGLONG when = clip::Now();
            std::vector<BYTE> b(sizeof(when) + body.size());
            memcpy(b.data(), &when, sizeof(when)); memcpy(b.data() + sizeof(when), body.data(), body.size());
            std::lock_guard<std::mutex> lk(g_gc.mx);
            if (gen == g_gc.gen) { g_gc.when = when; clip::WriteSealed(GcalCopyFile(), b); }
        }
    }
    GcalPublish(feed, gen); // mesmo sem novidade: o dia virou ou o fuso do PC mudou
    { std::lock_guard<std::mutex> lk(g_gc.mx); if (gen == g_gc.gen) g_gc.state = state; }
    g_gcFresh = true; g_gcBusy = false;
}

static void CALLBACK GcalTick(HWND, UINT, UINT_PTR, DWORD) {
    if (g_gcFresh.exchange(false)) { // chegou algo: redesenha quem mostra compromissos
        ClockRender(); WallCalRender(); AgendaRepaint();
        if (g_settingsWnd) InvalidateRect(g_settingsWnd, nullptr, FALSE);
    }
    std::string path; unsigned gen; int state;
    { std::lock_guard<std::mutex> lk(g_gc.mx); path = g_gc.path; gen = g_gc.gen; state = g_gc.state; }
    if (!g_gcBusy) {
        static bool was = false;
        if (was) { was = false; g_gcNext = GetTickCount64() + (state == kGcOk ? kGcEvery : kGcRetry); }
        if (!path.empty() && g_clock.agendaOn && (g_gcRan != gen || GetTickCount64() >= g_gcNext)) {
            g_gcBusy = true; was = true; g_gcRan = gen;
            std::thread(GcalWork, path, gen).detach();
        }
    }
    if (path.empty() && !g_gcBusy) { KillTimer(g_wnd, kGcTimer); return; }
    SetTimer(g_wnd, kGcTimer, g_gcBusy || g_gcFresh ? 300 : 20000, GcalTick);
}
static void GcalNow() { g_gcNext = 0; GcalTick(nullptr, 0, 0, 0); }
static void GcalRefresh() { { std::lock_guard<std::mutex> lk(g_gc.mx); g_gc.state = kGcWait; } GcalNow(); } // botão Atualizar
static void GcalStart() { // na abertura do Vizu
    std::vector<BYTE> b;
    if (g_lite || !clip::ReadSealed(GcalLinkFile(), b)) return;
    const std::string path = ical::LinkPath(std::string(b.begin(), b.end()));
    SecureZeroMemory(b.data(), b.size());
    if (path.empty()) return;
    { std::lock_guard<std::mutex> lk(g_gc.mx); g_gc.path = path; ++g_gc.gen; }
    GcalNow();
}
static void GcalForget() { // desconectar: apaga o link e a cópia
    { std::lock_guard<std::mutex> lk(g_gc.mx);
      SecureZeroMemory(g_gc.path.data(), g_gc.path.size());
      g_gc.path.clear(); g_gc.items.clear(); g_gc.when = 0; g_gc.state = kGcWait; ++g_gc.gen;
      for (const std::wstring& f : {GcalLinkFile(), GcalCopyFile()}) { DeleteFileW(f.c_str()); DeleteFileW((f + L".tmp").c_str()); }
      RemoveDirectoryW(GcalDir().c_str()); }
    g_gcFresh = true; GcalNow();
}
static bool GcalConnect(const std::string& path) { // path já conferido por ical::LinkPath
    const std::string link = std::string("https://") + ical::kHost + path;
    CreateDirectoryW(GcalDir().c_str(), nullptr);
    { std::lock_guard<std::mutex> lk(g_gc.mx);
      if (!clip::WriteSealed(GcalLinkFile(), std::vector<BYTE>(link.begin(), link.end()))) return false;
      DeleteFileW(GcalCopyFile().c_str());
      g_gc.path = path; g_gc.items.clear(); g_gc.when = 0; g_gc.state = kGcWait; ++g_gc.gen; }
    g_gcFresh = true; GcalNow();
    return true;
}

// "Atualizado às 14:32", "Sem internet · cópia de 24/12 14:32"... Vazio = não conectado.
static std::wstring GcalStatus() {
    ULONGLONG when; int state;
    { std::lock_guard<std::mutex> lk(g_gc.mx); if (g_gc.path.empty()) return L""; when = g_gc.when; state = g_gc.state; }
    std::wstring at;
    if (when) {
        FILETIME f = {(DWORD)when, (DWORD)(when >> 32)}; SYSTEMTIME u, l, n; GetLocalTime(&n);
        FileTimeToSystemTime(&f, &u); l = GcalLocalSys(u);
        wchar_t b[32];
        if (l.wYear == n.wYear && l.wMonth == n.wMonth && l.wDay == n.wDay) swprintf(b, 32, L"%02d:%02d", l.wHour, l.wMinute);
        else swprintf(b, 32, L"%02d/%02d %02d:%02d", l.wDay, l.wMonth, l.wHour, l.wMinute);
        at = b;
    }
    if (state == kGcOk) return T(L"Atualizado às ", L"Updated at ", L"Actualizado a las ") + at;
    if (state == kGcWait) return T(L"Atualizando…", L"Updating…", L"Actualizando…");
    const std::wstring why = state == kGcOffline ? T(L"Sem internet", L"No internet", L"Sin internet")
                           : state == kGcRefused ? T(L"O Google recusou o link", L"Google refused the link", L"Google rechazó el enlace")
                                                 : T(L"O link não trouxe um calendário", L"The link didn't return a calendar", L"El enlace no trajo un calendario");
    return at.empty() ? why : why + T(L" · cópia de ", L" · copy from ", L" · copia de ") + at;
}

// Os seus compromissos primeiro (mesma ordem do LoadAgenda, para editar pelo índice) e depois os do Google em [from, from + days).
static std::vector<AgendaItem> AgendaAll(SYSTEMTIME from, int days) {
    std::vector<AgendaItem> v = LoadAgenda();
    from.wHour = from.wMinute = from.wSecond = from.wMilliseconds = 0;
    const LONGLONG a = Minutes(from), b = a + days * 1440LL;
    std::lock_guard<std::mutex> lk(g_gc.mx);
    if (g_gc.path.empty()) return v;
    for (auto it = std::lower_bound(g_gc.items.begin(), g_gc.items.end(), a, [](const GcalItem& g, LONGLONG t) { return g.at < t; }); it != g_gc.items.end() && it->at < b; ++it) v.push_back(it->a);
    return v;
}
