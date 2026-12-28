// Ponte em C para a libcdr (C++). Só o que o Rust não consegue chamar direto: classes virtuais e std::string.
// .cc de propósito: o pré-teste do C++ cobra que todo .cpp do repositório entre no Vizu.exe em C++.
// Cada comando da libcdr chega ao Rust (vector_sink.rs) como: propriedades, uma a uma, e depois o número do comando.
#include <libcdr/libcdr.h>
#include <librevenge-stream/librevenge-stream.h>
#include <librevenge/librevenge.h>

using librevenge::RVNGPropertyList;

extern "C" {
// `grupo` nulo: propriedade do próprio comando; senão, do item `i` da lista `grupo` (svg:d, svg:points, degradês).
void vizu_cdr_prop(void* ctx, const char* grupo, unsigned long i, const char* nome, const char* texto, unsigned long tam, double num, int unidade);
void vizu_cdr_comando(void* ctx, int comando);
}

namespace {
class Ponte : public librevenge::RVNGDrawingInterface {
public:
    explicit Ponte(void* ctx) : ctx_(ctx) {}
    // Os números são os da enum Cmd do vector_sink.rs.
    void startPage(const RVNGPropertyList& p) override { Manda(1, p); }
    void endPage() override { Manda(2); }
    void startMasterPage(const RVNGPropertyList& p) override { Manda(3, p); }
    void endMasterPage() override { Manda(4); }
    void setStyle(const RVNGPropertyList& p) override { Manda(5, p); }
    void drawRectangle(const RVNGPropertyList& p) override { Manda(6, p); }
    void drawEllipse(const RVNGPropertyList& p) override { Manda(7, p); }
    void drawPolygon(const RVNGPropertyList& p) override { Manda(8, p); }
    void drawPolyline(const RVNGPropertyList& p) override { Manda(9, p); }
    void drawPath(const RVNGPropertyList& p) override { Manda(10, p); }
    void drawGraphicObject(const RVNGPropertyList& p) override { Manda(11, p); }
    void startTextObject(const RVNGPropertyList& p) override { Manda(12, p); }
    void endTextObject() override { Manda(13); }
    void openParagraph(const RVNGPropertyList& p) override { Manda(14, p); }
    void openListElement(const RVNGPropertyList& p) override { Manda(14, p); }
    void defineCharacterStyle(const RVNGPropertyList& p) override { Manda(15, p); }
    void openSpan(const RVNGPropertyList& p) override { Manda(16, p); }
    void insertText(const librevenge::RVNGString& t) override { Texto(t.cstr(), t.size()); }
    void insertSpace() override { Texto(" ", 1); }
    void insertTab() override { Texto("\t", 1); }
    void insertLineBreak() override { Manda(18); }

    void startDocument(const RVNGPropertyList&) override {}
    void endDocument() override {}
    void setDocumentMetaData(const RVNGPropertyList&) override {}
    void defineEmbeddedFont(const RVNGPropertyList&) override {}
    void startLayer(const RVNGPropertyList&) override {}
    void endLayer() override {}
    void startEmbeddedGraphics(const RVNGPropertyList&) override {}
    void endEmbeddedGraphics() override {}
    void openGroup(const RVNGPropertyList&) override {}
    void closeGroup() override {}
    void drawConnector(const RVNGPropertyList&) override {}
    void closeParagraph() override {}
    void closeSpan() override {}
    void insertField(const RVNGPropertyList&) override {}
    void openLink(const RVNGPropertyList&) override {}
    void closeLink() override {}
    void defineParagraphStyle(const RVNGPropertyList&) override {}
    void openOrderedListLevel(const RVNGPropertyList&) override {}
    void openUnorderedListLevel(const RVNGPropertyList&) override {}
    void closeOrderedListLevel() override {}
    void closeUnorderedListLevel() override {}
    void closeListElement() override {}
    void startTableObject(const RVNGPropertyList&) override {}
    void openTableRow(const RVNGPropertyList&) override {}
    void closeTableRow() override {}
    void openTableCell(const RVNGPropertyList&) override {}
    void closeTableCell() override {}
    void insertCoveredTableCell(const RVNGPropertyList&) override {}
    void endTableObject() override {}

private:
    void* ctx_;
    void Texto(const char* t, unsigned long n) { vizu_cdr_prop(ctx_, nullptr, 0, "texto", t, n, 0, 0); Manda(17); }
    void Manda(int c) { vizu_cdr_comando(ctx_, c); }
    void Manda(int c, const RVNGPropertyList& p) { Lista(p, nullptr, 0); Manda(c); }
    void Lista(const RVNGPropertyList& p, const char* grupo, unsigned long i) {
        RVNGPropertyList::Iter it(p);
        for (it.rewind(); it.next();) {
            if (const librevenge::RVNGPropertyListVector* v = it.child()) {
                if (!grupo) for (unsigned long k = 0; k < v->count(); ++k) Lista((*v)[k], it.key(), k);
            } else if (it()) {
                librevenge::RVNGString s = it()->getStr();
                vizu_cdr_prop(ctx_, grupo, i, it.key(), s.cstr(), s.size(), it()->getDouble(), (int)it()->getUnit());
            }
        }
    }
};
int Tipo(librevenge::RVNGInputStream& s) {
    if (libcdr::CDRDocument::isSupported(&s)) return 1;
    s.seek(0, librevenge::RVNG_SEEK_SET);
    return libcdr::CMXDocument::isSupported(&s) ? 2 : 0;
}
} // namespace

// 0: lido; 1: não é CorelDRAW (ou versão não suportada); 2: o desenho não pôde ser lido. Exceção de C++ nunca atravessa para o Rust.
extern "C" int vizu_cdr_ler(const unsigned char* dados, unsigned long tam, void* ctx) {
    try {
        librevenge::RVNGStringStream s(dados, tam);
        int tipo = Tipo(s);
        if (!tipo) return 1;
        Ponte p(ctx);
        s.seek(0, librevenge::RVNG_SEEK_SET);
        return (tipo == 1 ? libcdr::CDRDocument::parse(&s, &p) : libcdr::CMXDocument::parse(&s, &p)) ? 0 : 2;
    } catch (...) { return 2; }
}
