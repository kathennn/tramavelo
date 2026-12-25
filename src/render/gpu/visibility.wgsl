// One invocation per coverage sample. CPU clipping and tile binning preserve
// draw order; a strict depth comparison keeps the first triangle on a tie.
struct Triangle {
    a: vec4<f32>, // projected x, y, reciprocal depth, reciprocal area
    b: vec4<f32>,
    c: vec4<f32>,
    bounds: vec4<u32>, // [left, top, right, bottom), in pixels
}

struct Params {
    viewport: vec4<u32>, // width, height, tile columns, first tile
    tile_info: vec4<u32>, // samples per pixel, tile count, tile side, spare
    jitter: array<vec4<f32>, 25>,
}

@group(0) @binding(0) var<storage, read> triangles: array<Triangle>;
@group(0) @binding(1) var<storage, read> spans: array<vec2<u32>>;
@group(0) @binding(2) var<storage, read> indices: array<u32>;
@group(0) @binding(3) var<storage, read_write> winner: array<u32>;
@group(0) @binding(4) var<uniform> params: Params;

fn edge(a: vec4<f32>, b: vec4<f32>, x: f32, y: f32) -> f32 {
    return (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x);
}

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let samples = params.tile_info.x;
    let side = params.tile_info.z;
    let stride = side * side * samples;
    if (gid.x >= stride || gid.y >= params.tile_info.y) { return; }
    let tile = params.viewport.w + gid.y;
    let pixel = gid.x / samples;
    let x = (tile % params.viewport.z) * side + pixel % side;
    let y = (tile / params.viewport.z) * side + pixel / side;
    let out_index = gid.y * stride + gid.x;
    let span = spans[tile];
    if (x >= params.viewport.x || y >= params.viewport.y || span.x == span.y) {
        winner[out_index] = 0u;
        return;
    }
    let offset = params.jitter[gid.x % samples];
    let fx = f32(x) + offset.x;
    let fy = f32(y) + offset.y;
    var depth = 0.0;
    var visible = 0u;
    for (var i = span.x; i < span.y; i += 1u) {
        let id = indices[i];
        let t = triangles[id];
        if (x < t.bounds.x || y < t.bounds.y || x >= t.bounds.z || y >= t.bounds.w) { continue; }
        let u = edge(t.b, t.c, fx, fy) * t.a.w;
        let v = edge(t.c, t.a, fx, fy) * t.a.w;
        let q = (1.0 - u) - v;
        if (u >= -1e-6 && v >= -1e-6 && q >= -1e-6) {
            let inv = (u * t.a.z + v * t.b.z) + q * t.c.z;
            if (inv > depth) {
                depth = inv;
                visible = id + 1u;
            }
        }
    }
    winner[out_index] = visible;
}
