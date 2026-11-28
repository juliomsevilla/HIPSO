// Gaussian Splatting, segundo paso: cada gaussiana proyectada por `splat_project.wgsl` se dibuja
// como un cuadrilátero con la gaussiana 2D como transparencia. Llegan ya ordenadas de la más
// lejana a la más cercana y se mezclan con alfa premultiplicado.

struct Params {
    w0: vec4<f32>,
    w1: vec4<f32>,
    w2: vec4<f32>,
    centre: vec4<f32>,
    off: vec4<f32>,
    // anchura y altura de la vista en píxeles, distancia focal y factor de tamaño
    view: vec4<f32>,
    // opacidad mínima, 1 si el destino es sRGB (hay que pasar a lineal), 0, 0
    misc: vec4<f32>,
}

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> proj: array<vec4<f32>>;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) color: vec4<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) corner_id: u32, @builtin(instance_index) inst: u32) -> Out {
    let a = proj[2u * inst];
    let b = proj[2u * inst + 1u];
    let packed = bitcast<u32>(b.z);
    var o: Out;
    if (packed >> 24u) == 0u {
        // fuera de la vista o demasiado transparente: un vértice fuera del volumen de recorte
        o.pos = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        o.local = vec2<f32>(0.0);
        o.color = vec4<f32>(0.0);
        return o;
    }
    // vértices del cuadrilátero como banda de dos triángulos
    var q = vec2<f32>(-1.0, -1.0);
    if (corner_id & 1u) == 1u { q.x = 1.0; }
    if (corner_id & 2u) == 2u { q.y = 1.0; }
    let px = a.xy + q.x * a.zw + q.y * b.xy;
    o.pos = vec4<f32>(px.x / P.view.x * 2.0 - 1.0, 1.0 - px.y / P.view.y * 2.0, 0.5, 1.0);
    // coordenadas en σ: el cuadrilátero llega a 3 σ por cada lado
    o.local = q * 3.0;
    var rgb = vec3<f32>(
        f32(packed & 255u),
        f32((packed >> 8u) & 255u),
        f32((packed >> 16u) & 255u),
    ) / 255.0;
    if P.misc.y > 0.5 {
        rgb = pow(rgb, vec3<f32>(2.2));
    }
    o.color = vec4<f32>(rgb, f32((packed >> 24u) & 255u) / 255.0);
    return o;
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let alpha = in.color.a * exp(-0.5 * dot(in.local, in.local));
    if alpha < 1.0 / 255.0 {
        discard;
    }
    return vec4<f32>(in.color.rgb * alpha, alpha);
}
