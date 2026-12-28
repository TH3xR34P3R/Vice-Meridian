//! Incremental span publication. Each live copy has a dense slot. The
//! immutable pass snapshot owns its shadows and never borrows the heap.
//! Sharing keeps earlier readers valid by copying only pages we touch.

use std::sync::Arc;

type Item<T> = (Arc<T>, u64, u64);
const PAGE: usize = 128;

pub(super) struct Snapshot<T> {
    pages: Vec<Arc<Vec<Item<T>>>>,
    len: usize,
    width: usize,
}

impl<T> Clone for Snapshot<T> {
    fn clone(&self) -> Self {
        Self { pages: self.pages.clone(), len: self.len, width: self.width }
    }
}

impl<T> Snapshot<T> {
    pub(super) fn new(shared: bool, size: usize) -> Self {
        let width = if shared { PAGE } else { usize::MAX };
        let mut pages = Vec::with_capacity(size.div_ceil(width));
        if size > 0 {
            pages.push(Arc::new(Vec::with_capacity(width.min(size))));
        }
        Self { pages, len: 0, width }
    }

    pub(super) fn len(&self) -> usize {
        self.len
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &Item<T>> {
        self.pages.iter().flat_map(|p| p.iter())
    }

    pub(super) fn push(&mut self, item: Item<T>) -> usize {
        let index = self.len;
        if self.pages.last().is_none_or(|p| p.len() == self.width) {
            self.pages.push(Arc::new(Vec::with_capacity(self.width.min(PAGE))));
        }
        Arc::make_mut(self.pages.last_mut().unwrap()).push(item);
        self.len += 1;
        index
    }

    fn at_mut(&mut self, index: usize) -> &mut Item<T> {
        &mut Arc::make_mut(&mut self.pages[index / self.width])[index % self.width]
    }

    pub(super) fn resize(&mut self, index: usize, lo: u64, hi: u64) {
        let item = self.at_mut(index);
        item.1 = lo;
        item.2 = hi;
    }

    /// Return the key whose dense position changed.
    pub(super) fn remove(&mut self, index: usize) -> Option<usize> {
        let page = Arc::make_mut(self.pages.last_mut().unwrap());
        let last = page.pop().unwrap();
        if page.is_empty() {
            self.pages.pop();
        }
        self.len -= 1;
        if index == self.len {
            return None;
        }
        let key = Arc::as_ptr(&last.0) as usize;
        *self.at_mut(index) = last;
        Some(key)
    }
}

impl<T> std::ops::Index<usize> for Snapshot<T> {
    type Output = Item<T>;
    fn index(&self, index: usize) -> &Self::Output {
        &self.pages[index / self.width][index % self.width]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_pages_preserve_old_ranges_and_swapped_resources() {
        let mut live = Snapshot::new(true, 2 * PAGE + 1);
        for i in 0..=2 * PAGE {
            live.push((Arc::new(i), 1, 2));
        }
        let last = Arc::as_ptr(&live[2 * PAGE].0) as usize;
        let before = live.clone();
        live.resize(4, 5, 8);
        assert!(Arc::ptr_eq(&live.pages[1], &before.pages[1]));
        assert!(!Arc::ptr_eq(&live.pages[0], &before.pages[0]));
        assert_eq!(before[4].1, 1);
        assert_eq!(live[4].1, 5);
        assert_eq!(live.remove(1), Some(last));
        assert_eq!(*live[1].0, 2 * PAGE);
        assert_eq!(*before[1].0, 1);
        assert_eq!(live.len(), 2 * PAGE);
        assert_eq!(live.push((Arc::new(333), 4, 5)), 2 * PAGE);
        assert_eq!(live.remove(2 * PAGE), None);
    }
}

