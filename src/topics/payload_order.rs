use super::NodeId;

#[derive(Clone, Copy, Default)]
struct Links {
    previous: NodeId,
    next: NodeId,
}

/// Orders resident payloads by arrival. Topic IDs are stable until the
/// store is cleared, so a topic can move to the tail in constant time.
/// The root ID (zero) marks either end of the list.
#[derive(Default)]
pub(super) struct PayloadOrder {
    oldest: NodeId,
    newest: NodeId,
    links: Vec<Links>,
}

impl PayloadOrder {
    pub(super) fn append(&mut self, id: NodeId) {
        let index = id as usize;
        if self.links.len() <= index {
            self.links.resize(index + 1, Links::default());
        }
        self.links[index] = Links {
            previous: self.newest,
            next: 0,
        };
        if self.newest == 0 {
            self.oldest = id;
        } else {
            self.links[self.newest as usize].next = id;
        }
        self.newest = id;
    }

    pub(super) fn remove(&mut self, id: NodeId) {
        let links = std::mem::take(&mut self.links[id as usize]);
        if links.previous == 0 {
            debug_assert_eq!(self.oldest, id);
            self.oldest = links.next;
        } else {
            self.links[links.previous as usize].next = links.next;
        }
        if links.next == 0 {
            debug_assert_eq!(self.newest, id);
            self.newest = links.previous;
        } else {
            self.links[links.next as usize].previous = links.previous;
        }
    }

    pub(super) fn pop_oldest(&mut self) -> Option<NodeId> {
        let id = self.oldest;
        if id == 0 {
            return None;
        }
        self.remove(id);
        Some(id)
    }
}
