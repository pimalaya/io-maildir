//! # Maildir options
//!
//! What a caller sets once for every operation on its store: where custom
//! keywords are kept, and which headers a read strips.

use alloc::{string::String, vec::Vec};

use crate::flag::KeywordHeader;

/// How the coroutines keep custom keywords and read entries.
///
/// The default keeps no keyword and strips nothing: the keywords of a
/// flag set are dropped, and an entry reads with the letters of its name
/// alone.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MaildirOptions {
    /// Resolve and persist custom keywords through the `dovecot-keywords`
    /// file of each Maildir.
    pub dovecot_keywords: bool,
    /// Carry custom keywords in this header of the message itself.
    pub keywords_header: Option<KeywordHeader>,
    /// Header names stripped from the bytes of an entry read.
    pub strip_headers: Vec<String>,
}
