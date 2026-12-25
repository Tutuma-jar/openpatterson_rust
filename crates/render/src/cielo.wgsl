// Degradado del cielo: 8 bandas horizontales de 30 líneas (de 240) desde abajo, cada una de su color de abajo
// al de arriba (decomp: Sky_InitGradient, Sky_FillGradient). Son `POLY_G4`: van tramadas. Va detrás de
// `tramado.wgsl`.

struct Sky {
    // colors[2i]: abajo de la banda i (contando desde abajo); colors[2i + 1]: arriba.
    colors: array<vec4<f32>, 16>,
    // x, y: tamaño de la vista en píxeles; z, w: dónde empieza en el destino.
    size: vec4<f32>,
    // De píxeles del destino a la pantalla del original (`celdas`).
    trama: vec4<f32>,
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
    // La línea del original (0, la de arriba): el degradado cambia de una a otra, no dentro de ella.
    let linea = u32(clamp(floor((p.y - sky.size.w) * 240.0 / sky.size.y), 0.0, 239.0));
    let i = 7u - linea / 30u;
    let k = linea % 30u;
    let abajo = vec3<u32>(sky.colors[2u * i].rgb);
    let arriba = vec3<u32>(sky.colors[2u * i + 1u].rgb);
    // Entre los dos vértices, redondeado: (arriba · (30 − k) + abajo · k) / 30.
    let c = (arriba * (30u - k) + abajo * k + 15u) / 30u;
    return vec4<f32>(tramar(c, celdas(p.xy, sky.trama)), 1.0);
}
