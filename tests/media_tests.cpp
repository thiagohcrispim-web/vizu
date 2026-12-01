// Motor do widget de música (Media.inc.h).
//   media-tests.exe          teste automático: sem player (ou sem a API, no Wine) devolve vazio, sem travar nem cair.
//                            Comandos vão só para um player que não existe: não mexe na sua música.
//   media-tests.exe --diag   diagnóstico: mostra por 15 s, a cada 1 s, todos os players, o atual, título, artista,
//                            álbum, estado, posição/duração e os comandos que cada um aceita. Não envia comandos.
//   media-tests.exe --diag --cmd   igual, e no 5º segundo pausa/toca o player atual e no 10º volta ao início.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include "../Media.inc.h"
#include <cstdio>
#include <stdexcept>

static int checks = 0;
static void Check(bool ok, const char* message) { ++checks; if (!ok) throw std::runtime_error(message); }

static const char* StatusName(int s) {
    switch (s) { case media::Playing: return "tocando"; case media::Paused: return "pausado"; case media::Stopped: return "parado";
                 case media::Changing: return "trocando"; case media::Opened: return "aberto"; default: return "fechado"; }
}
static std::string Utf8(const std::wstring& w) {
    int n = WideCharToMultiByte(CP_UTF8, 0, w.c_str(), (int)w.size(), nullptr, 0, nullptr, nullptr);
    std::string r(n, '\0'); WideCharToMultiByte(CP_UTF8, 0, w.c_str(), (int)w.size(), r.data(), n, nullptr, nullptr); return r;
}
static std::string Time(INT64 t) { long s = (long)(t / 10000000); char b[16]; snprintf(b, sizeof b, "%ld:%02ld", s / 60, s % 60); return b; }

// PNG de teste feito com o próprio WIC: w x h, vermelho opaco.
static IStream* MakePng(UINT w, UINT h) {
    IWICImagingFactory* f = nullptr; IWICBitmapEncoder* enc = nullptr; IWICBitmapFrameEncode* fr = nullptr; IStream* st = nullptr;
    CreateStreamOnHGlobal(nullptr, TRUE, &st);
    std::vector<BYTE> px((size_t)w * h * 4);
    for (size_t i = 0; i < px.size(); i += 4) { px[i] = 0; px[i + 1] = 0; px[i + 2] = 255; px[i + 3] = 255; }
    WICPixelFormatGUID fmt = GUID_WICPixelFormat32bppBGRA;
    bool ok = st && SUCCEEDED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_IWICImagingFactory, (void**)&f)) &&
        SUCCEEDED(f->CreateEncoder(GUID_ContainerFormatPng, nullptr, &enc)) && SUCCEEDED(enc->Initialize(st, WICBitmapEncoderNoCache)) &&
        SUCCEEDED(enc->CreateNewFrame(&fr, nullptr)) && SUCCEEDED(fr->Initialize(nullptr)) && SUCCEEDED(fr->SetSize(w, h)) &&
        SUCCEEDED(fr->SetPixelFormat(&fmt)) && SUCCEEDED(fr->WritePixels(h, w * 4, (UINT)px.size(), px.data())) && SUCCEEDED(fr->Commit()) && SUCCEEDED(enc->Commit());
    if (fr) fr->Release();
    if (enc) enc->Release();
    if (f) f->Release();
    if (!ok && st) { st->Release(); st = nullptr; }
    if (st) { LARGE_INTEGER z = {}; st->Seek(z, STREAM_SEEK_SET, nullptr); }
    return st;
}

static int Diag(bool commands) {
    SetConsoleOutputCP(CP_UTF8);
    media::Engine e;
    e.Start();
    for (int i = 1; i <= 15; ++i) {
        Sleep(1000);
        media::Snapshot s = e.Get();
        printf("\n--- %2d s: %zu player(s) ---\n", i, s.players.size());
        if (s.empty()) printf("(vazio: nenhum player avisando o Windows)\n");
        for (size_t k = 0; k < s.players.size(); ++k) {
            const media::Player& p = s.players[k];
            printf("%s %s\n   %s - %s [%s]\n   %s  %s / %s\n   aceita:%s%s%s%s%s%s\n", (int)k == s.current ? ">>" : "  ", Utf8(p.app).c_str(),
                   Utf8(p.title).c_str(), Utf8(p.artist).c_str(), Utf8(p.album).c_str(), StatusName(p.status),
                   Time(p.position).c_str(), p.duration ? Time(p.duration).c_str() : "--:--",
                   p.can.play ? " play" : "", p.can.pause ? " pause" : "", p.can.toggle ? " play/pause" : "",
                   p.can.next ? " proxima" : "", p.can.prev ? " anterior" : "", p.can.seek ? " posicao" : "");
            if (p.cover) printf("   capa: %ux%u\n", p.cover->w, p.cover->h); else printf("   capa: (nenhuma)\n");
        }
        if (commands && i == 5) { printf("\n>> comando: play/pause no player atual\n"); e.Toggle(); }
        if (commands && i == 10) { printf("\n>> comando: voltar ao início (posição 0)\n"); e.Seek(0); }
        fflush(stdout);
    }
    e.Stop();
    return 0;
}

int wmain(int argc, wchar_t** argv) {
    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    bool diag = false, cmd = false;
    for (int i = 1; i < argc; ++i) { if (!wcscmp(argv[i], L"--diag")) diag = true; if (!wcscmp(argv[i], L"--cmd")) cmd = true; }
    if (diag) return Diag(cmd);
    try {
        media::Snapshot s = media::Poll(nullptr);
        Check(s.empty() && s.current == -1 && !s.now(), "Poll(nullptr) precisa devolver vazio");
        Check(!media::Send(nullptr, L"", media::kToggle), "comando sem gerenciador não pode dar certo");

        // Gerenciador real: no Wine/CI não existe (nullptr); num PC sem player devolve lista vazia.
        DWORD t0 = GetTickCount();
        media::ISessionManager* mgr = media::RequestManager();
        s = media::Poll(mgr);
        Check(!media::Send(mgr, L"nao.existe", media::kToggle), "comando para player inexistente não pode dar certo");
        if (mgr) mgr->Release();
        Check(GetTickCount() - t0 < 4 * media::kTimeout, "pedir o gerenciador passou do tempo-limite");
        printf("players encontrados: %zu\n", s.players.size());
        for (const media::Player& p : s.players) Check(p.duration >= 0 && p.position >= 0 && (!p.duration || p.position <= p.duration), "posição/duração fora do lugar");

        // Capa (fase 2): PNG grande reduzido para 256 no lado maior, cor preservada; lixo e nulo devolvem nulo.
        Check(!media::DecodeCover(nullptr) && !media::ReadCover(nullptr), "capa sem fonte precisa ser nula");
        if (IStream* png = MakePng(600, 300)) {
            auto c = media::DecodeCover(png);
            png->Release();
            Check(c && c->w == 256 && c->h == 128 && c->bgra.size() == 256u * 128 * 4, "capa não foi reduzida para 256x128");
            Check(c->bgra[2] > 240 && c->bgra[1] < 15 && c->bgra[0] < 15 && c->bgra[3] == 255, "cor da capa mudou");
        } else Check(false, "não consegui criar o PNG de teste");
        if (IStream* small = MakePng(40, 80)) {
            auto c = media::DecodeCover(small);
            small->Release();
            Check(c && c->w == 40 && c->h == 80, "capa pequena não pode ser ampliada");
        }
        {
            IStream* junk = nullptr;
            CreateStreamOnHGlobal(nullptr, TRUE, &junk);
            const char lixo[] = "isto nao e uma imagem";
            ULONG w = 0;
            if (junk) { junk->Write(lixo, sizeof lixo, &w); LARGE_INTEGER z = {}; junk->Seek(z, STREAM_SEEK_SET, nullptr); }
            Check(!media::DecodeCover(junk), "arquivo corrompido precisa dar capa nula");
            if (junk) junk->Release();
        }
        media::CoverCache cache;
        Check(media::Poll(nullptr, &cache).empty() && cache.byApp.empty(), "Poll com cache e sem gerenciador precisa ser vazio");

        // Motor completo: liga, recebe comandos (para um player que não existe), desliga rápido.
        const wchar_t* none = L"nao.existe";
        media::Engine e;
        e.Start();
        e.Toggle(none); e.Next(none); e.Prev(none); e.Seek(0, none); e.Play(none); e.Pause(none);
        Sleep(1500);
        t0 = GetTickCount();
        e.Stop();
        Check(GetTickCount() - t0 < 4 * media::kTimeout, "Stop demorou demais");
        Check(e.Get().empty(), "depois de Stop o retrato precisa ficar vazio");
        e.Start(); e.Stop(); // religar e desligar de novo
    } catch (const std::exception& ex) {
        fprintf(stderr, "FALHOU: %s\n", ex.what());
        return 1;
    }
    printf("media_tests: %d verificações ok\n", checks);
    return 0;
}
