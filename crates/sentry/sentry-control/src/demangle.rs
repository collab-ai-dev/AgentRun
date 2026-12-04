//! Rust symbol names, demangled: the legacy mangling (`_ZN...E`, its hash element dropped) and
//! the v0 mangling (`_R...`: paths, impls, closures and shims, generic arguments, types,
//! constants and back references). A suffix after `.` (`.llvm.123`, `.cold`) is dropped. A
//! name that is neither, or does not parse, answers `None`.

/// Bytes of output at most: a back reference can repeat a long path.
const MAX_OUTPUT: usize = 4096;
/// Nesting at most.
const MAX_DEPTH: u32 = 128;
/// Parsing steps at most.
const MAX_STEPS: u32 = 100_000;

/// The demangled name of `raw`, or `None`.
pub fn demangle(raw: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(raw).ok()?;
    for prefix in ["_ZN", "__ZN", "ZN"] {
        if let Some(inner) = text.strip_prefix(prefix) {
            return legacy(inner);
        }
    }
    // A v0 name holds no `.` or `$`: what follows one is a suffix.
    let text = text.split(['.', '$']).next().unwrap_or(text);
    for prefix in ["_R", "__R", "R"] {
        if let Some(inner) = text.strip_prefix(prefix) {
            return v0(inner);
        }
    }
    None
}

/// The demangled name of `raw`, or `raw` itself.
pub fn display(raw: &[u8]) -> String {
    demangle(raw).unwrap_or_else(|| String::from_utf8_lossy(raw).into_owned())
}

fn legacy(inner: &str) -> Option<String> {
    let mut rest = inner.as_bytes();
    let mut elements = Vec::new();
    loop {
        match rest.first()? {
            b'E' => {
                rest = &rest[1..];
                break;
            }
            b'0'..=b'9' => {
                let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
                let len: usize = std::str::from_utf8(&rest[..digits]).ok()?.parse().ok()?;
                let body = rest.get(digits..digits.checked_add(len)?)?;
                elements.push(std::str::from_utf8(body).ok()?);
                rest = &rest[digits + len..];
            }
            _ => return None,
        }
    }
    // A suffix after the name starts with `.`.
    if !(rest.is_empty() || rest.first() == Some(&b'.')) || elements.is_empty() {
        return None;
    }
    if let Some(last) = elements.last()
        && elements.len() > 1
        && last.len() == 17
        && last.starts_with('h')
        && last[1..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        elements.pop();
    }
    let mut out = String::new();
    for (i, e) in elements.iter().enumerate() {
        if i > 0 {
            out.push_str("::");
        }
        legacy_element(e, &mut out)?;
    }
    Some(out)
}

fn legacy_element(element: &str, out: &mut String) -> Option<()> {
    let mut rest = if element.starts_with("_$") {
        &element[1..]
    } else {
        element
    };
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix("..") {
            out.push_str("::");
            rest = r;
        } else if let Some(r) = rest.strip_prefix('$') {
            let (escape, after) = r.split_once('$')?;
            let c = match escape {
                "SP" => '@',
                "BP" => '*',
                "RF" => '&',
                "LT" => '<',
                "GT" => '>',
                "LP" => '(',
                "RP" => ')',
                "C" => ',',
                _ => {
                    let code = escape.strip_prefix('u')?;
                    char::from_u32(u32::from_str_radix(code, 16).ok()?)?
                }
            };
            out.push(c);
            rest = after;
        } else {
            let n = rest.find(['$', '.']).unwrap_or(rest.len()).max(1);
            out.push_str(&rest[..n]);
            rest = &rest[n..];
        }
    }
    Some(())
}

fn v0(inner: &str) -> Option<String> {
    let sym = inner.as_bytes();
    if sym.first()?.is_ascii_digit() {
        // An encoding version: only 0 is known.
        return None;
    }
    let mut p = V0 {
        sym,
        pos: 0,
        out: String::new(),
        skip: 0,
        depth: 0,
        steps: 0,
        bound: 0,
    };
    p.path(true)?;
    if p.pos < sym.len() {
        // The instantiating crate.
        p.skip += 1;
        p.path(false)?;
        p.skip -= 1;
    }
    (p.pos == sym.len()).then_some(p.out)
}

struct V0<'s> {
    sym: &'s [u8],
    pos: usize,
    out: String,
    /// Printing is off while above 0 (an impl's own path).
    skip: u32,
    depth: u32,
    steps: u32,
    /// Lifetimes bound by the binders around the current point.
    bound: u64,
}

impl V0<'_> {
    fn print(&mut self, s: &str) -> Option<()> {
        if self.skip == 0 {
            self.out.push_str(s);
            if self.out.len() > MAX_OUTPUT {
                return None;
            }
        }
        Some(())
    }

    fn peek(&self) -> Option<u8> {
        self.sym.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn eat(&mut self, b: u8) -> bool {
        let hit = self.peek() == Some(b);
        if hit {
            self.pos += 1;
        }
        hit
    }

    fn enter(&mut self) -> Option<()> {
        self.depth += 1;
        self.steps += 1;
        (self.depth <= MAX_DEPTH && self.steps <= MAX_STEPS).then_some(())
    }

    fn base62(&mut self) -> Option<u64> {
        if self.eat(b'_') {
            return Some(0);
        }
        let mut x = 0u64;
        loop {
            let c = self.next()?;
            let d = match c {
                b'0'..=b'9' => c - b'0',
                b'a'..=b'z' => 10 + c - b'a',
                b'A'..=b'Z' => 36 + c - b'A',
                b'_' => return x.checked_add(1),
                _ => return None,
            };
            x = x.checked_mul(62)?.checked_add(u64::from(d))?;
        }
    }

    fn opt_base62(&mut self, tag: u8) -> Option<u64> {
        if self.eat(tag) {
            self.base62()?.checked_add(1)
        } else {
            Some(0)
        }
    }

    fn decimal(&mut self) -> Option<usize> {
        if self.eat(b'0') {
            return Some(0);
        }
        let start = self.pos;
        while self.peek().is_some_and(|b| b.is_ascii_digit()) {
            self.pos += 1;
        }
        let digits = std::str::from_utf8(&self.sym[start..self.pos]).ok()?;
        if digits.is_empty() {
            return None;
        }
        digits.parse().ok()
    }

    /// An identifier: its text, and whether it is Punycode.
    fn ident(&mut self) -> Option<(String, bool)> {
        let puny = self.eat(b'u');
        let len = self.decimal()?;
        self.eat(b'_');
        let end = self.pos.checked_add(len)?;
        let body = std::str::from_utf8(self.sym.get(self.pos..end)?).ok()?;
        self.pos = end;
        Some((body.to_owned(), puny))
    }

    fn print_ident(&mut self, name: &str, puny: bool) -> Option<()> {
        if puny {
            self.print("punycode{")?;
            self.print(name)?;
            self.print("}")
        } else {
            self.print(name)
        }
    }

    fn backref<F>(&mut self, f: F) -> Option<()>
    where
        F: FnOnce(&mut Self) -> Option<()>,
    {
        let start = self.pos - 1;
        let to = usize::try_from(self.base62()?).ok()?;
        if to >= start {
            return None;
        }
        let back = std::mem::replace(&mut self.pos, to);
        let r = f(self);
        self.pos = back;
        r
    }

    fn path(&mut self, in_value: bool) -> Option<()> {
        self.enter()?;
        let tag = self.next()?;
        match tag {
            b'C' => {
                self.opt_base62(b's')?;
                let (name, puny) = self.ident()?;
                self.print_ident(&name, puny)?;
            }
            b'N' => {
                let ns = self.next()?;
                if !ns.is_ascii_alphabetic() {
                    return None;
                }
                self.path(in_value)?;
                let dis = self.opt_base62(b's')?;
                let (name, puny) = self.ident()?;
                if ns.is_ascii_uppercase() {
                    self.print("::{")?;
                    match ns {
                        b'C' => self.print("closure")?,
                        b'S' => self.print("shim")?,
                        _ => self.print(&char::from(ns).to_string())?,
                    }
                    if !name.is_empty() {
                        self.print(":")?;
                        self.print_ident(&name, puny)?;
                    }
                    self.print(&format!("#{dis}}}"))?;
                } else if !name.is_empty() {
                    self.print("::")?;
                    self.print_ident(&name, puny)?;
                }
            }
            b'M' | b'X' | b'Y' => {
                if tag != b'Y' {
                    self.opt_base62(b's')?;
                    self.skip += 1;
                    let r = self.path(false);
                    self.skip -= 1;
                    r?;
                }
                self.print("<")?;
                self.ty()?;
                if tag != b'M' {
                    self.print(" as ")?;
                    self.path(false)?;
                }
                self.print(">")?;
            }
            b'I' => {
                self.path(in_value)?;
                if in_value {
                    self.print("::")?;
                }
                self.print("<")?;
                let mut i = 0;
                while !self.eat(b'E') {
                    if i > 0 {
                        self.print(", ")?;
                    }
                    self.generic_arg()?;
                    i += 1;
                }
                self.print(">")?;
            }
            b'B' => self.backref(|p| p.path(in_value))?,
            _ => return None,
        }
        self.depth -= 1;
        Some(())
    }

    fn generic_arg(&mut self) -> Option<()> {
        if self.eat(b'L') {
            let lt = self.base62()?;
            self.lifetime(lt)
        } else if self.eat(b'K') {
            self.constant()
        } else {
            self.ty()
        }
    }

    fn lifetime(&mut self, lt: u64) -> Option<()> {
        if lt == 0 {
            return self.print("'_");
        }
        let depth = self.bound.checked_sub(lt)?;
        if depth < 26 {
            let c = char::from(b'a' + u8::try_from(depth).ok()?);
            self.print(&format!("'{c}"))
        } else {
            self.print(&format!("'_{depth}"))
        }
    }

    fn binder<F>(&mut self, f: F) -> Option<()>
    where
        F: FnOnce(&mut Self) -> Option<()>,
    {
        let count = self.opt_base62(b'G')?;
        if count > 0 {
            self.print("for<")?;
            for i in 0..count {
                if i > 0 {
                    self.print(", ")?;
                }
                self.bound += 1;
                self.lifetime(1)?;
            }
            self.print("> ")?;
        }
        let r = f(self);
        self.bound -= count;
        r
    }

    fn ty(&mut self) -> Option<()> {
        self.enter()?;
        let tag = self.next()?;
        if let Some(name) = basic(tag) {
            self.print(name)?;
            self.depth -= 1;
            return Some(());
        }
        match tag {
            b'R' | b'Q' => {
                self.print("&")?;
                if self.eat(b'L') {
                    let lt = self.base62()?;
                    if lt != 0 {
                        self.lifetime(lt)?;
                        self.print(" ")?;
                    }
                }
                if tag == b'Q' {
                    self.print("mut ")?;
                }
                self.ty()?;
            }
            b'P' | b'O' => {
                self.print(if tag == b'P' { "*const " } else { "*mut " })?;
                self.ty()?;
            }
            b'A' | b'S' => {
                self.print("[")?;
                self.ty()?;
                if tag == b'A' {
                    self.print("; ")?;
                    self.constant()?;
                }
                self.print("]")?;
            }
            b'T' => {
                self.print("(")?;
                let mut i = 0;
                while !self.eat(b'E') {
                    if i > 0 {
                        self.print(", ")?;
                    }
                    self.ty()?;
                    i += 1;
                }
                if i == 1 {
                    self.print(",")?;
                }
                self.print(")")?;
            }
            b'F' => self.binder(|p| p.fn_sig())?,
            b'D' => {
                self.binder(|p| {
                    p.print("dyn ")?;
                    let mut i = 0;
                    while !p.eat(b'E') {
                        if i > 0 {
                            p.print(" + ")?;
                        }
                        p.dyn_trait()?;
                        i += 1;
                    }
                    Some(())
                })?;
                if !self.eat(b'L') {
                    return None;
                }
                let lt = self.base62()?;
                if lt != 0 {
                    self.print(" + ")?;
                    self.lifetime(lt)?;
                }
            }
            b'B' => self.backref(|p| p.ty())?,
            _ => {
                self.pos -= 1;
                self.path(false)?;
            }
        }
        self.depth -= 1;
        Some(())
    }

    fn fn_sig(&mut self) -> Option<()> {
        if self.eat(b'U') {
            self.print("unsafe ")?;
        }
        if self.eat(b'K') {
            let abi = if self.eat(b'C') {
                "C".to_owned()
            } else {
                self.ident()?.0.replace('_', "-")
            };
            self.print(&format!("extern \"{abi}\" "))?;
        }
        self.print("fn(")?;
        let mut i = 0;
        while !self.eat(b'E') {
            if i > 0 {
                self.print(", ")?;
            }
            self.ty()?;
            i += 1;
        }
        self.print(")")?;
        if !self.eat(b'u') {
            self.print(" -> ")?;
            self.ty()?;
        }
        Some(())
    }

    fn dyn_trait(&mut self) -> Option<()> {
        let mut open = false;
        if self.eat(b'I') {
            self.path(false)?;
            self.print("<")?;
            let mut i = 0;
            while !self.eat(b'E') {
                if i > 0 {
                    self.print(", ")?;
                }
                self.generic_arg()?;
                i += 1;
            }
            open = true;
        } else {
            self.path(false)?;
        }
        while self.eat(b'p') {
            self.print(if open { ", " } else { "<" })?;
            open = true;
            let (name, puny) = self.ident()?;
            self.print_ident(&name, puny)?;
            self.print(" = ")?;
            self.ty()?;
        }
        if open {
            self.print(">")?;
        }
        Some(())
    }

    fn constant(&mut self) -> Option<()> {
        self.enter()?;
        if self.eat(b'B') {
            self.backref(|p| p.constant())?;
        } else if self.eat(b'p') {
            self.print("_")?;
        } else {
            let tag = self.next()?;
            match tag {
                b'h' | b't' | b'm' | b'y' | b'o' | b'j' => {
                    let v = self.const_data()?;
                    self.print(&v.to_string())?;
                }
                b'a' | b's' | b'l' | b'x' | b'n' | b'i' => {
                    let negative = self.eat(b'n');
                    let v = self.const_data()?;
                    self.print(&if negative {
                        format!("-{v}")
                    } else {
                        v.to_string()
                    })?;
                }
                b'b' => match self.const_data()? {
                    0 => self.print("false")?,
                    1 => self.print("true")?,
                    _ => return None,
                },
                b'c' => {
                    let c = char::from_u32(u32::try_from(self.const_data()?).ok()?)?;
                    self.print(&format!("{c:?}"))?;
                }
                _ => return None,
            }
        }
        self.depth -= 1;
        Some(())
    }

    fn const_data(&mut self) -> Option<u128> {
        let mut v = 0u128;
        loop {
            let c = self.next()?;
            if c == b'_' {
                return Some(v);
            }
            let d = char::from(c).to_digit(16)?;
            if c.is_ascii_uppercase() {
                return None;
            }
            v = v.checked_mul(16)?.checked_add(u128::from(d))?;
        }
    }
}

fn basic(tag: u8) -> Option<&'static str> {
    Some(match tag {
        b'a' => "i8",
        b'b' => "bool",
        b'c' => "char",
        b'd' => "f64",
        b'e' => "str",
        b'f' => "f32",
        b'h' => "u8",
        b'i' => "isize",
        b'j' => "usize",
        b'l' => "i32",
        b'm' => "u32",
        b'n' => "i128",
        b'o' => "u128",
        b's' => "i16",
        b't' => "u16",
        b'u' => "()",
        b'v' => "...",
        b'x' => "i64",
        b'y' => "u64",
        b'z' => "!",
        b'p' => "_",
        _ => return None,
    })
}

#[cfg(test)]
#[path = "demangle.test.rs"]
mod tests;
