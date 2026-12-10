// Degradado del cielo: 8 bandas horizontales de 30 líneas (de 240) desde abajo, cada una de su color de abajo
// al de arriba (decomp: Sky_InitGradient, Sky_FillGradient).

struct Sky {
    // colors[2i]: abajo de la banda i (contando desde abajo); colors[2i + 1]: arriba.
    colors: array<vec4<f32>, 16>,
    // x, y: tamaño del destino en píxeles.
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
    let line = p.y / sky.size.y * 240.0;
    let up = (240.0 - line) / 30.0;
    let i = u32(clamp(floor(up), 0.0, 7.0));
    let t = clamp(up - f32(i), 0.0, 1.0);
    let c = mix(sky.colors[2u * i].rgb, sky.colors[2u * i + 1u].rgb, t);
    return vec4<f32>(floor(c + 0.5) / 255.0, 1.0);
}
