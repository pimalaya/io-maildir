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
pub fn parse_dovecot_keywords(text: &str) -> BTreeMap<char, String> {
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
pub fn serialize_dovecot_keywords(table: &BTreeMap<char, String>) -> String {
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
pub fn rewrite_dovecot_keywords(text: &str, table: &BTreeMap<char, String>) -> Option<String> {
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
