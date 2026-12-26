// IslandLive.h - o que a ilha fechada mostra quando há mais de uma atividade e em que ponto da borda ela fica;
// e os alvos que aparecem ao arrastar um arquivo por cima. Sem Windows: testado em tests/island_tests.cpp.
#pragma once

namespace isle {
enum Kind { kIsNone, kIsClock, kIsFocus, kIsEvent, kIsMusic, kIsRec, kIsJob, kIsClaude }; // kIsClaude: aviso de poucos segundos, passa na frente de tudo

struct Activity {
    bool rec = false;     // gravando ou salvando o vídeo
    bool conv = false;    // conversão em andamento
    bool focus = false;   // Foco ou pausa contando
    long long event = -1; // minutos até o próximo compromisso da próxima hora; -1: nenhum
    bool music = false;   // tocando, ou pausada há menos de 1 minuto
};

// Primeiro o que a pessoa não pode esquecer ligado, depois o que tem hora, por último o que é só companhia.
inline Kind Pick(const Activity& a) {
    if (a.rec) return kIsRec;
    if (a.conv) return kIsJob;
    if (a.focus) return kIsFocus;
    if (a.event >= 0 && a.event <= 15) return kIsEvent;
    if (a.music) return kIsMusic;
    if (a.event >= 0) return kIsEvent;
    return kIsClock;
}

// Alvos ao arrastar, da esquerda para a direita: 0 é Guardar, 1 em diante são os formatos. Medidas a partir da borda esquerda da ilha.
struct Tile { float l, r; };
constexpr float kTilePad = 14, kTileGap = 10;
inline Tile DropTile(int i, int formats, float w) {
    const float in = w - 2 * kTilePad, keep = formats > 1 ? in * 0.3f : (in - kTileGap) / 2; // muitos formatos: Guardar cede espaço
    if (!i) return {kTilePad, kTilePad + keep};
    const float x = kTilePad + keep + kTileGap, each = (in - keep - kTileGap * formats) / formats;
    return {x + (i - 1) * (each + kTileGap), x + (i - 1) * (each + kTileGap) + each};
}
// Fora dos formatos vale Guardar: errar a mira nunca converte. O vão entre dois formatos é dividido ao meio.
inline int DropAt(float x, float y, float w, float h, int formats) {
    if (y < kTilePad || y > h - kTilePad) return 0;
    for (int i = 1; i <= formats; ++i) {
        const Tile t = DropTile(i, formats, w);
        if (x >= t.l - (i > 1 ? kTileGap / 2.0f : 0) && x < t.r + (i < formats ? kTileGap / 2.0f : 0)) return i;
    }
    return 0;
}

enum { kTop, kBottom, kLeft, kRight };
struct Place { int edge, pos; }; // pos: 0 a 1000 ao longo da borda, da esquerda para a direita ou de cima para baixo

// A borda mais perto de (x, y) numa área de w por h. Perto do meio da borda, encaixa no meio.
inline Place Snap(float w, float h, float x, float y, float magnet) {
    const float d[4] = {y, h - y, x, w - x};
    int e = kTop;
    for (int i = 1; i < 4; ++i) if (d[i] < d[e]) e = i;
    const float len = e < kLeft ? w : h, a = e < kLeft ? x : y;
    if (len <= 0 || (a - len / 2 < magnet && len / 2 - a < magnet)) return {e, 500};
    const float p = a / len * 1000 + 0.5f;
    return {e, p < 0 ? 0 : p > 1000 ? 1000 : (int)p};
}
}
