//! Names: snake case and the label name rule.

/// The snake case of a Rust identifier: `StatusClass` is `status_class`, `HTTPError` is
/// `http_error`, `Ring2Pool` is `ring2_pool`.
pub(crate) fn snake_case(ident: &str) -> String {
    let chars: Vec<char> = ident.trim_start_matches("r#").chars().collect();
    let mut out = String::with_capacity(chars.len() + 4);
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii_uppercase() {
            let prev = i.checked_sub(1).and_then(|p| chars.get(p)).copied();
            let next = chars.get(i + 1).copied();
            let after_lower = prev.is_some_and(|p| p.is_ascii_lowercase() || p.is_ascii_digit());
            let ends_acronym = prev.is_some_and(|p| p.is_ascii_uppercase())
                && next.is_some_and(|n| n.is_ascii_lowercase());
            if (after_lower || ends_acronym) && !out.ends_with('_') {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Checks a label name: `[a-z_][a-z0-9_]*`, not starting with `__`, which Prometheus reserves.
pub(crate) fn check_label_name(name: &str) -> Result<(), String> {
    let mut bytes = name.bytes();
    let Some(first) = bytes.next() else {
        return Err("a label name is not empty".to_owned());
    };
    if !(first.is_ascii_lowercase() || first == b'_') {
        return Err(format!(
            "the label name `{name}` starts with a lowercase letter or _"
        ));
    }
    if !bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
        return Err(format!("the label name `{name}` holds only a-z, 0-9 and _"));
    }
    if name.starts_with("__") {
        return Err(format!(
            "the label name `{name}` starts with __, which is reserved"
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "case.test.rs"]
mod tests;
