//! Checking in two rounds (`spec/ctlib.md`, CL11) and the snapshot of the first (CL12): a program checked on top of
//! a library round gets what one round gives it, and a snapshot read back gives the program the state that wrote it.

use crate::library::Library;
use crate::session::Sema;
use crate::{CheckCache, EntryMode, Module, Package, library_only, program_round, run_check, snapshot};
use carrot_diag::{Diagnostics, FileId, SourceMap};
use carrot_syntax::ast;

/// A small library in the place of `std`: types, an impl, a generic type, a constant, a default argument, and a
/// closure, which the rounds treat as they treat `std`.
const LIB: &str = "
struct Pair {
    a: i32,
    b: i32
}

Pair {
    fn sum(self): i32 { self.a + self.b }
}

struct Holder<T> {
    value: T
}

Holder<T> {
    fn get(self): T { self.value }
}

const BASE: i32 = 40

fn add(a: i32, b: i32 = 2): i32 { a + b }

fn apply(x: i32): i32 {
    let f = |y: i32| y + 1
    f(x)
}

fn unused(x: i32): i32 { x * 3 }
";

/// The program's own constant comes after the library's default-argument constant: its id must not take the
/// default's.
const MAIN: &str = "use std.lib

const LOCAL: i32 = 5

fn main() {
    let p = lib.Pair { a: 1, b: 2 }
    let h = lib.Holder<i32> { value: lib.BASE }
    let total = p.sum() + h.get() + lib.add(LOCAL) + lib.apply(1)
}
";

struct Files {
    sources: SourceMap,
    main_file: FileId,
    lib_file: FileId,
    main_ast: ast::File,
    lib_ast: ast::File,
}

fn files(main: &str) -> Files {
    files_with(LIB, main)
}

fn files_with(lib: &str, main: &str) -> Files {
    files_after(0, lib, main)
}

/// The files of a program that has `before` other files ahead of them, which shifts every file id.
fn files_after(before: usize, lib: &str, main: &str) -> Files {
    let mut sources = SourceMap::default();
    for i in 0..before {
        sources.add(format!("other{i}.ct"), String::new());
    }
    let main_file = sources.add("main.ct".to_string(), main.to_string());
    let lib_file = sources.add("lib.ct".to_string(), lib.to_string());
    let mut diags = Diagnostics::default();
    let main_ast = carrot_syntax::parse(main_file, main, &mut diags);
    let lib_ast = carrot_syntax::parse(lib_file, lib, &mut diags);
    assert!(!diags.has_errors(), "{:?}", errors(&diags));
    Files { sources, main_file, lib_file, main_ast, lib_ast }
}

/// The packages with the library first, as the rounds order them.
fn packages(f: &Files) -> Vec<Package<'_>> {
    vec![
        Package {
            name: "std".to_string(),
            is_root: false,
            edition: Default::default(),
            deps: Vec::new(),
            root_module: None,
            official: Vec::new(),
            library: Library::Bundled,
            content: None,
            link_libs: Vec::new(),
            modules: vec![Module { file: f.lib_file, path: vec!["lib".to_string()], ast: &f.lib_ast }],
        },
        Package {
            name: "app".to_string(),
            is_root: true,
            edition: Default::default(),
            deps: vec![("std".to_string(), 0)],
            root_module: None,
            official: Vec::new(),
            library: Library::No,
            content: None,
            link_libs: Vec::new(),
            modules: vec![Module { file: f.main_file, path: Vec::new(), ast: &f.main_ast }],
        },
    ]
}

/// The state after the round of the first of `packages`, which is the library.
fn check_library<'a>(packages: &'a [Package<'a>], sources: &'a SourceMap, cache: &mut CheckCache) -> Option<Sema<'a>> {
    crate::check_library(Sema::empty(EntryMode::Build, false, sources), packages, 0, |_, _| {}, cache)
}

/// The errors of `diags`, rendered.
fn errors(diags: &Diagnostics) -> Vec<String> {
    diags
        .iter()
        .filter(|d| d.severity == carrot_diag::Severity::Error)
        .map(|d| format!("{} {}:{} {}", d.code.0, d.span.lo, d.span.hi, d.message))
        .collect()
}

/// The names of the functions whose bodies were checked, sorted.
fn checked(program: &carrot_tir::Program) -> Vec<String> {
    let mut names: Vec<String> =
        program.functions.iter().filter(|f| f.body_checked && !f.symbolic).map(|f| f.name.clone()).collect();
    names.sort();
    names
}

#[test]
fn two_rounds_check_what_one_round_checks() {
    let f = files(MAIN);
    let packages = packages(&f);
    let mut cache = CheckCache::disabled();
    let mut one_diags = Diagnostics::default();
    let one = run_check(&packages, 1, 0, EntryMode::Build, false, &f.sources, &mut one_diags, &mut cache, true)
        .expect("one round");
    assert_eq!(errors(&one_diags), Vec::<String>::new());

    let sema = check_library(&packages, &f.sources, &mut cache).expect("the library checks");
    let mut two_diags = Diagnostics::default();
    let two = program_round(sema, &packages, (1, 0), EntryMode::Build, &mut two_diags, &mut cache).expect("two rounds");
    assert_eq!(errors(&two_diags), Vec::<String>::new());
    // The second round reaches the same bodies (the frozen ones included) and no others.
    assert_eq!(checked(&two), checked(&one));
    assert!(!checked(&two).iter().any(|n| n.ends_with("unused")), "{:?}", checked(&two));
    // The program's constant and the library's default each keep a constant of their own.
    let names: Vec<&str> = two.consts.iter().map(|c| c.name.as_str()).collect();
    assert!(names.iter().any(|n| n.ends_with("LOCAL")), "{names:?}");
    assert!(names.iter().any(|n| n.starts_with("default `b`")), "{names:?}");
    // `main` reads the program's constant and the library's default each by its own id.
    let main = two.functions.iter().find(|f| f.name == "main").expect("main");
    let mut used = ConstUses(Vec::new());
    carrot_tir::visit::walk_block(&mut used, &main.body);
    let mut read: Vec<&str> = used.0.iter().map(|id| two.consts[id.0].name.as_str()).collect();
    read.sort();
    assert_eq!(read, ["LOCAL", "default `b` of `std.lib.add`", "std.lib.BASE"]);
}

/// The constants a body reads.
struct ConstUses(Vec<carrot_tir::ConstId>);

impl carrot_tir::visit::Visit for ConstUses {
    fn expr(&mut self, e: &carrot_tir::Expr) {
        if let carrot_tir::ExprKind::Const(id) = &e.kind {
            self.0.push(*id);
        }
        carrot_tir::visit::walk_expr(self, e);
    }
}

#[test]
fn a_program_with_errors_gets_the_errors_of_one_round() {
    let main = "use std.lib\n\nfn main() {\n    let p = lib.Pair { a: 1, b: 2 }\n    let x: bool = p.sum()\n}\n";
    let f = files(main);
    let packages = packages(&f);
    let mut cache = CheckCache::disabled();
    let mut one_diags = Diagnostics::default();
    run_check(&packages, 1, 0, EntryMode::Build, false, &f.sources, &mut one_diags, &mut cache, true);
    let sema = check_library(&packages, &f.sources, &mut cache).expect("the library checks");
    let mut two_diags = Diagnostics::default();
    program_round(sema, &packages, (1, 0), EntryMode::Build, &mut two_diags, &mut cache);
    assert!(!errors(&one_diags).is_empty());
    assert_eq!(errors(&two_diags), errors(&one_diags));
}

#[test]
fn a_snapshot_read_back_gives_the_program_the_state_that_wrote_it() {
    let f = files(MAIN);
    let packages = packages(&f);
    let mut cache = CheckCache::disabled();
    let module_asts = vec![&f.lib_ast];
    let files = vec![f.lib_file];

    let sema = check_library(&packages, &f.sources, &mut cache).expect("the library checks");
    let bytes: &'static [u8] = Box::leak(snapshot::save(&sema).into_boxed_slice());
    let mut diags = Diagnostics::default();
    let direct = program_round(sema, &packages, (1, 0), EntryMode::Build, &mut diags, &mut cache).expect("direct");
    assert_eq!(errors(&diags), Vec::<String>::new());

    let loaded = snapshot::load(bytes, module_asts.clone(), files.clone(), EntryMode::Build, false, &f.sources)
        .expect("the snapshot reads back");
    // What was read writes as many bytes again (a hash set may list its members in another order).
    assert_eq!(snapshot::save(&loaded).len(), bytes.len());
    let mut diags = Diagnostics::default();
    let read = program_round(loaded, &packages, (1, 0), EntryMode::Build, &mut diags, &mut cache).expect("read");
    assert_eq!(errors(&diags), Vec::<String>::new());
    assert_eq!(format!("{read:?}"), format!("{direct:?}"));
}

#[test]
fn a_snapshot_preserves_nested_interface_defaults_and_can_specialize_new_receivers() {
    let lib = r"
struct Envelope<T> { payload: T }
interface Relay<M> {
    fn echo(&self, value: M): M { value }
}
struct Form {}
Form : Relay<Envelope<i32>> {}
type MessageAlias = Envelope<Envelope<i32>>
struct Aliased {}
Aliased : Relay<MessageAlias> {}
struct Generic<T> { marker: T }
Generic<T> : Relay<Envelope<T>> {}
";
    let main = r"
use std.lib
fn main() {
    let form = lib.Form {}
    let a = form.echo(lib.Envelope<i32> { payload: 7 })
    let generic = lib.Generic<bool> { marker: false }
    let b = generic.echo(lib.Envelope<bool> { payload: true })
    let wrapped = lib.MessageAlias { payload: a }
    let c = lib.Aliased {}.echo(wrapped)
    let _: (i32, bool) = (c.payload.payload, b.payload)
}
";
    let f = files_with(lib, main);
    let packages = packages(&f);
    let mut cache = CheckCache::disabled();
    let sema = check_library(&packages, &f.sources, &mut cache).expect("the library checks");
    let bytes = Box::leak(snapshot::save(&sema).into_boxed_slice());
    let loaded = snapshot::load(bytes, vec![&f.lib_ast], vec![f.lib_file], EntryMode::Build, false, &f.sources)
        .expect("the snapshot reads back");
    let mut diags = Diagnostics::default();
    let program =
        program_round(loaded, &packages, (1, 0), EntryMode::Build, &mut diags, &mut cache).expect("the program checks");
    assert!(errors(&diags).is_empty(), "{:?}", errors(&diags));
    for (name, ty) in
        [("Form.echo", "Envelope<i32>"), ("Aliased.echo", "Envelope<i32>>"), ("Generic<bool>.echo", "Envelope<bool>")]
    {
        let found = program.functions.iter().find(|f| f.name.ends_with(name)).expect("inherited method");
        assert!(found.body_checked, "{name}");
        assert!(found.ret.to_string().ends_with(ty), "{}: {}", found.name, found.ret);
        assert_eq!(found.locals[found.params[1].0].ty, found.ret);
    }
}

/// The library's files have other ids in a program with other files: everything a snapshot keeps about a file follows
/// them. An `unsafe` iterator's items are told apart by the place of its `next` (`spec/memory-rules.md`, RT6).
#[test]
fn a_snapshot_reads_back_into_a_program_with_other_file_ids() {
    let lib = format!(
        "{LIB}\ninterface Iterator<T> {{\n    fn next(&mut self): T\n}}\n\nstruct Count {{ n: i32 }}\n\n\
         unsafe Count : Iterator<i32> {{\n    fn next(&mut self): i32 {{ self.n }}\n}}\n"
    );
    let writer = files_with(&lib, MAIN);
    let mut cache = CheckCache::disabled();
    let written = packages(&writer);
    let sema = check_library(&written, &writer.sources, &mut cache).expect("the library checks");
    assert!(!sema.globals.distinct_item_fns.is_empty(), "the library has a distinct-item iterator");
    let bytes: &'static [u8] = Box::leak(snapshot::save(&sema).into_boxed_slice());

    let reader = files_after(3, &lib, MAIN);
    let loaded =
        snapshot::load(bytes, vec![&reader.lib_ast], vec![reader.lib_file], EntryMode::Build, false, &reader.sources)
            .expect("the snapshot reads back");
    assert!(loaded.globals.distinct_item_fns.iter().all(|(file, _)| *file == reader.lib_file));

    // The program on top of it is the one this program's own library round gives, places included.
    let packages = packages(&reader);
    let own = check_library(&packages, &reader.sources, &mut cache).expect("the library checks");
    let mut diags = Diagnostics::default();
    let direct = program_round(own, &packages, (1, 0), EntryMode::Build, &mut diags, &mut cache).expect("direct");
    let read = program_round(loaded, &packages, (1, 0), EntryMode::Build, &mut diags, &mut cache).expect("read");
    assert_eq!(errors(&diags), Vec::<String>::new());
    assert_eq!(format!("{read:?}"), format!("{direct:?}"));
}

#[test]
fn a_damaged_snapshot_is_refused() {
    let f = files(MAIN);
    let packages = packages(&f);
    let mut cache = CheckCache::disabled();
    let sema = check_library(&packages, &f.sources, &mut cache).expect("the library checks");
    let bytes = snapshot::save(&sema);
    for cut in [0, 1, bytes.len() / 3, bytes.len() / 2, bytes.len() - 1] {
        let part: &'static [u8] = Box::leak(bytes[..cut].to_vec().into_boxed_slice());
        assert!(
            snapshot::load(part, vec![&f.lib_ast], vec![f.lib_file], EntryMode::Build, false, &f.sources).is_none(),
            "a snapshot cut at {cut} of {} was read",
            bytes.len()
        );
    }
}

/// A state written from a read state copies the parts that were not made and writes the made ones again; the copied
/// state reads back to the same program as one written in full (CL12), also under other file ids, and a damaged copy
/// is refused.
#[test]
fn a_snapshot_with_copied_parts_reads_back_to_the_same_state() {
    let lib = format!(
        "{LIB}\ninterface Label {{\n    fn label(self): i32 {{ 7 }}\n}}\n\nstruct Labeled: Label {{\n    x: i32\n}}\n"
    );
    let main = "use std.lib\n\nfn main() {\n    let l = lib.Labeled { x: 1 }\n    let p = lib.Pair { a: 1, b: 2 }\n    \
                let h = lib.Holder<i32> { value: lib.BASE }\n    let _ = l.label() + p.sum() + h.get() + lib.add(lib.apply(1))\n}\n";
    let writer = files_with(&lib, main);
    let wpackages = packages(&writer);
    let mut cache = CheckCache::disabled();
    let sema = check_library(&wpackages, &writer.sources, &mut cache).expect("the library checks");
    let full: &'static [u8] = Box::leak(snapshot::save(&sema).into_boxed_slice());
    let loaded =
        snapshot::load(full, vec![&writer.lib_ast], vec![writer.lib_file], EntryMode::Build, false, &writer.sources)
            .expect("the snapshot reads back");
    // Make one entry in a table written by `Encode`, and leave the rest untouched.
    let _ = &loaded.globals.sigs[0];
    let copied = Box::leak(snapshot::save(&loaded).into_boxed_slice());
    assert_eq!(loaded.globals.sigs.made().count(), 1, "saving made the other signatures");
    assert_eq!(loaded.globals.structs.made().count(), 0, "saving decoded the structs");
    assert_eq!(loaded.tpl.structs.made().count(), 0, "saving decoded the struct templates");
    assert_eq!(loaded.fn_items.made().count(), 0, "saving decoded the function items");
    assert!(!loaded.globals.prelude.is_made(), "saving decoded the prelude");
    assert!(loaded.globals.modules.iter().all(|m| !m.names.is_made()), "saving decoded a module's names");

    let mut program = |sema| {
        let mut diags = Diagnostics::default();
        let program =
            program_round(sema, &wpackages, (1, 0), EntryMode::Build, &mut diags, &mut cache).expect("the program");
        assert_eq!(errors(&diags), Vec::<String>::new());
        format!("{program:?}")
    };
    let written = program(
        snapshot::load(full, vec![&writer.lib_ast], vec![writer.lib_file], EntryMode::Build, false, &writer.sources)
            .expect("the full state reads back"),
    );
    let read = program(
        snapshot::load(copied, vec![&writer.lib_ast], vec![writer.lib_file], EntryMode::Build, false, &writer.sources)
            .expect("the copied state reads back"),
    );
    assert_eq!(read, written);

    // The same state under other file ids, saved again from what was read and checked against a library checked there.
    let reader = files_after(3, &lib, main);
    let rpackages = packages(&reader);
    let loaded =
        snapshot::load(copied, vec![&reader.lib_ast], vec![reader.lib_file], EntryMode::Build, false, &reader.sources)
            .expect("the copied state reads back with other file ids");
    let copied_reader = Box::leak(snapshot::save(&loaded).into_boxed_slice());
    assert_eq!(loaded.globals.sigs.made().count(), 0, "saving decoded the reader's signatures");
    assert_eq!(loaded.tpl.structs.made().count(), 0, "saving decoded the reader's templates");
    let mut diags = Diagnostics::default();
    let own = program_round(
        check_library(&rpackages, &reader.sources, &mut cache).expect("the reader's library checks"),
        &rpackages,
        (1, 0),
        EntryMode::Build,
        &mut diags,
        &mut cache,
    )
    .expect("the reader's program");
    assert_eq!(errors(&diags), Vec::<String>::new());
    let mut diags = Diagnostics::default();
    let read = program_round(
        snapshot::load(
            copied_reader,
            vec![&reader.lib_ast],
            vec![reader.lib_file],
            EntryMode::Build,
            false,
            &reader.sources,
        )
        .expect("the reader's copied state reads back"),
        &rpackages,
        (1, 0),
        EntryMode::Build,
        &mut diags,
        &mut cache,
    )
    .expect("the reader's program from the copied state");
    assert_eq!(errors(&diags), Vec::<String>::new());
    assert_eq!(format!("{read:?}"), format!("{own:?}"));

    for cut in [0, 1, copied.len() / 3, copied.len() / 2, copied.len() - 1] {
        let part: &'static [u8] = Box::leak(copied[..cut].to_vec().into_boxed_slice());
        assert!(
            snapshot::load(
                part,
                vec![&reader.lib_ast],
                vec![reader.lib_file],
                EntryMode::Build,
                false,
                &reader.sources
            )
            .is_none(),
            "a copied state cut at {cut} of {} was read",
            copied.len()
        );
    }
}

/// The names of the functions whose code a library archive holds, by index.
fn precompiled(program: &carrot_tir::Program) -> Vec<(usize, String)> {
    let library = program.precompiled.as_ref().expect("the program is checked on top of a library");
    let functions = program.functions.iter().enumerate();
    functions.filter(|(i, _)| library.owner(*i).is_some()).map(|(i, f)| (i, f.name.clone())).collect()
}

#[test]
fn the_program_of_the_library_alone_has_every_function_a_program_takes_from_it() {
    // `broken` names something only `carrot test` provides, as the helpers of `std`'s tests do: neither it nor what
    // calls it is kept.
    let lib = format!(
        "{LIB}\nfn held(): i32 {{\n    let h = Holder<i32> {{ value: 3 }}\n    h.get()\n}}\n\n\
         fn broken() {{ testout.line(\"x\") }}\n\nfn calls_broken() {{ broken() }}\n"
    );
    let f = files_with(&lib, MAIN);
    let packages = packages(&f);
    let mut cache = CheckCache::disabled();
    let round = |cache: &mut CheckCache| {
        let mut sema = check_library(&packages, &f.sources, cache).expect("the library checks");
        sema.library_keys = vec!["key".to_string()];
        sema.library_consts = sema.const_decls.len();
        sema
    };
    let mut diags = Diagnostics::default();
    let alone = library_only(round(&mut cache), 0, &mut diags, &mut cache).expect("the library's program");
    assert_eq!(errors(&diags), Vec::<String>::new());
    let mut diags = Diagnostics::default();
    let program = program_round(round(&mut cache), &packages, (1, 0), EntryMode::Build, &mut diags, &mut cache)
        .expect("the program");
    assert_eq!(errors(&diags), Vec::<String>::new());

    let held = precompiled(&alone);
    assert_eq!(held, precompiled(&program));
    // Every one of them has its body in the library's program, whether or not this program reaches it.
    assert!(held.iter().all(|(i, _)| alone.functions[*i].body_checked), "{held:?}");
    let has = |name: &str| held.iter().any(|(_, n)| n == name);
    assert!(has("std.lib.unused") && has("std.lib.add"), "{held:?}");
    assert!(held.iter().any(|(_, n)| n.contains("Holder<i32>")), "the instance the library uses: {held:?}");
    assert!(!has("std.lib.broken") && !has("std.lib.calls_broken") && !has("main"), "{held:?}");
    assert!(alone.main.is_none());
}

/// A dependency is checked on top of the state of the library before it, read back from its bytes: each function
/// belongs to the library that checked it first, an instance of the earlier library's generic type included, and the
/// program gets what one round gives.
#[test]
fn a_library_is_checked_on_top_of_the_one_before_it() {
    let mid = "use std.lib\n\nfn kept(): u8 {\n    let h = lib.Holder<u8> { value: 7 as u8 }\n    h.get()\n}\n\n\
               fn twice(x: i32 = 4): i32 { lib.add(x, x) + lib.apply(x) }\n";
    let main = "use mid\nuse std.lib\n\nfn main() {\n    let a = mid.twice() + lib.add(1)\n    let b = mid.kept()\n    \
                let h = lib.Holder<u8> { value: b }\n    let c = h.get()\n}\n";
    let mut f = files(main);
    let mid_file = f.sources.add("mid.ct".to_string(), mid.to_string());
    let mut diags = Diagnostics::default();
    let mid_ast = carrot_syntax::parse(mid_file, mid, &mut diags);
    assert!(!diags.has_errors(), "{:?}", errors(&diags));
    let mut packages = packages(&f);
    packages.insert(
        1,
        Package {
            name: "mid".to_string(),
            is_root: false,
            edition: Default::default(),
            deps: vec![("std".to_string(), 0)],
            root_module: Some(0),
            official: Vec::new(),
            library: Library::Dependency,
            content: None,
            link_libs: Vec::new(),
            modules: vec![Module { file: mid_file, path: vec!["mid".to_string()], ast: &mid_ast }],
        },
    );
    packages[2].deps.push(("mid".to_string(), 1));

    let mut cache = CheckCache::disabled();
    let mut one_diags = Diagnostics::default();
    let one = run_check(&packages, 2, 0, EntryMode::Build, false, &f.sources, &mut one_diags, &mut cache, true)
        .expect("one round");
    assert_eq!(errors(&one_diags), Vec::<String>::new());

    // Every state goes through its bytes, as when the library before was built by another run.
    let read_back = |sema: Sema, count: usize| {
        let bytes: &'static [u8] = Box::leak(snapshot::save(&sema).into_boxed_slice());
        let modules = || packages[..count].iter().flat_map(|p| &p.modules);
        let (asts, files) = (modules().map(|m| m.ast).collect(), modules().map(|m| m.file).collect());
        let mut sema = snapshot::load(bytes, asts, files, EntryMode::Build, false, &f.sources).expect("reads back");
        sema.library_keys = (0..count).map(|i| format!("key{i}")).collect();
        sema.library_consts = sema.const_decls.len();
        sema
    };
    let chain = |cache: &mut CheckCache| {
        let first = read_back(check_library(&packages, &f.sources, cache).expect("the first library checks"), 1);
        read_back(crate::check_library(first, &packages, 1, |_, _| {}, cache).expect("the second library checks"), 2)
    };
    let mut diags = Diagnostics::default();
    let program = program_round(chain(&mut cache), &packages, (2, 0), EntryMode::Build, &mut diags, &mut cache)
        .expect("the program");
    assert_eq!(errors(&diags), Vec::<String>::new());
    assert_eq!(checked(&program), checked(&one));

    let owner = |name: &str| {
        let i = program.functions.iter().position(|f| f.name == name).unwrap_or_else(|| panic!("no `{name}`"));
        program.precompiled.as_ref().expect("libraries").owner(i)
    };
    assert_eq!(owner("std.lib.add"), Some(0));
    assert_eq!(owner("mid.twice"), Some(1));
    assert_eq!(owner("main"), None);
    let instance = program.functions.iter().find(|f| f.name.contains("Holder<u8>")).expect("the instance");
    assert_eq!(owner(&instance.name), Some(1));

    // The second library's program holds its own bodies, and leaves the first's to it.
    let mut diags = Diagnostics::default();
    let alone = library_only(chain(&mut cache), 1, &mut diags, &mut cache).expect("the library's program");
    assert_eq!(errors(&diags), Vec::<String>::new());
    let bodies = checked(&alone);
    assert!(bodies.contains(&"mid.kept".to_string()) && bodies.contains(&instance.name), "{bodies:?}");
    assert!(!bodies.contains(&"std.lib.unused".to_string()), "{bodies:?}");
}
