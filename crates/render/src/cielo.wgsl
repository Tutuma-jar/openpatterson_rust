// Degradado del cielo: 8 bandas horizontales de 30 líneas (de 240) desde abajo, cada una de su color de abajo
// al de arriba (decomp: Sky_InitGradient, Sky_FillGradient).

struct Sky {
    // colors[2i]: abajo de la banda i (contando desde abajo); colors[2i + 1]: arriba.
    colors: array<vec4<f32>, 16>,
    // x, y: tamaño de la vista en píxeles; z, w: dónde empieza en el destino.
    size: vec4<f32>,
}

@group(0) @binding(0) var<uniform> sky: Sky;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // Un triángulo que cubre la pantalla.
    let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(i & 2u) * 2.0 - 1.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let line = (p.y - sky.size.w) / sky.size.y * 240.0;
    let up = (240.0 - line) / 30.0;
    let i = u32(clamp(floor(up), 0.0, 7.0));
    let t = clamp(up - f32(i), 0.0, 1.0);
    let c = mix(sky.colors[2u * i].rgb, sky.colors[2u * i + 1u].rgb, t);
    // En el búfer de 15 bits: 5 bits por canal, truncados (sin tramado), y de vuelta a 8 como el resto.
    let m = vec3<u32>(clamp(floor(c + 0.5), vec3<f32>(0.0), vec3<f32>(255.0))) >> vec3<u32>(3u);
    return vec4<f32>(vec3<f32>((m << vec3<u32>(3u)) | (m >> vec3<u32>(2u))) / 255.0, 1.0);
}
