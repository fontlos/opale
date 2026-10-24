//! Zero-dependency generational arena for safe `Copy` reactive handles.

/// A generational slot identifier preventing ABA / use-after-dispose bugs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct SlotKey {
    index: u32,
    generation: u32,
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

/// A compact generational arena that recycles freed slots while invalidating old keys.
pub(crate) struct Arena<T> {
    entries: Vec<Entry<T>>,
    free_head: Option<u32>,
    len: usize,
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Arena<T> {
    pub(crate) const fn new() -> Self {
        Self {
            entries: Vec::new(),
            free_head: None,
            len: 0,
        }
    }

    pub(crate) fn insert(&mut self, value: T) -> SlotKey {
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
                    SlotKey { index, generation }
                }
                Entry::Occupied { .. } => {
                    unreachable!("free list must only point to vacant entries");
                }
            }
        } else {
            let index = u32::try_from(self.entries.len()).unwrap_or_else(|_| {
                panic!("reactive arena capacity exceeded u32::MAX entries");
            });
            let generation = 1;
            self.entries.push(Entry::Occupied { generation, value });
            SlotKey { index, generation }
        }
    }

    pub(crate) fn get(&self, key: SlotKey) -> Option<&T> {
        match self.entries.get(key.index as usize)? {
            Entry::Occupied { generation, value } if *generation == key.generation => Some(value),
            _ => None,
        }
    }

    pub(crate) fn get_mut(&mut self, key: SlotKey) -> Option<&mut T> {
        match self.entries.get_mut(key.index as usize)? {
            Entry::Occupied { generation, value } if *generation == key.generation => Some(value),
            _ => None,
        }
    }

    pub(crate) fn remove(&mut self, key: SlotKey) -> Option<T> {
        let entry = self.entries.get_mut(key.index as usize)?;
        match *entry {
            Entry::Occupied { generation, .. } if generation == key.generation => {
                // 推进代际号 (跳过 0), 保证复用槽位后旧 key 永远失效.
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
                self.free_head = Some(key.index);
                self.len -= 1;
                match old {
                    Entry::Occupied { value, .. } => Some(value),
                    Entry::Vacant { .. } => unreachable!("entry was verified occupied"),
                }
            }
            _ => None,
        }
    }

    pub(crate) fn contains(&self, key: SlotKey) -> bool {
        self.get(key).is_some()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.len
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recycled_slot_invalidates_previous_generation_key() {
        let mut arena = Arena::new();
        let first = arena.insert("alpha");
        assert_eq!(arena.get(first), Some(&"alpha"));
        assert_eq!(arena.remove(first), Some("alpha"));
        assert!(!arena.contains(first));

        let second = arena.insert("beta");
        assert_eq!(first.index, second.index);
        assert_ne!(first.generation, second.generation);
        assert_eq!(arena.get(first), None);
        assert_eq!(arena.get(second), Some(&"beta"));
        assert_eq!(arena.len(), 1);
    }
}
