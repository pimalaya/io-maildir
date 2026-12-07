//! # Maildir store
//!
//! Layout-aware view of a Maildir tree.
//!
//! Wraps the filesystem root with the layout convention used to map a
//! logical [`MaildirPath`] to its on-disk [`MaildirFsPath`]. Plain Maildir is
//! the zero-subfolders degenerate case of fs.

use alloc::string::String;

use crate::{
    maildir::{CUR, NEW, SEPARATOR, TMP},
    path::{MaildirFsPath, MaildirPath},
};

/// Root folder holding one or more Maildirs, plus the layout used to
/// translate logical mailbox names to on-disk paths.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MaildirStore {
    /// Filesystem root that holds the tree.
    pub root: MaildirFsPath,
    /// Maildir++ rules: root is itself INBOX, subfolders are dot-prefixed flat
    /// siblings of cur/new/tmp at the root, no nesting. Default off: fs layout
    /// (recursive descent through real nested directories).
    pub maildirpp: bool,
    /// Character between the id of an entry and its `2,<flags>` info
    /// section. The colon by default; `;` or `!` in a store kept on a
    /// filesystem that reserves the colon.
    pub separator: char,
}

impl MaildirStore {
    /// Resolves a logical mailbox path to its on-disk fs path under
    /// this store's layout.
    ///
    /// In fs layout, `"Foo/Bar"` → `<root>/Foo/Bar`. In Maildir++ layout,
    /// `"Foo/Bar"` → `<root>/.Foo.Bar`. The empty path resolves to the store
    /// root itself.
    pub fn resolve(&self, path: &MaildirPath) -> MaildirFsPath {
        if path.is_empty() {
            return self.root.clone();
        }

        if self.maildirpp {
            let mut segment = String::with_capacity(path.as_str().len() + 1);
            segment.push('.');
            for (i, component) in path.components().enumerate() {
                if i > 0 {
                    segment.push('.');
                }
                segment.push_str(component);
            }
            self.root.join(&segment)
        } else {
            self.root.join(path.as_str())
        }
    }

    /// Returns `true` when `path` names a folder below the root of this
    /// store: one segment at least, none of them `.` or `..`, nor `cur`,
    /// `new` or `tmp` in the fs layout.
    ///
    /// The fs layout keeps a folder beside the three subdirectories of
    /// its parent, so such a name resolves onto the parent's messages.
    /// A store whose separator is not the colon sits on a filesystem
    /// where the backslash separates paths too, so it takes none.
    pub fn names_folder(&self, path: &MaildirPath) -> bool {
        let subdir = |name: &str| !self.maildirpp && matches!(name, CUR | NEW | TMP);
        let reserved = |name: &str| self.separator != SEPARATOR && name.contains('\\');
        let mut names = path.components();
        path.names_folder() && !names.any(|name| subdir(name) || reserved(name))
    }

    /// Returns `true` when `path` names the root of this store or a
    /// folder below it, see [`Self::names_folder`].
    pub fn names_maildir(&self, path: &MaildirPath) -> bool {
        path.components().next().is_none() || self.names_folder(path)
    }

    /// Reverse of [`Self::resolve`]: given an on-disk fs path inside
    /// this store, returns the logical mailbox name. Returns `None` if
    /// `fs` is outside the store root.
    pub fn relative(&self, fs: &MaildirFsPath) -> Option<MaildirPath> {
        let rel = fs.strip_prefix(&self.root)?;
        if rel.is_empty() {
            return Some(MaildirPath::default());
        }

        if self.maildirpp {
            let stripped = rel.strip_prefix('.').unwrap_or(rel);
            let mut out = String::with_capacity(stripped.len());
            for (i, segment) in stripped.split('.').enumerate() {
                if i > 0 {
                    out.push('/');
                }
                out.push_str(segment);
            }
            Some(MaildirPath::from(out))
        } else {
            Some(MaildirPath::from(rel))
        }
    }
}

impl Default for MaildirStore {
    fn default() -> Self {
        Self {
            root: MaildirFsPath::default(),
            maildirpp: false,
            separator: SEPARATOR,
        }
    }
}
