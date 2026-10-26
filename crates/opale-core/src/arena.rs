//! Generational arena storage for `UiTree` nodes.

/// A stable generational identifier for a node inside [`UiTree`](crate::UiTree).
///
/// Reusing a freed slot bumps its generation counter so stale `NodeId` values
/// never accidentally refer to newly inserted nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId {
    index: u32,
    generation: u32,
}

impl NodeId {
    /// Return the internal slot index (for diagnostics or dense tables).
    pub const fn index(self) -> usize {
        self.index as usize
    }

    /// Return the slot generation counter.
    pub const fn generation(self) -> u32 {
        self.generation
    }
}

enum Entry<T> {
    Occupied {
        generation: u32,
        value: T,
    },
    Vacant {
        generation: u32,
        next_free: Option<u32>,
    },
}

/// Zero-dependency generational arena backing `UiTree`.
pub(crate) struct Arena<T> {
    entries: Vec<Entry<T>>,
    free_head: Option<u32>,
    len: usize,
}

impl<T> Arena<T> {
    pub(crate) const fn new() -> Self {
        Self {
            entries: Vec::new(),
            free_head: None,
            len: 0,
        }
    }

    pub(crate) fn insert(&mut self, value: T) -> NodeId {
        self.len += 1;
        if let Some(index) = self.free_head {
            let slot = &mut self.entries[index as usize];
            match *slot {
                Entry::Vacant {
                    generation,
                    next_free,
                } => {
                    self.free_head = next_free;
                    *slot = Entry::Occupied { generation, value };
                    NodeId { index, generation }
                }
                Entry::Occupied { .. } => {
                    unreachable!("free list must only reference vacant entries");
                }
            }
        } else {
            let index = u32::try_from(self.entries.len()).unwrap_or_else(|_| {
                panic!("UiTree arena capacity exceeded u32::MAX nodes");
            });
            let generation = 1;
            self.entries.push(Entry::Occupied { generation, value });
            NodeId { index, generation }
        }
    }

    pub(crate) fn get(&self, id: NodeId) -> Option<&T> {
        match self.entries.get(id.index as usize)? {
            Entry::Occupied { generation, value } if *generation == id.generation => Some(value),
            _ => None,
        }
    }

    pub(crate) fn get_mut(&mut self, id: NodeId) -> Option<&mut T> {
        match self.entries.get_mut(id.index as usize)? {
            Entry::Occupied { generation, value } if *generation == id.generation => Some(value),
            _ => None,
        }
    }

    pub(crate) fn remove(&mut self, id: NodeId) -> Option<T> {
        let entry = self.entries.get_mut(id.index as usize)?;
        match *entry {
            Entry::Occupied { generation, .. } if generation == id.generation => {
                let mut next_gen = generation.wrapping_add(1);
                if next_gen == 0 {
                    next_gen = 1;
                }
                let old = std::mem::replace(
                    entry,
                    Entry::Vacant {
                        generation: next_gen,
                        next_free: self.free_head,
                    },
                );
                self.free_head = Some(id.index);
                self.len -= 1;
                match old {
                    Entry::Occupied { value, .. } => Some(value),
                    Entry::Vacant { .. } => unreachable!("entry was verified occupied"),
                }
            }
            _ => None,
        }
    }

    pub(crate) fn contains(&self, id: NodeId) -> bool {
        self.get(id).is_some()
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }
}
