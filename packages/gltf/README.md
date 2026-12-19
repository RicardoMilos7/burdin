# glTF static scenes

Load a bounded, local subset of [glTF 2.0](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html)
or its binary GLB container. The loader consumes caller-provided bytes and
returns static triangles with world-space positions and base colors. It does
not open files, make network requests, or create GPU resources. Supply an
explicit asset list for external relative buffers; the embedded GLB BIN chunk
needs no separate asset. This is not a full glTF implementation: animation,
skinning, textures, and extended material shading are outside this milestone.

## Run the offline example

From the repository root:

```sh
carrot test --offline packages/gltf/examples/offscreen
carrot run --offline packages/gltf/examples/offscreen -- preview.png
```

The example embeds an authored triangle in both formats and uses the existing
`graphics.Canvas` path rasterizer. It consumes the loader's geometry and base
color after node translation; it doesn't parse the mesh twice or substitute
hard-coded render coordinates. Tests compare all pixels across the two
containers, check foreground and background pixels, and round-trip the image
through PNG. This is an orthographic XY preview, not a 3D renderer.

![Software-rendered glTF fixture: a cyan triangle on a navy background](https://raw.githubusercontent.com/RicardoMilos7/carrot/main/packages/gltf/examples/offscreen/preview.png)
