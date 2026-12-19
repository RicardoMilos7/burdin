# Faster List construction from owned arrays

`List.from([T; N])` now reserves the known number of items before it moves the elements.
An empty array needs no buffer. The existing iterator consumer still performs every move in
source order, preserving the behavior of non-Copy values. The one-argument iterator constructor
and stored-allocator APIs retain their existing policy. This does not change incremental
`List.push` growth for lists created with `List.new()`.

## Runtime and allocated memory

On x86-64 Linux, two release-mode fixtures constructed 50,000 lists each and consumed their
contents behind a `black_box` barrier. Both printed the same checked checksum. Eleven
alternating pairs ran the **prebuilt executables**, pinned to one CPU; compile time is not in
these figures. The control was compiler revision `d0232e5e30d3` before the List change.
Allocation traffic was collected in separate instrumented runs.

| Array length | Control runtime median | New runtime median | Median paired change |
| --- | ---: | ---: | ---: |
| 33 | 6.663 ms | 3.535 ms | -48.1% |
| 64 | 8.524 ms | 6.241 ms | -26.5% |

All paired runs improved for both sizes. Each instrumented run went from 250,001 to 50,001
allocation/reallocation events, including the final output allocation. For length 33,
cumulative requested bytes fell from 49,600,008 to 13,200,008, and peak live heap fell
from 512 to 264 bytes. For length 64, cumulative requested bytes fell to 25,600,008 and peak
live heap stayed at 512 bytes. There were no leaks. Process RSS did not measurably change.

```sh
old=/path/to/baseline/carrot
new=/path/to/updated/carrot
scratch=$(mktemp -d)
for n in 33 64; do
  src="crates/carrot_bench/fixtures/list_from_array_${n}.ct"
  "$old" build --release --offline "$src" -o "$scratch/old-$n"
  "$new" build --release --offline "$src" -o "$scratch/new-$n"
  taskset -c 2 python3 crates/carrot_bench/compare_programs.py \
    "$scratch/old-$n" "$scratch/new-$n" crates/carrot_bench/fixtures/list_from_array.expected \
    "$scratch/list-$n.json" --rounds 11
  "$old" run --release --offline --profile-alloc "$src"
  "$new" run --release --offline --profile-alloc "$src"
done
```

The two targeted std tests cover move/drop order, empty buffers, and zero-sized values.
A compile-fail fixture also confirms the source array cannot be reused after moving its
non-Copy items. Absolute timings reflect these fixtures and this machine.
