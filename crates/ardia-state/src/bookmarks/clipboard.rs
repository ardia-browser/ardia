use super::*;

type CopiedBookmarkIds = (Vec<BookmarkId>, Vec<(BookmarkId, BookmarkId)>);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemovedBookmarks {
    pub nodes: Vec<BookmarkNode>,
    pub places: Vec<BookmarkPlace>,
    pub looks: Vec<(BookmarkId, crate::groups::FolderLook)>,
}

impl RemovedBookmarks {
    pub fn height(&self) -> usize {
        let by_id: std::collections::HashMap<&BookmarkId, &BookmarkNode> =
            self.nodes.iter().map(|n| (n.id(), n)).collect();
        self.places
            .iter()
            .map(|place| subtree_height(&by_id, &place.id, 0))
            .max()
            .unwrap_or(0)
    }

    pub fn has_folders(&self) -> bool {
        self.nodes
            .iter()
            .any(|n| matches!(n, BookmarkNode::Folder { .. }))
    }
}

fn subtree_height(
    by_id: &std::collections::HashMap<&BookmarkId, &BookmarkNode>,
    id: &BookmarkId,
    depth: usize,
) -> usize {
    match by_id.get(id) {
        Some(BookmarkNode::Folder { children, .. }) if depth <= MAX_BOOKMARK_DEPTH => children
            .iter()
            .map(|c| 1 + subtree_height(by_id, c, depth + 1))
            .max()
            .unwrap_or(0),
        _ => 0,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BookmarkClipboard {
    Copy(RemovedBookmarks),
    Cut {
        profile: ProfileId,
        ids: Vec<BookmarkId>,
    },
}

impl BookmarkTree {
    fn require_folder(&self, parent: &BookmarkId) -> Result<(), BookmarkError> {
        match self.nodes.get(parent) {
            Some(BookmarkNode::Folder { .. }) => Ok(()),
            Some(_) => Err(BookmarkError::NotAFolder),
            None => Err(BookmarkError::Missing),
        }
    }

    fn copy_subtree(
        &mut self,
        ids: &IdGen,
        by_id: &std::collections::HashMap<&BookmarkId, &BookmarkNode>,
        from: &BookmarkId,
        parent: &BookmarkId,
        copies: &mut Vec<(BookmarkId, BookmarkId)>,
    ) -> Option<BookmarkId> {
        let node = by_id.get(from)?;
        let id = self.next_uuid(
            ids,
            if matches!(node, BookmarkNode::Folder { .. }) {
                "bf"
            } else {
                "bm"
            },
        );
        copies.push((from.clone(), id.clone()));
        let copy = match node {
            BookmarkNode::Url {
                title,
                url,
                favicon,
                added_at,
                ..
            } => BookmarkNode::Url {
                id: id.clone(),
                parent_id: parent.clone(),
                title: title.clone(),
                url: url.clone(),
                favicon: favicon.clone(),
                added_at: *added_at,
                sync_key: None,
            },
            BookmarkNode::Folder {
                title,
                children,
                added_at,
                ..
            } => {
                let kids = children
                    .iter()
                    .filter_map(|c| self.copy_subtree(ids, by_id, c, &id, copies))
                    .collect();
                BookmarkNode::Folder {
                    id: id.clone(),
                    parent_id: Some(parent.clone()),
                    title: title.clone(),
                    children: kids,
                    added_at: *added_at,
                    sync_key: None,
                }
            }
        };
        self.nodes_mut().insert(id.clone(), copy);
        self.pending_engine.insert(id.clone());
        Some(id)
    }

    fn place_children(&mut self, parent: &BookmarkId, index: Option<usize>, ids: &[BookmarkId]) {
        let nodes = self.nodes_mut();
        if let Some(BookmarkNode::Folder { children, .. }) = nodes.get_mut(parent) {
            let at = index.unwrap_or(children.len()).min(children.len());
            for (offset, id) in ids.iter().enumerate() {
                children.insert(at + offset, id.clone());
            }
        }
    }

    pub fn add_copies(
        &mut self,
        ids: &IdGen,
        parent: &BookmarkId,
        index: Option<usize>,
        removed: &RemovedBookmarks,
    ) -> Result<CopiedBookmarkIds, BookmarkError> {
        self.require_folder(parent)?;
        let by_id: std::collections::HashMap<&BookmarkId, &BookmarkNode> =
            removed.nodes.iter().map(|n| (n.id(), n)).collect();
        let mut made = Vec::with_capacity(removed.places.len());
        let mut copies = Vec::with_capacity(removed.nodes.len());
        for place in &removed.places {
            if let Some(id) = self.copy_subtree(ids, &by_id, &place.id, parent, &mut copies) {
                made.push(id);
            }
        }
        self.place_children(parent, index, &made);
        Ok((made, copies))
    }

    pub fn adopt(
        &mut self,
        removed: &RemovedBookmarks,
        parent: &BookmarkId,
        index: Option<usize>,
    ) -> Result<Vec<BookmarkId>, BookmarkError> {
        self.require_folder(parent)?;
        if removed
            .nodes
            .iter()
            .any(|n| self.nodes.contains_key(n.id()))
        {
            return Err(BookmarkError::Missing);
        }
        let tops: std::collections::HashSet<&BookmarkId> =
            removed.places.iter().map(|p| &p.id).collect();
        let mut added = Vec::with_capacity(removed.nodes.len());
        let nodes = self.nodes_mut();
        for node in &removed.nodes {
            let mut node = node.clone();
            if tops.contains(node.id()) {
                node.set_parent(parent.clone());
            }
            let id = node.id().clone();
            nodes.insert(id.clone(), node);
            added.push(id);
        }
        self.pending_engine.extend(added);
        let placed: Vec<BookmarkId> = removed.places.iter().map(|p| p.id.clone()).collect();
        self.place_children(parent, index, &placed);
        Ok(placed)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BookmarkClipboardCommand {
    Copy {
        profile: ProfileId,
        ids: Vec<BookmarkId>,
    },
    Cut {
        profile: ProfileId,
        ids: Vec<BookmarkId>,
    },
    Paste {
        profile: ProfileId,
        parent: Option<BookmarkId>,
        index: Option<usize>,
    },
}
