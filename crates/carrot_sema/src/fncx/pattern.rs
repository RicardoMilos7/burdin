//! Patterns: bindings, variants, literals, and how they take their scrutinee.

use super::FnCx;
use crate::globals::Global;
use carrot_diag::{Code, Span};
use carrot_syntax::ast;
use carrot_tir::{self as tir, BindMode, LocalId, LocalKind, Pat, Ty};

impl FnCx<'_> {
    /// How a binding of type `ty` takes its value: a view when the scrutinee is borrowed, otherwise a move for a
    /// non-Copy type and a copy for a Copy one.
    pub(super) fn bind_mode(&self, ty: &Ty, owned: bool) -> BindMode {
        if !owned {
            BindMode::View
        } else if self.globals.is_copy(ty) {
            BindMode::Copy
        } else {
            BindMode::Move
        }
    }

    pub(super) fn declare_binding(
        &mut self,
        name: &ast::Ident,
        ty: &Ty,
        mutable: bool,
        owned: bool,
    ) -> (LocalId, BindMode) {
        let mode = self.bind_mode(ty, owned);
        let existing = self
            .or_frames
            .iter()
            .rev()
            .find_map(|frame| frame.first.as_ref().and_then(|first| first.get(&name.name)).cloned());
        if let Some(existing) = existing {
            if existing.ty != *ty && existing.ty != Ty::Error && *ty != Ty::Error {
                let message = format!(
                    "binding `{}` has type `{ty}` here, but `{}` in another alternative",
                    name.name, existing.ty
                );
                let d = self.diags.error(Code::TYPE_MISMATCH, name.span, message);
                d.label(name.span, format!("`{}` is `{ty}` here", name.name));
                d.label(existing.span, format!("`{}` is `{}` here", name.name, existing.ty));
                d.help("every alternative of an `|` pattern must bind each name with the same type");
            } else if existing.mode != mode {
                let d = self.diags.error(
                    Code::TYPE_MISMATCH,
                    name.span,
                    format!("binding `{}` has a different ownership mode in another alternative", name.name),
                );
                d.label(name.span, "this alternative takes the value differently");
                d.label(existing.span, "the other alternative binds it here");
                d.help("every alternative of an `|` pattern must bind each name with the same ownership mode");
            } else if existing.mutable != mutable {
                let d = self.diags.error(
                    Code::TYPE_MISMATCH,
                    name.span,
                    format!("binding `{}` has a different mutability in another alternative", name.name),
                );
                d.label(name.span, "mutability differs from the other alternative");
                d.label(existing.span, "the other alternative declares it here");
            }
            self.record_or_binding(
                &name.name,
                super::OrBinding {
                    id: existing.id,
                    ty: existing.ty.clone(),
                    mode: existing.mode,
                    mutable: existing.mutable,
                    span: name.span,
                },
            );
            return (existing.id, existing.mode);
        }
        let kind = if mode == BindMode::View { LocalKind::View } else { LocalKind::Owned };
        let id = self.declare(&name.name, ty.clone(), mutable, kind, name.span);
        self.record_or_binding(&name.name, super::OrBinding { id, ty: ty.clone(), mode, mutable, span: name.span });
        (id, mode)
    }

    fn record_or_binding(&mut self, name: &str, binding: super::OrBinding) {
        for frame in &mut self.or_frames {
            frame.current.insert(name.to_string(), binding.clone());
        }
    }

    /// [`Self::pattern`] for a pattern that matches the value of `written`. From edition 2027 a parameter that borrows is
    /// a reference, and a pattern does not see through one, so a pattern that names a variant or a struct against a
    /// reference is E0003; the one fix is to match on the referent, `*written` (`spec/reference-parameters.md`, BP13).
    pub(super) fn pattern_on(&mut self, p: &ast::Pattern, written: &ast::Expr, ty: &Ty, owned: bool) -> Pat {
        let before = self.diags.len();
        let pat = self.pattern(p, ty, owned);
        if self.diags.len() > before
            && !self.generated
            && self.edition() >= crate::Edition::E2027
            && matches!(ty, Ty::Ref { .. })
            && super::borrow_args::prefix_safe(written)
            && let Some(d) = self.diags.get_mut(before)
            && ((d.code == Code::TYPE_MISMATCH
                && (d.message.starts_with(&format!("expected `{ty}`, found"))
                    || d.message.contains(&format!("needs a scrutinee that is an enum, but this one is `{ty}`"))))
                || (d.code == Code::UNKNOWN_NAME && d.message.ends_with("is not an enum variant")))
        {
            let mut depth = 0;
            let mut t = ty;
            while let Ty::Ref { inner, .. } = t {
                depth += 1;
                t = inner;
            }
            d.suggest_edits(
                "match on the value the reference points to with `*`",
                vec![carrot_diag::Edit {
                    span: Span::new(written.span.file, written.span.lo, written.span.lo),
                    replacement: "*".repeat(depth),
                }],
                carrot_diag::Applicability::MachineApplicable,
            );
        }
        pat
    }

    pub(super) fn pattern(&mut self, p: &ast::Pattern, ty: &Ty, owned: bool) -> Pat {
        use ast::PatternKind as P;
        let pat_mismatch = |cx: &mut Self, what: &str| {
            if *ty != Ty::Error {
                cx.diags.error(Code::TYPE_MISMATCH, p.span, format!("expected `{ty}`, found {what}"));
            }
            Pat::Wild
        };
        let option_inner = self.globals.option_payload(ty);
        let result_inner = self.globals.result_parts(ty);
        if let Some(path) = inferred_path(&p.kind)
            && !matches!(ty, Ty::Enum(_) | Ty::Error)
        {
            self.diags.error(
                Code::TYPE_MISMATCH,
                p.span,
                format!(
                    "`.{}` needs a scrutinee that is an enum, but this one is `{ty}`; write the enum's name",
                    path[1].name
                ),
            );
            self.pattern_children_as_errors(&p.kind, owned);
            return Pat::Wild;
        }
        match &p.kind {
            P::Wild => Pat::Wild,
            P::Binding { name, mutable } => {
                if !*mutable && is_removed_prelude_name(&name.name) && self.is_prelude(&name.name) {
                    self.removed_prelude_name(name);
                    return Pat::Wild;
                }
                if let Some(Global::Const(_)) = self.globals.value(self.module, &name.name) {
                    self.unsupported(p.span, "constants in patterns"); // e9000: pattern-constant
                    return Pat::Wild;
                }
                let (id, mode) = self.declare_binding(name, ty, *mutable, owned);
                Pat::Binding(id, mode)
            }
            P::Typed { .. } => {
                self.diags.error(
                    Code::TYPE_MISMATCH,
                    p.span,
                    "a type pattern is the whole pattern of a `match` arm on an `any` value",
                );
                Pat::Wild
            }
            P::At(name, inner) => {
                let inner = self.pattern(inner, ty, owned);
                let (id, mode) = self.declare_binding(name, ty, false, owned);
                Pat::At(id, mode, Box::new(inner))
            }
            P::Lit(lit) => self.lit_pattern(lit, ty, p.span).unwrap_or(Pat::Wild),
            P::Range(lo, hi) => {
                let (Some(lo), Some(hi)) = (self.lit_pattern(lo, ty, p.span), self.lit_pattern(hi, ty, p.span)) else {
                    return Pat::Wild;
                };
                let value = |p: &Pat| match p {
                    Pat::Int(v) => Some(*v),
                    Pat::Char(c) => Some(*c as i128),
                    _ => None,
                };
                match (value(&lo), value(&hi)) {
                    (Some(lo), Some(hi)) if lo <= hi => Pat::Range(lo, hi),
                    (Some(_), Some(_)) => {
                        self.diags.error(Code::TYPE_MISMATCH, p.span, "this range pattern is empty");
                        Pat::Wild
                    }
                    _ => pat_mismatch(self, "a range pattern"),
                }
            }
            P::TupleStruct(path, elems)
                if path.len() == 1 && is_removed_prelude_name(&path[0].name) && self.is_prelude(&path[0].name) =>
            {
                self.removed_prelude_name(&path[0]);
                elems.iter().for_each(|e| {
                    self.pattern(e, &Ty::Error, owned);
                });
                Pat::Wild
            }
            P::Path(path) if self.prelude_variant(path, ty) == Some("None") => match ty {
                _ if option_inner.is_some() => Pat::Variant(0, Vec::new()),
                Ty::Error => Pat::Variant(0, Vec::new()),
                _ => pat_mismatch(self, "`Option.None`"),
            },
            P::TupleStruct(path, elems) if self.prelude_variant(path, ty) == Some("Some") => match ty {
                _ if option_inner.is_some() => match self.rest_positions(elems, 1) {
                    Some(positions) => {
                        Pat::Variant(1, vec![self.sub_pattern(positions[0], option_inner.as_ref().unwrap(), owned)])
                    }
                    None => {
                        self.diags.error(Code::ARG_COUNT, p.span, "`Some` takes one pattern");
                        Pat::Wild
                    }
                },
                Ty::Error => {
                    elems.iter().for_each(|e| {
                        self.pattern(e, &Ty::Error, owned);
                    });
                    Pat::Wild
                }
                _ => pat_mismatch(self, "`Some(...)`"),
            },
            P::TupleStruct(path, elems) if matches!(self.prelude_variant(path, ty), Some("Ok" | "Err")) => {
                let ok = self.prelude_variant(path, ty) == Some("Ok");
                match ty {
                    _ if result_inner.is_some() => match self.rest_positions(elems, 1) {
                        Some(positions) => {
                            let (t, e) = result_inner.clone().unwrap();
                            let payload = if ok { t } else { e };
                            let inner = self.sub_pattern(positions[0], &payload, owned);
                            Pat::Variant(usize::from(!ok), vec![inner])
                        }
                        None => {
                            let name = if ok { "Ok" } else { "Err" };
                            self.diags.error(Code::ARG_COUNT, p.span, format!("`{name}` takes one pattern"));
                            Pat::Wild
                        }
                    },
                    Ty::Error => {
                        elems.iter().for_each(|e| {
                            self.pattern(e, &Ty::Error, owned);
                        });
                        Pat::Wild
                    }
                    _ => pat_mismatch(self, if ok { "`Ok(...)`" } else { "`Err(...)`" }),
                }
            }
            P::Or(alts) => {
                let index = self.or_frames.len();
                self.or_frames.push(super::OrFrame::default());
                let mut lowered = Vec::with_capacity(alts.len());
                for (alt_index, alt) in alts.iter().enumerate() {
                    self.or_frames[index].current.clear();
                    let alt_pat = self.pattern(alt, ty, owned);
                    let current = std::mem::take(&mut self.or_frames[index].current);
                    if alt_index == 0 {
                        self.or_frames[index].first = Some(current);
                    } else if let Some(first) = self.or_frames[index].first.clone() {
                        for (name, existing) in &first {
                            if !current.contains_key(name) {
                                let d = self.diags.error(
                                    Code::TYPE_MISMATCH,
                                    alt.span,
                                    format!("this pattern alternative does not bind `{name}`"),
                                );
                                d.label(alt.span, format!("missing binding `{name}`"));
                                d.label(existing.span, format!("`{name}` is bound here in the first alternative"));
                                d.help("every alternative of an `|` pattern must bind the same names");
                            }
                        }
                        for (name, binding) in &current {
                            if !first.contains_key(name) {
                                let d = self.diags.error(
                                    Code::TYPE_MISMATCH,
                                    binding.span,
                                    format!("binding `{name}` is not present in the other pattern alternatives"),
                                );
                                d.label(binding.span, format!("extra binding `{name}`"));
                                d.help("every alternative of an `|` pattern must bind the same names");
                            }
                        }
                    }
                    lowered.push(alt_pat);
                }
                self.or_frames.pop();
                Pat::Or(lowered)
            }
            P::Rest(_) => Pat::Wild, // only a list holds a rest; the list handles it
            P::Slice(elems) => self.slice_pattern(p.span, elems, ty, owned),
            P::Tuple(elems) => match ty {
                Ty::Tuple(ts) => match self.rest_positions(elems, ts.len()) {
                    Some(positions) => Pat::Product(
                        positions.into_iter().zip(ts).map(|(e, t)| self.sub_pattern(e, t, owned)).collect(),
                    ),
                    None => pat_mismatch(self, &format!("a tuple pattern with {} elements", elems.len())),
                },
                Ty::Unit => match self.rest_positions(elems, 0) {
                    Some(_) => Pat::Product(Vec::new()),
                    None => pat_mismatch(self, &format!("a tuple pattern with {} elements", elems.len())),
                },
                Ty::Error => {
                    elems.iter().for_each(|e| {
                        self.pattern(e, &Ty::Error, owned);
                    });
                    Pat::Wild
                }
                _ => pat_mismatch(self, &format!("a tuple pattern with {} elements", elems.len())),
            },
            P::Path(path) => {
                let Some((index, shape, _)) = self.variant_pattern(path, ty, p.span) else { return Pat::Wild };
                if shape != tir::VariantShape::Unit {
                    let how = if shape == tir::VariantShape::Tuple { "(...)" } else { " { ... }" };
                    let name = path.last().map(|n| n.name.as_str()).unwrap_or("");
                    self.diags.error(
                        Code::TYPE_MISMATCH,
                        p.span,
                        format!("variant `{name}` has fields; match it with `{name}{how}`"),
                    );
                    return Pat::Wild;
                }
                Pat::Variant(index, Vec::new())
            }
            P::TupleStruct(path, elems) => {
                let Some((index, shape, field_tys)) = self.variant_pattern(path, ty, p.span) else {
                    elems.iter().for_each(|e| {
                        self.pattern(e, &Ty::Error, owned);
                    });
                    return Pat::Wild;
                };
                let positions =
                    if shape == tir::VariantShape::Tuple { self.rest_positions(elems, field_tys.len()) } else { None };
                let Some(positions) = positions else {
                    let code = if shape == tir::VariantShape::Tuple { Code::ARG_COUNT } else { Code::TYPE_MISMATCH };
                    self.diags.error(
                        code,
                        p.span,
                        format!("this variant has {} field(s) and is not matched like this", field_tys.len()),
                    );
                    elems.iter().for_each(|e| {
                        self.pattern(e, &Ty::Error, owned);
                    });
                    return Pat::Wild;
                };
                Pat::Variant(
                    index,
                    positions.into_iter().zip(&field_tys).map(|(e, t)| self.sub_pattern(e, t, owned)).collect(),
                )
            }
            P::ReflectVariant { path, name, binding } => {
                self.reflect_variant_pattern(path, name, binding.as_ref(), ty, owned)
            }
            P::Struct(path, fields, rest) => {
                // A struct, or a variant with named fields.
                let owner;
                let (variant, defs): (Option<usize>, Vec<tir::FieldDef>) =
                    if let Some((target, variant, found, type_name)) = self.adt_path(path, ty) {
                        match variant {
                            None => {
                                // A variant pattern goes through `variant_pattern`, which checks visibility.
                                self.check_type_visibility(found, &type_name.name, type_name.span);
                                let Ty::Struct(a) = target else {
                                    if target == Ty::Error {
                                        return Pat::Wild;
                                    }
                                    return pat_mismatch(self, &format!("a `{}` pattern", path.last().unwrap().name));
                                };
                                if *ty != Ty::Struct(a.clone()) && *ty != Ty::Error {
                                    return pat_mismatch(self, &format!("a `{}` pattern", a.name));
                                }
                                let record = &self.globals.structs[a.id];
                                if record.is_union && !fields.is_empty() && self.unsafe_depth == 0 {
                                    self.diags
                                        .error(
                                            Code::UNSAFE_REQUIRED,
                                            p.span,
                                            "reading union fields in a pattern requires `unsafe` (CU1)",
                                        )
                                        .label(p.span, "unsafe union interpretation");
                                }
                                if !owned && !fields.is_empty() && (record.is_union || record.packed.is_some()) {
                                    self.diags
                                        .error(
                                            Code::C_ABI,
                                            p.span,
                                            "cannot borrow fields of a packed record or union through a pattern (CU3)",
                                        )
                                        .label(p.span, "copy the record before destructuring it");
                                }
                                owner = self.globals.struct_pkg[a.id];
                                (None, record.fields.clone())
                            }
                            Some(_) => {
                                let Some((index, shape, _)) = self.variant_pattern(path, ty, p.span) else {
                                    return Pat::Wild;
                                };
                                if shape != tir::VariantShape::Struct {
                                    return pat_mismatch(self, "a pattern with named fields");
                                }
                                let Ty::Enum(a) = ty else { return Pat::Wild };
                                owner = self.globals.enum_pkg[a.id];
                                (Some(index), self.globals.enums[a.id].variants[index].fields.clone())
                            }
                        }
                    } else if path.len() == 1 {
                        self.diags.error(Code::UNKNOWN_NAME, path[0].span, format!("unknown type `{}`", path[0].name));
                        return Pat::Wild;
                    } else {
                        let Some((index, shape, _)) = self.variant_pattern(path, ty, p.span) else {
                            return Pat::Wild;
                        };
                        if shape != tir::VariantShape::Struct {
                            return pat_mismatch(self, "a pattern with named fields");
                        }
                        let Ty::Enum(a) = ty else { return Pat::Wild };
                        owner = self.globals.enum_pkg[a.id];
                        (Some(index), self.globals.enums[a.id].variants[index].fields.clone())
                    };
                let from_other_package = owner != self.package();
                let mut subs: Vec<Pat> = defs.iter().map(|_| Pat::Wild).collect();
                let mut named = vec![false; defs.len()];
                for f in fields {
                    let Some(i) = defs.iter().position(|d| d.name == f.name.name) else {
                        self.diags.error(Code::UNKNOWN_NAME, f.name.span, format!("no field `{}` here", f.name.name));
                        if let Some(sub) = &f.pattern {
                            self.pattern(sub, &Ty::Error, owned);
                        }
                        continue;
                    };
                    if from_other_package && defs[i].is_priv {
                        self.diags.error(
                            Code::PRIVATE_ITEM,
                            f.name.span,
                            format!("field `{}` is `priv` in another package", f.name.name),
                        );
                    }
                    let fty = defs[i].ty.clone();
                    named[i] = true;
                    subs[i] = match &f.pattern {
                        Some(sub) => self.pattern(sub, &fty, owned),
                        None => {
                            let (id, mode) = self.declare_binding(&f.name, &fty, false, owned);
                            Pat::Binding(id, mode)
                        }
                    };
                }
                // A `..` that ignores no field is E0011 (RP4). A pattern without `..` may leave fields out: the
                // omitted fields are not bound and stay where they are (`spec/rest-patterns.md`, "Omitted fields").
                if let Some(span) = rest.filter(|_| named.iter().all(|n| *n)) {
                    self.diags.error(Code::REST_IGNORES_NOTHING, span, "this `..` stands for no field");
                }
                match variant {
                    Some(index) => Pat::Variant(index, subs),
                    None if *ty == Ty::Error => Pat::Wild,
                    None => Pat::Product(subs),
                }
            }
        }
    }

    /// `[p, ..., q]` against an array or a slice (`spec/array-patterns.md`, AP2-AP6). The first rest element counts;
    /// a later one was reported by the parser (E0010) and is skipped here. An array pattern without a rest names every
    /// element; with one, the rest stands for the elements the pattern does not name, and for an array that is none
    /// it is E0011 (AP4). A slice pattern with a rest matches every length from the named count up (AP5).
    fn slice_pattern(&mut self, span: Span, elems: &[ast::Pattern], ty: &Ty, owned: bool) -> Pat {
        use ast::PatternKind as P;
        let (elem, length) = match ty {
            Ty::Array(t, n) => ((**t).clone(), Some(*n)),
            Ty::Slice(t) => ((**t).clone(), None),
            _ => {
                if *ty != Ty::Error {
                    self.diags.error(Code::TYPE_MISMATCH, span, format!("expected `{ty}`, found an array pattern"));
                }
                // The names the pattern binds are still declared, so a use of them is not reported as unknown.
                for e in elems {
                    match &e.kind {
                        P::Rest(Some(name)) => {
                            self.declare_binding(name, &Ty::Error, false, owned);
                        }
                        _ => {
                            self.pattern(e, &Ty::Error, owned);
                        }
                    }
                }
                return Pat::Wild;
            }
        };
        let rest = elems.iter().position(|e| matches!(e.kind, P::Rest(_)));
        let named = elems.iter().filter(|e| !matches!(e.kind, P::Rest(_))).count();
        let (prefix_elems, suffix_elems): (&[ast::Pattern], Vec<&ast::Pattern>) = match rest {
            Some(r) => (&elems[..r], elems[r + 1..].iter().filter(|e| !matches!(e.kind, P::Rest(_))).collect()),
            None => (elems, Vec::new()),
        };
        let fits = match (length, rest) {
            (Some(n), Some(_)) => named as u64 <= n,
            (Some(n), None) => named as u64 == n,
            (None, _) => true,
        };
        if !fits {
            let n = length.unwrap_or(0);
            let expected = if rest.is_some() { format!("at most {n}") } else { n.to_string() };
            self.diags.error(
                Code::TYPE_MISMATCH,
                span,
                format!(
                    "expected `{ty}`, found an array pattern with {named} element(s) where {expected} are expected"
                ),
            );
            for e in elems {
                self.pattern(e, &Ty::Error, owned);
            }
            return Pat::Wild;
        }
        // The rest's type: the elements it stands for. An array rest that stands for none ignores nothing (E0011).
        let stands = length.map(|n| n - named as u64);
        if let (Some(0), Some(r)) = (stands, rest) {
            self.diags.error(Code::REST_IGNORES_NOTHING, elems[r].span, "this `..` stands for no element");
        }
        let rest_ty = match stands {
            Some(k) => Ty::Array(Box::new(elem.clone()), k),
            None => Ty::Slice(Box::new(elem.clone())),
        };
        let prefix: Vec<Pat> = prefix_elems.iter().map(|e| self.sub_pattern(Some(e), &elem, owned)).collect();
        let rest_pat = rest.map(|r| match &elems[r].kind {
            P::Rest(Some(name)) => {
                let (id, mode) = self.declare_binding(name, &rest_ty, false, owned);
                Box::new(Pat::Binding(id, mode))
            }
            _ => Box::new(Pat::Wild),
        });
        let suffix: Vec<Pat> = suffix_elems.into_iter().map(|e| self.sub_pattern(Some(e), &elem, owned)).collect();
        Pat::Slice { prefix, rest: rest_pat, suffix }
    }

    /// The sub-pattern for one position of a tuple, variant, or `Some`/`Ok`/`Err` pattern: a wildcard where a `..`
    /// stands for the position (`spec/rest-patterns.md`, RP1), otherwise the written pattern.
    fn sub_pattern(&mut self, p: Option<&ast::Pattern>, ty: &Ty, owned: bool) -> Pat {
        match p {
            Some(p) => self.pattern(p, ty, owned),
            None => Pat::Wild,
        }
    }

    /// The positions of a tuple-like pattern with `arity` positions: one entry per position, `None` where a `..`
    /// stands for it. The first `..` is the one that counts; a later one was reported by the parser (E0010) and is
    /// skipped here. `None` when the number of named positions does not fit `arity`, which the caller reports. A
    /// `..` that stands for no position is E0011 (RP4).
    fn rest_positions<'a>(&mut self, elems: &'a [ast::Pattern], arity: usize) -> Option<Vec<Option<&'a ast::Pattern>>> {
        use ast::PatternKind as P;
        // A name on a rest is only allowed in an array or slice pattern (E0016): a tuple has no rest binding.
        for e in elems {
            if let P::Rest(Some(name)) = &e.kind {
                self.diags.error(
                    Code::NAMED_REST,
                    e.span,
                    format!("`..{}` binds a rest only in an array or slice pattern", name.name),
                );
            }
        }
        let Some(rest) = elems.iter().position(|e| matches!(e.kind, P::Rest(_))) else {
            return (elems.len() == arity).then(|| elems.iter().map(Some).collect());
        };
        let named = elems.iter().filter(|e| !matches!(e.kind, P::Rest(_))).count();
        if named > arity {
            return None;
        }
        let stands = arity - named;
        if stands == 0 {
            self.diags.error(Code::REST_IGNORES_NOTHING, elems[rest].span, "this `..` stands for no element");
        }
        let mut out: Vec<Option<&ast::Pattern>> = elems[..rest].iter().map(Some).collect();
        out.extend(std::iter::repeat_n(None, stands));
        out.extend(elems[rest + 1..].iter().filter(|e| !matches!(e.kind, P::Rest(_))).map(Some));
        Some(out)
    }

    /// Resolves `Enum.Variant` in a pattern against the scrutinee type: the variant's index, shape, and field
    /// types. Reports an error and returns `None` if the path is not a variant of `ty`.
    pub(super) fn variant_pattern(
        &mut self,
        path: &[ast::Ident],
        ty: &Ty,
        span: Span,
    ) -> Option<(usize, tir::VariantShape, Vec<Ty>)> {
        let text: Vec<&str> = path.iter().map(|p| p.name.as_str()).collect();
        let text = text.join(".");
        let Some((enum_ty, variant, found, type_name)) = self.adt_path(path, ty).filter(|(_, v, _, _)| v.is_some())
        else {
            self.diags.error(Code::UNKNOWN_NAME, span, format!("`{text}` is not an enum variant"));
            return None;
        };
        self.check_type_visibility(found, &type_name.name, type_name.span);
        let variant = variant.expect("checked above");
        let Ty::Enum(a) = enum_ty else {
            self.diags.error(Code::UNKNOWN_NAME, span, format!("`{text}` is not an enum variant"));
            return None;
        };
        let def = &self.globals.enums[a.id];
        let Some(index) = def.variants.iter().position(|v| v.name == variant.name) else {
            self.diags.error(
                Code::UNKNOWN_NAME,
                variant.span,
                format!("`{}` has no variant `{}`", a.name, variant.name),
            );
            return None;
        };
        if *ty != Ty::Enum(a.clone()) {
            if *ty != Ty::Error {
                self.diags.error(Code::TYPE_MISMATCH, span, format!("expected `{ty}`, found a `{}` pattern", a.name));
            }
            return None;
        }
        let v = &def.variants[index];
        Some((index, v.shape, v.fields.iter().map(|f| f.ty.clone()).collect()))
    }

    /// `Some`, `None`, `Ok`, or `Err` when `path` names that variant of `Option` or `Result`: `Option.Some`,
    /// `Result.Err`, or the inferred `.Some` against a scrutinee of that type (`spec/target-typing.md`, TT13). A
    /// program that declares its own `Option` or `Result` keeps its own meaning for the qualified spelling.
    pub(super) fn prelude_variant<'a>(&self, path: &'a [ast::Ident], ty: &Ty) -> Option<&'a str> {
        let [head, variant] = path else { return None };
        let owner = if head.is_inferred() {
            if self.globals.option_payload(ty).is_some() {
                "Option"
            } else if self.globals.result_parts(ty).is_some() {
                "Result"
            } else {
                return None;
            }
        } else if (head.name == "Option" || head.name == "Result") && self.is_prelude_type(&head.name) {
            head.name.as_str()
        } else {
            return None;
        };
        match (owner, variant.name.as_str()) {
            ("Option", "Some" | "None") | ("Result", "Ok" | "Err") => Some(variant.name.as_str()),
            _ => None,
        }
    }

    /// Checks the sub-patterns of a pattern that cannot be matched, against the error type, so their own errors
    /// and bindings are still reported.
    /// `Type.{v.name}(p)` or `.{v.name}(p)`: the variant whose name the checker knows while compiling, with each
    /// payload field bound to a hidden local that `p.{f.name}` reads (RFL13). `_` binds nothing.
    fn reflect_variant_pattern(
        &mut self,
        path: &[ast::Ident],
        name: &ast::Expr,
        binding: Option<&ast::Ident>,
        ty: &Ty,
        owned: bool,
    ) -> Pat {
        let span = name.span;
        let Some(text) = self.computed_name(name) else {
            self.diags.error(
                Code::INVALID_COMPUTED_FIELD,
                span,
                "the variant in `Type.{...}(p)` must be a string literal or the `name` of a `for` variable over \
                 `Type.variants`, so that it is known while compiling (spec/reflection.md, RFL13)",
            );
            return Pat::Wild;
        };
        if *ty == Ty::Error {
            return Pat::Wild;
        }
        let Ty::Enum(a) = ty else {
            self.diags.error(Code::TYPE_MISMATCH, span, format!("expected `{ty}`, found a variant pattern"));
            return Pat::Wild;
        };
        let a = a.clone();
        if !path[0].is_inferred() {
            let mut full = path.to_vec();
            full.push(ast::Ident { name: text.clone(), span });
            if self.variant_pattern(&full, ty, span).is_none() {
                return Pat::Wild;
            }
        }
        let def = &self.globals.enums[a.id];
        let Some(index) = def.variants.iter().position(|v| v.name == text) else {
            self.diags.error(Code::UNKNOWN_NAME, span, format!("`{}` has no variant `{text}`", a.name));
            return Pat::Wild;
        };
        let fields = def.variants[index].fields.clone();
        let subs = fields
            .iter()
            .map(|f| match binding {
                None => Pat::Wild,
                Some(b) => {
                    let hidden = ast::Ident { name: payload_local(&b.name, &f.name), span: b.span };
                    let (id, mode) = self.declare_binding(&hidden, &f.ty, false, owned);
                    Pat::Binding(id, mode)
                }
            })
            .collect();
        Pat::Variant(index, subs)
    }

    fn pattern_children_as_errors(&mut self, kind: &ast::PatternKind, owned: bool) {
        match kind {
            ast::PatternKind::TupleStruct(_, elems) => {
                elems.iter().for_each(|e| {
                    self.pattern(e, &Ty::Error, owned);
                });
            }
            ast::PatternKind::Struct(_, fields, _) => {
                for f in fields {
                    match &f.pattern {
                        Some(sub) => {
                            self.pattern(sub, &Ty::Error, owned);
                        }
                        None => {
                            self.declare_binding(&f.name, &Ty::Error, false, owned);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn lit_pattern(&mut self, lit: &ast::LitPat, ty: &Ty, span: Span) -> Option<Pat> {
        match (lit, ty) {
            (_, Ty::Error) => None,
            (ast::LitPat::Int { value, negative }, Ty::Int(i)) => {
                self.int_value(*value, *negative, *i, span).map(Pat::Int)
            }
            (ast::LitPat::Bool(b), Ty::Bool) => Some(Pat::Bool(*b)),
            (ast::LitPat::Char(c), Ty::Char) => Some(Pat::Char(*c)),
            (ast::LitPat::Str(s), Ty::Str) => Some(Pat::Str(s.clone())),
            _ => {
                let what = match lit {
                    ast::LitPat::Int { .. } => "an integer literal",
                    ast::LitPat::Bool(_) => "a `bool` literal",
                    ast::LitPat::Char(_) => "a character literal",
                    ast::LitPat::Str(_) => "a string literal",
                };
                self.diags.error(Code::TYPE_MISMATCH, span, format!("expected `{ty}`, found {what}"));
                None
            }
        }
    }
}

/// The four prelude names that `Option` and `Result` no longer provide bare (E0305).
pub(super) fn is_removed_prelude_name(name: &str) -> bool {
    matches!(name, "Some" | "None" | "Ok" | "Err")
}

/// The path of an inferred variant pattern, `.Variant`, `.Variant(..)`, or `.Variant { .. }`.
/// The hidden local that holds the payload field `field` of a reflective variant pattern bound to `binding`
/// (RFL13). The name cannot be written in source, so only `binding.{...}` reaches it.
pub(super) fn payload_local(binding: &str, field: &str) -> String {
    format!("{binding}.{{{field}}}")
}

fn inferred_path(kind: &ast::PatternKind) -> Option<&[ast::Ident]> {
    use ast::PatternKind as P;
    match kind {
        P::Path(path) | P::TupleStruct(path, _) | P::Struct(path, ..)
            if path.first().is_some_and(|h| h.is_inferred()) =>
        {
            Some(path)
        }
        _ => None,
    }
}
