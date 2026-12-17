# GPU oracles

`tests/check_gpu.py` builds the [headless example](../../packages/gpu/examples/headless.ct)
against the official package. The four `*_while_mapped.ct` fixtures must fail
with E0111 for live byte, word or float views. `finish_twice` and `submit_twice`
require E0100; `device_send` requires E0280 and `unsafe_raw` requires E0161.
The ordinary package test subprocess has an isolated environment;
the script also runs `carrot build --tests` executables with the provider
visible. The example is the mandatory driver check on a configured runner.

The golden files were derived geometrically, not recorded from the renderer.
Each of eight lines is a top-to-bottom row of eight hexadecimal RGBA8 words.
The background is 112233ff. Compare each channel independently within 1 LSB.

* Triangle: vertices (1,1), (7,1), (1,7.5) in pixel coordinates. Pixel (x,y)
  is 4080bfff when x and y are both at least 1 and
  `13*(2*x-1) + 12*(2*y-1) < 156`. No sampled pixel lies on the diagonal.
  Repeat with an indirect compute dispatch generating the GPU draw arguments.
  Indirect and indexed-indirect draws paint opposite halves, and the complete
  result must be byte-identical to the direct draw.
* Quad: fill [1,7) × [1,7) with four nearest-sampled 3×3 quadrants (red,
  green, blue, yellow). The center [3,5) × [3,5) is white with alpha 128
  over those opaque colors, changing each zero channel to 128.

The matrix oracle uses `math.Matrix<2, 3>.times`, with exactly representable
inputs. The parallel reduction sums integers 1 through 8 in a workgroup.
Hardware screenshots and CPU rasterizer output are not substituted.
