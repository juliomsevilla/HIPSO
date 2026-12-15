struct E { a: vec4<f32>, bg: vec4<f32> }
@group(0) @binding(0) var tc: texture_2d<f32>;
@group(0) @binding(1) var tz: texture_2d<f32>;
@group(0) @binding(2) var<uniform> v: E;

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
  let x = f32((vi << 1u) & 2u);
  let y = f32(vi & 2u);
  return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}

// Relieve en pantalla: un punto se oscurece según lo que le tapan los vecinos más cercanos
// a la cámara. Los vecinos de fondo (profundidad 0) no cuentan.
@fragment
fn fs_edl(@builtin(position) fp: vec4<f32>) -> @location(0) vec4<f32> {
  let xy = vec2<i32>(fp.xy);
  let z0 = textureLoad(tz, xy, 0).r;
  if (z0 <= 0.0) { return vec4<f32>(v.bg.rgb, 1.0); }
  let r = i32(v.a.x);
  let l0 = log2(z0);
  var s = 0.0;
  var offs = array<vec2<i32>, 4>(vec2<i32>(r, 0), vec2<i32>(-r, 0), vec2<i32>(0, r), vec2<i32>(0, -r));
  for (var k = 0; k < 4; k++) {
    let zn = textureLoad(tz, xy + offs[k], 0).r;
    if (zn > 0.0) { s += max(0.0, l0 - log2(zn)); }
  }
  let shade = exp(-s * 300.0 * v.a.y / 4.0);
  return vec4<f32>(textureLoad(tc, xy, 0).rgb * shade, 1.0);
}
