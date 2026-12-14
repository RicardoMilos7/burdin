# `rand`

Seedable pseudo-random number generators, cryptographic RNGs, statistical distributions, weighted choice, and shuffling/sampling for `List<T>` (issue #570).

Use it with `use rand` — no `[dependencies]` entry needed.

## Quick start

```carrot
use rand

fn main() {
    // Fast, OS-seeded default generator (Xoshiro256**)
    let mut r = rand.rng()
    let roll = r.range_i64_inclusive(1, 6).unwrap()
    let z = r.normal(0.0, 1.0).unwrap()

    // Deterministic seeded generator
    let mut det = rand.seeded(42)
    let mut deck = List<i64>.new()
    deck.push(1)
    deck.push(2)
    deck.push(3)
    deck.push(4)
    det.shuffle(&mut deck)
    let hand = det.sample(deck.as_slice(), 2)

    // Cryptographically secure randomness
    let mut csprng = rand.crypto_rng()
    let token = csprng.bytes(32)

    println("roll={} z={} hand_len={} token_len={}", roll, z, hand.len(), token.len())
}
```

## Generators

All generators implement `RngCore` (`next_u32`, `next_u64`, `fill_bytes`) and can be wrapped in `Rng.new(gen)` or passed directly to any distribution or sequence helper:

- `Pcg32` — PCG-XSH-RR 64/32 with configurable `(seed, stream)`, `from_seed`, `from_entropy`, `advance(delta)` ($O(\log \Delta)$ jump-ahead), and `from_parts(state, inc)`.
- `Xoshiro256StarStar` — fast 64-bit all-purpose generator (`from_seed`, `from_state`, `from_entropy`, `jump()` for $2^{128}$ steps, `long_jump()` for $2^{192}$ steps, and `split()`).
- `ChaCha8Rng`, `ChaCha12Rng`, `ChaCha20Rng` — seekable ChaCha generators (`from_seed([u8; 32])`, `from_u64`, `from_entropy`, `set_stream(u64)`, `set_word_pos(u64)`).
- `OsRng` — direct, unbuffered operating-system CSPRNG.

## Distributions

- Unbiased ranges: `UniformU64`, `UniformI64`, `UniformUsize`, `UniformF64` (`new` for half-open `[low, high)`, `new_inclusive` for `[low, high]`).
- Discrete & continuous: `Bernoulli`, `Normal`, `LogNormal`, `Exponential`, `Poisson` (Knuth + PTRS), `Binomial` (geometric + BTRS), `Gamma` (Marsaglia-Tsang + Ahrens-Dieter), `Beta`.
- Weighted choice: `WeightedIndex` using Vose's Alias Method ($O(n)$ build, $O(1)$ per sample).

## Shuffling and sampling

- `shuffle`, `partial_shuffle` on `&mut List<T>`.
- `choose`, `choose_index`, `choose_weighted`, `sample` (without replacement), `sample_indices`, `sample_with_replacement`.

## Stability guarantee

For any given seed (and stream, where applicable), the output sequence of `Pcg32`, `Xoshiro256StarStar`, `ChaCha8Rng`, `ChaCha12Rng`, and `ChaCha20Rng` is fixed across platforms and releases. Known-answer vectors are verified in `tests/rand/vectors.txt` by `carrot_test_driver check_rand`.
