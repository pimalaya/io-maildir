//! # Dovecot keywords format
//!
//! Pure parsers and serialisers for the `dovecot-keywords` sidecar
//! file dropped at the root of a Maildir by Dovecot / mbsync, mapping
//! single lowercase letters `a..z` to keyword names.

use core::fmt::Write as _;

use alloc::{
    collections::{BTreeMap, btree_map::Entry},
    string::{String, ToString},
};

use crate::flag::is_valid_keyword;

const SLOT_MIN: u8 = b'a';
const SLOT_COUNT: u8 = 26;

/// Parses a `dovecot-keywords` file content into a slot table.
///
/// Each non-empty line is expected to start with a slot number (decimal
/// integer, 0-based) followed by whitespace and the keyword name. Slot
/// `N` maps to letter `'a' + N` while `N < 26`. Gaps and trailing
/// whitespace are tolerated; malformed lines are skipped.
pub(crate) fn parse_dovecot_keywords(text: &str) -> BTreeMap<char, String> {
    let mut table = BTreeMap::new();

    for line in text.lines() {
        let line = line.trim();

        if line.is_empty() {
            continue;
        }

        let Some((idx, name)) = line.split_once(char::is_whitespace) else {
            continue;
        };

        let Ok(n) = idx.trim().parse::<u8>() else {
            continue;
        };

        if n >= SLOT_COUNT {
            continue;
        }

        let letter = (SLOT_MIN + n) as char;
        table.insert(letter, name.trim().to_string());
    }

    table
}

/// Serialises a slot table back into the `dovecot-keywords` line
/// format. Slot indices are written in ascending order regardless of
/// the input ordering, so the output is deterministic. A name holding
/// a line feed is skipped: it would read back as several slots.
pub(crate) fn serialize_dovecot_keywords(table: &BTreeMap<char, String>) -> String {
    let mut out = String::new();

    for (letter, name) in table {
        let Some(n) = letter_to_slot(*letter) else {
            continue;
        };

        if name.contains('\n') {
            continue;
        }

        let _ = writeln!(out, "{n} {name}");
    }

    out
}

/// Rewrites a `dovecot-keywords` file content so its slots `a..z` are
/// those of `table`, the lines of any other slot kept as they are.
///
/// Returns `None` when a line is no `<index> <name>` one: the slot it
/// stands for is unknown, so the file is not safe to rewrite.
pub(crate) fn rewrite_dovecot_keywords(
    text: &str,
    table: &BTreeMap<char, String>,
) -> Option<String> {
    let mut out = String::new();
    let mut rest = table.clone();

    for line in text.lines() {
        let trimmed = line.trim();

        if trimmed.is_empty() {
            continue;
        }

        let (idx, _) = trimmed.split_once(char::is_whitespace)?;
        let n = idx.parse::<u32>().ok()?;

        if n >= SLOT_COUNT as u32 {
            out.push_str(line);
            out.push('\n');
            continue;
        }

        let letter = (SLOT_MIN + n as u8) as char;
        if let Some(name) = rest.remove(&letter) {
            let slot = BTreeMap::from([(letter, name)]);
            out.push_str(&serialize_dovecot_keywords(&slot));
        }
    }

    out.push_str(&serialize_dovecot_keywords(&rest));

    Some(out)
}

/// Returns the slot letter `table` already names `keyword` by, if any,
/// names compared without case.
///
/// The read counterpart of [`allocate_keyword_slot`], for callers with
/// nothing to write: a keyword the table does not name is on no message
/// of that Maildir either.
pub fn keyword_slot(table: &BTreeMap<char, String>, keyword: &str) -> Option<char> {
    table
        .iter()
        .find(|(_, name)| name.eq_ignore_ascii_case(keyword))
        .map(|(letter, _)| *letter)
}

/// Returns the lowest free slot if `keyword` is not yet known, or the
/// existing letter if it is. Returns `None` when every slot is taken,
/// or when a new `keyword` would not read back as written: empty,
/// padded with whitespace or holding a control character.
pub fn allocate_keyword_slot(table: &mut BTreeMap<char, String>, keyword: &str) -> Option<char> {
    if let Some(letter) = keyword_slot(table, keyword) {
        return Some(letter);
    }

    if !is_valid_keyword(keyword) {
        return None;
    }

    for n in 0..SLOT_COUNT {
        let letter = (SLOT_MIN + n) as char;
        if let Entry::Vacant(slot) = table.entry(letter) {
            slot.insert(keyword.to_string());
            return Some(letter);
        }
    }

    None
}

fn letter_to_slot(c: char) -> Option<u8> {
    let b = c as u32;
    if b >= SLOT_MIN as u32 && b < (SLOT_MIN + SLOT_COUNT) as u32 {
        Some((b as u8) - SLOT_MIN)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use alloc::{collections::BTreeMap, string::ToString};

    use crate::dovecot::utils::{
        allocate_keyword_slot, keyword_slot, parse_dovecot_keywords, serialize_dovecot_keywords,
    };

    #[test]
    fn parse_dovecot_table_basic() {
        let text = "0 Important\n1 Work\n2 Personal\n";
        let table = parse_dovecot_keywords(text);
        assert_eq!(table.get(&'a'), Some(&"Important".to_string()));
        assert_eq!(table.get(&'b'), Some(&"Work".to_string()));
        assert_eq!(table.get(&'c'), Some(&"Personal".to_string()));
    }

    #[test]
    fn parse_dovecot_table_with_gaps() {
        let text = "0 Important\n\n3 Work\n";
        let table = parse_dovecot_keywords(text);
        assert_eq!(table.get(&'a'), Some(&"Important".to_string()));
        assert_eq!(table.get(&'d'), Some(&"Work".to_string()));
        assert!(!table.contains_key(&'b'));
    }

    #[test]
    fn parse_dovecot_table_drops_overflow() {
        let text = "26 ShouldBeIgnored\n0 Ok\n";
        let table = parse_dovecot_keywords(text);
        assert_eq!(table.get(&'a'), Some(&"Ok".to_string()));
        assert_eq!(table.len(), 1);
    }

    #[test]
    fn serialize_dovecot_table_deterministic() {
        let mut table = BTreeMap::new();
        table.insert('b', "Work".to_string());
        table.insert('a', "Important".to_string());
        assert_eq!(serialize_dovecot_keywords(&table), "0 Important\n1 Work\n");
    }

    #[test]
    fn allocate_returns_existing_slot() {
        let mut table = BTreeMap::new();
        table.insert('a', "Work".to_string());
        assert_eq!(allocate_keyword_slot(&mut table, "Work"), Some('a'));
        assert_eq!(table.len(), 1);
    }

    #[test]
    fn a_name_is_found_whatever_its_case() {
        let mut table = BTreeMap::new();
        table.insert('a', "$Forwarded".to_string());

        assert_eq!(keyword_slot(&table, "$forwarded"), Some('a'));
        assert_eq!(allocate_keyword_slot(&mut table, "$FORWARDED"), Some('a'));
        assert_eq!(table.len(), 1);
    }

    #[test]
    fn allocate_picks_lowest_free_slot() {
        let mut table = BTreeMap::new();
        table.insert('a', "Work".to_string());
        table.insert('c', "Personal".to_string());
        assert_eq!(allocate_keyword_slot(&mut table, "New"), Some('b'));
    }

    #[test]
    fn allocate_refuses_a_keyword_that_would_not_read_back() {
        let mut table = BTreeMap::new();
        table.insert('a', "Work".to_string());

        for keyword in [
            "", " ", " x", "x ", "x\n0 y", "x\r\ny", "x\ty", "x\0", "x\u{85}y",
        ] {
            assert_eq!(allocate_keyword_slot(&mut table, keyword), None);
        }

        assert_eq!(serialize_dovecot_keywords(&table), "0 Work\n");
        assert_eq!(allocate_keyword_slot(&mut table, "Project X"), Some('b'));
    }

    #[test]
    fn allocate_returns_the_slot_of_a_name_the_file_already_holds() {
        let mut table = parse_dovecot_keywords("0 odd\tname\n");
        assert_eq!(allocate_keyword_slot(&mut table, "odd\tname"), Some('a'));
    }

    #[test]
    fn serialize_skips_a_name_holding_a_line_break() {
        let mut table = BTreeMap::new();
        table.insert('a', "x\n0 y".to_string());
        table.insert('b', "Work".to_string());
        assert_eq!(serialize_dovecot_keywords(&table), "1 Work\n");
    }

    #[test]
    fn allocate_returns_none_when_full() {
        let mut table = BTreeMap::new();
        for n in 0..26 {
            table.insert((b'a' + n) as char, format!("k{n}"));
        }
        assert_eq!(allocate_keyword_slot(&mut table, "extra"), None);
    }

    #[test]
    fn a_file_holding_a_stray_line_still_names_its_keywords() {
        let table = parse_dovecot_keywords("0 $Junk\nnot a slot\n");
        assert_eq!(table.get(&'a'), Some(&"$Junk".to_string()));
        assert_eq!(table.len(), 1);
    }
}
