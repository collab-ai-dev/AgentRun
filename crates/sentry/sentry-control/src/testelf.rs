//! Tests only: a small ELF64 x86_64 file with code, `.eh_frame_hdr` and `.eh_frame`, a build-ID
//! note and a symbol table, laid out at file offset = address from 0.

/// Where `.eh_frame_hdr` starts; `.eh_frame` follows it.
pub const EH_AT: usize = 0x2000;
/// Where the note starts.
pub const NOTE_AT: usize = 0x3000;
/// The end of the one loaded segment.
pub const LOAD_END: usize = 0x4000;

/// One function: its symbol, its range and its FDE program.
pub struct Func {
    pub name: &'static str,
    pub start: u64,
    pub len: u64,
    pub program: Vec<u8>,
}

/// What the file holds.
#[derive(Default)]
pub struct Spec {
    /// Code bytes at their addresses (below `EH_AT`).
    pub code: Vec<(u64, Vec<u8>)>,
    pub funcs: Vec<Func>,
    /// Statics: name, address, size.
    pub objects: Vec<(&'static str, u64, u64)>,
    pub build_id: Option<Vec<u8>>,
    pub symtab: bool,
    /// The CIE's augmentation is `zPLR` (with a personality) rather than `zR`.
    pub personality: bool,
}

fn put(buf: &mut Vec<u8>, at: usize, bytes: &[u8]) {
    if buf.len() < at + bytes.len() {
        buf.resize(at + bytes.len(), 0);
    }
    buf[at..at + bytes.len()].copy_from_slice(bytes);
}

fn u16le(v: u16) -> [u8; 2] {
    v.to_le_bytes()
}
fn u32le(v: u32) -> [u8; 4] {
    v.to_le_bytes()
}
fn u64le(v: u64) -> [u8; 8] {
    v.to_le_bytes()
}

fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}

/// The CIE and FDEs at `at`; answers the bytes and each FDE's address.
fn eh_frame(spec: &Spec, at: u64) -> (Vec<u8>, Vec<u64>) {
    let mut out = Vec::new();
    // The CIE.
    let mut cie = vec![0, 0, 0, 0, 1];
    if spec.personality {
        cie.extend_from_slice(b"zPLR\0");
    } else {
        cie.extend_from_slice(b"zR\0");
    }
    cie.extend_from_slice(&[1, 0x78, 16]);
    if spec.personality {
        // P: an indirect pc-relative sdata4 pointer, then L and R.
        cie.extend_from_slice(&[7, 0x9b, 0, 0, 0, 0, 0x1b, 0x1b]);
    } else {
        cie.extend_from_slice(&[1, 0x1b]);
    }
    // def_cfa rsp+8; the return address at cfa-8.
    cie.extend_from_slice(&[0x0c, 7, 8, 0x90, 1]);
    while !(cie.len() + 4).is_multiple_of(8) {
        cie.push(0);
    }
    out.extend_from_slice(&u32le(cie.len() as u32));
    out.extend_from_slice(&cie);
    let mut fdes = Vec::new();
    for f in &spec.funcs {
        let fde_at = at + out.len() as u64;
        fdes.push(fde_at);
        let mut body = Vec::new();
        // The CIE pointer: back from this field to the CIE.
        body.extend_from_slice(&u32le((fde_at + 4 - at) as u32));
        let field = fde_at + 8;
        body.extend_from_slice(&u32le(f.start.wrapping_sub(field) as u32));
        body.extend_from_slice(&u32le(f.len as u32));
        if spec.personality {
            body.extend_from_slice(&[4, 0, 0, 0, 0]);
        } else {
            body.push(0);
        }
        body.extend_from_slice(&f.program);
        while !(body.len() + 4).is_multiple_of(8) {
            body.push(0);
        }
        out.extend_from_slice(&u32le(body.len() as u32));
        out.extend_from_slice(&body);
    }
    out.extend_from_slice(&[0, 0, 0, 0]);
    (out, fdes)
}

/// The file.
pub fn build(spec: &Spec) -> Vec<u8> {
    let mut f = Vec::new();
    put(&mut f, 0, &[0; LOAD_END]);
    for (at, bytes) in &spec.code {
        put(&mut f, *at as usize, bytes);
    }
    // `.eh_frame_hdr`: 12 bytes of header, 8 a function; `.eh_frame` after it.
    let hdr = EH_AT as u64;
    let frame_at = hdr + 12 + 8 * spec.funcs.len() as u64;
    let (frame, fdes) = eh_frame(spec, frame_at);
    let mut h = vec![1, 0x1b, 0x03, 0x3b];
    h.extend_from_slice(&u32le(frame_at.wrapping_sub(hdr + 4) as u32));
    h.extend_from_slice(&u32le(spec.funcs.len() as u32));
    let mut table: Vec<(u64, u64)> = spec.funcs.iter().map(|x| x.start).zip(fdes).collect();
    table.sort_unstable();
    for (start, fde) in table {
        h.extend_from_slice(&u32le(start.wrapping_sub(hdr) as u32));
        h.extend_from_slice(&u32le(fde.wrapping_sub(hdr) as u32));
    }
    put(&mut f, EH_AT, &h);
    put(&mut f, frame_at as usize, &frame);
    let eh_len = (frame_at - hdr) as usize + frame.len();
    // The note.
    let mut note = Vec::new();
    if let Some(id) = &spec.build_id {
        // Another note first.
        note.extend_from_slice(&u32le(4));
        note.extend_from_slice(&u32le(4));
        note.extend_from_slice(&u32le(1));
        note.extend_from_slice(b"GNU\0abcd");
        note.extend_from_slice(&u32le(4));
        note.extend_from_slice(&u32le(id.len() as u32));
        note.extend_from_slice(&u32le(3));
        note.extend_from_slice(b"GNU\0");
        note.extend_from_slice(id);
        pad4(&mut note);
    }
    put(&mut f, NOTE_AT, &note);

    // The symbol table and its strings past the loaded bytes, then the section headers.
    let mut shdrs: Vec<[u8; 64]> = vec![[0; 64]];
    if spec.symtab {
        let mut strtab = vec![0u8];
        let mut syms = vec![0u8; 24];
        let mut add = |name: &str, value: u64, size: u64, info: u8| {
            let off = strtab.len() as u32;
            strtab.extend_from_slice(name.as_bytes());
            strtab.push(0);
            let mut s = [0u8; 24];
            s[0..4].copy_from_slice(&u32le(off));
            s[4] = info;
            s[6..8].copy_from_slice(&u16le(1));
            s[8..16].copy_from_slice(&u64le(value));
            s[16..24].copy_from_slice(&u64le(size));
            syms.extend_from_slice(&s);
        };
        for x in &spec.funcs {
            add(x.name, x.start, x.len, 0x12);
        }
        for (name, at, size) in &spec.objects {
            add(name, *at, *size, 0x11);
        }
        // An undefined symbol and a section symbol are passed over.
        add("undefined", 0, 0, 0x12);
        let sym_at = f.len();
        f.extend_from_slice(&syms);
        let str_at = f.len();
        f.extend_from_slice(&strtab);
        let mut fix_undefined = syms.len() - 24 + 6;
        fix_undefined += sym_at;
        f[fix_undefined..fix_undefined + 2].copy_from_slice(&u16le(0));
        let section = |kind: u32, at: usize, len: usize, link: u32| {
            let mut s = [0u8; 64];
            s[4..8].copy_from_slice(&u32le(kind));
            s[24..32].copy_from_slice(&u64le(at as u64));
            s[32..40].copy_from_slice(&u64le(len as u64));
            s[40..44].copy_from_slice(&u32le(link));
            s
        };
        shdrs.push(section(2, sym_at, syms.len(), 2));
        shdrs.push(section(3, str_at, strtab.len(), 0));
    }
    while !f.len().is_multiple_of(8) {
        f.push(0);
    }
    let shoff = f.len();
    for s in &shdrs {
        f.extend_from_slice(s);
    }

    // The header and the program headers.
    let mut e = [0u8; 64];
    e[0..4].copy_from_slice(b"\x7fELF");
    e[4] = 2;
    e[5] = 1;
    e[6] = 1;
    e[16..18].copy_from_slice(&u16le(3));
    e[18..20].copy_from_slice(&u16le(62));
    e[32..40].copy_from_slice(&u64le(64));
    e[40..48].copy_from_slice(&u64le(shoff as u64));
    e[54..56].copy_from_slice(&u16le(56));
    e[56..58].copy_from_slice(&u16le(3));
    e[58..60].copy_from_slice(&u16le(64));
    e[60..62].copy_from_slice(&u16le(shdrs.len() as u16));
    put(&mut f, 0, &e);
    let phdr = |kind: u32, flags: u32, at: usize, len: usize| {
        let mut p = [0u8; 56];
        p[0..4].copy_from_slice(&u32le(kind));
        p[4..8].copy_from_slice(&u32le(flags));
        p[8..16].copy_from_slice(&u64le(at as u64));
        p[16..24].copy_from_slice(&u64le(at as u64));
        p[32..40].copy_from_slice(&u64le(len as u64));
        p[40..48].copy_from_slice(&u64le(len as u64));
        p
    };
    put(&mut f, 64, &phdr(1, 5, 0, LOAD_END));
    put(&mut f, 120, &phdr(4, 4, NOTE_AT, note.len()));
    put(&mut f, 176, &phdr(0x6474_e550, 4, EH_AT, eh_len));
    f
}
