//! The methods of every struct and enum, by type and name. A library has thousands of them and a program looks at the
//! types it uses, so the methods of a library's type are read when something first asks for one (`spec/ctlib.md`,
//! CL12).

use carrot_diag::Span;
use carrot_tir::{FuncId, FxHashMap, LazyVec};

/// A struct (`false`) or an enum (`true`), and its index.
type Key = (bool, usize);

/// What every lookup of a method needs to know.
#[derive(Clone, Debug)]
pub(crate) struct MethodInfo {
    pub(crate) func: Func,
    /// Package-private.
    pub(crate) is_priv: bool,
    /// An associated constant, `const NAME: Ty = expr` (`spec/associated-types.md`, AT8).
    pub(crate) is_const: bool,
    /// Where it was declared.
    pub(crate) span: Span,
    /// The package of the impl block or interface that defines it, for visibility.
    pub(crate) package: usize,
}

/// The function of a method.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Func {
    Created(FuncId),
    /// An inherent method of a concrete instance of a generic type from a dependency, made when a lookup first asks for
    /// it (`spec/query.md`, QL12), from this entry of [`crate::session::Sema::deferred_srcs`].
    Deferred(usize),
}

impl MethodInfo {
    /// The function, when it is created.
    pub(crate) fn created(&self) -> Option<FuncId> {
        match self.func {
            Func::Created(id) => Some(id),
            Func::Deferred(_) => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct MethodTable {
    /// The place of each type's methods in `tables`.
    pub(crate) types: FxHashMap<Key, usize>,
    pub(crate) tables: LazyVec<'static, FxHashMap<String, MethodInfo>>,
    /// How many methods have their function.
    pub(crate) created: usize,
}

impl MethodTable {
    /// The method `name` of `key`, created or deferred.
    pub(crate) fn get(&self, key: Key, name: &str) -> Option<&MethodInfo> {
        self.tables[*self.types.get(&key)?].get(name)
    }

    /// The function of the method `name` of `key`, when it is created.
    pub(crate) fn func(&self, key: Key, name: &str) -> Option<FuncId> {
        self.get(key, name)?.created()
    }

    /// The names of the methods of `key`, created or deferred.
    pub(crate) fn names(&self, key: Key) -> impl Iterator<Item = &String> {
        self.types.get(&key).into_iter().flat_map(|&table| self.tables[table].keys())
    }

    pub(crate) fn insert(&mut self, key: Key, name: String, method: MethodInfo) {
        self.created += usize::from(method.created().is_some());
        let table = *self.types.entry(key).or_insert_with(|| {
            self.tables.push(FxHashMap::default());
            self.tables.len() - 1
        });
        self.tables[table].insert(name, method);
    }

    /// Gives the deferred method `name` of `key` its function.
    pub(crate) fn create(&mut self, key: Key, name: &str, func: FuncId) {
        let method = self.tables[self.types[&key]].get_mut(name).expect("a deferred method is registered");
        debug_assert!(method.created().is_none());
        method.func = Func::Created(func);
        self.created += 1;
    }
}
