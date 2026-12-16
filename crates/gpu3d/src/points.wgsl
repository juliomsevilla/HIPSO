struct U { a: vec4<f32>, b: vec4<f32>, c: vec4<f32>, d: vec4<f32>, e: vec4<f32> }
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read> pos: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> col: array<u32>;

struct VO {
  @builtin(position) p: vec4<f32>,
  @location(0) c: vec3<f32>,
  @location(1) z: f32,
  @location(2) uv: vec2<f32>,
  @location(3) sz: f32,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VO {
  var o: VO;
  // fuera del volumen de recorte: la primitiva se descarta entera
  o.p = vec4<f32>(2.0, 2.0, 2.0, 1.0);
  let p = pos[ii];
  let dx = p.x - u.a.x;
  let dy = p.y - u.a.y;
  let dz = (p.z - u.a.z) * u.a.w;
  let dist = u.b.x; let sy = u.b.y; let cy = u.b.z; let sp = u.b.w;
  let cp = u.c.x; let f = u.c.y; let hw = u.c.z; let hh = u.c.w;
  let x1 = dx * cy - dy * sy;
  let y1 = dx * sy + dy * cy;
  let depth = y1 * cp - dz * sp + dist;
  if (depth < 1e-3) { return o; }
  let sx = x1 * f / depth + hw;
  let sy2 = -(y1 * sp + dz * cp) * f / depth + hh;
  let size = clamp(p.w * f / depth * u.d.x, u.d.y, u.d.z);
  // tira de triángulos: cuatro vértices por punto en lugar de seis
  let corner = vec2<f32>(select(-0.5, 0.5, (vi & 1u) == 1u), select(-0.5, 0.5, (vi & 2u) == 2u));
  let px = sx + corner.x * size;
  let py = sy2 + corner.y * size;
  o.p = vec4<f32>(px / hw - 1.0, 1.0 - py / hh, depth / u.d.w, 1.0);
  let c = col[ii];
  o.c = vec3<f32>(f32(c & 255u), f32((c >> 8u) & 255u), f32((c >> 16u) & 255u)) / 255.0;
  o.z = depth;
  o.uv = corner * 2.0;
  o.sz = size;
  return o;
}

struct FO { @location(0) c: vec4<f32>, @location(1) z: f32 }

@fragment
fn fs(i: VO) -> FO {
  var o: FO;
  // por debajo de tres píxeles un círculo es un cuadrado: recortar solo dejaría huecos
  if (u.e.x > 0.5 && i.sz >= 3.0 && dot(i.uv, i.uv) > 1.0) { discard; }
  o.c = vec4<f32>(i.c, 1.0);
  o.z = i.z;
  return o;
}
