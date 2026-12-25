// Primitivas 2D del HUD en el espacio de pantalla del original (512 × 240). Va detrás de `psx.wgsl`.

const CARA_TRAMADA: u32 = 4u;

struct Pantalla {
    // NDC = (x · m.x + m.y, y · m.z + m.w).
    m: vec4<f32>,
    // De píxeles del destino a la pantalla del original (`celdas`).
    trama: vec4<f32>,
}

@group(0) @binding(0) var<uniform> pantalla: Pantalla;

struct VsIn {
    // x, y en píxeles del original.
    @location(0) pos: vec2<f32>,
    // r, g, b y las banderas `CARA_*`.
    @location(1) color: vec4<u32>,
    // u, v y un relleno.
    @location(2) uv: vec4<u32>,
    // u y v mínimas y máximas.
    @location(3) bounds: vec4<u32>,
    // CLUT y página en el formato de la orden de dibujo.
    @location(4) tex: vec2<u32>,
}

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) color: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) bounds: vec4<u32>,
    @location(3) @interpolate(flat) tex: vec2<u32>,
    @location(4) @interpolate(flat) flags: u32,
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip = vec4<f32>(in.pos.x * pantalla.m.x + pantalla.m.y, in.pos.y * pantalla.m.z + pantalla.m.w, 0.0, 1.0);
    out.color = vec3<f32>(in.color.rgb);
    out.uv = vec2<f32>(in.uv.xy);
    out.bounds = in.bounds;
    out.tex = in.tex;
    out.flags = in.color.a;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let tramada = (in.flags & CARA_TRAMADA) != 0u;
    let trozo = celdas(in.clip.xy, pantalla.trama);
    let p = pixel_psx(in.flags, in.color, in.uv, in.bounds, in.tex, tramada, trozo);
    if p.a < 0.0 {
        discard;
    }
    return p;
}
