# `collections`

Official extra data structures package for Carrot (stage 3, issue #577). Import it with `use collections` — no
`carrot.toml` entry is required.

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

- `examples/btree.ct`
- `examples/index_map.ct`
- `examples/small_list.ct`
- `examples/bitset.ct`
- `examples/ring_buffer.ct`
- `examples/slot_map.ct`
- `examples/arena_interner.ct`
- `examples/cache.ct`

Run any example with:

```sh
CARROT_PACKAGES=packages carrot run packages/collections/examples/btree.ct
```

## Testing

```sh
carrot test packages/collections
carrot test --release packages/collections
target/carrot_test_driver check_collections
```
