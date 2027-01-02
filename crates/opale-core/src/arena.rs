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
    // 尾部收缩回收槽位后提高新建槽位的起始代际基准, 防止曾被裁剪索引上的旧 NodeId 发生 ABA 碰撞.
    base_gen: u32,
}

impl<T> Arena<T> {
    pub(crate) const fn new() -> Self {
        Self {
            entries: Vec::new(),
            free_head: None,
            len: 0,
            base_gen: 1,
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
            let generation = self.base_gen;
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

    pub(crate) fn capacity(&self) -> usize {
        self.entries.capacity()
    }

    /// Pop trailing vacant slots without breaking generational safety and shrink
    /// excessive backing capacity.
    pub(crate) fn compact_tail(&mut self) {
        let mut popped = false;
        if self.base_gen < u32::MAX {
            while let Some(Entry::Vacant { generation, .. }) = self.entries.last() {
                let gen_val = *generation;
                if gen_val == u32::MAX {
                    break;
                }
                self.entries.pop();
                self.base_gen = self.base_gen.max(gen_val);
                popped = true;
            }
        }

        if popped {
            // 仅在实际裁掉尾部空槽时重建空闲链表, 稳态无空尾时为 O(1) 短路.
            self.free_head = None;
            for (idx, entry) in self.entries.iter_mut().enumerate().rev() {
                if let Entry::Vacant { next_free, .. } = entry {
                    *next_free = self.free_head;
                    self.free_head = Some(idx as u32);
                }
            }
        }

        let threshold = self.entries.len().saturating_mul(2).max(64);
        if self.entries.capacity() > threshold {
            self.entries.shrink_to_fit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_tail_reclaims_capacity_and_rejects_stale_ids() {
        let mut arena = Arena::new();
        let root = arena.insert(0usize);
        let mut temp = Vec::new();
        for i in 1..=256 {
            temp.push(arena.insert(i));
        }
        let peak_cap = arena.capacity();
        assert!(peak_cap >= 257);

        for &id in &temp {
            assert!(arena.remove(id).is_some());
        }
        arena.compact_tail();

        assert_eq!(arena.len(), 1);
        assert!(arena.capacity() < peak_cap);
        assert_eq!(arena.get(root), Some(&0));

        // 复用被裁掉的索引时, 新代际号必须严格大于旧 NodeId, 杜绝 ABA.
        let reused = arena.insert(999);
        assert_eq!(reused.index(), temp[0].index());
        assert_ne!(reused.generation(), temp[0].generation());
        assert_eq!(arena.get(temp[0]), None);
        assert_eq!(arena.get(reused), Some(&999));
    }
}
