# fonts

See the [guide](../../website/src/content/docs/guide/fonts.md), [API](../../docs/packages/fonts.md) and
[coordinate conventions](../../spec/fonts.md). The package depends on the official `unicode` package.

`Font.fallback` embeds Carrot Mono, a compact set of grayscale masks derived from DejaVu Sans Mono. The checked-in
data needs no build-time dependencies. A maintainer can regenerate it with Pillow 13:

```sh
python3 packages/fonts/generate_fallback.py /path/to/DejaVuSansMono.ttf
carrot test packages/fonts
```

See [LICENSE-DEJAVU.txt](LICENSE-DEJAVU.txt) for the font license and required notice.
