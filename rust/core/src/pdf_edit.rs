//! Juntar, dividir e extrair páginas de PDF sem renderizar: os objetos originais (texto, vetores, fontes, imagens) são
//! copiados e renumerados. Lê tabelas xref clássicas e xref streams (PDF 1.5+), com objetos dentro de object streams.
//! PDFs com senha (/Encrypt) não são suportados. Tudo aqui trabalha com bytes: PDF não é texto.
use crate::{error::{Error, Res}, formats::{find, inflate::inflate}, ops};
use std::{cell::RefCell, collections::{BTreeMap, BTreeSet, HashMap, HashSet}, fs, path::Path, rc::Rc};

fn is_ws(c: u8) -> bool { matches!(c, b' ' | b'\n' | b'\r' | b'\t' | 12 | 0) }
fn is_delim(c: u8) -> bool { is_ws(c) || b"/[]<>()%{}".contains(&c) }
/// O byte `i`, ou 0 depois do fim.
fn at(s: &[u8], i: usize) -> u8 { s.get(i).copied().unwrap_or(0) }
fn has(s: &[u8], i: usize, k: &[u8]) -> bool { s.get(i..).is_some_and(|r| r.starts_with(k)) }
fn find_from(s: &[u8], k: &[u8], from: usize) -> Option<usize> { find(s.get(from..)?, k).map(|p| p + from) }
fn rfind(s: &[u8], k: &[u8]) -> Option<usize> { s.windows(k.len()).rposition(|w| w == k) }
fn skip(s: &[u8], mut i: usize, f: impl Fn(u8) -> bool) -> usize { while i < s.len() && f(s[i]) { i += 1; } i }
fn trim(s: &[u8]) -> &[u8] { let a = skip(s, 0, is_ws); let mut e = s.len(); while e > a && is_ws(s[e - 1]) { e -= 1; } &s[a..e] }
/// Inteiro no começo do texto (espaços e sinal aceitos) e onde ele acaba. None = não há dígitos.
fn int(s: &[u8]) -> Option<(i64, usize)> {
    let a = skip(s, 0, is_ws);
    let b = a + matches!(at(s, a), b'-' | b'+') as usize;
    let e = skip(s, b, |c| c.is_ascii_digit());
    let n = s[b..e].iter().fold(0i64, |n, c| n.saturating_mul(10).saturating_add((c - b'0') as i64));
    (e > b).then_some((if at(s, a) == b'-' { -n } else { n }, e))
}
fn num(s: &[u8]) -> i64 { int(s).map_or(0, |n| n.0) }
/// Todos os inteiros seguidos.
fn ints(mut s: &[u8]) -> impl Iterator<Item = i64> + '_ { std::iter::from_fn(move || { let (n, e) = int(s)?; s = &s[e..]; Some(n) }) }

/// Pula texto entre parênteses (aninhados, com escapes), texto hexadecimal ou comentário a partir de s[i].
fn skip_special(s: &[u8], mut i: usize) -> usize {
    match s[i] {
        b'(' => {
            let mut depth = 0;
            while i < s.len() {
                match s[i] { b'\\' => i += 1, b'(' => depth += 1, b')' => { depth -= 1; if depth == 0 { return i + 1; } } _ => {} }
                i += 1;
            }
            s.len()
        }
        b'<' if i + 1 < s.len() && s[i + 1] != b'<' => find_from(s, b">", i).map_or(s.len(), |e| e + 1),
        b'%' => skip(s, i, |c| c != b'\n' && c != b'\r'),
        _ => i + 1, // sempre avança: um '<' solto no fim do objeto não pode travar o laço
    }
}
/// Até o ">>" (ou "]") que fecha o "<<" (ou "[") em `p`.
fn dict_end(s: &[u8], p: usize) -> usize {
    let (mut i, mut depth) = (p, 0);
    while i < s.len() {
        if matches!(s[i], b'(' | b'%') || s[i] == b'<' && i + 1 < s.len() && s[i + 1] != b'<' { i = skip_special(s, i); }
        else if has(s, i, b"<<") { depth += 1; i += 2; }
        else if has(s, i, b">>") { i += 2; depth -= 1; if depth == 0 { return i; } }
        else { i += 1; }
    }
    s.len()
}

/// Valor bruto de uma chave ("/Nome") num dicionário: número, nome, "N G R", [...] ou <<...>>. Vazio = não tem.
fn get<'a>(d: &'a [u8], key: &str) -> &'a [u8] {
    let key = key.as_bytes();
    let (mut i, mut depth) = (0, 0);
    while i < d.len() {
        let (c, n) = (d[i], at(d, i + 1));
        if matches!(c, b'(' | b'%') || c == b'<' && i + 1 < d.len() && n != b'<' { i = skip_special(d, i); continue; }
        if c == b'<' && n == b'<' { depth += 1; i += 2; continue; }
        if c == b'>' && n == b'>' { depth -= 1; i += 2; continue; }
        if c == b'[' { depth += 1; } else if c == b']' { depth -= 1; }
        else if depth == 1 && c == b'/' && has(d, i, key) && (i + key.len() >= d.len() || is_delim(d[i + key.len()])) { return value(d, skip(d, i + key.len(), is_ws)); }
        i += 1;
    }
    &[]
}
fn value(d: &[u8], v: usize) -> &[u8] {
    let mut e = v;
    if has(d, v, b"<<") {
        let mut depth = 0;
        while e < d.len() {
            if has(d, e, b"<<") { depth += 1; e += 2; }
            else if matches!(d[e], b'(' | b'<') { e = skip_special(d, e); }
            else if has(d, e, b">>") { e += 2; depth -= 1; if depth == 0 { break; } }
            else { e += 1; }
        }
    } else if at(d, v) == b'[' {
        let mut depth = 0;
        while e < d.len() {
            if has(d, e, b"<<") || has(d, e, b">>") { e += 2; continue; }
            if matches!(d[e], b'(' | b'<') { e = skip_special(d, e); continue; }
            if d[e] == b'[' { depth += 1; } else if d[e] == b']' { depth -= 1; }
            e += 1;
            if depth == 0 { break; }
        }
    } else if matches!(at(d, v), b'(' | b'<') { e = skip_special(d, v); }
    else {
        e = skip(d, v + (at(d, v) == b'/') as usize, |c| !is_delim(c));
        // referência "N G R"?
        let a = skip(d, e, is_ws);
        let b = skip(d, a, |c| c.is_ascii_digit());
        let r = skip(d, b, is_ws);
        if b > a && at(d, r) == b'R' && (r + 1 >= d.len() || is_delim(d[r + 1])) { e = r + 1; }
    }
    &d[v.min(d.len())..e.min(d.len())]
}

/// "N G R" -> N.
fn ref_num(v: &[u8]) -> Option<i32> {
    let (n, a) = int(v)?;
    let (_, b) = int(&v[a..])?;
    (at(v, skip(v, a + b, is_ws)) == b'R').then(|| i32::try_from(n).ok()).flatten()
}
/// Percorre o texto fora de strings e comentários: `f(trecho comum, None)` ou `f(referência, Some(N))`.
fn walk_refs(s: &[u8], mut f: impl FnMut(&[u8], Option<i32>)) {
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        let mut e = i + 1;
        let mut n = None;
        if matches!(c, b'<' | b'>') && at(s, i + 1) == c { e = i + 2; } // << e >>
        else if matches!(c, b'(' | b'%' | b'<') { e = skip_special(s, i); }
        else if c.is_ascii_digit() && (i == 0 || is_delim(s[i - 1])) {
            let digit = |c: u8| c.is_ascii_digit();
            e = skip(s, i, digit);
            let b = skip(s, e, is_ws);
            let g = skip(s, b, digit);
            let r = skip(s, g, is_ws);
            if b > e && g > b && r > g && at(s, r) == b'R' && (r + 1 >= s.len() || is_delim(s[r + 1])) {
                n = Some(i32::try_from(num(&s[i..e])).unwrap_or(-1));
                e = r + 1;
            }
        }
        let e = e.min(s.len());
        f(&s[i..e], n);
        i = e;
    }
}
/// Todas as referências "N G R".
fn refs(s: &[u8]) -> Vec<i32> { let mut v = vec![]; walk_refs(s, |_, n| v.extend(n)); v }
/// Troca cada "N G R" por "M 0 R", ou "null" se não estiver no mapa.
fn renumber(s: &[u8], map: &BTreeMap<i32, Option<usize>>) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    walk_refs(s, |t, n| match n {
        None => out.extend(t),
        Some(n) => match map.get(&n) { Some(Some(m)) => out.extend(format!("{m} 0 R").bytes()), _ => out.extend(b"null") },
    });
    out
}
fn remove_key(d: &[u8], key: &str) -> Vec<u8> {
    let v = get(d, key);
    let mut from = 0;
    while let Some(p) = find_from(d, key.as_bytes(), from).filter(|_| !v.is_empty()) { // a ocorrência da chave cujo valor é `v`
        let q = skip(d, p + key.len(), is_ws);
        if has(d, q, v) { return [&d[..p], &d[q + v.len()..]].concat(); }
        from = p + 1;
    }
    d.to_vec()
}
/// Insere "/Chave valor" logo depois do "<<" inicial.
fn add_key(d: &[u8], key: &str, v: &[u8]) -> Vec<u8> {
    match find(d, b"<<") { None => d.to_vec(), Some(p) => [&d[..p + 2], key.as_bytes(), b" ", v, b" ", &d[p + 2..]].concat() }
}
/// Desfaz o preditor PNG, linha a linha (1 byte por coluna).
fn png_unfilter(d: &[u8], cols: usize) -> Vec<u8> {
    if cols >= d.len() { return vec![]; }
    let mut out: Vec<u8> = Vec::with_capacity(d.len());
    for (r, row) in d.chunks_exact(cols + 1).enumerate() {
        for (i, b) in row[1..].iter().enumerate() {
            let k = out.len();
            let up = if r > 0 { out[k - cols] } else { 0 };
            let (left, ul) = if i > 0 { (out[k - 1], if r > 0 { out[k - cols - 1] } else { 0 }) } else { (0, 0) };
            let add = match row[0] {
                1 => left,
                2 => up,
                3 => ((left as u32 + up as u32) / 2) as u8,
                4 => {
                    let p = left as i32 + up as i32 - ul as i32;
                    let [a, b, c] = [left, up, ul].map(|v| (p - v as i32).abs());
                    if a <= b && a <= c { left } else if b <= c { up } else { ul }
                }
                _ => 0,
            };
            out.push(b.wrapping_add(add));
        }
    }
    out
}
const INHERITED: [&str; 4] = ["/Resources", "/MediaBox", "/CropBox", "/Rotate"];

#[derive(Debug, Clone, Default)]
struct Obj { dict: Vec<u8>, stream: Option<Vec<u8>> }
#[derive(Debug, Clone, Copy)]
enum Loc { At(usize), In { stm: i32, index: usize } }
/// `inherited`: dicionário com o que vem dos nós de cima.
#[derive(Debug, Clone)]
struct Page { num: i32, inherited: Vec<u8> }

/// PDF aberto para copiar páginas.
#[derive(Debug)]
pub struct File { data: Vec<u8>, trailer: Vec<u8>, xref: BTreeMap<i32, Loc>, stms: RefCell<HashMap<i32, Option<Rc<Obj>>>>, pages: Vec<Page> }
impl File {
    pub fn load(path: &Path) -> Res<Self> {
        if fs::metadata(path)?.len() > 1 << 30 { return Err(Error::msg("PDF grande demais")); }
        Self::parse(fs::read(path)?)
    }
    fn parse(data: Vec<u8>) -> Res<Self> {
        if data.len() < 32 || !data.starts_with(b"%PDF") { return Err(Error::msg("não é um PDF")); }
        let mut f = Self { data, trailer: vec![], xref: BTreeMap::new(), stms: RefCell::default(), pages: vec![] };
        if !f.read_xref_chain() || get(&f.trailer, "/Root").is_empty() { f.xref.clear(); f.trailer.clear(); f.stms.take(); f.scan_objects(); }
        if !get(&f.trailer, "/Encrypt").is_empty() { return Err(Error::msg("PDF protegido por senha")); }
        let root = ref_num(get(&f.trailer, "/Root")).ok_or_else(|| Error::msg("PDF inválido ou danificado"))?;
        if let Some(tree) = f.load_obj(root).and_then(|c| ref_num(get(&c.dict, "/Pages"))) {
            let (mut out, mut budget) = (vec![], 1_000_000);
            f.walk(tree, b"<<>>", &mut out, &mut vec![], &mut budget);
            f.pages = out;
        }
        Ok(f)
    }
    pub fn page_count(&self) -> usize { self.pages.len() }

    fn load_obj(&self, n: i32) -> Option<Obj> { self.load_at(n, 0) }
    // `depth`: um /Length que aponta para si mesmo (ou em círculo) não pode estourar a pilha.
    fn load_at(&self, n: i32, depth: u32) -> Option<Obj> {
        if depth > 8 { return None; }
        match *self.xref.get(&n)? { Loc::At(p) => self.parse_at(p, depth), Loc::In { stm, index } => self.from_obj_stm(stm, index, n, depth) }
    }
    /// Objeto "N G obj ... endobj".
    fn parse_at(&self, off: usize, depth: u32) -> Option<Obj> {
        let d = &self.data[..];
        let start = off + find(d.get(off..(off.checked_add(64)?).min(d.len()))?, b"obj")? + 3;
        let e = find_from(d, b"endobj", start).unwrap_or(d.len());
        let Some(s) = find(&d[start..e], b"stream").map(|s| s + start) else { return Some(Obj { dict: trim(&d[start..e]).to_vec(), stream: None }) };
        let pre = &d[start..s];
        let dict = find(pre, b"<<").map_or(pre, |p| &pre[p..dict_end(pre, p)]).to_vec();
        let mut ds = s + 6;
        ds += (at(d, ds) == b'\r') as usize;
        ds += (at(d, ds) == b'\n') as usize;
        let ds = ds.min(d.len());
        let lv = get(&dict, "/Length");
        let len = match ref_num(lv) { None => num(lv), Some(n) => self.load_at(n, depth + 1).map_or(0, |o| num(&o.dict)) };
        let end = usize::try_from(len).ok().and_then(|l| ds.checked_add(l)).filter(|e| *e <= d.len() && find(&d[*e..(*e + 20).min(d.len())], b"endstream").is_some());
        let end = end.unwrap_or_else(|| { // /Length errado: procura o fim
            let mut e = find_from(d, b"endstream", ds).unwrap_or(ds);
            while e > ds && matches!(d[e - 1], b'\n' | b'\r') { e -= 1; }
            e
        });
        Some(Obj { dict, stream: Some(d[ds..end].to_vec()) })
    }
    /// Dados de um stream sem filtro ou com FlateDecode (e preditor PNG).
    fn decode(o: &Obj) -> Option<Vec<u8>> {
        let s = o.stream.as_ref()?;
        let f = get(&o.dict, "/Filter");
        if f.is_empty() { return Some(s.clone()); }
        let p = find(f, b"FlateDecode")?;
        if s.len() < 2 || f[p..].contains(&b'/') { return None; }
        let mut out = vec![];
        if !inflate(&s[2..], 256 << 20, &mut out) && out.is_empty() { return None; } // pula o cabeçalho zlib
        let parms = get(&o.dict, "/DecodeParms");
        let (pred, cols) = (num(get(parms, "/Predictor")), num(get(parms, "/Columns")));
        Some(if pred >= 10 && cols > 0 { png_unfilter(&out, cols as usize) } else { out })
    }
    fn from_obj_stm(&self, stm: i32, index: usize, n: i32, depth: u32) -> Option<Obj> {
        let known = self.stms.borrow().get(&stm).cloned();
        let c = match known {
            Some(c) => c,
            None => {
                let c = match self.xref.get(&stm) { Some(Loc::At(p)) => self.parse_at(*p, depth + 1), _ => None }
                    .and_then(|o| Some(Rc::new(Obj { stream: Some(Self::decode(&o)?), dict: o.dict })));
                self.stms.borrow_mut().insert(stm, c.clone());
                c
            }
        }?;
        let data = c.stream.as_deref()?;
        let (count, first) = (num(get(&c.dict, "/N")).max(0) as usize, usize::try_from(num(get(&c.dict, "/First"))).ok()?);
        let items: Vec<i64> = ints(&data[..first.min(data.len())]).take(count.saturating_mul(2)).collect();
        let items: Vec<_> = items.chunks_exact(2).collect();
        let i = items.iter().enumerate().position(|(i, t)| t[0] == n as i64 || i == index)?;
        let pos = |t: &[i64]| usize::try_from(t[1]).ok().and_then(|o| o.checked_add(first));
        let a = pos(items[i])?;
        let b = match items.get(i + 1) { Some(t) => pos(t)?, None => data.len() }.min(data.len());
        Some(Obj { dict: trim(data.get(a..b.max(a).min(data.len()))?).to_vec(), stream: None })
    }

    fn read_xref_chain(&mut self) -> bool {
        let tail = &self.data[self.data.len().saturating_sub(1100)..];
        let Some(sx) = rfind(tail, b"startxref") else { return false };
        let mut off = num(&tail[sx + 9..]);
        let mut seen = HashSet::new();
        while off > 0 && (off as u64) < self.data.len() as u64 && seen.insert(off) {
            let Some(tr) = self.read_xref_at(off as usize) else { return false };
            if self.trailer.is_empty() { self.trailer = tr.clone(); }
            let stm = num(get(&tr, "/XRefStm")); // arquivos híbridos
            if stm > 0 { self.read_xref_at(stm as usize); }
            off = num(get(&tr, "/Prev"));
        }
        !self.xref.is_empty()
    }
    /// Lê uma tabela (o que já está em `xref` é mais novo e fica) e devolve o trailer dela.
    fn read_xref_at(&mut self, off: usize) -> Option<Vec<u8>> {
        if off >= self.data.len() { return None; }
        let a = skip(&self.data, off, is_ws);
        if has(&self.data, a, b"xref") { return self.read_table(a + 4); }
        let o = self.parse_at(a, 0).filter(|o| find(get(&o.dict, "/Type"), b"XRef").is_some())?;
        let d = Self::decode(&o)?;
        let w: Vec<i64> = ints(get(&o.dict, "/W").strip_prefix(b"[").unwrap_or_default()).take(3).collect();
        let w = [0, 1, 2].map(|i| w.get(i).copied().unwrap_or(0));
        if w.iter().any(|w| !(0..=8).contains(w)) { return None; }
        let w = w.map(|w| w as usize);
        let rec = w.iter().sum::<usize>();
        if rec == 0 { return None; }
        let index: Vec<i64> = match get(&o.dict, "/Index") { [] => vec![0, num(get(&o.dict, "/Size"))], [_, l @ ..] => ints(l).collect() };
        let field = |r: &[u8]| r.iter().fold(0u64, |v, b| v << 8 | *b as u64);
        let mut recs = d.chunks_exact(rec);
        for s in index.chunks_exact(2) {
            for i in 0..s[1].max(0) {
                let Some(r) = recs.next() else { break };
                let Ok(n) = i32::try_from(s[0].saturating_add(i)) else { continue };
                let (f2, f3) = (field(&r[w[0]..w[0] + w[1]]), field(&r[w[0] + w[1]..]));
                let loc = match if w[0] > 0 { field(&r[..w[0]]) } else { 1 } {
                    1 => Loc::At(f2 as usize),
                    2 => match i32::try_from(f2) { Ok(stm) => Loc::In { stm, index: f3 as usize }, _ => continue },
                    _ => continue,
                };
                self.xref.entry(n).or_insert(loc);
            }
        }
        Some(o.dict)
    }
    fn read_table(&mut self, mut p: usize) -> Option<Vec<u8>> {
        let d = &self.data[..];
        loop {
            p = skip(d, p, is_ws);
            if has(d, p, b"trailer") {
                let t = &d[p + 7..(p + 7 + 8192).min(d.len())];
                let s = find(t, b"<<")?;
                return Some(t[s..dict_end(t, s)].to_vec());
            }
            let line = &d[p..(p + 40).min(d.len())];
            let (start, a) = int(line)?;
            let (count, b) = int(&line[a..])?;
            p = skip(d, p + a + b, is_ws);
            for i in 0..count.max(0) {
                let Some(e) = d.get(p..p + 18) else { break };
                if e[17] == b'n' { if let Ok(n) = i32::try_from(start.saturating_add(i)) { self.xref.entry(n).or_insert(Loc::At(num(e).max(0) as usize)); } }
                p += 20;
                if p - 1 < d.len() && !is_ws(d[p - 1]) && is_ws(d[p - 2]) { p -= 1; } // tolera fim de linha de 1 byte
            }
        }
    }
    /// Sem xref válida: procura "N G obj" no arquivo (o último vence) e o trailer ou o catálogo.
    fn scan_objects(&mut self) {
        let d = &self.data[..];
        let back = |mut i: usize, f: fn(u8) -> bool| { while i > 0 && f(d[i - 1]) { i -= 1; } i };
        let digit = |c: u8| c.is_ascii_digit();
        let mut from = 0;
        while let Some(p) = find_from(d, b" obj", from) {
            from = p + 4;
            let g = back(p, digit);
            if g == p || g == 0 || !is_ws(d[g - 1]) { continue; }
            let n = back(g - 1, is_ws);
            let s = back(n, digit);
            if s < n { if let Ok(k) = i32::try_from(num(&d[s..n])) { self.xref.insert(k, Loc::At(s)); } }
        }
        if let Some(p) = rfind(d, b"trailer").and_then(|t| find_from(d, b"<<", t)) { self.trailer = d[p..dict_end(d, p)].to_vec(); }
        if get(&self.trailer, "/Root").is_empty() {
            if let Some(n) = self.xref.keys().find(|n| self.load_obj(**n).is_some_and(|o| get(&o.dict, "/Type") == b"/Catalog")) { self.trailer = format!("<< /Root {n} 0 R >>").into_bytes(); }
        }
    }
    /// Páginas na ordem do documento. `budget` limita as visitas: árvore em círculo não trava.
    fn walk(&self, n: i32, inherited: &[u8], out: &mut Vec<Page>, path: &mut Vec<i32>, budget: &mut u32) {
        if path.len() > 64 || *budget == 0 || path.contains(&n) { return; }
        *budget -= 1;
        let Some(o) = self.load_obj(n) else { return };
        let mut inherited = inherited.to_vec();
        for k in INHERITED {
            let v = get(&o.dict, k);
            if !v.is_empty() { inherited = add_key(&remove_key(&inherited, k), k, v); }
        }
        let (kind, kids) = (get(&o.dict, "/Type"), get(&o.dict, "/Kids"));
        if kind == b"/Page" || kind.is_empty() && kids.is_empty() { out.push(Page { num: n, inherited }); return; }
        path.push(n);
        for k in refs(kids) { self.walk(k, &inherited, out, path, budget); }
        path.pop();
    }
}
pub struct Part<'a> { pub file: &'a File, pub pages: Vec<usize> }

/// PDF novo com as páginas pedidas, na ordem. Não sobrescreve arquivo existente. Objetos compartilhados (fontes, imagens)
/// são copiados uma vez por arquivo.
pub fn assemble(parts: &[Part], out: &Path) -> Res<()> { ops::write_new(out, &build(parts).ok_or_else(|| Error::msg("nenhuma página para gravar"))?) }

fn build(parts: &[Part]) -> Option<Vec<u8>> {
    let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offs = vec![0usize; 2]; // 1 = catálogo, 2 = árvore de páginas
    let mut new_pages = vec![];
    for part in parts {
        let f = part.file;
        let chosen: Vec<&Page> = part.pages.iter().filter_map(|p| f.pages.get(*p)).collect();
        let wanted: BTreeSet<i32> = chosen.iter().map(|p| p.num).collect();
        let mut map: BTreeMap<i32, Option<usize>> = BTreeMap::new(); // número original -> novo (None = null)
        let mut new_obj = || { offs.push(0); offs.len() };
        // descobre os objetos usados pelas páginas escolhidas (sem seguir /Parent nem outras páginas)
        let mut stack = vec![];
        for p in &chosen { map.entry(p.num).or_insert_with(|| { stack.push(p.num); Some(new_obj()) }); }
        let mut objs = BTreeMap::new();
        while let Some(n) = stack.pop() {
            let Some(mut o) = f.load_obj(n) else { map.insert(n, None); continue };
            if wanted.contains(&n) { o.dict = page_dict(&o.dict, chosen.iter().find(|p| p.num == n)?); }
            for r in refs(&o.dict) {
                if map.contains_key(&r) { continue; }
                let other = f.load_obj(r).is_none_or(|o| matches!(get(&o.dict, "/Type"), b"/Page" | b"/Pages")); // links para fora viram null
                map.insert(r, if other { None } else { stack.push(r); Some(new_obj()) });
            }
            objs.insert(n, o);
        }
        for (n, o) in objs {
            let Some(Some(nn)) = map.get(&n) else { continue };
            let mut body = renumber(&o.dict, &map);
            if wanted.contains(&n) { body = add_key(&body, "/Parent", b"2 0 R"); }
            offs[nn - 1] = out.len();
            out.extend(format!("{nn} 0 obj\n").bytes());
            match o.stream {
                None => out.extend(body),
                Some(s) => {
                    out.extend(add_key(&remove_key(&body, "/Length"), "/Length", s.len().to_string().as_bytes()));
                    out.extend(b"\nstream\n"); out.extend(s); out.extend(b"\nendstream");
                }
            }
            out.extend(b"\nendobj\n");
        }
        new_pages.extend(chosen.iter().filter_map(|p| map.get(&p.num).copied().flatten())); // página que não carregou fica de fora
    }
    if new_pages.is_empty() { return None; }
    offs[0] = out.len();
    out.extend(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    offs[1] = out.len();
    let kids: String = new_pages.iter().map(|p| format!("{p} 0 R ")).collect();
    out.extend(format!("2 0 obj\n<< /Type /Pages /Count {} /Kids [{kids}] >>\nendobj\n", new_pages.len()).bytes());
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offs.len() + 1).bytes());
    for o in &offs { out.extend(if *o > 0 { format!("{o:010} 00000 n \n") } else { "0000000000 65535 f \n".into() }.bytes()); } // 0 = objeto não gravado: livre
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offs.len() + 1).bytes());
    Some(out)
}
/// Sem o pai antigo e com o que a página herdava.
fn page_dict(d: &[u8], p: &Page) -> Vec<u8> {
    let mut d = remove_key(d, "/Parent");
    for k in INHERITED {
        let v = get(&p.inherited, k);
        if get(&d, k).is_empty() && !v.is_empty() { d = add_key(&d, k, v); }
    }
    d
}

/// Como o `_wtoi`: espaços, sinal, dígitos; o que vier depois é ignorado; sem número = 0.
fn wtoi(s: &str) -> i32 {
    let t = s.trim_start();
    let (neg, t) = match t.as_bytes().first() { Some(b'-') => (true, &t[1..]), Some(b'+') => (false, &t[1..]), _ => (false, t) };
    let n = t.bytes().take_while(u8::is_ascii_digit).fold(0i32, |n, c| n.saturating_mul(10).saturating_add((c - b'0') as i32));
    if neg { -n } else { n }
}
/// "1-3, 5; 8-" -> índices de 0. Vazio = todas; o que passa do fim é ignorado.
pub fn parse_range(s: &str, count: usize) -> Vec<usize> {
    let count_i = count as i32;
    if s.chars().all(|c| matches!(c, ' ' | ',' | ';')) { return (0..count).collect(); }
    let mut out = vec![];
    for part in s.split([',', ';']) {
        let (a, b) = match part.split_once('-') {
            None => { let n = wtoi(part); (n, n) }
            Some((a, rest)) => (match wtoi(a) { 0 => 1, n => n }, if rest.trim_matches(' ').is_empty() { count_i } else { wtoi(rest) }),
        };
        out.extend((a.max(1)..=b.min(count_i)).map(|i| i as usize - 1));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{temp_dir, unique_path};
    #[test]
    fn referencias() {
        assert!(refs(b"<< /A <").is_empty()); // '<' solto no fim não trava
        assert_eq!(renumber(b"5 0 R <", &BTreeMap::new()), b"null <");
        assert_eq!(refs(b"<</Kids [3 0 R 4 0 R]>>"), [3, 4]);
        assert_eq!(refs(b"(5 0 R) <36> % 7 0 R\n 8 0 R 9 0 RG 1.5 0 R"), [8]);
        assert_eq!(renumber(b"<</A 3 0 R/B(3 0 R)/C 4 0 R>>", &BTreeMap::from([(3, Some(12)), (4, None)])), b"<</A 12 0 R/B(3 0 R)/C null>>");
    }
    #[test]
    fn dicionario() {
        let d = b"<</Sub <</A 9>> /A 12 0 R /N /Nome /L [1 [2 (])] 3] /S (a\\)b) /Z <</K [1]>>/U 5>>";
        let g = |k| std::str::from_utf8(get(d, k)).unwrap();
        assert_eq!([g("/A"), g("/N"), g("/L"), g("/S"), g("/Z"), g("/U"), g("/K")], ["12 0 R", "/Nome", "[1 [2 (])] 3]", "(a\\)b)", "<</K [1]>>", "5", ""]);
        assert_eq!(remove_key(d, "/A"), [&b"<</Sub <</A 9>> "[..], &d[25..]].concat());
        assert_eq!(add_key(b"<</B 1>>", "/A", b"2"), b"<</A 2 /B 1>>");
        assert!(get(b"<</A", "/A").is_empty() && get(b"", "/A").is_empty() && get(b"<</A <<", "/A") == b"<<");
    }

    /// Três páginas; tamanho e fonte herdados, conteúdo compartilhado e uma anotação que aponta para a página 3.
    fn sample(xref: bool) -> Vec<u8> {
        let objs = ["<</Type/Catalog/Pages 2 0 R>>", "<</Type/Pages/Count 3/Kids[3 0 R 7 0 R]/MediaBox[0 0 20 10]/Resources<</Font<</F1 6 0 R>>>>>>",
            "<</Type/Pages/Parent 2 0 R/Kids[4 0 R 5 0 R]/Count 2/Rotate 90>>", "<</Type/Page/Parent 3 0 R/Contents 8 0 R/Annots[<</Dest[7 0 R]>>]>>",
            "<</Type/Page/Parent 3 0 R/MediaBox[0 0 5 5]/Contents 8 0 R>>", "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>", "<</Type/Page/Parent 2 0 R>>",
            "<</Length 9 0 R>>stream\n1 0 0 rg 0 0 10 10 re f\nendstream", "24"];
        let (mut b, mut t) = (b"%PDF-1.4\n".to_vec(), format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1));
        for (i, o) in objs.iter().enumerate() { t += &format!("{:010} 00000 n \n", b.len()); b.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes()); }
        let at = b.len();
        if xref { b.extend(format!("{t}trailer\n<</Size 10/Root 1 0 R>>\nstartxref\n{at}\n%%EOF").bytes()); }
        b
    }
    fn page(f: &File, i: usize) -> String { String::from_utf8(page_dict(&f.load_obj(f.pages[i].num).unwrap().dict, &f.pages[i])).unwrap() }
    #[test]
    fn junta_e_extrai() {
        let dir = temp_dir();
        for xref in [true, false] { // sem a tabela, procura os objetos
            let f = File::parse(sample(xref)).unwrap();
            assert_eq!(f.page_count(), 3);
            assert_eq!(f.load_obj(8).unwrap().stream.unwrap(), b"1 0 0 rg 0 0 10 10 re f\n");
            let p = unique_path(&dir, "vizu-pdfedit", ".pdf");
            assemble(&[Part { file: &f, pages: vec![1, 0, 9] }, Part { file: &f, pages: vec![2] }], &p).unwrap();
            assert!(assemble(&[Part { file: &f, pages: vec![0] }], &p).is_err()); // não sobrescreve
            let g = File::load(&p).unwrap();
            fs::remove_file(&p).unwrap();
            assert_eq!(g.page_count(), 3);
            let (a, b, c) = (page(&g, 0), page(&g, 1), page(&g, 2));
            assert!(a.contains("/MediaBox[0 0 5 5]") && a.contains("/Rotate 90") && b.contains("/MediaBox [0 0 20 10]") && !c.contains("/Rotate"), "{a}\n{b}\n{c}");
            assert!(b.contains("/Dest[null]") && a.contains("/Font<</F1") && !g.xref.values().any(|l| matches!(l, Loc::In { .. })));
            assert_eq!((g.data.windows(9).filter(|w| w == b"Helvetica").count(), g.data.windows(4).filter(|w| w == b"re f").count()), (2, 1)); // uma vez por arquivo
            let d = crate::pdfium::render(&g.data, 1, 20, 40).unwrap(); // o PDFium abre e desenha (página girada)
            assert!(d.pixels().chunks_exact(4).filter(|p| p == &[0, 0, 255, 255]).count() > 300);
        }
        assert!(build(&[Part { file: &File::parse(sample(true)).unwrap(), pages: vec![7] }]).is_none());
    }
    #[test]
    fn preditor() {
        assert_eq!(png_unfilter(&[0, 1, 2, 3, 1, 1, 1, 1, 2, 1, 1, 1, 3, 2, 2, 2, 4, 1, 1, 1, 9], 3), [1, 2, 3, 1, 2, 3, 2, 3, 4, 3, 5, 6, 4, 6, 7]);
        assert!(png_unfilter(&[2, 1], usize::MAX).is_empty());
    }
    /// PDF 1.5: objetos dentro de um object stream e a tabela num stream, sem compressão.
    #[test]
    fn object_stream() {
        let objs = ["<</Type/Catalog/Pages 2 0 R>>", "<</Type/Pages/Count 1/Kids[3 0 R]>>", "<</Type/Page/MediaBox[0 0 9 9]>>"];
        let head = format!("1 0 2 {} 3 {} ", objs[0].len(), objs[0].len() + objs[1].len());
        let (first, inner) = (head.len(), head + &objs.concat());
        let mut b = b"%PDF-1.5\n%........................\n".to_vec();
        let o4 = b.len();
        b.extend(format!("4 0 obj<</Type/ObjStm/N 3/First {first}/Length {}>>stream\n{inner}\nendstream endobj\n", inner.len()).bytes());
        let o5 = b.len();
        b.extend(b"5 0 obj<</Type/XRef/W[1 2 1]/Index[1 5]/Size 6/Root 1 0 R/Length 20>>stream\n");
        for r in [[2, 4, 0], [2, 4, 1], [2, 4, 2], [1, o4, 0], [1, o5, 0]] { b.extend([r[0] as u8, (r[1] >> 8) as u8, r[1] as u8, r[2] as u8]); }
        b.extend(format!("\nendstream endobj\nstartxref\n{o5}\n%%EOF").bytes());
        let f = File::parse(b.clone()).unwrap();
        assert_eq!((f.page_count(), f.xref.len()), (1, 5));
        assert!(build(&[Part { file: &f, pages: vec![0] }]).is_some_and(|b| find(&b, b"/MediaBox [0 0 9 9]").is_some() || find(&b, b"/MediaBox[0 0 9 9]").is_some()));
        hostile(&b);
    }
    fn hostile(b: &[u8]) {
        let go = |b: &[u8]| if let Ok(f) = File::parse(b.to_vec()) { let _ = build(&[Part { file: &f, pages: (0..f.page_count().min(9)).collect() }]); };
        for n in 0..b.len() { go(&b[..n]); }
        for i in 0..b.len() { for v in [0xFF, b'9', b'<', b' '] { let mut x = b.to_vec(); x[i] = v; go(&x); } }
    }
    #[test]
    fn corrompidos() {
        hostile(&sample(true));
        let msg = |b: &[u8]| File::parse(b.to_vec()).unwrap_err().to_string();
        let pad = " ".repeat(40);
        assert_eq!(msg(b"nada"), "não é um PDF");
        assert_eq!(msg(format!("%PDF-1.4{pad}").as_bytes()), "PDF inválido ou danificado");
        assert_eq!(msg(format!("%PDF-1.4{pad}\ntrailer<</Root 1 0 R/Encrypt 2 0 R>>").as_bytes()), "PDF protegido por senha");
        // /Length que aponta para o próprio objeto e árvore de páginas em círculo: terminam
        let f = File::parse(b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[2 0 R 2 0 R 3 0 R]>>endobj\n3 0 obj<</Type/Page/Length 3 0 R>>stream\nx\nendstream endobj".to_vec()).unwrap();
        assert!(f.page_count() > 0);
    }
    #[test]
    fn intervalos() {
        assert_eq!(parse_range("", 3), [0, 1, 2]);
        assert_eq!(parse_range(" , ;", 2), [0, 1]);
        assert_eq!(parse_range("1-3, 5", 9), [0, 1, 2, 4]);
        assert_eq!(parse_range("8-;2", 9), [7, 8, 1]);
        assert_eq!(parse_range("-2", 9), [0, 1]);
        assert_eq!(parse_range("3-1,99,x,0", 9), [] as [usize; 0]);
        assert_eq!(parse_range("2-9999999999", 4), [1, 2, 3]);
    }
}
