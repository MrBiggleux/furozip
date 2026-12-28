//! The archive as an arena of nodes, owned by Rust. The UI only ever sees one
//! folder at a time: a sorted, filtered list of ids ([`Tree::list`]) and the
//! rows for the slice it is displaying ([`Tree::rows`]).
//!
//! Nodes are created parent-first, so a node's id is always greater than its
//! parent's; that makes bottom-up passes a reverse scan.

use std::cmp::Ordering;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::listing::{EntryKind, Listing};
use crate::names;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS,
)]
#[ts(export)]
pub struct NodeId(pub u32);

impl NodeId {
    pub const ROOT: NodeId = NodeId(0);
}

#[derive(Debug)]
pub struct Node {
    pub parent: NodeId,
    /// Display name (legacy code pages decoded).
    pub name: Box<str>,
    /// Lowercase, diacritic-free form of `name`, for search and sorting.
    pub fold: Box<str>,
    /// This component exactly as 7zz listed it.
    pub raw: Box<[u8]>,
    /// The full listed path, kept only when it differs from the joined components
    /// (leading `/`, `./`, doubled slashes…).
    pub listed: Option<Box<[u8]>>,
    pub kind: EntryKind,
    /// For directories: total size of everything below.
    pub size: Option<u64>,
    pub packed: Option<u64>,
    pub modified: Option<i64>,
    pub encrypted: bool,
    /// A directory that only exists because entries live under it.
    pub implicit: bool,
    /// Name decoded from a legacy code page: renamed after extraction.
    pub legacy: bool,
    pub link: Option<Box<[u8]>>,
    pub hardlink: Option<Box<[u8]>>,
    /// Index into [`Tree::method`]'s table; 0 when not listed. A few distinct
    /// methods are shared by thousands of entries.
    pub method: u16,
    pub crc: Option<u32>,
    /// Unix permission bits.
    pub mode: Option<u16>,
    pub children: Vec<NodeId>,
}

pub struct Tree {
    nodes: Vec<Node>,
    /// Distinct `Method` values; index 0 is "none".
    methods: Vec<Box<str>>,
    /// Node of each listing entry, in archive order (`None` for skipped entries).
    entries: Vec<Option<NodeId>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum SortKey {
    Name,
    Size,
    Packed,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Sort {
    pub key: SortKey,
    pub descending: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Sort {
            key: SortKey::Name,
            descending: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum RowKind {
    File,
    Dir,
    Link,
}

/// One line of the file list, as sent to the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: NodeId,
    pub name: String,
    pub kind: RowKind,
    pub size: Option<u64>,
    pub packed: Option<u64>,
    pub modified: Option<i64>,
    pub encrypted: bool,
    /// For search results: the folder holding the entry, relative to the searched folder.
    pub location: Option<String>,
}

/// Whether the files only macOS uses ([`names::is_mac_extra`]) are shown.
/// Hidden by default: they are clutter, as they are in the Finder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MacFiles {
    Show,
    #[default]
    Hide,
}

/// A folder in the sidebar tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: NodeId,
    pub name: String,
    /// Shows a disclosure triangle.
    pub has_folders: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct Crumb {
    pub id: NodeId,
    pub name: String,
}

/// To compare paths: 7zz and macOS may store « é » composed or decomposed.
pub fn path_key(path: &[u8]) -> String {
    match std::str::from_utf8(path) {
        Ok(path) => path.nfc().collect(),
        // legacy bytes: one character each, so that none looks like another
        Err(_) => path.iter().map(|&b| char::from(b)).collect(),
    }
}

impl Tree {
    /// Builds the tree. `fallback_name` names entries that have no `Path`
    /// (bzip2 and xz streams).
    pub fn build(listing: &Listing, fallback_name: &str) -> Tree {
        let mut tree = Tree {
            nodes: Vec::with_capacity(listing.entries.len() + 1),
            methods: vec!["".into()],
            entries: Vec::new(),
        };
        let mut methods: HashMap<&str, u16> = HashMap::new();
        tree.nodes.push(Node {
            parent: NodeId::ROOT,
            name: "".into(),
            fold: "".into(),
            raw: Box::new([]),
            listed: None,
            kind: EntryKind::Dir,
            size: None,
            packed: None,
            modified: None,
            encrypted: false,
            implicit: true,
            legacy: false,
            link: None,
            hardlink: None,
            method: 0,
            crc: None,
            mode: None,
            children: Vec::new(),
        });
        // (parent, component) -> directory node; borrows names from the listing
        let mut dirs: HashMap<(NodeId, &[u8]), NodeId> =
            HashMap::with_capacity(listing.entries.len() / 4);

        for entry in &listing.entries {
            let path: &[u8] = entry.path.as_deref().unwrap_or(fallback_name.as_bytes());
            let parts: Vec<&[u8]> = path
                .split(|b| *b == b'/')
                .filter(|p| !p.is_empty() && *p != b".")
                .collect();
            let Some((last, ancestors)) = parts.split_last() else {
                tree.entries.push(None);
                continue;
            };
            let mut parent = NodeId::ROOT;
            for part in ancestors {
                parent = match dirs.get(&(parent, *part)) {
                    Some(id) => *id,
                    None => {
                        let id = tree.push(parent, part, EntryKind::Dir, true);
                        dirs.insert((parent, *part), id);
                        id
                    }
                };
            }
            let id = match (entry.kind, dirs.get(&(parent, *last))) {
                (EntryKind::Dir, Some(existing)) => *existing,
                (EntryKind::Dir, None) => {
                    let id = tree.push(parent, last, EntryKind::Dir, false);
                    dirs.insert((parent, *last), id);
                    id
                }
                (kind, _) => tree.push(parent, last, kind, false),
            };
            let method = entry.method.as_deref().map_or(0, |method| {
                let table = &mut tree.methods;
                // beyond u16::MAX distinct methods (never seen), the rest show none
                *methods.entry(method).or_insert_with(|| {
                    u16::try_from(table.len()).map_or(0, |i| {
                        table.push(method.into());
                        i
                    })
                })
            });
            let node = &mut tree.nodes[id.0 as usize];
            node.method = method;
            node.implicit = false;
            node.modified = entry.modified;
            node.encrypted = entry.encrypted;
            if entry.kind != EntryKind::Dir {
                node.size = entry.size;
                node.packed = entry.packed;
            }
            node.link = entry.link.as_deref().map(Into::into);
            node.hardlink = entry.hardlink.as_deref().map(Into::into);
            node.crc = entry.crc;
            node.mode = entry.mode;
            if parts.join(&b'/') != path {
                node.listed = Some(path.into());
            }
            tree.entries.push(Some(id));
        }
        tree.sum_directories();
        tree
    }

    fn push(&mut self, parent: NodeId, raw: &[u8], kind: EntryKind, implicit: bool) -> NodeId {
        let id = NodeId(u32::try_from(self.nodes.len()).expect("fewer than 4 billion entries"));
        let (name, legacy) = names::display(raw);
        self.nodes.push(Node {
            parent,
            fold: names::fold(&name).into(),
            name: name.into(),
            raw: raw.into(),
            listed: None,
            kind,
            size: None,
            packed: None,
            modified: None,
            encrypted: false,
            implicit,
            legacy,
            link: None,
            hardlink: None,
            method: 0,
            crc: None,
            mode: None,
            children: Vec::new(),
        });
        self.nodes[parent.0 as usize].children.push(id);
        id
    }

    fn sum_directories(&mut self) {
        let mut totals: Vec<(u64, u64)> = vec![(0, 0); self.nodes.len()];
        for i in (1..self.nodes.len()).rev() {
            let node = &self.nodes[i];
            let (size, packed) = if node.kind == EntryKind::Dir {
                totals[i]
            } else {
                (node.size.unwrap_or(0), node.packed.unwrap_or(0))
            };
            let parent = node.parent.0 as usize;
            totals[parent].0 += size;
            totals[parent].1 += packed;
        }
        for (node, (size, packed)) in self.nodes.iter_mut().zip(totals) {
            if node.kind == EntryKind::Dir {
                node.size = Some(size);
                node.packed = Some(packed);
            }
        }
    }

    /// The `Method` of a node as listed, if any.
    pub fn method(&self, id: NodeId) -> Option<&str> {
        match self.node(id).method {
            0 => None,
            i => self.methods.get(i as usize).map(|m| &**m),
        }
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.0 as usize]
    }

    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.0 as usize)
    }

    /// Number of nodes, root and implicit directories included.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.len() == 1
    }

    /// Node of each listing entry, in archive order.
    pub fn entries(&self) -> &[Option<NodeId>] {
        &self.entries
    }

    pub fn ids(&self) -> impl Iterator<Item = NodeId> + '_ {
        (1..self.nodes.len()).map(|i| NodeId(i as u32))
    }

    /// Path to hand back to 7zz: exactly as listed.
    pub fn raw_path(&self, id: NodeId) -> Vec<u8> {
        let node = self.node(id);
        if let Some(listed) = &node.listed {
            return listed.to_vec();
        }
        self.path(id)
    }

    /// The components joined, without what may surround them in the listing
    /// (leading `/` or `./`, doubled slashes): where the node is, one way only.
    pub fn path(&self, id: NodeId) -> Vec<u8> {
        let mut parts = Vec::new();
        let mut cur = id;
        while cur != NodeId::ROOT {
            parts.push(&*self.node(cur).raw);
            cur = self.node(cur).parent;
        }
        parts.reverse();
        parts.join(&b'/')
    }

    /// The node at `path` (as [`Tree::path`] writes it).
    pub fn find(&self, path: &[u8]) -> Option<NodeId> {
        path.split(|b| *b == b'/')
            .filter(|part| !part.is_empty())
            .try_fold(NodeId::ROOT, |dir, part| {
                let named = |id: &NodeId| *self.node(*id).raw == *part;
                self.node(dir).children.iter().copied().find(named)
            })
    }

    /// Every node by its path ([`path_key`]): to find many at once.
    pub fn index(&self) -> HashMap<String, NodeId> {
        self.ids()
            .map(|id| (path_key(&self.path(id)), id))
            .collect()
    }

    /// The deepest folder that still exists on the way to `path`.
    pub fn nearest_folder(&self, path: &[u8]) -> NodeId {
        let mut dir = NodeId::ROOT;
        for part in path.split(|b| *b == b'/').filter(|part| !part.is_empty()) {
            let next =
                self.node(dir).children.iter().copied().find(|&id| {
                    self.node(id).kind == EntryKind::Dir && *self.node(id).raw == *part
                });
            match next {
                Some(id) => dir = id,
                None => break,
            }
        }
        dir
    }

    /// Display path relative to `base` ("" when equal).
    pub fn display_path(&self, base: NodeId, id: NodeId) -> String {
        let mut parts = Vec::new();
        let mut cur = id;
        while cur != base && cur != NodeId::ROOT {
            parts.push(&*self.node(cur).name);
            cur = self.node(cur).parent;
        }
        parts.reverse();
        parts.join("/")
    }

    pub fn breadcrumb(&self, dir: NodeId) -> Vec<Crumb> {
        let mut crumbs = Vec::new();
        let mut cur = dir;
        loop {
            crumbs.push(Crumb {
                id: cur,
                name: self.node(cur).name.to_string(),
            });
            if cur == NodeId::ROOT {
                break;
            }
            cur = self.node(cur).parent;
        }
        crumbs.reverse();
        crumbs
    }

    /// Children of `dir`, or with a query every descendant whose name contains it
    /// (case- and accent-insensitive), sorted with directories first.
    pub fn list(&self, dir: NodeId, sort: Sort, query: Option<&str>, mac: MacFiles) -> Vec<NodeId> {
        let query = query.map(names::fold).filter(|q| !q.is_empty());
        let mut ids: Vec<NodeId> = match &query {
            None => self.shown_children(dir, mac).collect(),
            Some(q) => {
                let mut found = Vec::new();
                // a hidden folder hides what it holds
                let mut stack: Vec<NodeId> = self.shown_children(dir, mac).collect();
                while let Some(id) = stack.pop() {
                    if self.node(id).fold.contains(q.as_str()) {
                        found.push(id);
                    }
                    stack.extend(self.shown_children(id, mac));
                }
                found
            }
        };
        ids.sort_unstable_by(|a, b| self.compare(*a, *b, sort));
        ids
    }

    fn compare(&self, a: NodeId, b: NodeId, sort: Sort) -> Ordering {
        let (na, nb) = (self.node(a), self.node(b));
        let dirs_first = (nb.kind == EntryKind::Dir).cmp(&(na.kind == EntryKind::Dir));
        let by_name = || {
            names::natural_cmp(&na.fold, &nb.fold)
                .then_with(|| na.name.cmp(&nb.name))
                .then(a.cmp(&b))
        };
        let primary = match sort.key {
            SortKey::Name => Ordering::Equal,
            SortKey::Size => na.size.cmp(&nb.size),
            SortKey::Packed => na.packed.cmp(&nb.packed),
            SortKey::Modified => na.modified.cmp(&nb.modified),
        };
        let ord = primary.then_with(by_name);
        dirs_first.then(if sort.descending { ord.reverse() } else { ord })
    }

    /// The folders directly inside `dir`, by name; empty for anything else.
    pub fn folders(&self, dir: NodeId, mac: MacFiles) -> Vec<Folder> {
        if self.get(dir).is_none_or(|n| n.kind != EntryKind::Dir) {
            return Vec::new();
        }
        let is_dir = |id: &NodeId| self.node(*id).kind == EntryKind::Dir;
        let mut ids: Vec<NodeId> = self.shown_children(dir, mac).filter(is_dir).collect();
        ids.sort_unstable_by(|a, b| self.compare(*a, *b, Sort::default()));
        ids.into_iter()
            .map(|id| Folder {
                id,
                name: self.node(id).name.to_string(),
                has_folders: self.shown_children(id, mac).any(|c| is_dir(&c)),
            })
            .collect()
    }

    /// Whether `id` is one of the files only macOS uses, hidden with `mac`.
    pub fn hidden(&self, id: NodeId, mac: MacFiles) -> bool {
        let node = self.node(id);
        mac == MacFiles::Hide && names::is_mac_extra(&node.name, node.kind == EntryKind::Dir)
    }

    /// The children of `dir` that `mac` shows, in listing order.
    pub fn shown_children(&self, dir: NodeId, mac: MacFiles) -> impl Iterator<Item = NodeId> {
        self.node(dir)
            .children
            .iter()
            .copied()
            .filter(move |&id| !self.hidden(id, mac))
    }

    /// Rows for a slice of a list built from `dir`.
    pub fn rows(&self, dir: NodeId, ids: &[NodeId]) -> Vec<Row> {
        ids.iter()
            .map(|&id| {
                let node = self.node(id);
                Row {
                    id,
                    name: node.name.to_string(),
                    kind: match node.kind {
                        EntryKind::File => RowKind::File,
                        EntryKind::Dir => RowKind::Dir,
                        EntryKind::Symlink => RowKind::Link,
                    },
                    size: node.size,
                    packed: node.packed,
                    modified: node.modified,
                    encrypted: node.encrypted,
                    location: (node.parent != dir).then(|| self.display_path(dir, node.parent)),
                }
            })
            .collect()
    }

    /// Records a symlink target read from the entry's data (ZIP, 7z).
    pub fn set_link(&mut self, id: NodeId, target: Vec<u8>) {
        self.nodes[id.0 as usize].link = Some(target.into());
    }

    /// `id` and everything below it.
    pub fn subtree(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = vec![id];
        let mut i = 0;
        while i < out.len() {
            out.extend_from_slice(&self.node(out[i]).children);
            i += 1;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listing::{Cipher, RawEntry};

    fn entry(path: &str, kind: EntryKind, size: u64) -> RawEntry {
        RawEntry {
            path: Some(path.as_bytes().to_vec()),
            kind,
            size: Some(size),
            packed: Some(size / 2),
            modified: Some(size as i64),
            encrypted: false,
            cipher: Cipher::None,
            link: None,
            hardlink: None,
            method: None,
            crc: None,
            mode: None,
        }
    }

    fn sample() -> Tree {
        use EntryKind::*;
        let listing = Listing {
            info: Default::default(),
            entries: vec![
                entry("docs/file10.txt", File, 10),
                entry("docs/file2.txt", File, 200),
                entry("docs", Dir, 0), // listed after its children
                entry("docs/Été/photo.jpg", File, 30),
                entry("readme.md", File, 5),
                entry("./weird//path.txt", File, 1),
            ],
        };
        Tree::build(&listing, "unused")
    }

    fn names(tree: &Tree, ids: &[NodeId]) -> Vec<String> {
        ids.iter()
            .map(|id| tree.node(*id).name.to_string())
            .collect()
    }

    #[test]
    fn implicit_directories_and_late_dir_entries_merge() {
        let tree = sample();
        let root = tree.list(NodeId::ROOT, Sort::default(), None, MacFiles::Hide);
        assert_eq!(names(&tree, &root), ["docs", "weird", "readme.md"]);
        let docs = root[0];
        assert!(
            !tree.node(docs).implicit,
            "the explicit entry filled the implicit node"
        );
        assert!(tree.node(root[1]).implicit);
    }

    #[test]
    fn directory_sizes_are_totals() {
        let tree = sample();
        let docs = tree.list(NodeId::ROOT, Sort::default(), None, MacFiles::Hide)[0];
        assert_eq!(tree.node(docs).size, Some(240));
        assert_eq!(tree.node(NodeId::ROOT).size, Some(246));
    }

    #[test]
    fn natural_sort_dirs_first_and_descending() {
        let tree = sample();
        let docs = tree.list(NodeId::ROOT, Sort::default(), None, MacFiles::Hide)[0];
        let asc = tree.list(docs, Sort::default(), None, MacFiles::Hide);
        assert_eq!(names(&tree, &asc), ["Été", "file2.txt", "file10.txt"]);
        let by_size = tree.list(
            docs,
            Sort {
                key: SortKey::Size,
                descending: true,
            },
            None,
            MacFiles::Hide,
        );
        assert_eq!(names(&tree, &by_size), ["Été", "file2.txt", "file10.txt"]);
        let by_size_asc = tree.list(
            docs,
            Sort {
                key: SortKey::Size,
                descending: false,
            },
            None,
            MacFiles::Hide,
        );
        assert_eq!(
            names(&tree, &by_size_asc),
            ["Été", "file10.txt", "file2.txt"]
        );
    }

    #[test]
    fn search_is_recursive_and_accent_insensitive() {
        let tree = sample();
        let found = tree.list(NodeId::ROOT, Sort::default(), Some("ete"), MacFiles::Hide);
        assert_eq!(names(&tree, &found), ["Été"]);
        let found = tree.list(NodeId::ROOT, Sort::default(), Some("PHOTO"), MacFiles::Hide);
        let rows = tree.rows(NodeId::ROOT, &found);
        assert_eq!(rows[0].location.as_deref(), Some("docs/Été"));
    }

    #[test]
    fn raw_paths_round_trip_what_was_listed() {
        let tree = sample();
        let found = tree.list(NodeId::ROOT, Sort::default(), Some("path"), MacFiles::Hide);
        assert_eq!(tree.raw_path(found[0]), b"./weird//path.txt");
        let photo = tree.list(NodeId::ROOT, Sort::default(), Some("photo"), MacFiles::Hide)[0];
        assert_eq!(tree.raw_path(photo), "docs/Été/photo.jpg".as_bytes());
        let crumbs: Vec<String> = tree
            .breadcrumb(tree.node(photo).parent)
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(crumbs, ["", "docs", "Été"]);
    }

    #[test]
    fn nameless_entry_uses_the_fallback() {
        let mut e = entry("x", EntryKind::File, 1);
        e.path = None;
        let tree = Tree::build(
            &Listing {
                info: Default::default(),
                entries: vec![e],
            },
            "x.tar",
        );
        assert_eq!(
            names(
                &tree,
                &tree.list(NodeId::ROOT, Sort::default(), None, MacFiles::Hide)
            ),
            ["x.tar"]
        );
    }

    #[test]
    fn folders_for_the_sidebar() {
        let tree = sample();
        let names = |dir| {
            tree.folders(dir, MacFiles::Hide)
                .into_iter()
                .map(|f| (f.name, f.has_folders))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(NodeId::ROOT),
            [("docs".to_owned(), true), ("weird".to_owned(), false)]
        );
        let docs = tree.folders(NodeId::ROOT, MacFiles::Hide)[0].id;
        assert_eq!(names(docs), [("Été".to_owned(), false)]);
        let file = tree
            .ids()
            .find(|id| tree.node(*id).kind != EntryKind::Dir)
            .unwrap();
        assert!(names(file).is_empty());
    }

    #[test]
    fn mac_files_are_hidden_unless_asked() {
        let tree = Tree::build(
            &Listing {
                info: Default::default(),
                entries: vec![
                    entry("Photos/a.jpg", EntryKind::File, 1),
                    entry("Photos/._a.jpg", EntryKind::File, 1),
                    entry("Photos/.DS_Store", EntryKind::File, 1),
                    entry("__MACOSX/Photos/._a.jpg", EntryKind::File, 1),
                    entry(".DS_Store", EntryKind::File, 1),
                ],
            },
            "x.zip",
        );
        let list = |dir, query, mac| names(&tree, &tree.list(dir, Sort::default(), query, mac));
        assert_eq!(list(NodeId::ROOT, None, MacFiles::Hide), ["Photos"]);
        assert_eq!(
            list(NodeId::ROOT, None, MacFiles::Show),
            ["__MACOSX", "Photos", ".DS_Store"]
        );
        let photos = tree.list(NodeId::ROOT, Sort::default(), None, MacFiles::Hide)[0];
        assert_eq!(list(photos, None, MacFiles::Hide), ["a.jpg"]);
        // search leaves hidden folders alone
        assert_eq!(list(NodeId::ROOT, Some("a.jpg"), MacFiles::Hide), ["a.jpg"]);
        assert_eq!(list(NodeId::ROOT, Some("a.jpg"), MacFiles::Show).len(), 3);
        let folders = |mac| {
            tree.folders(NodeId::ROOT, mac)
                .into_iter()
                .map(|f| f.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(folders(MacFiles::Hide), ["Photos"]);
        assert_eq!(folders(MacFiles::Show), ["__MACOSX", "Photos"]);
    }

    #[test]
    fn rows_serialise_in_camel_case() {
        let tree = sample();
        let ids = tree.list(NodeId::ROOT, Sort::default(), None, MacFiles::Hide);
        let json = serde_json::to_value(tree.rows(NodeId::ROOT, &ids[2..])).unwrap();
        assert_eq!(
            json,
            serde_json::json!([{
                "id": ids[2].0, "name": "readme.md", "kind": "file", "size": 5, "packed": 2,
                "modified": 5, "encrypted": false, "location": null
            }])
        );
    }
}
