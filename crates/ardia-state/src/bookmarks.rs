use crate::ids::{BookmarkId, IdGen};
use crate::json;
use crate::model::Millis;
use crate::omnibox::suggest::PageRow;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const BAR_ROOT: &str = "bar";
pub const OTHER_ROOT: &str = "other";
pub const MAX_BOOKMARK_DEPTH: usize = 64;
pub const LEGACY_BOOKMARK_SEED: &str = "netnyahoo-bookmark:";

pub fn is_bookmark_uuid(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    if bytes[8] != b'-' || bytes[13] != b'-' || bytes[18] != b'-' || bytes[23] != b'-' {
        return false;
    }
    bytes.iter().enumerate().all(|(i, b)| {
        matches!(i, 8 | 13 | 18 | 23) || b.is_ascii_digit() || (b'a'..=b'f').contains(b)
    })
}

fn uuid_from(words: [u32; 4]) -> String {
    let hex: String = words.iter().map(|w| format!("{w:08x}")).collect();
    let nibble = u8::from_str_radix(&hex[16..17], 16).unwrap_or(0);
    let v = format!("{:x}", (nibble & 0x3) | 0x8);
    format!(
        "{}-{}-4{}-{}{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[13..16],
        v,
        &hex[17..20],
        &hex[20..32]
    )
}

pub fn bookmark_uuid_for(id: &str) -> String {
    if is_bookmark_uuid(id) {
        return id.to_owned();
    }
    let text = format!("{LEGACY_BOOKMARK_SEED}{id}");
    let (mut h1, mut h2, mut h3, mut h4): (u32, u32, u32, u32) =
        (1779033703, 3144134277, 1013904242, 2773480762);
    for k in text.encode_utf16() {
        let k = u32::from(k);
        h1 = h2 ^ (h1 ^ k).wrapping_mul(597399067);
        h2 = h3 ^ (h2 ^ k).wrapping_mul(2869860233);
        h3 = h4 ^ (h3 ^ k).wrapping_mul(951274213);
        h4 = h1 ^ (h4 ^ k).wrapping_mul(2716044179);
    }
    h1 = (h3 ^ (h1 >> 18)).wrapping_mul(597399067);
    h2 = (h4 ^ (h2 >> 22)).wrapping_mul(2869860233);
    h3 = (h1 ^ (h3 >> 17)).wrapping_mul(951274213);
    h4 = (h2 ^ (h4 >> 19)).wrapping_mul(2716044179);
    h1 ^= h2 ^ h3 ^ h4;
    h2 ^= h1;
    h3 ^= h1;
    h4 ^= h1;
    uuid_from([h1, h2, h3, h4])
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum BookmarkNode {
    #[serde(rename_all = "camelCase")]
    Url {
        id: BookmarkId,
        parent_id: BookmarkId,
        #[serde(default, deserialize_with = "json::lenient")]
        title: String,
        url: String,
        #[serde(default, deserialize_with = "json::lenient")]
        favicon: Option<String>,
        #[serde(default, deserialize_with = "json::millis")]
        added_at: Millis,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "json::lenient"
        )]
        sync_key: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Folder {
        id: BookmarkId,
        #[serde(default, deserialize_with = "json::lenient")]
        parent_id: Option<BookmarkId>,
        #[serde(default, deserialize_with = "json::lenient")]
        title: String,
        #[serde(default, deserialize_with = "json::lenient")]
        children: Vec<BookmarkId>,
        #[serde(default, deserialize_with = "json::millis")]
        added_at: Millis,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "json::lenient"
        )]
        sync_key: Option<String>,
    },
}

impl BookmarkNode {
    pub fn id(&self) -> &BookmarkId {
        match self {
            BookmarkNode::Url { id, .. } | BookmarkNode::Folder { id, .. } => id,
        }
    }

    pub fn parent(&self) -> Option<&BookmarkId> {
        match self {
            BookmarkNode::Url { parent_id, .. } => Some(parent_id),
            BookmarkNode::Folder { parent_id, .. } => parent_id.as_ref(),
        }
    }

    pub fn title(&self) -> &str {
        match self {
            BookmarkNode::Url { title, .. } | BookmarkNode::Folder { title, .. } => title,
        }
    }

    fn set_parent(&mut self, parent: BookmarkId) {
        match self {
            BookmarkNode::Url { parent_id, .. } => *parent_id = parent,
            BookmarkNode::Folder { parent_id, .. } => *parent_id = Some(parent),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BookmarkError {
    #[error("no bookmark or folder has that id")]
    Missing,
    #[error("that bookmark can't hold children")]
    NotAFolder,
    #[error("a folder can't move inside itself")]
    Cycle,
    #[error("the bookmarks bar and other bookmarks can't be removed or moved")]
    Root,
}

#[derive(Clone, Debug)]
pub struct BookmarkTree {
    pub engine_profile: String,
    nodes: std::sync::Arc<IndexMap<BookmarkId, BookmarkNode>>,
    pending_engine: std::collections::HashSet<BookmarkId>,
    pending_engine_keys: std::collections::HashSet<BookmarkId>,
}

impl PartialEq for BookmarkTree {
    fn eq(&self, other: &Self) -> bool {
        self.engine_profile == other.engine_profile
            && (std::sync::Arc::ptr_eq(&self.nodes, &other.nodes) || self.nodes == other.nodes)
    }
}

const BOOKMARK_URL_INDEXES_KEPT: usize = 4;

type KeptBookmarkUrlIndex = (
    std::sync::Weak<IndexMap<BookmarkId, BookmarkNode>>,
    std::sync::Arc<std::collections::HashMap<String, BookmarkId>>,
);

thread_local! {
    static BOOKMARK_URL_INDEX: std::cell::RefCell<Vec<KeptBookmarkUrlIndex>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn bookmark_url_index(
    nodes: &std::sync::Arc<IndexMap<BookmarkId, BookmarkNode>>,
) -> std::sync::Arc<std::collections::HashMap<String, BookmarkId>> {
    BOOKMARK_URL_INDEX.with(|cell| {
        let mut kept = cell.borrow_mut();
        let ptr = std::sync::Arc::as_ptr(nodes);
        if let Some(at) = kept
            .iter()
            .position(|(seen, _)| std::ptr::eq(seen.as_ptr(), ptr))
        {
            let hit = kept.remove(at);
            let index = std::sync::Arc::clone(&hit.1);
            kept.push(hit);
            return index;
        }
        kept.retain(|(seen, _)| seen.strong_count() > 0);
        let mut map = std::collections::HashMap::with_capacity(nodes.len());
        for (id, node) in nodes.iter() {
            if let BookmarkNode::Url { url, .. } = node {
                map.entry(url.clone()).or_insert_with(|| id.clone());
            }
        }
        let index = std::sync::Arc::new(map);
        kept.push((
            std::sync::Arc::downgrade(nodes),
            std::sync::Arc::clone(&index),
        ));
        let over = kept.len().saturating_sub(BOOKMARK_URL_INDEXES_KEPT);
        kept.drain(..over);
        index
    })
}

fn evict_bookmark_url_index(nodes: &std::sync::Arc<IndexMap<BookmarkId, BookmarkNode>>) {
    let ptr = std::sync::Arc::as_ptr(nodes);
    BOOKMARK_URL_INDEX.with(|cell| {
        let mut kept = cell.borrow_mut();
        kept.retain(|(seen, _)| seen.strong_count() > 0 && !std::ptr::eq(seen.as_ptr(), ptr));
    });
}

fn nodes_mut(
    nodes: &mut std::sync::Arc<IndexMap<BookmarkId, BookmarkNode>>,
) -> &mut IndexMap<BookmarkId, BookmarkNode> {
    evict_bookmark_url_index(nodes);
    std::sync::Arc::make_mut(nodes)
}

fn root_id(root: &str, engine_profile: &str) -> BookmarkId {
    let profile = if engine_profile.is_empty() {
        crate::ids::DEFAULT_PROFILE_ID
    } else {
        engine_profile
    };
    BookmarkId::new(format!("{root}@{profile}"))
}

impl BookmarkTree {
    pub fn new(engine_profile: &str, now: Millis) -> Self {
        let mut tree = BookmarkTree {
            engine_profile: engine_profile.to_owned(),
            nodes: std::sync::Arc::new(IndexMap::new()),
            pending_engine: std::collections::HashSet::new(),
            pending_engine_keys: std::collections::HashSet::new(),
        };
        tree.ensure_roots(now);
        tree
    }

    pub fn from_nodes(engine_profile: &str, nodes: Vec<BookmarkNode>, now: Millis) -> Self {
        let mut tree = BookmarkTree {
            engine_profile: engine_profile.to_owned(),
            nodes: std::sync::Arc::new(nodes.into_iter().map(|n| (n.id().clone(), n)).collect()),
            pending_engine: std::collections::HashSet::new(),
            pending_engine_keys: std::collections::HashSet::new(),
        };
        tree.ensure_roots(now);
        tree.repair();
        tree
    }

    pub fn from_nodes_with_pending(
        engine_profile: &str,
        nodes: Vec<BookmarkNode>,
        pending_engine: std::collections::HashSet<BookmarkId>,
        now: Millis,
    ) -> Self {
        let mut tree = BookmarkTree {
            engine_profile: engine_profile.to_owned(),
            nodes: std::sync::Arc::new(nodes.into_iter().map(|n| (n.id().clone(), n)).collect()),
            pending_engine,
            pending_engine_keys: std::collections::HashSet::new(),
        };
        tree.ensure_roots(now);
        tree.repair();
        tree
    }

    pub fn pending_engine(&self) -> &std::collections::HashSet<BookmarkId> {
        &self.pending_engine
    }

    pub fn pending_engine_keys(&self) -> &std::collections::HashSet<BookmarkId> {
        &self.pending_engine_keys
    }

    pub fn with_pending_engine_keys(mut self, keys: impl IntoIterator<Item = BookmarkId>) -> Self {
        self.pending_engine_keys = keys
            .into_iter()
            .filter(|id| !self.is_root(id.as_str()) && self.nodes.contains_key(id))
            .collect();
        self
    }

    pub fn is_pending_engine(&self, id: &str) -> bool {
        self.pending_engine.contains(id)
    }

    pub fn mark_pending_engine(&mut self, id: BookmarkId) {
        if !self.is_root(id.as_str()) && self.nodes.contains_key(&id) {
            self.pending_engine.insert(id);
        }
    }

    pub fn clear_pending_engine(&mut self, mut predicate: impl FnMut(&BookmarkId) -> bool) {
        self.pending_engine.retain(|id| !predicate(id));
    }

    pub fn without_pending_engine(&self, mut predicate: impl FnMut(&BookmarkId) -> bool) -> Self {
        let pending_engine = self
            .pending_engine
            .iter()
            .filter(|id| !predicate(id))
            .cloned()
            .collect();
        BookmarkTree {
            engine_profile: self.engine_profile.clone(),
            nodes: std::sync::Arc::clone(&self.nodes),
            pending_engine,
            pending_engine_keys: self.pending_engine_keys.clone(),
        }
    }

    fn ensure_roots(&mut self, now: Millis) {
        let nodes = nodes_mut(&mut self.nodes);
        for (root, title) in [(BAR_ROOT, "Bookmarks Bar"), (OTHER_ROOT, "Other Bookmarks")] {
            let id = root_id(root, &self.engine_profile);
            match nodes.get_mut(&id) {
                Some(BookmarkNode::Folder { parent_id, .. }) => {
                    *parent_id = None;
                }
                _ => {
                    nodes.insert(
                        id.clone(),
                        BookmarkNode::Folder {
                            id,
                            parent_id: None,
                            title: title.into(),
                            children: Vec::new(),
                            added_at: now,
                            sync_key: None,
                        },
                    );
                }
            }
        }
    }

    fn repair(&mut self) {
        let bar = self.bar();
        let other = self.other();
        let mut clear_root_parents: Vec<BookmarkId> = Vec::new();
        for root in [&bar, &other] {
            if let Some(BookmarkNode::Folder {
                parent_id: Some(_), ..
            }) = self.nodes.get(root)
            {
                clear_root_parents.push(root.clone());
            }
        }
        if !clear_root_parents.is_empty() {
            let nodes = nodes_mut(&mut self.nodes);
            for root in clear_root_parents {
                if let Some(BookmarkNode::Folder { parent_id, .. }) = nodes.get_mut(&root) {
                    *parent_id = None;
                }
            }
        }
        let mut break_cycles: Vec<BookmarkId> = Vec::new();
        let mut settled: std::collections::HashSet<&str> =
            std::collections::HashSet::with_capacity(self.nodes.len());
        for start in self.nodes.keys() {
            if settled.contains(start.as_str()) {
                continue;
            }
            let mut path: Vec<&BookmarkId> = Vec::new();
            let mut on_path: std::collections::HashMap<&str, usize> =
                std::collections::HashMap::new();
            let mut cur = start;
            loop {
                if settled.contains(cur.as_str()) {
                    break;
                }
                if let Some(&cycle_start) = on_path.get(cur.as_str()) {
                    for id in &path[cycle_start..] {
                        if **id != bar && **id != other {
                            break_cycles.push((*id).clone());
                        }
                    }
                    break;
                }
                on_path.insert(cur.as_str(), path.len());
                path.push(cur);
                match self.nodes.get(cur).and_then(BookmarkNode::parent) {
                    Some(parent) if self.nodes.contains_key(parent) => cur = parent,
                    _ => break,
                }
            }
            for id in path {
                settled.insert(id.as_str());
            }
        }
        if !break_cycles.is_empty() {
            let nodes = nodes_mut(&mut self.nodes);
            for id in &break_cycles {
                if let Some(node) = nodes.get_mut(id) {
                    node.set_parent(other.clone());
                }
            }
            if let Some(BookmarkNode::Folder { children, .. }) = nodes.get_mut(&other) {
                let mut present: std::collections::HashSet<BookmarkId> =
                    children.iter().cloned().collect();
                for id in break_cycles {
                    if present.insert(id.clone()) {
                        children.push(id);
                    }
                }
            }
        }
        let mut fixes: Vec<(BookmarkId, Vec<BookmarkId>)> = Vec::new();
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for (id, node) in self.nodes.iter() {
            let BookmarkNode::Folder { children, .. } = node else {
                continue;
            };
            let parents_ok = children
                .iter()
                .all(|c| self.nodes.get(c).is_some_and(|n| n.parent() == Some(id)));
            let unique_ok = if !parents_ok {
                false
            } else if children.len() <= 16 {
                !children
                    .iter()
                    .enumerate()
                    .any(|(i, c)| children[..i].contains(c))
            } else {
                seen.clear();
                children.iter().all(|c| seen.insert(c.as_str()))
            };
            if parents_ok && unique_ok {
                continue;
            }
            seen.clear();
            let unique: Vec<BookmarkId> = children
                .iter()
                .filter(|c| {
                    self.nodes.get(*c).is_some_and(|n| n.parent() == Some(id))
                        && seen.insert(c.as_str())
                })
                .cloned()
                .collect();
            fixes.push((id.clone(), unique));
        }
        if !fixes.is_empty() {
            let nodes = nodes_mut(&mut self.nodes);
            for (id, unique) in fixes {
                if let Some(BookmarkNode::Folder { children, .. }) = nodes.get_mut(&id) {
                    *children = unique;
                }
            }
        }
        if !self.pending_engine.is_empty() {
            self.pending_engine
                .retain(|id| *id != bar && *id != other && self.nodes.contains_key(id));
        }
    }

    pub fn bar(&self) -> BookmarkId {
        root_id(BAR_ROOT, &self.engine_profile)
    }

    pub fn other(&self) -> BookmarkId {
        root_id(OTHER_ROOT, &self.engine_profile)
    }

    pub fn get(&self, id: &str) -> Option<&BookmarkNode> {
        self.nodes.get(id)
    }

    pub fn nodes(&self) -> impl Iterator<Item = &BookmarkNode> {
        self.nodes.values()
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.len() <= 2
    }

    pub fn children(&self, folder: &str) -> &[BookmarkId] {
        match self.nodes.get(folder) {
            Some(BookmarkNode::Folder { children, .. }) => children,
            _ => &[],
        }
    }

    fn is_root(&self, id: &str) -> bool {
        id == self.bar().as_str() || id == self.other().as_str()
    }

    fn insert_child(
        &mut self,
        parent: &BookmarkId,
        index: Option<usize>,
        node: BookmarkNode,
    ) -> Result<BookmarkId, BookmarkError> {
        match self.nodes.get(parent) {
            Some(BookmarkNode::Folder { .. }) => {}
            Some(_) => return Err(BookmarkError::NotAFolder),
            None => return Err(BookmarkError::Missing),
        }
        let id = node.id().clone();
        let nodes = nodes_mut(&mut self.nodes);
        if let Some(BookmarkNode::Folder { children, .. }) = nodes.get_mut(parent) {
            let at = index.unwrap_or(children.len()).min(children.len());
            children.insert(at, id.clone());
        }
        nodes.insert(id.clone(), node);
        self.pending_engine.insert(id.clone());
        Ok(id)
    }

    fn next_uuid(&self, ids: &IdGen, prefix: &str) -> BookmarkId {
        loop {
            let id = BookmarkId::from(bookmark_uuid_for(&ids.next(prefix)));
            if !self.nodes.contains_key(&id) {
                return id;
            }
        }
    }

    pub fn add_url(
        &mut self,
        ids: &IdGen,
        parent: &BookmarkId,
        index: Option<usize>,
        title: &str,
        url: &str,
        now: Millis,
    ) -> Result<BookmarkId, BookmarkError> {
        let id = self.next_uuid(ids, "bm");
        self.insert_child(
            parent,
            index,
            BookmarkNode::Url {
                id,
                parent_id: parent.clone(),
                title: title.into(),
                url: url.into(),
                favicon: None,
                added_at: now,
                sync_key: None,
            },
        )
    }

    pub fn add_folder(
        &mut self,
        ids: &IdGen,
        parent: &BookmarkId,
        index: Option<usize>,
        title: &str,
        now: Millis,
    ) -> Result<BookmarkId, BookmarkError> {
        let id = self.next_uuid(ids, "bf");
        self.insert_child(
            parent,
            index,
            BookmarkNode::Folder {
                id,
                parent_id: Some(parent.clone()),
                title: title.into(),
                children: Vec::new(),
                added_at: now,
                sync_key: None,
            },
        )
    }

    pub fn rename(&mut self, id: &str, new_title: &str) -> Result<(), BookmarkError> {
        if !self.nodes.contains_key(id) {
            return Err(BookmarkError::Missing);
        }
        let nodes = nodes_mut(&mut self.nodes);
        match nodes.get_mut(id) {
            Some(BookmarkNode::Url { title, .. } | BookmarkNode::Folder { title, .. }) => {
                *title = new_title.to_owned();
                Ok(())
            }
            None => Err(BookmarkError::Missing),
        }
    }

    fn detach(&mut self, id: &str) {
        let parent = self.nodes.get(id).and_then(|n| n.parent().cloned());
        if let Some(parent) = parent {
            let nodes = nodes_mut(&mut self.nodes);
            if let Some(BookmarkNode::Folder { children, .. }) = nodes.get_mut(&parent) {
                children.retain(|c| c != id);
            }
        }
    }

    pub fn remove(&mut self, id: &str) -> Result<usize, BookmarkError> {
        if self.is_root(id) {
            return Err(BookmarkError::Root);
        }
        let Some(root_idx) = self.nodes.get_index_of(id) else {
            return Err(BookmarkError::Missing);
        };
        self.detach(id);
        let nodes = nodes_mut(&mut self.nodes);
        let total = nodes.len();
        let mut gone = vec![false; total];
        let mut stack = vec![root_idx];
        let mut removed = 0usize;
        while let Some(idx) = stack.pop() {
            if gone[idx] {
                continue;
            }
            gone[idx] = true;
            removed += 1;
            if let Some((_, BookmarkNode::Folder { children, .. })) = nodes.get_index(idx) {
                for child in children {
                    if let Some(child_idx) = nodes.get_index_of(child)
                        && !gone[child_idx]
                    {
                        stack.push(child_idx);
                    }
                }
            }
        }
        if !self.pending_engine.is_empty() || !self.pending_engine_keys.is_empty() {
            for (idx, is_gone) in gone.iter().enumerate() {
                if *is_gone && let Some((node_id, _)) = nodes.get_index(idx) {
                    self.pending_engine.remove(node_id);
                    self.pending_engine_keys.remove(node_id);
                }
            }
        }
        if removed == 1 {
            nodes.shift_remove_index(root_idx);
        } else {
            let mut cursor = 0usize;
            nodes.retain(|_, _| {
                let keep = !gone[cursor];
                cursor += 1;
                keep
            });
        }
        Ok(removed)
    }

    pub fn ancestors(&self, id: &str) -> Vec<BookmarkId> {
        let mut out = Vec::new();
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::from([id]);
        let mut at = self.nodes.get(id).and_then(BookmarkNode::parent);
        while let Some(parent) = at {
            if !seen.insert(parent.as_str()) {
                break;
            }
            out.push(parent.clone());
            at = self.nodes.get(parent).and_then(BookmarkNode::parent);
        }
        out
    }

    pub fn move_node(
        &mut self,
        id: &str,
        parent: &BookmarkId,
        index: Option<usize>,
    ) -> Result<(), BookmarkError> {
        if self.is_root(id) {
            return Err(BookmarkError::Root);
        }
        if !self.nodes.contains_key(id) {
            return Err(BookmarkError::Missing);
        }
        if parent.as_str() == id {
            return Err(BookmarkError::Cycle);
        }
        if !matches!(self.nodes.get(parent), Some(BookmarkNode::Folder { .. })) {
            return Err(BookmarkError::NotAFolder);
        }
        if self.ancestors(parent.as_str()).iter().any(|a| a == id) {
            return Err(BookmarkError::Cycle);
        }
        self.detach(id);
        let nodes = nodes_mut(&mut self.nodes);
        if let Some(node) = nodes.get_mut(id) {
            node.set_parent(parent.clone());
        }
        if let Some(BookmarkNode::Folder { children, .. }) = nodes.get_mut(parent) {
            let at = index.unwrap_or(children.len()).min(children.len());
            children.insert(at, BookmarkId::new(id));
        }
        Ok(())
    }

    pub fn find_url(&self, url: &str) -> Option<&BookmarkNode> {
        let id = bookmark_url_index(&self.nodes).get(url)?.clone();
        self.nodes.get(&id)
    }

    pub fn rows(&self) -> impl Iterator<Item = PageRow<'_>> {
        self.nodes.values().filter_map(|n| match n {
            BookmarkNode::Url {
                url,
                title,
                favicon,
                ..
            } => Some(PageRow {
                url,
                title,
                favicon: favicon.as_deref(),
                visits: 0,
                last_visit: 0,
            }),
            BookmarkNode::Folder { .. } => None,
        })
    }

    pub fn import(
        &mut self,
        ids: &IdGen,
        parent: &BookmarkId,
        imported: &ardia_import_core::BookmarkNode,
        now: Millis,
    ) -> Result<usize, BookmarkError> {
        let mut added = 0;
        let mut stack: Vec<(BookmarkId, &ardia_import_core::BookmarkNode, usize)> = imported
            .children
            .iter()
            .flatten()
            .rev()
            .map(|c| (parent.clone(), c, 0))
            .collect();
        while let Some((into, node, depth)) = stack.pop() {
            let at = |ms: Option<f64>| ms.filter(|v| v.is_finite()).map_or(now, |v| v as Millis);
            match node.node_type {
                ardia_import_core::NodeType::Url => {
                    if let Some(url) = node
                        .url
                        .as_deref()
                        .filter(|u| !crate::omnibox::url::is_javascript_url(u))
                    {
                        self.add_url(ids, &into, None, &node.title, url, at(node.date_added))?;
                        added += 1;
                    }
                }
                ardia_import_core::NodeType::Folder => {
                    if depth >= MAX_BOOKMARK_DEPTH {
                        continue;
                    }
                    let folder =
                        self.add_folder(ids, &into, None, &node.title, at(node.date_added))?;
                    added += 1;
                    stack.extend(
                        node.children
                            .iter()
                            .flatten()
                            .rev()
                            .map(|c| (folder.clone(), c, depth + 1)),
                    );
                }
            }
        }
        Ok(added)
    }

    pub fn to_value(&self) -> Value {
        Value::Array(
            self.nodes
                .values()
                .map(|n| serde_json::to_value(n).unwrap_or(Value::Null))
                .collect(),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookmarkPlace {
    pub id: BookmarkId,
    pub parent: BookmarkId,
    pub index: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemovedBookmarks {
    pub nodes: Vec<BookmarkNode>,
    pub places: Vec<BookmarkPlace>,
}

impl BookmarkTree {
    pub fn is_folder(&self, id: &str) -> bool {
        matches!(self.nodes.get(id), Some(BookmarkNode::Folder { .. }))
    }

    pub fn depth_of(&self, id: &str) -> usize {
        self.ancestors(id).len()
    }

    pub fn height_of(&self, id: &str) -> usize {
        let mut deepest = 0;
        let mut stack = vec![(BookmarkId::new(id), 0usize)];
        while let Some((at, depth)) = stack.pop() {
            deepest = deepest.max(depth);
            if depth > MAX_BOOKMARK_DEPTH {
                break;
            }
            if let Some(BookmarkNode::Folder { children, .. }) = self.nodes.get(&at) {
                stack.extend(children.iter().map(|c| (c.clone(), depth + 1)));
            }
        }
        deepest
    }

    pub fn set_url(&mut self, id: &str, new_url: &str) -> Result<(), BookmarkError> {
        match self.nodes.get(id) {
            Some(BookmarkNode::Url { .. }) => {}
            Some(BookmarkNode::Folder { .. }) => return Err(BookmarkError::NotAFolder),
            None => return Err(BookmarkError::Missing),
        }
        let nodes = nodes_mut(&mut self.nodes);
        if let Some(BookmarkNode::Url { url, .. }) = nodes.get_mut(id) {
            *url = new_url.to_owned();
        }
        Ok(())
    }

    fn removable_tops(&self, ids: &[BookmarkId]) -> Vec<BookmarkId> {
        let removable: std::collections::HashSet<&BookmarkId> = ids
            .iter()
            .filter(|id| self.nodes.get(*id).and_then(BookmarkNode::parent).is_some())
            .collect();
        let mut tops: Vec<BookmarkId> = Vec::new();
        let mut seen: std::collections::HashSet<&BookmarkId> = std::collections::HashSet::new();
        for id in ids {
            if removable.contains(id)
                && !self
                    .ancestors(id.as_str())
                    .iter()
                    .any(|a| removable.contains(a))
                && seen.insert(id)
            {
                tops.push(id.clone());
            }
        }
        tops
    }

    pub fn removal_of(&self, ids: &[BookmarkId]) -> RemovedBookmarks {
        let mut removed = RemovedBookmarks::default();
        let mut visited: std::collections::HashSet<BookmarkId> = std::collections::HashSet::new();
        for id in self.removable_tops(ids) {
            let Some(parent) = self.nodes.get(&id).and_then(BookmarkNode::parent).cloned() else {
                continue;
            };
            let index = self
                .children(parent.as_str())
                .iter()
                .position(|c| c == &id)
                .unwrap_or(0);
            removed.places.push(BookmarkPlace {
                id: id.clone(),
                parent,
                index,
            });
            let mut stack = vec![id];
            while let Some(at) = stack.pop() {
                if !visited.insert(at.clone()) {
                    continue;
                }
                if let Some(node) = self.nodes.get(&at) {
                    if let BookmarkNode::Folder { children, .. } = node {
                        stack.extend(children.iter().cloned());
                    }
                    removed.nodes.push(node.clone());
                }
            }
        }
        removed
    }

    pub fn remove_many(&mut self, ids: &[BookmarkId]) -> usize {
        self.removable_tops(ids)
            .iter()
            .filter_map(|id| self.remove(id.as_str()).ok())
            .sum()
    }

    pub fn restore_removed(&mut self, removed: &RemovedBookmarks) -> usize {
        let by_id: std::collections::HashMap<&BookmarkId, &BookmarkNode> =
            removed.nodes.iter().map(|n| (n.id(), n)).collect();
        let mut by_parent: IndexMap<BookmarkId, Vec<&BookmarkPlace>> = IndexMap::new();
        let mut seen_places: std::collections::HashSet<&BookmarkId> =
            std::collections::HashSet::new();
        for place in &removed.places {
            if self.nodes.contains_key(&place.id)
                || !by_id.contains_key(&place.id)
                || !seen_places.insert(&place.id)
            {
                continue;
            }
            by_parent
                .entry(place.parent.clone())
                .or_default()
                .push(place);
        }
        by_parent.retain(|parent, _| {
            matches!(self.nodes.get(parent), Some(BookmarkNode::Folder { .. }))
        });
        if by_parent.is_empty() {
            return 0;
        }
        let mut restored = 0;
        let nodes = nodes_mut(&mut self.nodes);
        for (parent, mut list) in by_parent {
            let Some(BookmarkNode::Folder { children, .. }) = nodes.get(&parent) else {
                continue;
            };
            list.sort_by_key(|p| p.index);
            let staying = children.clone();
            let mut next: Vec<BookmarkId> = Vec::with_capacity(staying.len() + list.len());
            let mut kept = 0;
            for place in &list {
                while next.len() < place.index && kept < staying.len() {
                    next.push(staying[kept].clone());
                    kept += 1;
                }
                next.push(place.id.clone());
            }
            next.extend(staying[kept..].iter().cloned());
            if let Some(BookmarkNode::Folder { children, .. }) = nodes.get_mut(&parent) {
                *children = next;
            }
            let mut stack: Vec<BookmarkId> = list.iter().map(|p| p.id.clone()).collect();
            while let Some(id) = stack.pop() {
                if nodes.contains_key(&id) {
                    continue;
                }
                let Some(node) = by_id.get(&id).copied() else {
                    continue;
                };
                if let BookmarkNode::Folder { children, .. } = node {
                    stack.extend(children.iter().cloned());
                }
                nodes.insert(id.clone(), node.clone());
                self.pending_engine.insert(id);
                restored += 1;
            }
        }
        restored
    }

    pub fn move_many(
        &mut self,
        ids: &[BookmarkId],
        parent: &BookmarkId,
        index: Option<usize>,
    ) -> Result<usize, BookmarkError> {
        if !self.nodes.contains_key(parent) {
            return Err(BookmarkError::Missing);
        }
        if !self.is_folder(parent.as_str()) {
            return Err(BookmarkError::NotAFolder);
        }
        let mut above: std::collections::HashSet<BookmarkId> =
            self.ancestors(parent.as_str()).into_iter().collect();
        above.insert(parent.clone());
        let mut seen_picked: std::collections::HashSet<&BookmarkId> =
            std::collections::HashSet::new();
        let picked: Vec<BookmarkId> = ids
            .iter()
            .filter(|id| {
                self.nodes.get(*id).and_then(BookmarkNode::parent).is_some()
                    && !above.contains(*id)
                    && seen_picked.insert(*id)
            })
            .cloned()
            .collect();
        let picked_set: std::collections::HashSet<&BookmarkId> = picked.iter().collect();
        let moving: Vec<BookmarkId> = picked
            .iter()
            .filter(|id| {
                !self
                    .ancestors(id.as_str())
                    .iter()
                    .any(|a| picked_set.contains(a))
            })
            .cloned()
            .collect();
        if moving.is_empty() {
            return Ok(0);
        }
        for id in &moving {
            self.detach(id.as_str());
            let nodes = nodes_mut(&mut self.nodes);
            if let Some(node) = nodes.get_mut(id) {
                node.set_parent(parent.clone());
            }
        }
        let nodes = nodes_mut(&mut self.nodes);
        if let Some(BookmarkNode::Folder { children, .. }) = nodes.get_mut(parent) {
            let at = index.unwrap_or(children.len()).min(children.len());
            for (offset, id) in moving.iter().enumerate() {
                children.insert(at + offset, id.clone());
            }
        }
        Ok(moving.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tree() -> BookmarkTree {
        let nodes: Vec<BookmarkNode> = serde_json::from_value(json!([
            {"kind": "folder", "id": "bar@default", "parentId": null, "title": "Bookmarks Bar", "children": ["a", "b", "ghost"], "addedAt": 1795525598667u64},
            {"kind": "url", "id": "a", "parentId": "bar@default", "title": "A", "url": "https://a.example/", "favicon": null, "addedAt": 1},
            {"kind": "folder", "id": "b", "parentId": "bar@default", "title": "B", "children": ["c"], "addedAt": 2},
            {"kind": "url", "id": "c", "parentId": "b", "title": "C", "url": "https://c.example/", "favicon": null, "addedAt": 3}
        ]))
        .unwrap();
        BookmarkTree::from_nodes("", nodes, 0)
    }

    #[test]
    fn cache_rows_round_trip_and_dangling_children_are_dropped() {
        let t = tree();
        assert_eq!(
            t.children("bar@default")
                .iter()
                .map(BookmarkId::as_str)
                .collect::<Vec<_>>(),
            vec!["a", "b"]
        );
        assert!(t.get("other@default").is_some());
        let value = t.to_value();
        let back: Vec<BookmarkNode> = serde_json::from_value(value).unwrap();
        assert_eq!(back.len(), t.len());
        assert_eq!(t.rows().count(), 2);
    }

    #[test]
    fn moves_refuse_cycles_and_roots() {
        let mut t = tree();
        assert_eq!(
            t.move_node("b", &BookmarkId::new("c"), None),
            Err(BookmarkError::NotAFolder)
        );
        assert_eq!(
            t.move_node("b", &BookmarkId::new("b"), None),
            Err(BookmarkError::Cycle)
        );
        assert_eq!(
            t.move_node("bar@default", &t.other(), None),
            Err(BookmarkError::Root)
        );
        let other = t.other();
        t.move_node("a", &other, Some(0)).unwrap();
        assert_eq!(t.children("other@default"), &[BookmarkId::new("a")]);
        assert_eq!(t.get("a").unwrap().parent(), Some(&other));
        assert_eq!(t.remove("b"), Ok(2));
        assert_eq!(t.remove("bar@default"), Err(BookmarkError::Root));
        assert_eq!(t.remove("zzz"), Err(BookmarkError::Missing));
    }

    #[test]
    fn adds_and_imports_into_folders() {
        let mut t = tree();
        let ids = IdGen::with_launch("t");
        let bar = t.bar();
        let folder = t.add_folder(&ids, &bar, Some(0), "New", 5).unwrap();
        let link = t
            .add_url(&ids, &folder, None, "Rust", "https://rust-lang.org/", 6)
            .unwrap();
        assert_eq!(t.children(folder.as_str()), &[link]);
        assert_eq!(
            t.add_url(&ids, &BookmarkId::new("a"), None, "x", "y", 0),
            Err(BookmarkError::NotAFolder)
        );
        let imported = ardia_import_core::BookmarkNode::folder(
            "Imported",
            vec![
                ardia_import_core::BookmarkNode::link("One", "https://one.example/", Some(1000.0)),
                ardia_import_core::BookmarkNode::link("Evil", "javascript:alert(1)", None),
                ardia_import_core::BookmarkNode::folder(
                    "Sub",
                    vec![ardia_import_core::BookmarkNode::link(
                        "Two",
                        "https://two.example/",
                        None,
                    )],
                    None,
                ),
            ],
            None,
        );
        let other = t.other();
        assert_eq!(t.import(&ids, &other, &imported, 9), Ok(3));
        assert!(t.find_url("https://two.example/").is_some());
        assert!(t.find_url("javascript:alert(1)").is_none());
        t.rename("a", "Renamed").unwrap();
        assert_eq!(t.get("a").unwrap().title(), "Renamed");
    }

    #[test]
    fn newly_created_bookmarks_and_folders_use_lowercase_uuids() {
        let mut t = BookmarkTree::new("", 1);
        let ids = IdGen::with_launch("uuid-check");
        let bar = t.bar();
        let folder = t.add_folder(&ids, &bar, None, "Work", 2).unwrap();
        let link = t
            .add_url(&ids, &folder, None, "Docs", "https://docs.example/", 3)
            .unwrap();
        assert!(is_bookmark_uuid(folder.as_str()));
        assert!(is_bookmark_uuid(link.as_str()));
        assert_ne!(folder, link);
        assert_eq!(
            bookmark_uuid_for("bm-1"),
            "de8f26f1-cf94-4896-bcf5-f260fa6f106a"
        );
    }

    #[test]
    fn without_pending_engine_shares_nodes_arc_and_clears_matching_ids() {
        let mut t = BookmarkTree::new("", 1);
        let ids = IdGen::with_launch("pending-share");
        let bar = t.bar();
        let a = t
            .add_url(&ids, &bar, None, "A", "https://a.example/", 2)
            .unwrap();
        let b = t
            .add_url(&ids, &bar, None, "B", "https://b.example/", 3)
            .unwrap();
        assert!(t.is_pending_engine(a.as_str()));
        assert!(t.is_pending_engine(b.as_str()));
        let cleaned = t.without_pending_engine(|id| id == &a);
        assert!(std::sync::Arc::ptr_eq(&t.nodes, &cleaned.nodes));
        assert_eq!(t, cleaned);
        assert!(!cleaned.is_pending_engine(a.as_str()));
        assert!(cleaned.is_pending_engine(b.as_str()));
        assert!(t.is_pending_engine(a.as_str()));

        let mut shared = cleaned.clone();
        let removed = RemovedBookmarks {
            nodes: vec![BookmarkNode::Url {
                id: BookmarkId::new("missing-restore"),
                parent_id: BookmarkId::new("gone-folder"),
                title: "Gone".into(),
                url: "https://gone.example/".into(),
                favicon: None,
                added_at: 4,
                sync_key: None,
            }],
            places: vec![BookmarkPlace {
                id: BookmarkId::new("missing-restore"),
                parent: BookmarkId::new("gone-folder"),
                index: 0,
            }],
        };
        assert_eq!(shared.restore_removed(&removed), 0);
        assert!(std::sync::Arc::ptr_eq(&shared.nodes, &cleaned.nodes));
    }

    #[test]
    fn find_url_cache_does_not_force_cow_clone_on_subsequent_edits() {
        let mut t = BookmarkTree::new("", 1);
        let ids = IdGen::with_launch("cache-cow");
        let bar = t.bar();
        let a = t
            .add_url(&ids, &bar, None, "A", "https://a.example/", 2)
            .unwrap();
        assert_eq!(
            t.find_url("https://a.example/").map(BookmarkNode::id),
            Some(&a)
        );
        let ptr_before = std::sync::Arc::as_ptr(&t.nodes);
        t.rename(a.as_str(), "A2").unwrap();
        assert_eq!(std::sync::Arc::as_ptr(&t.nodes), ptr_before);
        assert_eq!(
            t.find_url("https://a.example/").map(BookmarkNode::id),
            Some(&a)
        );
        t.set_url(a.as_str(), "https://a2.example/").unwrap();
        assert_eq!(std::sync::Arc::as_ptr(&t.nodes), ptr_before);
        assert!(t.find_url("https://a.example/").is_none());
        assert_eq!(
            t.find_url("https://a2.example/").map(BookmarkNode::id),
            Some(&a)
        );
    }

    #[test]
    fn find_url_cache_does_not_retain_strong_arc_across_threads() {
        let mut t = BookmarkTree::new("", 1);
        let ids = IdGen::with_launch("cache-xthread");
        let bar = t.bar();
        let a = t
            .add_url(&ids, &bar, None, "A", "https://a.example/", 2)
            .unwrap();
        let (to_worker, from_main) = std::sync::mpsc::channel::<BookmarkTree>();
        let (to_main, from_worker) = std::sync::mpsc::channel::<BookmarkTree>();
        let a_worker = a.clone();
        let worker = std::thread::spawn(move || {
            let first = from_main.recv().unwrap();
            assert_eq!(
                first.find_url("https://a.example/").map(BookmarkNode::id),
                Some(&a_worker)
            );
            to_main.send(first).unwrap();
            let second = from_main.recv().unwrap();
            assert!(second.find_url("https://a.example/").is_none());
            assert_eq!(
                second.find_url("https://a2.example/").map(BookmarkNode::id),
                Some(&a_worker)
            );
            to_main.send(second).unwrap();
        });
        to_worker.send(t).unwrap();
        let mut returned = from_worker.recv().unwrap();
        assert_eq!(std::sync::Arc::strong_count(&returned.nodes), 1);
        returned.set_url(a.as_str(), "https://a2.example/").unwrap();
        to_worker.send(returned).unwrap();
        let final_tree = from_worker.recv().unwrap();
        worker.join().unwrap();
        assert_eq!(
            final_tree
                .find_url("https://a2.example/")
                .map(BookmarkNode::id),
            Some(&a)
        );
    }
}
