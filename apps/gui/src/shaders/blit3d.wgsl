struct B { a: vec4<f32> }
@group(0) @binding(0) var t: texture_2d<f32>;
@group(0) @binding(1) var<uniform> b: B;

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
  let x = f32((vi << 1u) & 2u);
  let y = f32(vi & 2u);
  return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}

fn lin(c: f32) -> f32 {
  if (c <= 0.04045) { return c / 12.92; }
  return pow((c + 0.055) / 1.055, 2.4);
}

// Pinta la imagen ya compuesta en el rectángulo de la vista (egui fija el viewport al del callback)
@fragment
fn fs(@builtin(position) fp: vec4<f32>) -> @location(0) vec4<f32> {
  let c = textureLoad(t, vec2<i32>(i32(fp.x - b.a.y), i32(fp.y - b.a.z)), 0).rgb;
  if (b.a.x > 0.5) { return vec4<f32>(lin(c.r), lin(c.g), lin(c.b), 1.0); }
  return vec4<f32>(c, 1.0);
}
