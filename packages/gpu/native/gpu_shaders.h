// Vertex storage is one 64-byte instance per quad. Generate six corners
// from vertex_index rather than uploading duplicated vertices and indices.
static const char quad_shader[] =
    "@group(0) @binding(0) var<uniform> viewport: vec2f;\n"
    "@group(0) @binding(1) var atlas: texture_2d<f32>;\n"
    "@group(0) @binding(2) var point: sampler;\n"
    "struct V {\n"
    "  @builtin(position) pos: vec4f,\n"
    "  @location(0) uv: vec2f,\n"
    "  @location(1) @interpolate(flat) bounds: vec4f,\n"
    "  @location(2) @interpolate(flat) clip: vec4f,\n"
    "  @location(3) @interpolate(flat) color: vec4f,\n"
    "  @location(4) @interpolate(flat) radius: f32,\n"
    "  @location(5) @interpolate(flat) image: u32,\n"
    "}\n"
    "@vertex fn vs(@builtin(vertex_index) n: u32, @location(0) bounds: vec4f,\n"
    "  @location(1) tex: vec4f, @location(2) clip: vec4f, @location(3) radius: f32,\n"
    "  @location(4) rgba: u32, @location(5) image: u32) -> V {\n"
    "  let corners = array<vec2f,6>(vec2f(0,0), vec2f(1,0), vec2f(0,1),\n"
    "                               vec2f(0,1), vec2f(1,0), vec2f(1,1));\n"
    "  let unit = corners[n];\n"
    "  let extent = select(0.0, 0.5, radius > 0.0);\n"
    "  let corner = bounds.xy + unit * bounds.zw + (unit * 2.0 - 1.0) * extent;\n"
    // Crop before rasterization, not just by discarding fragments. Round the
    // clip out to whole pixels; the fragment still owns exact fractional edges.
    "  let lo = floor(clip.xy);\n"
    "  let pixel = clamp(corner, lo, max(lo, ceil(clip.zw)));\n"
    "  let ndc = pixel / viewport * vec2f(2,-2) + vec2f(-1,1);\n"
    // Keep an image anchored to the original bounds, even if cropped on all
    // sides. Do not perturb the coordinates of the untouched corners.
    "  var sample_unit = unit;\n"
    "  if image != 0u && any(pixel != corner) {\n"
    "    sample_unit = select(unit, (pixel - bounds.xy) / bounds.zw, pixel != corner);\n"
    "  }\n"
    "  let color = unpack4x8unorm(rgba).wzyx;\n"
    "  return V(vec4f(ndc,0,1), mix(tex.xy, tex.zw, sample_unit), bounds, clip, color, radius, image);\n"
    "}\n"
    "fn paint(v: V, premultiplied: bool) -> vec4f {\n"
    "  let p = v.pos.xy;\n"
    "  if any(p < v.clip.xy) || any(p >= v.clip.zw) { discard; }\n"
    "  var color = v.color;\n"
    "  var tint_opacity = color.a;\n"
    "  if v.image != 0u { color *= textureSampleLevel(atlas, point, v.uv, 0.0); }\n"
    "  if v.radius > 0.0 {\n"
    "    let half_size = v.bounds.zw * 0.5;\n"
    "    let r = min(v.radius, min(half_size.x, half_size.y));\n"
    "    let d = abs(p - v.bounds.xy - half_size) - half_size + vec2f(r);\n"
    "    let sd = length(max(d, vec2f(0.0))) + min(max(d.x, d.y), 0.0) - r;\n"
    "    let coverage = clamp(0.5 - sd, 0.0, 1.0);\n"
    "    color.a *= coverage;\n"
    "    tint_opacity *= coverage;\n"
    "  }\n"
    // A render target already carries its own alpha in RGB. Only tint
    // opacity and coverage multiply a premultiplied sample.
    "  let weight = select(color.a, tint_opacity, premultiplied && v.image != 0u);\n"
    "  return vec4f(color.rgb * weight, color.a);\n"
    "}\n"
    "@fragment fn fs(v: V) -> @location(0) vec4f { return paint(v, false); }\n"
    "@fragment fn fs_premul(v: V) -> @location(0) vec4f { return paint(v, true); }\n";

// Presentation is a 1:1 texture load. If a surface exposes only sRGB
// attachments, invert the output transfer function before hardware encoding.
static const char blit_shader[] =
    "@group(0) @binding(0) var source: texture_2d<f32>;\n"
    "@vertex fn vs(@builtin(vertex_index) n: u32) -> @builtin(position) vec4f {\n"
    "  let xy = array<vec2f,3>(vec2f(-1,-1), vec2f(3,-1), vec2f(-1,3));\n"
    "  return vec4f(xy[n], 0, 1);\n"
    "}\n"
    "@fragment fn fs(@builtin(position) p: vec4f) -> @location(0) vec4f {\n"
    "  return textureLoad(source, vec2i(p.xy), 0);\n"
    "}\n"
    "fn inverse_srgb(c: vec4f) -> vec4f {\n"
    "  let hi = pow((c.rgb + 0.055) / 1.055, vec3f(2.4));\n"
    "  return vec4f(select(hi, c.rgb / 12.92, c.rgb <= vec3f(0.04045)), c.a);\n"
    "}\n"
    "fn to_straight(c: vec4f) -> vec4f {\n"
    "  return vec4f(clamp(c.rgb / max(c.a, 0.000001), vec3f(0), vec3f(1)) * select(0.0, 1.0, c.a > 0.0), c.a);\n"
    "}\n"
    "@fragment fn fs_srgb(@builtin(position) p: vec4f) -> @location(0) vec4f {\n"
    "  return inverse_srgb(textureLoad(source, vec2i(p.xy), 0));\n"
    "}\n"
    "@fragment fn fs_straight(@builtin(position) p: vec4f) -> @location(0) vec4f {\n"
    "  return to_straight(textureLoad(source, vec2i(p.xy), 0));\n"
    "}\n"
    "@fragment fn fs_straight_srgb(@builtin(position) p: vec4f) -> @location(0) vec4f {\n"
    "  return inverse_srgb(to_straight(textureLoad(source, vec2i(p.xy), 0)));\n"
    "}\n";

// A scissored, unblended draw replaces old pixels even for alpha zero.
// Share the viewport's uniform allocation and queue write with the quads.
static const char replace_shader[] =
    "struct Data { viewport: vec2f, background: u32, pad: u32 }\n"
    "@group(0) @binding(0) var<uniform> data: Data;\n"
    "@vertex fn vs(@builtin(vertex_index) n: u32) -> @builtin(position) vec4f {\n"
    "  let xy = array<vec2f,3>(vec2f(-1,-1), vec2f(3,-1), vec2f(-1,3));\n"
    "  return vec4f(xy[n], 0, 1);\n"
    "}\n"
    "@fragment fn fs() -> @location(0) vec4f {\n"
    "  let c = unpack4x8unorm(data.background).wzyx;\n"
    "  return vec4f(c.rgb * c.a, c.a);\n"
    "}\n";
