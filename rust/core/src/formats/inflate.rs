//! Descompactação deflate (ZIP, SVGZ, canais de PSD). O que já saiu fica em `out` mesmo quando o fluxo está cortado.

struct Huff { count: [u16; 16], symbol: [u16; 288] }
impl Huff {
    /// O segundo valor: códigos que sobraram (< 0 = tabela impossível).
    fn new(len: &[u8]) -> (Self, i32) {
        let mut h = Self { count: [0; 16], symbol: [0; 288] };
        for &l in len { h.count[l as usize] += 1; }
        if h.count[0] as usize == len.len() { return (h, 0); }
        let mut left = 1i32;
        for l in 1..16 { left = (left << 1) - h.count[l] as i32; if left < 0 { return (h, left); } }
        let mut offs = [0u16; 16];
        for l in 1..15 { offs[l + 1] = offs[l] + h.count[l]; }
        for (s, &l) in len.iter().enumerate() { if l != 0 { h.symbol[offs[l as usize] as usize] = s as u16; offs[l as usize] += 1; } }
        (h, left)
    }
}

struct Inflater<'a> { inp: &'a [u8], pos: usize, buf: u32, cnt: u32, out: &'a mut Vec<u8>, max: usize }

/// `true` se o fluxo terminou direito. Para quando a saída passa de `max`.
pub fn inflate(inp: &[u8], max: usize, out: &mut Vec<u8>) -> bool { Inflater { inp, pos: 0, buf: 0, cnt: 0, out, max }.run().is_some() }

pub fn gunzip(b: &[u8]) -> Option<Vec<u8>> {
    if b.len() < 18 || b[..3] != [0x1F, 0x8B, 8] { return None; }
    let flags = b[3];
    let mut p = 10;
    if flags & 4 != 0 { p += 2 + (b[p] as usize | (b[p + 1] as usize) << 8); }
    for bit in [8, 16] { if flags & bit != 0 { p += b.get(p..)?.iter().position(|c| *c == 0)? + 1; } } // nome e comentário
    if flags & 2 != 0 { p += 2; }
    let mut out = vec![];
    inflate(b.get(p..).filter(|r| !r.is_empty())?, 256 << 20, &mut out).then_some(out)
}

impl Inflater<'_> {
    fn bits(&mut self, need: u32) -> Option<u32> {
        while self.cnt < need {
            self.buf |= (*self.inp.get(self.pos)? as u32) << self.cnt;
            self.pos += 1;
            self.cnt += 8;
        }
        let v = self.buf & ((1 << need) - 1);
        self.buf >>= need;
        self.cnt -= need;
        Some(v)
    }
    fn decode(&mut self, h: &Huff) -> Option<usize> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= self.bits(1)? as i32;
            let count = h.count[len] as i32;
            if code - count < first { return h.symbol.get((index + code - first) as usize).map(|s| *s as usize); }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
    fn codes(&mut self, lc: &Huff, dc: &Huff) -> Option<()> {
        const LBASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
        const LEXT: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
        const DBASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
        const DEXT: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
        loop {
            match self.decode(lc)? {
                256 => return Some(()),
                b @ 0..=255 => self.out.push(b as u8),
                s => {
                    let len = *LBASE.get(s - 257)? as usize + self.bits(LEXT[s - 257] as u32)? as usize;
                    let d = self.decode(dc)?;
                    let dist = *DBASE.get(d)? as usize + self.bits(DEXT[d] as u32)? as usize;
                    let from = self.out.len().checked_sub(dist)?;
                    if dist >= len { self.out.extend_from_within(from..from + len); } else { for i in from..from + len { self.out.push(self.out[i]); } }
                }
            }
            if self.out.len() > self.max { return None; }
        }
    }
    fn stored(&mut self) -> Option<()> {
        (self.buf, self.cnt) = (0, 0);
        let h = self.inp.get(self.pos..self.pos + 4)?;
        let len = h[0] as usize | (h[1] as usize) << 8;
        self.pos += 4;
        self.out.extend_from_slice(self.inp.get(self.pos..self.pos + len)?);
        self.pos += len;
        Some(())
    }
    fn fixed(&mut self) -> Option<()> {
        let mut l = [8u8; 288];
        l[144..256].fill(9);
        l[256..280].fill(7);
        self.codes(&Huff::new(&l).0, &Huff::new(&[5; 30]).0)
    }
    fn dynamic(&mut self) -> Option<()> {
        const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
        let (nlen, ndist, ncode) = (self.bits(5)? as usize + 257, self.bits(5)? as usize + 1, self.bits(4)? as usize + 4);
        if nlen > 286 || ndist > 30 { return None; }
        let mut l = [0u8; 320];
        for &o in &ORDER[..ncode] { l[o] = self.bits(3)? as u8; }
        let (lc, left) = Huff::new(&l[..19]);
        if left != 0 { return None; }
        l = [0; 320];
        let (mut i, n) = (0, nlen + ndist);
        while i < n {
            let (v, rep) = match self.decode(&lc)? {
                s @ 0..=15 => (s as u8, 1),
                16 => (*l.get(i.checked_sub(1)?)?, 3 + self.bits(2)? as usize),
                17 => (0, 3 + self.bits(3)? as usize),
                _ => (0, 11 + self.bits(7)? as usize),
            };
            if i + rep > n { return None; }
            l[i..i + rep].fill(v);
            i += rep;
        }
        if l[256] == 0 { return None; }
        let table = |t: &[u8]| { let (h, e) = Huff::new(t); (e == 0 || e > 0 && t.len() - h.count[0] as usize == 1).then_some(h) };
        self.codes(&table(&l[..nlen])?, &table(&l[nlen..n])?)
    }
    fn run(&mut self) -> Option<()> {
        loop {
            let last = self.bits(1)?;
            match self.bits(2)? { 0 => self.stored()?, 1 => self.fixed()?, 2 => self.dynamic()?, _ => return None }
            if last == 1 { return Some(()); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixo_guardado_e_cortado() {
        let z = [0x2B, 0xCB, 0xAC, 0x2A, 0x55, 0x28, 0x1B, 0xFA, 0x44, 0x5A, 0x66, 0x2E, 0x00];
        let mut o = vec![];
        assert!(inflate(&z, 1000, &mut o), "{o:?}");
        assert_eq!(String::from_utf8(o).unwrap(), "vizu ".repeat(40) + "fim");
        for n in 0..z.len() - 1 { assert!(!inflate(&z[..n], 1000, &mut vec![])); }
        assert!(!inflate(&z, 50, &mut vec![]));
        let mut o = vec![];
        assert!(inflate(&[1, 3, 0, 0xFC, 0xFF, 7, 8, 9], 10, &mut o) && o == [7, 8, 9]);
        assert!(!inflate(&[7], 10, &mut vec![]) && !inflate(&[], 10, &mut vec![]));
    }
    #[test]
    fn dinamico() {
        let z = b"\x2D\x50\x49\x72\xC0\x30\x08\x7B\xAB\x90\x09\x81\x38\x4E\xFF\x7F\xAA\xD4\xA9\x97\x19\x2F\x42\x0B\xF8\x30\xB3\xB1\x51\xD7\x7E\xA1\x71\xE3\x21\x03\x99\x18\x20\xA7\xC9\x4D\xA0\x13\xB8\x2A\x73\x3F\x7A\x6E\xB0\xB0\x27\x62\xDD\xF5\xA2\x27\x9E\xCA\x47\x80\x8E\xD3\x3F\x02\x63\x87\x30\x40\x34\x07\xAB\x83\x26\x5C\xA6\x20\x86\x60\x1A\xE3\x5D\xC1\x8A\xE0\x63\xB5\x97\x8D\x75\x54\x64\xDD\x75\xF1\xD2\x31\x43\xBF\xF1\x3D\x51\xD9\xE9\x2A\xAD\xC4\x36\x37\x6F\x79\xF4\xED\x7F\xCC\x97\x21\x31\x1C\xD1\x85\xA9\xED\x3E\xE5\x7B\x63\x6A\x54\x2B\x7A\x3F\x94\x29\x04\xA0\xDD\xE4\x3C\xA0\x3C\x0D\xBE\x0A\xC8\x24\x5A\x39\xF8\xC7\xBB\x53\x8A\x73\x0E\x6D\x49\x7C\x8B\xA8\x13\xA5\x60\x67\x39\xA2\x30\xF4\xE7\xBF\x85\xBC\x8D\x5B\x9A\x6A\x1A\xDE\x55\x6E\x23\x14\xDD\xC2\xCE\x7C\xA1\x5B\x9E\x46\x97\x50\x2F\x64\x4D\x9D\x3B\x2E\x6D\x0A\xDB\x3E\x56\xF2\x17";
        let mut s = 1u32;
        let want: Vec<u8> = (0..400).map(|_| { s = s.wrapping_mul(1103515245).wrapping_add(12345) & 0x7FFF_FFFF; let v = (s >> 16) as u8; (v & (v >> 3) & 15) + 97 }).collect();
        let mut o = vec![];
        assert!(inflate(z, 400, &mut o) && o == want);
        for n in 0..z.len() - 1 { assert!(!inflate(&z[..n], 400, &mut vec![])); }
        for i in 0..z.len() { let mut b = z.to_vec(); b[i] ^= 0x55; inflate(&b, 400, &mut vec![]); } // lixo não trava
    }
    #[test]
    fn gzip_com_nome() {
        let mut g = vec![0x1F, 0x8B, 8, 8, 0, 0, 0, 0, 0, 3, b'a', 0];
        g.extend([1, 3, 0, 0xFC, 0xFF, 7, 8, 9]);
        g.extend([0; 8]);
        assert_eq!(gunzip(&g).unwrap(), [7, 8, 9]);
        for n in 0..18 { assert!(gunzip(&g[..n]).is_none()); }
        g[3] = 4; // campo extra que passa do fim
        (g[10], g[11]) = (0xFF, 0xFF);
        assert!(gunzip(&g).is_none());
    }
}
