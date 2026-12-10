# `collections`

Official extra data structures package for Burdin (stage 3, issue #577). Import it with `use collections` — no
`burdin.toml` entry is required.

## Included data structures

- **`BTreeMap<K, V>` & `BTreeSet<T>`** — ordered map and set backed by a B-tree (`first_key`, `last_key`, `range`,
  sorted `keys`/`entries`).
- **`IndexMap<K, V>` & `IndexSet<T>`** — hash map and set preserving insertion order with O(1) index access,
  O(1) `swap_remove`, and order-preserving `shift_remove`.
- **`SmallList<T, const N: usize>`** — small-size-optimized list storing up to `N` elements inline before spilling to
  the heap.
- **`BitSet` & `BitVec`** — packed 64-bit-word bit set (`union`, `intersection`, `difference`, `symmetric_difference`)
  and bit vector (`push`, `pop`, `set`, `toggle`, `count_ones`, `count_zeros`).
- **`RingBuffer<T>`** — fixed-capacity FIFO ring buffer with non-overwriting `try_push` and overwriting
  `push_overwrite`.
- **`SlotMap<V>` & `SlotKey`** — sparse associative container with generational keys that reject stale handles after
  removal and slot reuse.
- **`TypedArena<T>` & `StringInterner`** — bump-allocated arena and deduplicating string interner (`Symbol`) built on
  `std.alloc.Arena` (`Allocator`).
- **`LruCache<K, V>` & `LfuCache<K, V>`** — bounded LRU and LFU caches supporting count-based (`new`),
  weight/size-based (`with_max_weight`), or combined (`with_limits`) eviction.

## Examples

Runnable examples for every data structure live in `packages/collections/examples/`:

- `examples/btree.bd`
- `examples/index_map.bd`
- `examples/small_list.bd`
- `examples/bitset.bd`
- `examples/ring_buffer.bd`
- `examples/slot_map.bd`
- `examples/arena_interner.bd`
- `examples/cache.bd`

Run any example with:

```sh
BURDIN_PACKAGES=packages burdin run packages/collections/examples/btree.bd
```

## Testing

```sh
burdin test packages/collections
burdin test --release packages/collections
python3 tests/check_collections.py
```
