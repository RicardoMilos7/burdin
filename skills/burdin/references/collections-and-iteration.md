# Collections, Iteration, and Sorting

API: [`List`, `Map`, `Set`, `Deque` in the std docs](https://ricardomilos7.github.io/burdin/api/);
guide: [collections](https://ricardomilos7.github.io/burdin/guide/collections/) and
[closures and iterators](https://ricardomilos7.github.io/burdin/guide/closures-and-iterators/).

## The Collections

| Type | Make | Common methods |
| --- | --- | --- |
| `List<T>` | `List<T>.new()`, `List.from([1, 2])`, `.collect<List<T>>()` | `push`, `pop`, `len`, `is_empty`, `first`, `last`, `get(i)`, `xs[i]`, `contains(&x)`, `sort`, `iter`, `as_slice` |
| `Map<K, V>` | `Map<K, V>.new()` | `insert(k, v)`, `get(&k)`, `get_mut(&k)`, `contains_key(&k)`, `remove(&k)`, `get_or_insert(k, v)`, `update(&k, f)`, `keys`, `values`, `iter`, `into_values` |
| `Set<T>` | `Set<T>.new()` | `insert(x)`, `contains(&x)`, `remove(&x)`, `len` |
| `Deque<T>` | `Deque<T>.new()` | `push_back`, `push_front`, `pop_front`, `pop_back` |

- **Inserting takes ownership; looking up borrows.** `map.insert(key, value)`
  moves both in; `map.get(&key)`, `map.contains_key(&key)`, `map.remove(&key)`,
  and `set.contains(&x)` take a reference to the key type. For a
  `Map<String, V>`, write `map.get(&String.from("k"))` or keep the key in a
  local and pass `&key`.
- `get` returns `Option<&V>`; read it with `match`, `if let`, or
  `.map(|v: &V|: U { ... })`. A key needs `Eq` (and a struct key `Hash`).
- A map has no order. To print in a stable order, collect and sort the keys.
- There is no entry API: use `get_or_insert`, `get_or`, `update`, or `upsert`.

```burdin
fn main() {
    let mut counts = Map<String, i32>.new()
    for word in "b a b c b".split_whitespace() {
        *counts.get_or_insert(String.from(word), 0) += 1
    }
    counts.update(&String.from("a"), |n: &mut i32| { *n = *n + 10 })
    let missing = counts.get(&String.from("zed")).map(|n: &i32|: i32 { *n }) orelse 0
    let mut keys = counts.keys().cloned().to_list()
    keys.sort()
    for k in keys.iter() {
        println("{k} {*counts.get(&k).unwrap()}")
    }
    println("zed {missing}")
}
```

## What a `for` Loop Binds, and When to Write `&x`

| You write | The loop variable | The collection |
| --- | --- | --- |
| `for x in list` / `for x in list.iter()` | the element, read in place | still usable afterwards |
| `for x in mut list` / `list.iter_mut()` | `&mut T`; write `*x = ...` | still usable afterwards |
| `for x in list.into_iter()` | each element by value (owned) | consumed |
| `for (k, v) in map` / `map.iter()` | the key and value, read in place | still usable afterwards |
| `for v in map.into_values()` | each value by value | consumed |

A loop over a borrowed collection names **the element itself**, not a
reference: read fields and call methods directly (`x.name`, `x.len()`), copy a
`Copy` element by using it, and **write `&x` where a `&T` is expected**. The
compiler's `E0003` says "write `&` to borrow it" with a fix:

```burdin fails E0003
fn main() {
    let names = List.from([String.from("a"), String.from("a")])
    let mut seen = Set<String>.new()
    for name in names.iter() {
        if !seen.contains(name) {
            seen.insert(name.clone())
        }
    }
}
```

```burdin
fn show(s: &String) {
    println("{s}")
}

fn main() {
    let nums = List.from([1, 2, 3, 2])
    let names = List.from([String.from("a"), String.from("a")])
    let mut seen = Set<i32>.new()
    for n in nums.iter() {
        if !seen.contains(&n) {
            seen.insert(n)
        }
    }
    let mut seen_names = Set<String>.new()
    for name in names.iter() {
        show(&name)
        if !seen_names.contains(&name) {
            seen_names.insert(name.clone())
        }
    }
    println("{seen.len()} distinct numbers, {seen_names.len()} distinct names")
}
```

A loop borrows its collection, so pushing to or removing from the same
collection inside the loop is `E0111`. Collect the changes into a new list
and apply them after the loop.

## Maps: Iterate Without Leaking

`burdin test` fails any test that leaks memory, and one map pattern leaks
today: discarding the key with `_` while consuming the map
(`for (_, v) in map.into_iter()`) leaks each key when the value is a struct
(issue #1286). Use one of these instead:

```burdin
struct Tally {
    n: usize,
}

fn main() {
    println("ok")
}

test "values without leaking the keys" {
    let mut totals = Map<String, Tally>.new()
    totals.insert(String.from("Rust"), Tally { n: 2 })
    totals.insert(String.from("Go"), Tally { n: 1 })

    let mut sum: usize = 0
    for (_, t) in totals.iter() {
        sum = sum + t.n
    }

    let mut moved = List<usize>.new()
    for t in totals.into_values() {
        moved.push(t.n)
    }
    assert_eq(sum, 3)?
    assert_eq(moved.len(), 2)?
}
```

When a test reports `test leak: N allocation(s) leaked`, look for a value that
is consumed and partly discarded: a `_` pattern over owned data, or a struct
moved out of a collection and dropped half-way. Binding the part to a name
(`(_k, v)`) frees it.

## Sorting

- `list.sort()` sorts ascending; the element type needs `Ord` (derive it with
  `: Ord`, which also gives `==`; a struct with an `f64` field cannot).
- `sort_by(|a: &T, b: &T|: Ordering { ... })` takes a comparator; `Ordering`
  (`Less`, `Equal`, `Greater`) is in the prelude. `sort_by_key(|x: &T|: K { ... })`
  sorts by a key; wrap it in `Reverse { value: ... }` for descending order.
  The stable sorts are `sort`, `sort_by`, `sort_by_key`; `sort_unstable_by`
  is faster.
- **`cmp` borrows its argument:** `a.n.cmp(&b.n)`. Chain ties with
  `.then(...)`, reverse with `.reverse()` or by swapping `a` and `b`.
- Floats have no `cmp`; use `a.total_cmp(b)` (it takes the `f64` by value).

```burdin
struct Row: Clone, Debug {
    name: String,
    count: usize,
}

fn main() {
    let mut rows = List<Row>.new()
    rows.push(Row { name: String.from("b"), count: 2 })
    rows.push(Row { name: String.from("a"), count: 2 })
    rows.push(Row { name: String.from("c"), count: 9 })
    // Most first; ties by name, ascending.
    rows.sort_by(|a: &Row, b: &Row|: Ordering { b.count.cmp(&a.count).then(a.name.cmp(&b.name)) })
    for r in rows.iter() {
        println("{r.name} {r.count}")
    }

    let mut pairs = List.from([(String.from("x"), 3), (String.from("y"), 1)])
    pairs.sort_by(|a: &(String, i32), b: &(String, i32)|: Ordering { a.1.cmp(&b.1) })
    println("{pairs:?}")

    let mut nums = List.from([3, 1, 2])
    nums.sort_by_key(|x: &i32|: Reverse<i32> { Reverse { value: *x } })
    println("{nums:?}")
}
```

## Enums with `match` and Closures

A closure borrows what it captures. Using a non-`Copy` enum value by value
inside it (passing it to a function that takes `m: Mode`) moves out of that
borrow, which is `E0101`:

```burdin fails E0101
enum Mode {
    Count,
    Sum,
}

fn apply(m: Mode, n: i32): i32 {
    match m {
        Mode.Count => 1,
        Mode.Sum => n,
    }
}

fn main() {
    let m = Mode.Sum
    let ys = List.from([1, 2, 3]).iter().map(|x: i32|: i32 { apply(m, x) }).to_list()
    println("{ys:?}")
}
```

A unit-only enum (no payloads) should derive `Copy`, and `Eq` to compare it
with `==`; then it can be passed by value anywhere, closures included:

```burdin
enum Mode: Copy, Eq {
    Count,
    Sum,
}

fn apply(m: Mode, n: i32): i32 {
    match m {
        Mode.Count => 1,
        Mode.Sum => n,
    }
}

fn main() {
    let m = Mode.Sum
    let xs = List.from([1, 2, 3])
    let ys = xs.iter().map(|x: i32|: i32 { apply(m, x) }).to_list()
    if m == Mode.Sum {
        println("{ys:?}")
    }
}
```

An enum with owned payloads (`String`, `List`) cannot be `Copy`: give the
function a `&Mode` parameter and pass `&m`, or `.clone()` it (derive
`Clone`).

## Iterator Adapters

Collections and ranges take lazy adapters directly: `map`, `filter`,
`enumerate`, `zip`, `take`, `skip`, `rev`, `flat_map`, `take_while`, then a
consumer: `to_list()`, `collect<List<T>>()`, `count()`, `sum()`, `fold`,
`any`, `all`, `find`, `position`, `min_by_key`, `max_by_key`.

A closure passed to an adapter infers its parameter types, so leave them off
unless the compiler asks (a closure in a plain `let` needs them). The item
type is not always what it looks like: `list.iter()` over a `List<String>`
yields `&String`, so `filter`, which passes a reference to each item, gives
its closure a `& &String` (written with a space; `&&` is the logical-and
token). Letting the compiler infer it avoids the problem:

```burdin
fn main() {
    let words = List.from([String.from("pear"), String.from("fig"), String.from("apple")])
    let long = words.iter().filter(|w| w.len() > 3).count()
    let kept: List<String> = words.iter().filter(|w| w.len() > 3).cloned().to_list()
    let lens = words.iter().map(|w| w.len()).to_list()
    let total: i32 = (1..=4).map(|n| n * n).sum()
    let sum = List.from([1, 2, 3]).iter().fold(0, |acc, n| acc + n)
    for (i, w) in words.iter().enumerate() {
        println("{i}: {w}")
    }
    let square = |n: i32|: i32 { n * n }
    println("{long} long {kept:?} {lens:?} {total} {sum} {square(4)}")
}
```
