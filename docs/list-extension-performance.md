# Extending a List from a slice

`List.extend_from_slice` reserves capacity once and then writes each cloned item
into its already-reserved slot, advancing the length after each write. It no
longer calls the general-purpose `push` growth check for every element.
Capacity, allocation policy, the clone order, and custom allocator handling are
unchanged.

Prebuilt Linux x86-64 programs repeatedly extended a pre-reserved list from a
slice, changed the source's first item each round, and checked a checksum and
capacity. The same compiler build settings were used on both sides. Timings
are isolated from compilation and report nine alternating pairs on one pinned
CPU, comparing each pair before taking the median percentage.

| Source slice | Dev baseline → candidate | Dev paired change | Release baseline → candidate | Release paired change |
| --- | ---: | ---: | ---: | ---: |
| 16 × u64 | 9.16 → 7.60 ms | −17.0% | 1.83 → 1.46 ms | −16.1% |
| 4,096 × u64 | 28.90 → 22.81 ms | −21.4% | 3.24 → 1.43 ms | −56.4% |
| 65,536 × u64 | 29.82 → 23.32 ms | −20.6% | 3.40 → 1.74 ms | −48.5% |
| 64 × u8 | 16.50 → 12.93 ms | −21.4% | 3.91 → 2.04 ms | −48.6% |
| 4,096 × u8 | 29.81 → 22.81 ms | −23.2% | 10.06 → 3.15 ms | −68.3% |

Median process RSS was unchanged. These are batch-copy fixture results, not a
claim that the same percentage applies to an application's overall runtime.
Five focused tests passed, including custom allocator behavior, handwritten
Clone on a Copy item, and exactly one allocation when growing a list.

For reproduction, use drivers built from before and after the change with
separate cache roots, build the selected fixture with `--backend llvm` (with
and without `--release`), then compare the prebuilt programs:

```sh
taskset -c 2 python3 crates/carrot_bench/compare_programs.py \
  /tmp/baseline-extend /tmp/candidate-extend \
  crates/carrot_bench/fixtures/list_extend/extend_4096.stdout \
  /tmp/list-extension.json --rounds 9
```
