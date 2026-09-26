//! Per-reader delivery: each reader of a subscription has a queue of unread
//! items that coalesces events by id, plus a direct slot for the waiting reader.

use std::collections::HashMap;
use std::task::Waker;

use fava_events::EventRecord;
use imbl::OrdMap;
use nostr::prelude::EventId;

use crate::results::Item;

pub(crate) struct ReaderState {
    pub(crate) queue: ReaderQueue,
    pub(crate) accepts_ephemeral: bool,
    pub(crate) direct: Option<Item>,
    pub(crate) waker: Option<Waker>,
}

#[derive(Default)]
pub(crate) struct ReaderSlab {
    pub(crate) slots: Vec<Option<ReaderState>>,
    free: Vec<usize>,
    len: usize,
}

impl ReaderSlab {
    pub(crate) fn insert(&mut self, reader: ReaderState) -> usize {
        let index = if let Some(index) = self.free.pop() {
            self.slots[index] = Some(reader);
            index
        } else {
            self.slots.push(Some(reader));
            self.slots.len() - 1
        };
        self.len += 1;
        index
    }

    pub(crate) fn get_mut(&mut self, id: usize) -> Option<&mut ReaderState> {
        self.slots.get_mut(id)?.as_mut()
    }

    pub(crate) fn remove(&mut self, id: usize) -> Option<ReaderState> {
        let reader = self.slots.get_mut(id)?.take()?;
        self.free.push(id);
        self.len -= 1;
        Some(reader)
    }

    #[cfg(test)]
    pub(crate) fn values(&self) -> impl Iterator<Item = &ReaderState> {
        self.slots.iter().filter_map(Option::as_ref)
    }

    pub(crate) fn values_mut(&mut self) -> impl Iterator<Item = &mut ReaderState> {
        self.slots.iter_mut().filter_map(Option::as_mut)
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }
}

#[cfg(test)]
impl std::ops::Index<&usize> for ReaderSlab {
    type Output = ReaderState;

    fn index(&self, id: &usize) -> &Self::Output {
        self.slots[*id].as_ref().expect("reader is present")
    }
}

impl ReaderState {
    pub(crate) fn push(
        &mut self,
        item: Item,
        tracks_view: bool,
        advance_view: bool,
    ) -> Option<Waker> {
        if self.waker.is_some() && self.queue.len == 0 && self.direct.is_none() {
            if advance_view {
                self.queue.apply_to_view(&item, tracks_view);
            }
            self.direct = Some(item);
            self.waker.take()
        } else {
            self.queue.push(item, tracks_view);
            None
        }
    }
}

pub(crate) fn wake_all(wakers: Vec<Waker>) {
    for waker in wakers {
        waker.wake();
    }
}

pub(crate) struct QueueEntry {
    pub(crate) item: Item,
    previous: Option<usize>,
    next: Option<usize>,
    tracks_view: bool,
    was_in_view: bool,
}

#[derive(Default)]
pub(crate) struct ReaderQueue {
    pub(crate) slots: Vec<Option<QueueEntry>>,
    pub(crate) free: Vec<usize>,
    head: Option<usize>,
    tail: Option<usize>,
    pub(crate) len: usize,
    pub(crate) unread: HashMap<EventId, usize>,
    pub(crate) view: OrdMap<EventId, EventRecord>,
    /// Core-owned queues advance `view` once after each sync batch. Standalone
    /// queue tests use the default lazy mode and advance it on each pop.
    pub(crate) eager_view: bool,
}

impl ReaderQueue {
    pub(crate) fn eager() -> Self {
        Self {
            eager_view: true,
            ..Self::default()
        }
    }

    pub(crate) fn apply_to_view(&mut self, item: &Item, tracks_view: bool) {
        if !tracks_view {
            return;
        }
        match item {
            Item::Event(event) => {
                self.view.insert(event.event().id, event.clone());
            }
            Item::Removed(id) => {
                self.view.remove(id);
            }
            _ => {}
        }
    }

    pub(crate) fn push(&mut self, item: Item, tracks_view: bool) {
        let event_id = match &item {
            Item::Event(event) => Some(event.event().id),
            Item::Removed(id) => Some(*id),
            _ => None,
        };
        if let Some(id) = event_id
            && tracks_view
        {
            if let Some(key) = self.unread.get(&id).copied() {
                let was_in_view = self.slots[key]
                    .as_ref()
                    .expect("unread index points to a queue entry")
                    .was_in_view;
                match item {
                    Item::Event(_) => {
                        self.slots[key]
                            .as_mut()
                            .expect("unread index points to a queue entry")
                            .item = item;
                    }
                    Item::Removed(_) if was_in_view => {
                        self.slots[key]
                            .as_mut()
                            .expect("unread index points to a queue entry")
                            .item = item;
                    }
                    Item::Removed(_) => {
                        self.remove(key);
                    }
                    _ => unreachable!(),
                }
                return;
            }
            if matches!(item, Item::Removed(_)) && !self.view.contains_key(&id) {
                return;
            }
        }
        let was_in_view = event_id.is_some_and(|id| self.view.contains_key(&id));
        let key = self.allocate(QueueEntry {
            item,
            previous: self.tail,
            next: None,
            tracks_view,
            was_in_view,
        });
        if let Some(tail) = self.tail {
            self.slots[tail]
                .as_mut()
                .expect("queue tail is occupied")
                .next = Some(key);
        } else {
            self.head = Some(key);
        }
        self.tail = Some(key);
        if let Some(id) = event_id
            && tracks_view
        {
            self.unread.insert(id, key);
        }
    }

    fn allocate(&mut self, entry: QueueEntry) -> usize {
        self.len += 1;
        if let Some(key) = self.free.pop() {
            self.slots[key] = Some(entry);
            key
        } else {
            self.slots.push(Some(entry));
            self.slots.len() - 1
        }
    }

    fn remove(&mut self, key: usize) -> QueueEntry {
        let entry = self.slots[key].take().expect("queue entry is occupied");
        if let Some(previous) = entry.previous {
            self.slots[previous]
                .as_mut()
                .expect("previous queue entry is occupied")
                .next = entry.next;
        } else {
            self.head = entry.next;
        }
        if let Some(next) = entry.next {
            self.slots[next]
                .as_mut()
                .expect("next queue entry is occupied")
                .previous = entry.previous;
        } else {
            self.tail = entry.previous;
        }
        if let Item::Event(event) = &entry.item
            && entry.tracks_view
        {
            self.unread.remove(&event.event().id);
        }
        if let Item::Removed(id) = &entry.item
            && entry.tracks_view
        {
            self.unread.remove(id);
        }
        self.free.push(key);
        self.len -= 1;
        entry
    }

    pub(crate) fn pop(&mut self) -> Option<Item> {
        let key = self.head?;
        let entry = self.remove(key);
        if !self.eager_view {
            self.apply_to_view(&entry.item, entry.tracks_view);
        }
        self.shrink_if_needed();
        Some(entry.item)
    }

    pub(crate) fn take_all(&mut self) -> Vec<Item> {
        let mut items = Vec::with_capacity(self.len);
        while let Some(key) = self.head {
            let entry = self.remove(key);
            if !self.eager_view {
                self.apply_to_view(&entry.item, entry.tracks_view);
            }
            items.push(entry.item);
        }
        self.shrink_if_needed();
        items
    }

    fn shrink_if_needed(&mut self) {
        if self.len == 0 {
            // Keep a small empty slab reusable. The common stream shape is one
            // queued item followed by one pop; discarding that allocation here
            // made every subsequent delivery allocate once per reader.
            if self.slots.capacity() > 4 {
                self.slots = vec![None];
                self.free = vec![0];
            }
            // The unread index can otherwise retain its peak stalled-reader
            // table after the queue has drained (hundreds of KiB per reader at
            // 5,000 items). Keep only the small reusable allowance promised by
            // the queue-storage contract.
            if self.unread.capacity() > 4 {
                self.unread.shrink_to(4);
            }
            return;
        }
        if self.slots.capacity() <= self.len.saturating_mul(4) {
            return;
        }
        let mut rebuilt = ReaderQueue {
            slots: Vec::with_capacity(self.len.saturating_mul(2)),
            view: self.view.clone(),
            eager_view: self.eager_view,
            ..ReaderQueue::default()
        };
        let mut key = self.head;
        while let Some(current) = key {
            let mut entry = self.slots[current]
                .take()
                .expect("linked queue entry is occupied");
            key = entry.next;
            entry.previous = rebuilt.tail;
            entry.next = None;
            let event_id = match &entry.item {
                Item::Event(event) => Some(event.event().id),
                Item::Removed(id) => Some(*id),
                _ => None,
            };
            let tracks_view = entry.tracks_view;
            let next_key = rebuilt.allocate(entry);
            if let Some(tail) = rebuilt.tail {
                rebuilt.slots[tail]
                    .as_mut()
                    .expect("rebuilt queue tail is occupied")
                    .next = Some(next_key);
            } else {
                rebuilt.head = Some(next_key);
            }
            rebuilt.tail = Some(next_key);
            if let Some(id) = event_id
                && tracks_view
            {
                rebuilt.unread.insert(id, next_key);
            }
        }
        *self = rebuilt;
    }
}
