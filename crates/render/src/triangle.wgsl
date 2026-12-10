// Triángulo de prueba de la fase 0: tres vértices fijos, girados por un uniforme.

struct Uniforms {
    // x = cos(ángulo), y = sen(ángulo), z = relación de aspecto (ancho / alto), w sin uso.
    rot: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    // Centroide en el origen: el centro de la pantalla queda siempre dentro.
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(0.0, 0.6),
        vec2<f32>(-0.52, -0.3),
        vec2<f32>(0.52, -0.3),
    );
    var color = array<vec3<f32>, 3>(
        vec3<f32>(0.9, 0.2, 0.15),
        vec3<f32>(0.2, 0.75, 0.25),
        vec3<f32>(0.2, 0.35, 0.95),
    );
    let p = pos[i];
    let r = vec2<f32>(p.x * u.rot.x - p.y * u.rot.y, p.x * u.rot.y + p.y * u.rot.x);
    var out: VsOut;
    out.pos = vec4<f32>(r.x / u.rot.z, r.y, 0.0, 1.0);
    out.color = color[i];
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
