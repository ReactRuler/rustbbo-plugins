//! Other tools for presets save the letters with accents as two or more wrong ones. Here they get them back.

const LONGEST: usize = 4;

fn letter(garbled: &[char]) -> Option<(char, usize)> {
    let mut bytes = [0; LONGEST];
    (2..=LONGEST.min(garbled.len())).find_map(|length| {
        for (byte, letter) in bytes.iter_mut().zip(&garbled[..length]) {
            *byte = u8::try_from(*letter).ok()?;
        }
        let mut letters = str::from_utf8(&bytes[..length]).ok()?.chars();
        letters.next().filter(|letter| !letter.is_ascii() && letters.next().is_none()).map(|letter| (letter, length))
    })
}

pub fn repaired(text: &str) -> String {
    let letters: Vec<char> = text.chars().collect();
    let mut repaired = String::with_capacity(text.len());
    let mut rest = letters.as_slice();
    while let Some(&first) = rest.first() {
        let (letter, length) = letter(rest).unwrap_or((first, 1));
        repaired.push(letter);
        rest = &rest[length..];
    }
    repaired
}

pub fn repair(text: &mut String) {
    if !text.is_ascii() {
        *text = repaired(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn garbled(text: &str) -> String {
        text.bytes().map(char::from).collect()
    }

    #[test]
    fn texts_garbled_by_other_tools_get_their_letters_back() {
        for text in ["¡Sube!", "la posición está añadida", "ÁÉÍÓÚÑÜ àèìòù çãõ äöß ğış", "† ‡ – — ═ »", "plain", ""]
        {
            assert_eq!(repaired(&garbled(text)), text);
        }
    }

    #[test]
    fn good_texts_stay_and_only_the_garbled_part_changes() {
        for text in ["¡Sube!", "la posición", "Ã", "Â", "ÑÑ ÓÓ", "1 → 2", "🙂 é"] {
            assert_eq!(repaired(text), text);
        }
        assert_eq!(repaired(&format!("posición → {}", garbled("lámpara"))), "posición → lámpara");
    }
}
