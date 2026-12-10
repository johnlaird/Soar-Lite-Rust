//! Soar's doubly-linked lists (`insert_at_head_of_dll`, `remove_from_dll`, …) over arena
//! indices. A list is a `Head` (first, last); each element keeps a `Link` (prev, next) for each
//! list it can be on, reached through an accessor, so one element can sit on several lists as
//! in Soar (a right memory on its bucket, alpha memory and WME lists).

pub const NIL: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub prev: u32,
    pub next: u32,
}

impl Default for Link {
    fn default() -> Self {
        Link { prev: NIL, next: NIL }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    pub first: u32,
    pub last: u32,
}

impl Default for Head {
    fn default() -> Self {
        Head { first: NIL, last: NIL }
    }
}

impl Head {
    pub fn is_empty(&self) -> bool {
        self.first == NIL
    }
}

/// `links!(Name, Type, field)`: the list of `Type`s threaded through `field`.
#[macro_export]
macro_rules! links {
    ($n:ident, $t:ty, $f:ident) => {
        pub struct $n;
        impl $crate::kernel::list::Links<$t> for $n {
            #[inline]
            fn link(t: &$t) -> &$crate::kernel::list::Link {
                &t.$f
            }
            #[inline]
            fn link_mut(t: &mut $t) -> &mut $crate::kernel::list::Link {
                &mut t.$f
            }
        }
    };
}

/// Lists over the elements of one arena; `L` picks the element's link for this list.
pub trait Links<T> {
    fn link(t: &T) -> &Link;
    fn link_mut(t: &mut T) -> &mut Link;
}

/// `insert_at_head_of_dll`.
pub fn push_front<T, L: Links<T>>(arena: &mut [T], h: &mut Head, i: u32) {
    {
        let l = L::link_mut(&mut arena[i as usize]);
        l.prev = NIL;
        l.next = h.first;
    }
    if h.first != NIL {
        L::link_mut(&mut arena[h.first as usize]).prev = i;
    } else {
        h.last = i;
    }
    h.first = i;
}

/// `insert_at_tail_of_dll`.
pub fn push_back<T, L: Links<T>>(arena: &mut [T], h: &mut Head, i: u32) {
    {
        let l = L::link_mut(&mut arena[i as usize]);
        l.next = NIL;
        l.prev = h.last;
    }
    if h.last != NIL {
        L::link_mut(&mut arena[h.last as usize]).next = i;
    } else {
        h.first = i;
    }
    h.last = i;
}

/// Insert `i` just before `at`, which is on the list (`relink_to_right_mem`).
pub fn insert_before<T, L: Links<T>>(arena: &mut [T], h: &mut Head, at: u32, i: u32) {
    let prev = L::link(&arena[at as usize]).prev;
    {
        let l = L::link_mut(&mut arena[i as usize]);
        l.prev = prev;
        l.next = at;
    }
    L::link_mut(&mut arena[at as usize]).prev = i;
    if prev != NIL {
        L::link_mut(&mut arena[prev as usize]).next = i;
    } else {
        h.first = i;
    }
}

/// `remove_from_dll`.
pub fn remove<T, L: Links<T>>(arena: &mut [T], h: &mut Head, i: u32) {
    let Link { prev, next } = *L::link(&arena[i as usize]);
    if prev != NIL {
        L::link_mut(&mut arena[prev as usize]).next = next;
    } else {
        h.first = next;
    }
    if next != NIL {
        L::link_mut(&mut arena[next as usize]).prev = prev;
    } else {
        h.last = prev;
    }
    *L::link_mut(&mut arena[i as usize]) = Link::default();
}

/// The elements from first to last (a snapshot, so the list may change while it is used).
pub fn to_vec<T, L: Links<T>>(arena: &[T], h: &Head) -> Vec<u32> {
    let mut v = vec![];
    let mut i = h.first;
    while i != NIL {
        v.push(i);
        i = L::link(&arena[i as usize]).next;
    }
    v
}

/// An arena with a free list (Soar's memory pools): freed slots are reused, newest first.
#[derive(Clone, Debug)]
pub struct Arena<T> {
    pub items: Vec<T>,
    free: Vec<u32>,
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Arena { items: vec![], free: vec![] }
    }
}

impl<T> Arena<T> {
    pub fn alloc(&mut self, t: T) -> u32 {
        match self.free.pop() {
            Some(i) => {
                self.items[i as usize] = t;
                i
            }
            None => {
                self.items.push(t);
                (self.items.len() - 1) as u32
            }
        }
    }
    pub fn free_len(&self) -> usize {
        self.free.len()
    }
    pub fn free(&mut self, i: u32) {
        self.free.push(i);
    }
    /// Which slots hold live items (not on the free list).
    pub fn live_mask(&self) -> Vec<bool> {
        let mut m = vec![true; self.items.len()];
        for &i in &self.free {
            m[i as usize] = false;
        }
        m
    }
    #[inline]
    pub fn get(&self, i: u32) -> &T {
        &self.items[i as usize]
    }
    #[inline]
    pub fn get_mut(&mut self, i: u32) -> &mut T {
        &mut self.items[i as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct E {
        a: Link,
    }
    struct A;
    impl Links<E> for A {
        fn link(t: &E) -> &Link {
            &t.a
        }
        fn link_mut(t: &mut E) -> &mut Link {
            &mut t.a
        }
    }
    #[test]
    fn dll() {
        let mut v: Vec<E> = (0..4).map(|_| E::default()).collect();
        let mut h = Head::default();
        push_front::<E, A>(&mut v, &mut h, 0);
        push_front::<E, A>(&mut v, &mut h, 1);
        push_back::<E, A>(&mut v, &mut h, 2);
        assert_eq!(to_vec::<E, A>(&v, &h), vec![1, 0, 2]);
        insert_before::<E, A>(&mut v, &mut h, 1, 3);
        assert_eq!(to_vec::<E, A>(&v, &h), vec![3, 1, 0, 2]);
        remove::<E, A>(&mut v, &mut h, 3);
        remove::<E, A>(&mut v, &mut h, 0);
        assert_eq!(to_vec::<E, A>(&v, &h), vec![1, 2]);
        remove::<E, A>(&mut v, &mut h, 1);
        remove::<E, A>(&mut v, &mut h, 2);
        assert!(h.is_empty());
    }
}
