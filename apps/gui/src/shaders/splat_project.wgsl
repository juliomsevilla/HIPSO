// Gaussian Splatting, primer paso: cada gaussiana, ya en orden de profundidad, se proyecta a una
// elipse en pantalla (EWA, Zwicker et al., 2001). El resultado se guarda en un búfer contiguo que
// lee después el sombreador de vértices: así las lecturas dispersas de los datos de la escena se
// hacen una vez por gaussiana y no una por cada vértice del cuadrilátero.

struct Params {
    // filas de W: de las coordenadas de la escena a las de la cámara (derecha, arriba, profundidad)
    w0: vec4<f32>,
    w1: vec4<f32>,
    w2: vec4<f32>,
    // centro de la escena, que se resta a las posiciones
    centre: vec4<f32>,
    // desplazamiento que se suma tras girar: menos el objetivo de la cámara y la distancia
    off: vec4<f32>,
    // anchura y altura de la vista en píxeles, distancia focal y factor de tamaño
    view: vec4<f32>,
    // opacidad mínima, 1 si el destino es sRGB (hay que pasar a lineal), tamaño máximo de una
    // gaussiana al cuadrado (0: sin límite), 0
    misc: vec4<f32>,
}

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> data: array<u32>;
@group(0) @binding(2) var<storage, read> order: array<u32>;
// por gaussiana, dos vec4: (x, y, eje 1) y (eje 2, color empaquetado, 0); color 0: no se dibuja
@group(0) @binding(3) var<storage, read_write> proj: array<vec4<f32>>;

fn word(i: u32) -> f32 {
    return bitcast<f32>(data[i]);
}

fn hide(i: u32) {
    proj[2u * i] = vec4<f32>(0.0);
    proj[2u * i + 1u] = vec4<f32>(0.0);
}

@compute @workgroup_size(256)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if i >= arrayLength(&order) {
        return;
    }
    let base = order[i] * 10u;
    let packed = data[base + 9u];
    let alpha = f32((packed >> 24u) & 255u) / 255.0;
    if alpha < P.misc.x || alpha <= 0.0 {
        hide(i);
        return;
    }
    let p = vec3<f32>(word(base), word(base + 1u), word(base + 2u));

    // las gaussianas enormes (el cielo y los flotantes de las escenas al aire libre) no se
    // dibujan: su tamaño es la raíz de la traza de la covarianza, que no baja de la desviación mayor
    if P.misc.z > 0.0 && word(base + 3u) + word(base + 6u) + word(base + 8u) > P.misc.z {
        hide(i);
        return;
    }

    // la posición en la cámara
    let d = p - P.centre.xyz;
    let t = vec3<f32>(dot(P.w0.xyz, d), dot(P.w1.xyz, d), dot(P.w2.xyz, d)) + P.off.xyz;
    if t.z < 0.05 {
        hide(i);
        return;
    }
    let f = P.view.z;
    let sx = f * t.x / t.z + P.view.x * 0.5;
    let sy = P.view.y * 0.5 - f * t.y / t.z;

    // covarianza 3D en la cámara: W·Σ·Wᵀ
    let sigma = mat3x3<f32>(
        vec3<f32>(word(base + 3u), word(base + 4u), word(base + 5u)),
        vec3<f32>(word(base + 4u), word(base + 6u), word(base + 7u)),
        vec3<f32>(word(base + 5u), word(base + 7u), word(base + 8u)),
    );
    let w = transpose(mat3x3<f32>(P.w0.xyz, P.w1.xyz, P.w2.xyz));
    let sv = w * sigma * transpose(w);

    // jacobiano de la proyección en píxeles (y hacia abajo)
    let j0 = vec3<f32>(f / t.z, 0.0, -f * t.x / (t.z * t.z));
    let j1 = vec3<f32>(0.0, -f / t.z, f * t.y / (t.z * t.z));
    let k2 = P.view.w * P.view.w;
    // más 0,3 en la diagonal: una gaussiana nunca baja de un píxel de ancho
    let a = dot(j0, sv * j0) * k2 + 0.3;
    let b = dot(j0, sv * j1) * k2;
    let c = dot(j1, sv * j1) * k2 + 0.3;

    // ejes de la elipse: autovalores y autovectores de [[a, b], [b, c]]
    let mid = 0.5 * (a + c);
    let rad = sqrt(max(0.25 * (a - c) * (a - c) + b * b, 0.0));
    let l1 = mid + rad;
    let l2 = max(mid - rad, 0.1);
    var v1 = vec2<f32>(1.0, 0.0);
    if abs(b) > 1e-9 {
        v1 = normalize(vec2<f32>(b, l1 - a));
    } else if c > a {
        v1 = vec2<f32>(0.0, 1.0);
    }
    let v2 = vec2<f32>(-v1.y, v1.x);
    // 3 σ; si una gaussiana pegada a la cámara se pasa de 1500 px se encoge entera, con la misma
    // forma, para que no cubra toda la memoria de vídeo
    var r1 = 3.0 * sqrt(l1);
    var r2 = 3.0 * sqrt(l2);
    let big = max(r1, r2);
    if big > 1500.0 {
        r1 = r1 * 1500.0 / big;
        r2 = r2 * 1500.0 / big;
    }

    // lo que cae del todo fuera de la vista no se dibuja
    if sx + r1 < 0.0 || sx - r1 > P.view.x || sy + r1 < 0.0 || sy - r1 > P.view.y {
        hide(i);
        return;
    }
    proj[2u * i] = vec4<f32>(sx, sy, r1 * v1.x, r1 * v1.y);
    proj[2u * i + 1u] = vec4<f32>(r2 * v2.x, r2 * v2.y, bitcast<f32>(packed), 0.0);
}
