//! Translate the Android keyboard's text snapshots without splitting Unicode characters.

pub(crate) fn byte_offset(text: &str, utf16: i32) -> Option<usize> {
    let offset = usize::try_from(utf16).ok()?;
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units == offset {
            return Some(byte);
        }
        units += ch.len_utf16();
    }
    (units == offset).then_some(text.len())
}

pub(crate) fn suffix_edit<'a>(previous: &str, current: &'a str) -> (usize, &'a str) {
    let shared: usize = previous.chars().zip(current.chars()).take_while(|(a, b)| a == b).map(|(c, _)| c.len_utf8()).sum();
    (previous.len() - shared, &current[shared..])
}

#[cfg(test)]
mod tests {
    use super::{byte_offset, suffix_edit};

    #[test]
    fn composing_span_after_an_emoji_uses_utf16_offsets() {
        let text = "a📄日本";
        let start = byte_offset(text, 3).unwrap();
        let end = byte_offset(text, 5).unwrap();
        assert_eq!(&text[start..end], "日本");
        assert!(byte_offset(text, 2).is_none());
    }

    #[test]
    fn autocorrection_replaces_only_the_changed_suffix() {
        let previous = "📄 latihan teh";
        let (deleted, inserted) = suffix_edit(previous, "📄 latihan the ");
        assert_eq!(&previous[previous.len() - deleted..], "eh");
        assert_eq!(inserted, "he ");
    }
}
