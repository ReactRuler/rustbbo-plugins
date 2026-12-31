//! Goes through a JSON without building it. The pages of Immutable are long and only four words of them matter: reading all of it took so
//! much work that the client could pause the plugin.

fn past_spaces(text: &[u8], at: usize) -> usize {
    at + text.get(at..).unwrap_or_default().iter().take_while(|letter| letter.is_ascii_whitespace()).count()
}

/// Where a string that begins at this quote ends, after its last quote.
fn end_of_string(text: &[u8], start: usize) -> Option<usize> {
    let mut at = start + 1;
    loop {
        match text.get(at)? {
            b'"' => return Some(at + 1),
            b'\\' => at += 2,
            _ => at += 1,
        }
    }
}

/// Where the value that begins here ends.
fn end_of(text: &[u8], start: usize) -> Option<usize> {
    let mut depth = 0_usize;
    let mut at = start;
    loop {
        match text.get(at)? {
            b'"' => {
                at = end_of_string(text, at)?;
                if depth == 0 {
                    return Some(at);
                }
                continue;
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' if depth == 0 => return Some(at),
            b'}' | b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at + 1);
                }
            }
            b',' if depth == 0 => return Some(at),
            _ => {}
        }
        at += 1;
    }
}

/// The value of a key of this object, and all that is written after it: where it ends is not looked for.
pub fn value<'a>(object: &'a [u8], key: &str) -> Option<&'a [u8]> {
    let mut at = past_spaces(object, 0);
    if object.get(at) != Some(&b'{') {
        return None;
    }
    loop {
        at = past_spaces(object, at + 1);
        if object.get(at) != Some(&b'"') {
            return None;
        }
        let end = end_of_string(object, at)?;
        let name = object.get(at + 1..end - 1)?;
        let colon = past_spaces(object, end);
        if object.get(colon) != Some(&b':') {
            return None;
        }
        let start = past_spaces(object, colon + 1);
        if name == key.as_bytes() {
            return object.get(start..);
        }
        at = past_spaces(object, end_of(object, start)?);
        if object.get(at) != Some(&b',') {
            return None;
        }
    }
}

/// The values of this list, or nothing when it is not one.
pub fn items(list: &[u8]) -> Option<Vec<&[u8]>> {
    let mut found = Vec::new();
    let mut at = past_spaces(list, 0);
    if list.get(at) != Some(&b'[') {
        return None;
    }
    at = past_spaces(list, at + 1);
    while list.get(at) != Some(&b']') {
        let end = end_of(list, at)?;
        found.push(list.get(at..end).filter(|item| !item.is_empty())?);
        at = past_spaces(list, end);
        match list.get(at)? {
            b',' => at = past_spaces(list, at + 1),
            b']' => {}
            _ => return None,
        }
    }
    Some(found)
}

/// The string that begins here. The ones that are read have nothing written in another way.
pub fn text(value: &[u8]) -> Option<&str> {
    let end = end_of_string(value, value.first().filter(|first| **first == b'"').map(|_| 0)?)?;
    std::str::from_utf8(value.get(1..end - 1)?).ok()
}
