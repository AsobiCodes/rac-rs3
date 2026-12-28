// Brightness of the final half-size bloom after upsampling and all lamps.
// The shared counter is local. One thread marks all tiles whose horizontal
// streak could overlap this tile, with padding for bilinear sampling.
@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> marks: array<atomic<u32>>;
var<workgroup> hot: atomic<u32>;

@compute @workgroup_size(16, 4)
fn mark_glare(@builtin(global_invocation_id) pix: vec3u,
              @builtin(workgroup_id) tile: vec3u, @builtin(local_invocation_index) lane: u32) {
    let size = textureDimensions(image);
    let at = min(pix.xy, size - vec2u(1));
    let rgb = textureLoad(image, vec2i(at), 0).rgb;
    // Keep unexpected signs and nonfinite values on the original path.
    if (!all(rgb >= vec3f(0.)) || !all(rgb < vec3f(.17))) { atomicStore(&hot, 1u); }
    workgroupBarrier();
    if (atomicLoad(&hot) == 0u) { return; }
    let grid = (size + vec2u(15, 3)) / vec2u(16, 4);
    // reach/aspect converted to the input's horizontal pixel coordinates.
    // 0.064 instead of 0.063, plus two pixels for sample/viewport rounding.
    let radius = (size.y * 64u + 2000u + 15999u) / 16000u;
    let width = 2u * radius + 1u;
    for (var i = lane; i < width * 3u; i += 64u) {
        let q = tile.xy + vec2u(i % width, i / width) - vec2u(radius, 1u);
        if (all(q < grid)) { atomicStore(&marks[q.x + q.y * grid.x], 1u); }
    }
}
