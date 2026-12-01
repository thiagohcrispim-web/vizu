// Media.inc.h - motor do widget de música: lê e controla o que está tocando em qualquer player que avisa o
// Windows (Spotify, navegador, Deezer, Media Player...) pela sessão de mídia do sistema
// (Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows 10 1809+).
//
// As interfaces WinRT são declaradas aqui à mão (o MinGW não traz windows.media.control.h).
// Origem dos IIDs e da ordem dos métodos: Windows SDK 10.0.26100.0, arquivos
// Include/10.0.26100.0/winrt/windows.media.control.idl e windows.storage.streams.idl (capa, fase 2) (pacote NuGet Microsoft.Windows.SDK.CPP 10.0.26100.9457).
// A ordem dos métodos na vtable PRECISA ser a do .idl: um método fora do lugar chama outro método sem aviso.
//
// Fase 1: só o motor, sem interface. Atualiza por polling a cada 1 s numa thread própria (MTA), para nunca travar
// a janela. Sem player ou com a API falhando, o retrato fica vazio.
#pragma once
#include "Ocr.h" // ocr::Factory, ocr::Str, ocr::IVectorView; pdfrt::Wait, pdfrt::IAsyncResult
#include <string>
#include <vector>
#include <mutex>
#include <thread>
#include <atomic>
#include <deque>
#include <condition_variable>
#include <memory>
#include <map>
#include <wincodec.h>

namespace media {

using pdfrt::IAsyncResult;
using ocr::IVectorView;

// IAsyncOperation<boolean>: mesma vtable do IAsyncResult, mas GetResults devolve um boolean.
struct IAsyncBool : public IInspectable {
    virtual HRESULT STDMETHODCALLTYPE put_Completed(void*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_Completed(void**) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetResults(boolean* result) = 0;
};

// GlobalSystemMediaTransportControlsSessionPlaybackStatus
enum Status { Closed = 0, Opened = 1, Changing = 2, Stopped = 3, Playing = 4, Paused = 5 };

// {CC254827-4B3D-438F-9232-10C76BC7E038} IRandomAccessStreamWithContentType: só repassado como IUnknown.
// {33EE3134-1DD6-4E3A-8067-D1C162E8642B}
struct IRandomAccessStreamReference : public IInspectable {
    virtual HRESULT STDMETHODCALLTYPE OpenReadAsync(IAsyncResult<IInspectable>**) = 0; // IAsyncOperation<IRandomAccessStreamWithContentType*>
};

// {6501A3E6-BC7A-503A-BB1B-68F158F3FB03}
struct IPlaybackControls : public IInspectable {
    virtual HRESULT STDMETHODCALLTYPE get_IsPlayEnabled(boolean*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_IsPauseEnabled(boolean*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_IsStopEnabled(boolean*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_IsRecordEnabled(boolean*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_IsFastForwardEnabled(boolean*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_IsRewindEnabled(boolean*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_IsNextEnabled(boolean*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_IsPreviousEnabled(boolean*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_IsChannelUpEnabled(boolean*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_IsChannelDownEnabled(boolean*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_IsPlayPauseToggleEnabled(boolean*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_IsShuffleEnabled(boolean*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_IsRepeatEnabled(boolean*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_IsPlaybackRateEnabled(boolean*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_IsPlaybackPositionEnabled(boolean*) = 0;
};

// {94B4B6CF-E8BA-51AD-87A7-C10ADE106127}
struct IPlaybackInfo : public IInspectable {
    virtual HRESULT STDMETHODCALLTYPE get_Controls(IPlaybackControls**) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_PlaybackStatus(int*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_PlaybackType(IInspectable**) = 0;   // IReference<MediaPlaybackType> (não usado)
    virtual HRESULT STDMETHODCALLTYPE get_AutoRepeatMode(IInspectable**) = 0; // IReference<...> (não usado)
    virtual HRESULT STDMETHODCALLTYPE get_PlaybackRate(IInspectable**) = 0;   // IReference<DOUBLE> (não usado)
    virtual HRESULT STDMETHODCALLTYPE get_IsShuffleActive(IInspectable**) = 0; // IReference<boolean> (não usado)
};

// {EDE34136-6F25-588D-8ECF-EA5B6735AAA5}. TimeSpan e DateTime: INT64 em unidades de 100 ns.
struct ITimelineProperties : public IInspectable {
    virtual HRESULT STDMETHODCALLTYPE get_StartTime(INT64*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_EndTime(INT64*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_MinSeekTime(INT64*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_MaxSeekTime(INT64*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_Position(INT64*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_LastUpdatedTime(INT64*) = 0; // DateTime: mesma base do FILETIME (1601, UTC)
};

// {68856CF6-ADB4-54B2-AC16-05837907ACB6}
struct IMediaProperties : public IInspectable {
    virtual HRESULT STDMETHODCALLTYPE get_Title(HSTRING*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_Subtitle(HSTRING*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_AlbumArtist(HSTRING*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_Artist(HSTRING*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_AlbumTitle(HSTRING*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_TrackNumber(INT32*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_Genres(IInspectable**) = 0;        // IVectorView<HSTRING> (não usado)
    virtual HRESULT STDMETHODCALLTYPE get_AlbumTrackCount(INT32*) = 0;
    virtual HRESULT STDMETHODCALLTYPE get_PlaybackType(IInspectable**) = 0;  // IReference<MediaPlaybackType> (não usado)
    virtual HRESULT STDMETHODCALLTYPE get_Thumbnail(IRandomAccessStreamReference**) = 0; // capa (pode vir nula)
};

// {7148C835-9B14-5AE2-AB85-DC9B1C14E1A8}
struct ISession : public IInspectable {
    virtual HRESULT STDMETHODCALLTYPE get_SourceAppUserModelId(HSTRING*) = 0;
    virtual HRESULT STDMETHODCALLTYPE TryGetMediaPropertiesAsync(IAsyncResult<IMediaProperties>**) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetTimelineProperties(ITimelineProperties**) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetPlaybackInfo(IPlaybackInfo**) = 0;
    virtual HRESULT STDMETHODCALLTYPE TryPlayAsync(IAsyncBool**) = 0;
    virtual HRESULT STDMETHODCALLTYPE TryPauseAsync(IAsyncBool**) = 0;
    virtual HRESULT STDMETHODCALLTYPE TryStopAsync(IAsyncBool**) = 0;
    virtual HRESULT STDMETHODCALLTYPE TryRecordAsync(IAsyncBool**) = 0;
    virtual HRESULT STDMETHODCALLTYPE TryFastForwardAsync(IAsyncBool**) = 0;
    virtual HRESULT STDMETHODCALLTYPE TryRewindAsync(IAsyncBool**) = 0;
    virtual HRESULT STDMETHODCALLTYPE TrySkipNextAsync(IAsyncBool**) = 0;
    virtual HRESULT STDMETHODCALLTYPE TrySkipPreviousAsync(IAsyncBool**) = 0;
    virtual HRESULT STDMETHODCALLTYPE TryChangeChannelUpAsync(IAsyncBool**) = 0;
    virtual HRESULT STDMETHODCALLTYPE TryChangeChannelDownAsync(IAsyncBool**) = 0;
    virtual HRESULT STDMETHODCALLTYPE TryTogglePlayPauseAsync(IAsyncBool**) = 0;
    virtual HRESULT STDMETHODCALLTYPE TryChangeAutoRepeatModeAsync(int mode, IAsyncBool**) = 0;
    virtual HRESULT STDMETHODCALLTYPE TryChangePlaybackRateAsync(DOUBLE rate, IAsyncBool**) = 0;
    virtual HRESULT STDMETHODCALLTYPE TryChangeShuffleActiveAsync(boolean on, IAsyncBool**) = 0;
    virtual HRESULT STDMETHODCALLTYPE TryChangePlaybackPositionAsync(INT64 position, IAsyncBool**) = 0;
    // seguem 6 métodos de eventos (TimelinePropertiesChanged, PlaybackInfoChanged, MediaPropertiesChanged): não usados
};

// {CACE8EAC-E86E-504A-AB31-5FF8FF1BCE49}
struct ISessionManager : public IInspectable {
    virtual HRESULT STDMETHODCALLTYPE GetCurrentSession(ISession**) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetSessions(IVectorView<ISession>**) = 0;
    // seguem 4 métodos de eventos (CurrentSessionChanged, SessionsChanged): não usados na fase 1
};

static const IID IID_ISessionManagerStatics = {0x2050C4EE, 0x11A0, 0x57DE, {0xAE, 0xD7, 0xC9, 0x7C, 0x70, 0x33, 0x82, 0x45}};
struct ISessionManagerStatics : public IInspectable {
    virtual HRESULT STDMETHODCALLTYPE RequestAsync(IAsyncResult<ISessionManager>**) = 0;
};

// ---------- dados que o motor devolve ----------

struct Commands { bool play = false, pause = false, toggle = false, next = false, prev = false, seek = false; };

// Capa do álbum já decodificada: BGRA pré-multiplicado (pronto para AlphaBlend/Direct2D), lado maior <= kCoverSide.
struct Cover { UINT w = 0, h = 0; std::vector<BYTE> bgra; };
constexpr UINT kCoverSide = 256;

struct Player {
    std::wstring app;              // AppUserModelId do player (ex.: Spotify.exe, MSEdge)
    std::wstring title, artist, album;
    int status = Closed;           // Status
    INT64 position = 0;            // 100 ns, já estimada até agora se estiver tocando
    INT64 duration = 0;            // 100 ns (0 = desconhecida, ex.: transmissão ao vivo)
    Commands can;                  // comandos que este player aceita agora
    std::shared_ptr<const Cover> cover; // nula = sem capa (o player não mandou, ou ainda não chegou)
    bool playing() const { return status == Playing; }
};

struct Snapshot {
    std::vector<Player> players;
    int current = -1;              // índice do player atual em players, ou -1
    bool empty() const { return players.empty(); }
    const Player* now() const { return current >= 0 && current < (int)players.size() ? &players[current] : nullptr; }
};

// ---------- leitura (sempre devolve algo; falha = vazio) ----------

constexpr DWORD kTimeout = 2000; // nenhuma chamada ao player espera mais que isso

inline ISessionManager* RequestManager() {
    ISessionManagerStatics* st = nullptr;
    IAsyncResult<ISessionManager>* op = nullptr;
    ISessionManager* mgr = nullptr;
    if (SUCCEEDED(ocr::Factory(L"Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager", IID_ISessionManagerStatics, &st)) &&
        SUCCEEDED(st->RequestAsync(&op)) && op && SUCCEEDED(pdfrt::Wait(op, kTimeout)) && FAILED(op->GetResults(&mgr)))
        mgr = nullptr;
    if (op) op->Release();
    if (st) st->Release();
    return mgr;
}

inline std::wstring AppId(ISession* s) {
    HSTRING h = nullptr;
    return SUCCEEDED(s->get_SourceAppUserModelId(&h)) ? ocr::Str(h) : std::wstring();
}

inline INT64 NowTicks() { FILETIME ft; GetSystemTimeAsFileTime(&ft); return (INT64)(((ULONGLONG)ft.dwHighDateTime << 32) | ft.dwLowDateTime); }

inline Player Read(ISession* s) {
    Player p;
    p.app = AppId(s);
    IAsyncResult<IMediaProperties>* op = nullptr;
    IMediaProperties* mp = nullptr;
    if (SUCCEEDED(s->TryGetMediaPropertiesAsync(&op)) && op && SUCCEEDED(pdfrt::Wait(op, kTimeout)) && SUCCEEDED(op->GetResults(&mp)) && mp) {
        HSTRING h = nullptr;
        if (SUCCEEDED(mp->get_Title(&h))) p.title = ocr::Str(h);
        h = nullptr; if (SUCCEEDED(mp->get_Artist(&h))) p.artist = ocr::Str(h);
        h = nullptr; if (SUCCEEDED(mp->get_AlbumTitle(&h))) p.album = ocr::Str(h);
        mp->Release();
    }
    if (op) op->Release();
    IPlaybackInfo* info = nullptr;
    if (SUCCEEDED(s->GetPlaybackInfo(&info)) && info) {
        int st = Closed;
        if (SUCCEEDED(info->get_PlaybackStatus(&st))) p.status = st;
        IPlaybackControls* c = nullptr;
        if (SUCCEEDED(info->get_Controls(&c)) && c) {
            boolean b = 0;
            if (SUCCEEDED(c->get_IsPlayEnabled(&b))) p.can.play = b;
            b = 0; if (SUCCEEDED(c->get_IsPauseEnabled(&b))) p.can.pause = b;
            b = 0; if (SUCCEEDED(c->get_IsPlayPauseToggleEnabled(&b))) p.can.toggle = b;
            b = 0; if (SUCCEEDED(c->get_IsNextEnabled(&b))) p.can.next = b;
            b = 0; if (SUCCEEDED(c->get_IsPreviousEnabled(&b))) p.can.prev = b;
            b = 0; if (SUCCEEDED(c->get_IsPlaybackPositionEnabled(&b))) p.can.seek = b;
            c->Release();
        }
        info->Release();
    }
    ITimelineProperties* tl = nullptr;
    if (SUCCEEDED(s->GetTimelineProperties(&tl)) && tl) {
        INT64 start = 0, end = 0, pos = 0, upd = 0;
        tl->get_StartTime(&start); tl->get_EndTime(&end); tl->get_Position(&pos); tl->get_LastUpdatedTime(&upd);
        p.duration = end > start ? end - start : 0;
        // O player só avisa a posição de vez em quando; tocando, soma o tempo que passou desde o aviso.
        if (p.status == Playing && upd > 0) { INT64 d = NowTicks() - upd; if (d > 0) pos += d; }
        pos -= start;
        if (pos < 0) pos = 0;
        if (p.duration && pos > p.duration) pos = p.duration;
        p.position = pos;
        tl->Release();
    }
    return p;
}

// Decodifica uma imagem (PNG/JPEG/BMP...) com o WIC e reduz para lado maior <= maxSide. Falha = nulo.
inline std::shared_ptr<const Cover> DecodeCover(IStream* src, UINT maxSide = kCoverSide) {
    if (!src || !maxSide) return nullptr;
    IWICImagingFactory* f = nullptr;
    IWICBitmapDecoder* dec = nullptr;
    IWICBitmapFrameDecode* frame = nullptr;
    IWICBitmapScaler* sc = nullptr;
    IWICFormatConverter* cv = nullptr;
    std::shared_ptr<Cover> out;
    UINT w = 0, h = 0;
    if (SUCCEEDED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_IWICImagingFactory, (void**)&f)) &&
        SUCCEEDED(f->CreateDecoderFromStream(src, nullptr, WICDecodeMetadataCacheOnDemand, &dec)) &&
        SUCCEEDED(dec->GetFrame(0, &frame)) && SUCCEEDED(frame->GetSize(&w, &h)) && w && h && w <= 16384 && h <= 16384) {
        UINT tw = w, th = h;
        if (w > maxSide || h > maxSide) {
            if (w >= h) { tw = maxSide; th = (UINT)((UINT64)h * maxSide / w); } else { th = maxSide; tw = (UINT)((UINT64)w * maxSide / h); }
            tw = tw ? tw : 1;
            th = th ? th : 1;
        }
        IWICBitmapSource* srcBmp = frame;
        if ((tw != w || th != h) && SUCCEEDED(f->CreateBitmapScaler(&sc)) && SUCCEEDED(sc->Initialize(frame, tw, th, WICBitmapInterpolationModeFant))) srcBmp = sc;
        else { tw = w; th = h; }
        if (SUCCEEDED(f->CreateFormatConverter(&cv)) &&
            SUCCEEDED(cv->Initialize(srcBmp, GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, nullptr, 0, WICBitmapPaletteTypeCustom))) {
            auto c = std::make_shared<Cover>();
            c->w = tw; c->h = th; c->bgra.resize((size_t)tw * th * 4);
            if (SUCCEEDED(cv->CopyPixels(nullptr, tw * 4, (UINT)c->bgra.size(), c->bgra.data()))) out = c;
        }
    }
    for (IUnknown* u : {(IUnknown*)cv, (IUnknown*)sc, (IUnknown*)frame, (IUnknown*)dec, (IUnknown*)f}) if (u) u->Release();
    return out;
}

// Lê a capa da faixa atual do player. Sem capa ou falha = nulo.
inline std::shared_ptr<const Cover> ReadCover(ISession* s, UINT maxSide = kCoverSide) {
    std::shared_ptr<const Cover> out;
    IAsyncResult<IMediaProperties>* op = nullptr;
    IMediaProperties* mp = nullptr;
    IRandomAccessStreamReference* ref = nullptr;
    IAsyncResult<IInspectable>* open = nullptr;
    IInspectable* ras = nullptr;
    IStream* st = nullptr;
    if (s && SUCCEEDED(s->TryGetMediaPropertiesAsync(&op)) && op && SUCCEEDED(pdfrt::Wait(op, kTimeout)) && SUCCEEDED(op->GetResults(&mp)) && mp &&
        SUCCEEDED(mp->get_Thumbnail(&ref)) && ref && SUCCEEDED(ref->OpenReadAsync(&open)) && open && SUCCEEDED(pdfrt::Wait(open, kTimeout)) &&
        SUCCEEDED(open->GetResults(&ras)) && ras && SUCCEEDED(CreateStreamOverRandomAccessStream(ras, IID_IStream, (void**)&st)) && st)
        out = DecodeCover(st, maxSide);
    for (IUnknown* u : {(IUnknown*)st, (IUnknown*)ras, (IUnknown*)open, (IUnknown*)ref, (IUnknown*)mp, (IUnknown*)op}) if (u) u->Release();
    return out;
}

// Guarda a capa de cada player por faixa: só pede de novo quando a faixa muda. Alguns players mandam a capa
// um pouco depois do título, então sem capa tenta mais algumas vezes (uma por atualização).
struct CoverCache {
    struct Entry { std::wstring track; std::shared_ptr<const Cover> cover; int tries = 0; };
    std::map<std::wstring, Entry> byApp;
    static constexpr int kMaxTries = 5;
};

// Lê todos os players do gerenciador. mgr nulo = vazio. Com cache, também traz a capa.
inline Snapshot Poll(ISessionManager* mgr, CoverCache* covers = nullptr) {
    Snapshot snap;
    if (!mgr) return snap;
    std::wstring cur;
    ISession* c = nullptr;
    if (SUCCEEDED(mgr->GetCurrentSession(&c)) && c) { cur = AppId(c); c->Release(); }
    IVectorView<ISession>* v = nullptr;
    if (SUCCEEDED(mgr->GetSessions(&v)) && v) {
        UINT32 n = 0; v->get_Size(&n);
        for (UINT32 i = 0; i < n && i < 32; ++i) {
            ISession* s = nullptr;
            if (SUCCEEDED(v->GetAt(i, &s)) && s) {
                snap.players.push_back(Read(s));
                if (covers) {
                    Player& p = snap.players.back();
                    CoverCache::Entry& e = covers->byApp[p.app];
                    std::wstring track = p.title + L"\x1f" + p.artist + L"\x1f" + p.album;
                    if (e.track != track) { e.track = track; e.cover = nullptr; e.tries = 0; }
                    if (!e.cover && e.tries < CoverCache::kMaxTries && !p.title.empty()) { ++e.tries; e.cover = ReadCover(s); }
                    p.cover = e.cover;
                }
                if (snap.current < 0 && !cur.empty() && snap.players.back().app == cur) snap.current = (int)snap.players.size() - 1;
                s->Release();
            }
        }
        v->Release();
    }
    if (snap.current < 0 && !snap.players.empty()) snap.current = 0;
    if (covers) for (auto it = covers->byApp.begin(); it != covers->byApp.end();) { // player fechado: solta a capa
        bool open = false;
        for (const Player& p : snap.players) if (p.app == it->first) { open = true; break; }
        it = open ? std::next(it) : covers->byApp.erase(it);
    }
    return snap;
}

// ---------- comandos ----------

enum Cmd { kToggle, kPlay, kPause, kNext, kPrev, kSeek };

inline bool Send(ISessionManager* mgr, const std::wstring& app, Cmd cmd, INT64 position = 0) {
    if (!mgr) return false;
    ISession* target = nullptr;
    if (app.empty()) mgr->GetCurrentSession(&target);
    else {
        IVectorView<ISession>* v = nullptr;
        if (SUCCEEDED(mgr->GetSessions(&v)) && v) {
            UINT32 n = 0; v->get_Size(&n);
            for (UINT32 i = 0; i < n && !target; ++i) {
                ISession* s = nullptr;
                if (SUCCEEDED(v->GetAt(i, &s)) && s) { if (AppId(s) == app) target = s; else s->Release(); }
            }
            v->Release();
        }
    }
    if (!target) return false;
    IAsyncBool* op = nullptr;
    HRESULT hr = E_FAIL;
    switch (cmd) {
    case kToggle: hr = target->TryTogglePlayPauseAsync(&op); break;
    case kPlay:   hr = target->TryPlayAsync(&op); break;
    case kPause:  hr = target->TryPauseAsync(&op); break;
    case kNext:   hr = target->TrySkipNextAsync(&op); break;
    case kPrev:   hr = target->TrySkipPreviousAsync(&op); break;
    case kSeek: { // o player conta a posição a partir de StartTime; Player::position conta do início da faixa
        ITimelineProperties* tl = nullptr; INT64 start = 0;
        if (SUCCEEDED(target->GetTimelineProperties(&tl)) && tl) { tl->get_StartTime(&start); tl->Release(); }
        hr = target->TryChangePlaybackPositionAsync(start + (position < 0 ? 0 : position), &op);
        break;
    }
    }
    boolean ok = 0;
    if (SUCCEEDED(hr) && op && SUCCEEDED(pdfrt::Wait(op, kTimeout))) op->GetResults(&ok);
    if (op) op->Release();
    target->Release();
    return ok != 0;
}

// ---------- motor: thread própria, polling a cada 1 s ----------
// Uso: media::Engine e; e.Start(); ... e.Get() (retrato atual) ... e.Toggle(); ... e.Stop();
class Engine {
    std::mutex m_;
    std::condition_variable cv_;
    std::thread th_;
    bool stop_ = false;
    Snapshot snap_;
    struct Req { std::wstring app; Cmd cmd; INT64 pos; };
    std::deque<Req> q_;

    void Loop() {
        // MTA: as respostas dos players chegam em outras threads e a espera não depende de mensagens desta.
        HRESULT co = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        ISessionManager* mgr = nullptr;
        CoverCache covers;
        DWORD lastTry = 0;
        bool first = true;
        for (;;) {
            if (!mgr && (first || GetTickCount() - lastTry > 10000)) { mgr = RequestManager(); lastTry = GetTickCount(); first = false; }
            for (;;) {
                Req r;
                { std::lock_guard<std::mutex> l(m_); if (q_.empty()) break; r = q_.front(); q_.pop_front(); }
                Send(mgr, r.app, r.cmd, r.pos);
            }
            Snapshot s = Poll(mgr, &covers);
            {
                std::unique_lock<std::mutex> l(m_);
                snap_ = std::move(s);
                cv_.wait_for(l, std::chrono::milliseconds(1000), [this] { return stop_ || !q_.empty(); });
                if (stop_) break;
            }
        }
        if (mgr) mgr->Release();
        if (SUCCEEDED(co)) CoUninitialize();
    }
    void Push(Cmd c, const std::wstring& app, INT64 pos = 0) {
        { std::lock_guard<std::mutex> l(m_); if (q_.size() < 16) q_.push_back({app, c, pos}); }
        cv_.notify_all();
    }
public:
    ~Engine() { Stop(); }
    void Start() {
        if (th_.joinable()) return;
        stop_ = false;
        try { th_ = std::thread([this] { Loop(); }); } catch (...) {} // sem thread: continua vazio
    }
    void Stop() {
        { std::lock_guard<std::mutex> l(m_); stop_ = true; }
        cv_.notify_all();
        if (th_.joinable()) th_.join();
        std::lock_guard<std::mutex> l(m_);
        snap_ = Snapshot();
        q_.clear();
    }
    Snapshot Get() { std::lock_guard<std::mutex> l(m_); return snap_; }
    // app vazio = player atual do Windows. Comando que o player não aceita é ignorado por ele.
    void Toggle(const std::wstring& app = L"") { Push(kToggle, app); }
    void Play(const std::wstring& app = L"") { Push(kPlay, app); }
    void Pause(const std::wstring& app = L"") { Push(kPause, app); }
    void Next(const std::wstring& app = L"") { Push(kNext, app); }
    void Prev(const std::wstring& app = L"") { Push(kPrev, app); }
    // Posição em 100 ns, contada do início da faixa (igual a Player::position).
    void Seek(INT64 position100ns, const std::wstring& app = L"") { Push(kSeek, app, position100ns); }
};

} // namespace media
