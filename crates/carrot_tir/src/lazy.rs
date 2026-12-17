//! A table whose entries are made when they are first read: the functions and signatures a program takes from a
//! library (`spec/ctlib.md`, CL12), of which it uses a few out of thousands.

use crate::FxHashMap;
use std::any::Any;
use std::cell::Cell;
use std::hash::{Hash, Hasher};
use std::ops::{Index, IndexMut};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

/// Making an entry runs its library's decoder, which is not thread-safe: it shares `Rc` state with the other tables of
/// the same library. While several threads read a program (the codegen units, issue #1483), every entry is made while
/// this lock is held, by one thread at a time. Reading an entry that is already made takes no lock, and neither does
/// making one while no other thread reads ([`SHARED`]), which is every phase but code generation. Taking the lock
/// *before* a cell starts its initialization (not inside it) keeps two threads from each holding one cell half-made
/// while waiting for the other's.
static LOADING: Mutex<()> = Mutex::new(());

/// How many [`ReadersGuard`]s are alive: while it is not zero, threads other than the one that made the guard may read
/// the tables.
static SHARED: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// How deep this thread is in making entries: a decoder that reads another lazy table takes the lock again.
    static LOAD_DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// Declares that other threads read the lazy tables until it is dropped: entries are made under the loading lock
/// meanwhile. Make it before starting the threads and drop it after joining them; the thread that makes it must not
/// change the tables in between.
pub struct ReadersGuard(());

/// Starts a [`ReadersGuard`].
pub fn shared_readers() -> ReadersGuard {
    SHARED.fetch_add(1, Ordering::SeqCst);
    ReadersGuard(())
}

impl Drop for ReadersGuard {
    fn drop(&mut self) {
        SHARED.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Holds [`LOADING`] for this thread until dropped, while other threads read; nested holds on the same thread are free.
struct LoadGuard {
    _held: Option<MutexGuard<'static, ()>>,
    counted: bool,
}

impl LoadGuard {
    fn take() -> LoadGuard {
        // The thread that started the readers, or the only one, makes entries without the lock. A reader thread starts
        // after the guard (`std::thread::scope` orders it), so it always sees the count.
        if SHARED.load(Ordering::Relaxed) == 0 {
            return LoadGuard { _held: None, counted: false };
        }
        let outermost = LOAD_DEPTH.with(|d| {
            d.set(d.get() + 1);
            d.get() == 1
        });
        LoadGuard {
            _held: outermost.then(|| LOADING.lock().unwrap_or_else(|poisoned| poisoned.into_inner())),
            counted: true,
        }
    }
}

impl Drop for LoadGuard {
    fn drop(&mut self) {
        if self.counted {
            LOAD_DEPTH.with(|d| d.set(d.get() - 1));
        }
    }
}

/// The value of `cell`, made by `make` (under [`LOADING`] while other threads read) when it is not made yet.
fn made_once<V>(cell: &OnceLock<V>, make: impl FnOnce() -> V) -> &V {
    if let Some(value) = cell.get() {
        return value;
    }
    let _guard = LoadGuard::take();
    cell.get_or_init(make)
}

/// Makes the entry at an index.
pub type Load<'a, T> = Rc<dyn Fn(usize) -> T + 'a>;

/// A vector whose first entries may still be in the library they come from. Reading one by index makes it; adding and
/// changing entries works as on a `Vec`. [`LazyVec::iter`] makes every entry, and [`LazyVec::made`] visits the ones
/// something already asked for.
pub struct LazyVec<'a, T> {
    /// Boxed, so that an entry nothing reads takes one word.
    items: Vec<OnceLock<Box<T>>>,
    /// `None` when every entry was made as it was added.
    load: Option<Load<'a, T>>,
    /// What the entries that were never made were read from, so they can be written back as they were (CL12).
    origin: Option<Rc<dyn Any>>,
}

/// One value that may still be in the library it comes from. Reading it makes it. Copies of a `Lazy` share the value;
/// changing one copies it first (issue #1482: the query library's memo hands out a checked body without copying it).
#[derive(Clone)]
pub struct Lazy<T> {
    value: OnceLock<Arc<T>>,
    /// `None` when the value was made from the start.
    load: Option<Rc<dyn Fn() -> T>>,
    /// What the value was read from, while it is still encoded, so it can be written back as it was (CL12).
    origin: Option<Rc<dyn Any>>,
}

impl<T> Lazy<T> {
    /// A value `load` makes when it is first read.
    pub fn new(load: Rc<dyn Fn() -> T>) -> Self {
        Lazy { value: OnceLock::new(), load: Some(load), origin: None }
    }

    /// Whether something has read the value (or it never needed making).
    pub fn is_made(&self) -> bool {
        self.value.get().is_some()
    }

    /// The encoded value this one was read from, when it is still untouched ([`Lazy::with_origin`]).
    pub fn origin(&self) -> Option<&Rc<dyn Any>> {
        self.origin.as_ref()
    }

    /// Records what this value was read from, so an untouched value can be written back as the bytes it was.
    pub fn with_origin(mut self, origin: Rc<dyn Any>) -> Self {
        self.origin = Some(origin);
        self
    }

    fn make(&self) -> T {
        (self.load.as_ref().expect("a value that is not made has a loader"))()
    }
}

impl<T> From<T> for Lazy<T> {
    fn from(value: T) -> Self {
        Lazy { value: Arc::new(value).into(), load: None, origin: None }
    }
}

impl<T: Default> Default for Lazy<T> {
    fn default() -> Self {
        T::default().into()
    }
}

impl<T> std::ops::Deref for Lazy<T> {
    type Target = T;
    fn deref(&self) -> &T {
        made_once(&self.value, || Arc::new(self.make())).as_ref()
    }
}

impl<T: Clone> std::ops::DerefMut for Lazy<T> {
    fn deref_mut(&mut self) -> &mut T {
        if self.value.get().is_none() {
            let _guard = LoadGuard::take();
            self.value = Arc::new(self.make()).into();
        }
        Arc::make_mut(self.value.get_mut().expect("just made"))
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Lazy<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

/// A map whose first entries may still be in the library they come from: looking a key up makes its entry, and no
/// other. Entries are added and changed, never removed, and are kept in the order they were added.
#[derive(Clone)]
pub struct LazyMap<K, V> {
    /// Where the entry of each key is, by the key's hash. Keys that share a hash take the next free number.
    places: FxHashMap<u64, usize>,
    entries: LazyVec<'static, (K, V)>,
}

impl<K: Hash + Eq, V> LazyMap<K, V> {
    /// A map of `entries`, each under the hash in `hashes` ([`LazyMap::hashes`]).
    pub fn new(hashes: impl ExactSizeIterator<Item = u64>, entries: LazyVec<'static, (K, V)>) -> Self {
        let mut places = FxHashMap::with_capacity_and_hasher(hashes.len() + hashes.len() / 4, Default::default());
        places.extend(hashes.enumerate().map(|(i, hash)| (hash, i)));
        LazyMap { places, entries }
    }

    /// The number each entry is found by, and the entries.
    pub fn parts(&self) -> (Vec<u64>, &LazyVec<'static, (K, V)>) {
        let mut hashes = vec![0; self.entries.len()];
        for (&hash, &i) in &self.places {
            hashes[i] = hash;
        }
        (hashes, &self.entries)
    }

    /// Where `key` is, or the number it would take.
    fn find(&self, key: &K) -> Result<usize, u64> {
        let mut hasher = crate::FxHasher::default();
        key.hash(&mut hasher);
        let mut hash = hasher.finish();
        loop {
            match self.places.get(&hash) {
                Some(&i) if self.entries[i].0 == *key => return Ok(i),
                Some(_) => hash = hash.wrapping_add(1),
                None => return Err(hash),
            }
        }
    }

    pub fn get(&self, key: &K) -> Option<&V> {
        self.find(key).ok().map(|i| &self.entries[i].1)
    }

    pub fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        self.find(key).ok().map(|i| &mut self.entries[i].1)
    }

    pub fn contains_key(&self, key: &K) -> bool {
        self.find(key).is_ok()
    }

    /// Adds the entry, or replaces the one `key` has.
    pub fn insert(&mut self, key: K, value: V) {
        match self.find(&key) {
            Ok(i) => self.entries[i].1 = value,
            Err(hash) => {
                self.places.insert(hash, self.entries.len());
                self.entries.push((key, value));
            }
        }
    }

    /// The value of `key`, which is `value` when it had none.
    pub fn or_insert(&mut self, key: K, value: V) -> &mut V {
        let i = match self.find(&key) {
            Ok(i) => i,
            Err(hash) => {
                self.places.insert(hash, self.entries.len());
                self.entries.push((key, value));
                self.entries.len() - 1
            }
        };
        &mut self.entries[i].1
    }

    /// Every entry, in the order they were added. The ones not made yet are made.
    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.entries.iter().map(|(k, v)| (k, v))
    }
}

impl<K, V> Default for LazyMap<K, V> {
    fn default() -> Self {
        LazyMap { places: Default::default(), entries: Default::default() }
    }
}

impl<K: Hash + Eq, V> Index<&K> for LazyMap<K, V> {
    type Output = V;

    fn index(&self, key: &K) -> &V {
        self.get(key).expect("the key is in the map")
    }
}

impl<T> Default for LazyVec<'_, T> {
    fn default() -> Self {
        LazyVec { items: Vec::new(), load: None, origin: None }
    }
}

impl<'a, T> LazyVec<'a, T> {
    /// `len` entries, each made by `load` when it is first read.
    pub fn new(len: usize, load: Load<'a, T>) -> Self {
        // Room for what a program adds, so that its first entry does not move all of a library's.
        let mut items = Vec::with_capacity(len + len / 4);
        items.extend(std::iter::repeat_with(OnceLock::new).take(len));
        LazyVec { items, load: Some(load), origin: None }
    }

    /// The encoded table this one was read from, when it has one ([`LazyVec::with_origin`]).
    pub fn origin(&self) -> Option<&Rc<dyn Any>> {
        self.origin.as_ref()
    }

    /// Records what the entries not made yet were read from, so they can be written back as the bytes they were.
    pub fn with_origin(mut self, origin: Rc<dyn Any>) -> Self {
        self.origin = Some(origin);
        self
    }

    /// Whether entry `index` was made (or added) in this run. An entry that was not can be copied from its origin.
    pub fn is_made(&self, index: usize) -> bool {
        self.items.get(index).is_some_and(|item| item.get().is_some())
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn push(&mut self, item: T) {
        self.items.push(Box::new(item).into());
    }

    fn make(&self, index: usize) -> T {
        (self.load.as_ref().expect("an entry that is not made has a loader"))(index)
    }

    pub fn get(&self, index: usize) -> Option<&T> {
        self.items.get(index).map(|item| &**made_once(item, || self.make(index).into()))
    }

    /// Replaces the entry at `index`, which need not have been made.
    pub fn set(&mut self, index: usize, item: T) {
        self.items[index] = Box::new(item).into();
    }

    /// Every entry, in order. The ones not made yet are made.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &T> + DoubleEndedIterator + Clone {
        (0..self.len()).map(|i| &self[i])
    }

    /// The entries from `start` on, with their indices. The ones before are not made.
    pub fn iter_from(&self, start: usize) -> impl Iterator<Item = (usize, &T)> {
        (start..self.len()).map(|i| (i, &self[i]))
    }

    /// The entries made so far, with their indices.
    pub fn made(&self) -> impl Iterator<Item = (usize, &T)> {
        self.items.iter().enumerate().filter_map(|(i, item)| Some((i, &**item.get()?)))
    }

    /// The same entries with `change` applied to each: to the ones made now, to the others when they are.
    pub fn changed(mut self, change: impl Fn(usize, &mut T) + 'a) -> Self
    where
        T: 'a,
    {
        // The change applies to entries still encoded, so their old bytes no longer say what they are.
        self.origin = None;
        self.made_mut().for_each(|(i, item)| change(i, item));
        if let Some(load) = self.load.take() {
            self.load = Some(Rc::new(move |i| {
                let mut item = load(i);
                change(i, &mut item);
                item
            }));
        }
        self
    }

    /// [`LazyVec::made`], to keep them.
    pub fn into_made(self) -> impl Iterator<Item = (usize, T)> {
        self.items.into_iter().enumerate().filter_map(|(i, item)| Some((i, *item.into_inner()?)))
    }

    /// [`LazyVec::made`], to change them.
    pub fn made_mut(&mut self) -> impl Iterator<Item = (usize, &mut T)> {
        self.items.iter_mut().enumerate().filter_map(|(i, item)| Some((i, &mut **item.get_mut()?)))
    }
}

impl<T> Index<usize> for LazyVec<'_, T> {
    type Output = T;

    fn index(&self, index: usize) -> &T {
        made_once(&self.items[index], || self.make(index).into()).as_ref()
    }
}

impl<T> IndexMut<usize> for LazyVec<'_, T> {
    fn index_mut(&mut self, index: usize) -> &mut T {
        if self.items[index].get().is_none() {
            let _guard = LoadGuard::take();
            self.items[index] = Box::new(self.make(index)).into();
        }
        self.items[index].get_mut().expect("just made")
    }
}

impl<T> From<Vec<T>> for LazyVec<'_, T> {
    fn from(items: Vec<T>) -> Self {
        LazyVec { items: items.into_iter().map(|item| Box::new(item).into()).collect(), load: None, origin: None }
    }
}

impl<T, const N: usize> From<[T; N]> for LazyVec<'_, T> {
    fn from(items: [T; N]) -> Self {
        Vec::from(items).into()
    }
}

impl<T: Clone> Clone for LazyVec<'_, T> {
    fn clone(&self) -> Self {
        LazyVec { items: self.items.clone(), load: self.load.clone(), origin: self.origin.clone() }
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for LazyVec<'_, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn a_value_is_made_when_it_is_read() {
        let asked = Rc::new(std::cell::Cell::new(0));
        let log = asked.clone();
        let mut v = Lazy::new(Rc::new(move || {
            log.set(log.get() + 1);
            vec![log.get()]
        }));
        assert!(!v.is_made());
        v.push(5);
        assert_eq!((v.as_slice(), v.is_made(), asked.get()), ([1, 5].as_slice(), true, 1));
        assert_eq!(*Lazy::from(3), 3);
    }

    #[test]
    fn a_map_makes_only_the_entries_looked_up() {
        let mut written: LazyMap<String, usize> = LazyMap::default();
        for i in 0..100 {
            written.insert(format!("key {i}"), i);
        }
        let hashes = written.parts().0;
        let made = Rc::new(RefCell::new(Vec::new()));
        let log = made.clone();
        let load = move |i: usize| {
            log.borrow_mut().push(i);
            (format!("key {i}"), i)
        };
        let mut read = LazyMap::new(hashes.into_iter(), LazyVec::new(100, Rc::new(load)));
        assert_eq!(read.get(&"key 42".to_string()), Some(&42));
        assert!(!read.contains_key(&"key 100".to_string()));
        read.insert("key 7".to_string(), 70);
        read.insert("key 100".to_string(), 1);
        *read.get_mut(&"key 42".to_string()).unwrap() += 1;
        assert_eq!(*made.borrow(), [42, 7]);
        assert_eq!(
            (read[&"key 7".to_string()], read[&"key 42".to_string()], read[&"key 100".to_string()]),
            (70, 43, 1)
        );
        assert_eq!(read.iter().count(), 101);
    }

    #[test]
    fn keys_with_one_hash_are_kept_apart() {
        #[derive(PartialEq, Eq, Debug)]
        struct Same(u8);
        impl Hash for Same {
            fn hash<H: Hasher>(&self, state: &mut H) {
                state.write_u8(0);
            }
        }
        let mut map = LazyMap::default();
        for i in 0..5 {
            map.insert(Same(i), i);
        }
        assert!((0..5).all(|i| map[&Same(i)] == i));
        assert!(!map.contains_key(&Same(5)));
    }

    #[test]
    fn an_entry_is_made_once_and_only_when_it_is_read() {
        let asked = Rc::new(RefCell::new(Vec::new()));
        let log = asked.clone();
        let mut v: LazyVec<String> = LazyVec::new(
            4,
            Rc::new(move |i| {
                log.borrow_mut().push(i);
                format!("item {i}")
            }),
        );
        v.push("pushed".to_string());
        assert_eq!((v[2].as_str(), v[2].as_str(), v[4].as_str()), ("item 2", "item 2", "pushed"));
        v[1].push('!');
        v.set(3, "set".to_string());
        assert_eq!(*asked.borrow(), [2, 1]);
        assert_eq!(
            v.made().map(|(i, s)| format!("{i}:{s}")).collect::<Vec<_>>(),
            ["1:item 1!", "2:item 2", "3:set", "4:pushed"]
        );
        assert_eq!(v.iter().count(), 5);
        assert_eq!(*asked.borrow(), [2, 1, 0]);
        assert!(v.get(5).is_none());
    }

    #[test]
    fn a_change_waits_for_the_entries_that_are_not_made() {
        let v: LazyVec<usize> = LazyVec::new(3, Rc::new(|i| i * 10));
        assert_eq!(v[1], 10);
        let v = v.changed(|i, item| *item += i);
        assert_eq!(v.made().collect::<Vec<_>>(), [(1, &11)]);
        assert_eq!(v.iter().copied().collect::<Vec<_>>(), [0, 11, 22]);
        assert_eq!(v.iter_from(2).collect::<Vec<_>>(), [(2, &22)]);
    }
}
