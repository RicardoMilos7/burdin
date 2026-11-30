//! The iteration protocol (`spec/iterators.md`).
//!
//! `Iterator<T>` and `Iterable<T>` are ordinary generic interfaces declared by `std`. `List`, `Map`, and the ranges
//! implement them with impl blocks in `std` like any other type, as do the iterators of `iter_mut()`, `map.iter()`,
//! `chunks`, and `windows` (issue #1130). The types the compiler builds in implement the protocol here instead: an
//! array and a slice have a known item type, and `next`, `iter`, and `into_iter` are built-in methods (see
//! `builtins::method` and `fncx::call`).
//!
//! This module answers the questions the checker asks: what an iterator yields, what a collection iterates over,
//! and whether a type implements `Iterator` or `Iterable` without an impl block.

use crate::generics::Bound;
use crate::globals::{Globals, adt_key};
use burdin_tir::Ty;

impl Globals {
    /// The item type of the one iterator the compiler builds in, a slice: its element by value when it is `Copy`, and
    /// a shared view otherwise. Every other iterator is a `std` struct with an impl block (issue #1130).
    pub(crate) fn builtin_iterator_item(&self, ty: &Ty, env: &crate::generics::Env) -> Option<Ty> {
        Some(match ty {
            Ty::Slice(elem) => Self::element_item(elem, env, self),
            _ => return None,
        })
    }

    /// The item type of one of the compiler-known iterators that can also take items from the back: a slice
    /// (`spec/iterators.md`, IT14). The owning and map iterators cannot.
    pub(crate) fn builtin_double_ended_item(&self, ty: &Ty, env: &crate::generics::Env) -> Option<Ty> {
        match ty {
            Ty::Slice(_) => self.builtin_iterator_item(ty, env),
            _ => None,
        }
    }

    /// The item type of one of the compiler-known iterable collections, an array or a slice: what `iter()` yields.
    /// `List` and `Map` answer through their impl blocks in `std` ([`Self::declared_item`]).
    pub(crate) fn builtin_iterable_item(&self, ty: &Ty, env: &crate::generics::Env) -> Option<Ty> {
        Some(match ty {
            Ty::Array(elem, _) | Ty::Slice(elem) => Self::element_item(elem, env, self),
            _ => return None,
        })
    }

    /// The item type of `ty` as an `Iterator`: a built-in iterator's item, or the `T` of a user
    /// `Type: Iterator<T>` block.
    pub(crate) fn iterator_item(&self, ty: &Ty, env: &crate::generics::Env) -> Option<Ty> {
        if let Some(item) = self.builtin_iterator_item(ty, env) {
            return Some(item);
        }
        self.declared_item(ty, self.iterator_iface, env)
    }

    /// The item type of `ty` as an `Iterable`: what a `for` loop over it binds.
    pub(crate) fn iterable_item(&self, ty: &Ty, env: &crate::generics::Env) -> Option<Ty> {
        if let Some(item) = self.builtin_iterable_item(ty, env) {
            return Some(item);
        }
        self.declared_item(ty, self.iterable_iface, env)
    }

    /// The interface arguments a built-in type satisfies for `iface` (the iterator protocol only).
    pub(crate) fn builtin_iface_args(&self, ty: &Ty, iface: usize, env: &crate::generics::Env) -> Option<Vec<Ty>> {
        if Some(iface) == self.iterator_iface {
            return self.builtin_iterator_item(ty, env).map(|item| vec![item]);
        }
        if Some(iface) == self.iterable_iface {
            return self.builtin_iterable_item(ty, env).map(|item| vec![item]);
        }
        if Some(iface) == self.double_ended_iface {
            return self.builtin_double_ended_item(ty, env).map(|item| vec![item]);
        }
        None
    }

    /// Whether a `List<String>` collects `str` items, copying each (issue #1019). This is the one `FromIterator` the
    /// compiler still provides: the list's impl block already has the `from_iter` that takes `String` items, and one
    /// instance cannot have two members of one name (`spec/iterators.md`, IT18). `None` for every other case, which
    /// the impl blocks in `std` decide.
    pub(crate) fn builtin_from_iterator(&self, ty: &Ty, args: &[Ty], _env: &crate::generics::Env) -> Option<bool> {
        let [item] = args else { return None };
        if *item == Ty::Str
            && let Some((Ty::String, alloc)) = self.list_parts(ty)
        {
            return Some(alloc.is_global());
        }
        None
    }

    /// The item type recorded by a `Type: Iterator<T>` or `Type: Iterable<T>` block, for a concrete instance or a
    /// type parameter with the bound in scope. The first block that matches the instance and whose `where` clause it
    /// meets wins, so `List<T>: Iterable<T> where T: Copy` gives `List<i32>` its item before the `Iterable<&T>` block
    /// for every other element does.
    pub(crate) fn declared_item(&self, ty: &Ty, iface: Option<usize>, env: &crate::generics::Env) -> Option<Ty> {
        let iface = iface?;
        // An `impl Interface` value has the item its interface names (`crate::opaque`).
        if let Some(o) = self.opaque_of(ty) {
            return self.bound_closure(&o.bound).into_iter().find_map(|c| match c {
                Bound::User(i, args) if i == iface && args.len() == 1 => Some(args[0].clone()),
                _ => None,
            });
        }
        match ty {
            Ty::Param(name) => env.iter().find(|(n, _)| n == &**name).and_then(|(_, bounds)| {
                bounds.iter().find_map(|b| {
                    match self
                        .bound_closure(b)
                        .into_iter()
                        .find(|c| matches!(c, Bound::User(i, args) if *i == iface && args.len() == 1))
                    {
                        Some(Bound::User(_, args)) => Some(args[0].clone()),
                        _ => None,
                    }
                })
            }),
            _ => {
                let key = adt_key(ty);
                self.impls.iter().find_map(|info| {
                    if info.iface != iface {
                        return None;
                    }
                    let subst: Vec<(String, Ty)> = match info.head {
                        crate::generics::Head::Builtin => self.builtin_impl_match(info, ty)?,
                        _ if key.is_none() => return None,
                        crate::generics::Head::Plain(k) => {
                            if Some(k) != key {
                                return None;
                            }
                            Vec::new()
                        }
                        crate::generics::Head::Generic(template) => match key.and_then(|key| self.adt_origin.get(&key))
                        {
                            Some((t, args)) if *t == template => {
                                self.match_impl_args(&info.params, &info.args, args)?
                            }
                            _ => return None,
                        },
                    };
                    if !self.impl_wheres_met(info, &subst, env) {
                        return None;
                    }
                    info.iface_args.first().map(|a| self.subst_ty(a, &subst))
                })
            }
        }
    }

    /// An element yielded by a borrowing collection: the value when it is `Copy`, a shared view otherwise. This
    /// keeps `for` and `.iter()` alike comfortable with numbers while non-`Copy` elements stay borrowed.
    fn element_item(elem: &Ty, env: &crate::generics::Env, globals: &Globals) -> Ty {
        let copy = match elem {
            Ty::Param(name) => globals.bound_in_env(name, &Bound::Copy, env),
            _ => globals.is_copy(elem),
        };
        if copy { elem.clone() } else { Self::shared_view(elem) }
    }

    fn shared_view(ty: &Ty) -> Ty {
        Ty::Ref { mutable: false, inner: Box::new(ty.clone()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generics::param_ty;
    use burdin_tir::IntTy;

    fn i32_() -> Ty {
        Ty::Int(IntTy::I32)
    }

    #[test]
    fn only_arrays_and_slices_are_built_in_iterables() {
        let mut g = crate::testutil::lang_globals();
        assert_eq!(g.builtin_iterable_item(&Ty::Array(Box::new(i32_()), 3), &[]), Some(i32_()));
        let shared = Ty::Ref { mutable: false, inner: Box::new(Ty::String) };
        assert_eq!(g.builtin_iterable_item(&Ty::Slice(Box::new(Ty::String)), &[]), Some(shared));
        // A map is `Iterable` through its impl block in `std` (issue #1130), not here.
        let map = g.test_map(Ty::Str, i32_());
        assert_eq!(g.builtin_iterable_item(&map, &[]), None);
    }

    #[test]
    fn iterators_report_their_item() {
        let g = Globals::default();
        assert_eq!(g.builtin_iterator_item(&Ty::Slice(Box::new(i32_())), &[]), Some(i32_()));
        // Every other iterator is a `std` struct that answers through its impl block (issue #1130).
        assert_eq!(g.builtin_iterator_item(&Ty::String, &[]), None);
    }

    fn globals_with_from_iterator() -> Globals {
        let mut g = Globals { from_iterator_iface: Some(0), ..Default::default() };
        g.interfaces.push(crate::generics::InterfaceInfo {
            name: "std.FromIterator".into(),
            module: 0,
            params: vec!["T".into()],
            bounds: vec![Vec::new()],
            requires: Vec::new(),
            assoc: Vec::new(),
            assoc_bounds: Vec::new(),
            methods: Vec::new(),
        });
        g
    }

    #[test]
    fn maps_are_built_through_their_impl_block() {
        let mut g = globals_with_from_iterator();
        g.lang_map = Some(2);
        let pair = Ty::Tuple(vec![Ty::String, i32_()]);
        let map = g.test_map(Ty::String, i32_());
        // `Map<K, V>: FromIterator<(K, V)>` is a block in `std` (issue #1130), so the built-in check has no opinion.
        assert_eq!(g.builtin_from_iterator(&map, &[pair], &[]), None);
        assert_eq!(g.builtin_from_iterator(&map, &[Ty::String], &[]), None);
    }

    #[test]
    fn strings_options_and_results_are_built_through_their_impl_blocks() {
        // `String`, `Option`, and `Result` implement `FromIterator` with blocks in `std` (`spec/iterators.md`, IT18),
        // so the built-in check has no opinion on any of them.
        let mut g = globals_with_from_iterator();
        g.lang_option = Some(0);
        g.lang_result = Some(1);
        for item in [Ty::Char, Ty::Str, Ty::String, i32_()] {
            assert_eq!(g.builtin_from_iterator(&Ty::String, std::slice::from_ref(&item), &[]), None);
        }
        let option = g.test_option(Ty::String);
        let option_item = g.test_option(Ty::Char);
        assert_eq!(g.builtin_from_iterator(&option, &[option_item], &[]), None);
        let result = g.test_result(Ty::String, Ty::String);
        let ok_item = g.test_result(Ty::Char, Ty::String);
        assert_eq!(g.builtin_from_iterator(&result, &[ok_item], &[]), None);
        assert_eq!(g.builtin_from_iterator(&i32_(), &[i32_()], &[]), None);
    }

    #[test]
    fn only_slices_walk_backwards() {
        let g = Globals::default();
        assert_eq!(g.builtin_double_ended_item(&Ty::Slice(Box::new(i32_())), &[]), Some(i32_()));
        assert_eq!(g.builtin_double_ended_item(&Ty::Array(Box::new(i32_()), 2), &[]), None);
    }

    #[test]
    fn the_double_ended_interface_has_its_own_builtin_arguments() {
        let g = Globals { iterator_iface: Some(0), double_ended_iface: Some(1), ..Default::default() };
        let slice = Ty::Slice(Box::new(i32_()));
        assert_eq!(g.builtin_iface_args(&slice, 1, &[]), Some(vec![i32_()]));
        assert_eq!(g.builtin_iface_args(&Ty::String, 1, &[]), None, "a string is not an iterator");
    }

    #[test]
    fn a_type_parameter_needs_the_bound() {
        let mut g = Globals { iterator_iface: Some(0), ..Default::default() };
        g.interfaces.push(crate::generics::InterfaceInfo {
            name: "std.Iterator".into(),
            module: 0,
            params: vec!["T".into()],
            bounds: vec![Vec::new()],
            requires: Vec::new(),
            assoc: Vec::new(),
            assoc_bounds: Vec::new(),
            methods: Vec::new(),
        });
        let env: &[(String, Vec<Bound>)] = &[("I".into(), vec![Bound::User(0, vec![i32_()])])];
        assert_eq!(g.iterator_item(&param_ty("I"), env), Some(i32_()));
        assert_eq!(g.iterator_item(&param_ty("J"), env), None);
    }
}
