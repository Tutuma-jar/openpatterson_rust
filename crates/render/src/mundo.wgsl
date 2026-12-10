// Triángulos texturizados como los de la GPU de la PlayStation: la VRAM entera es una textura de 16 bits
// y cada cara lleva su página y su paleta; el téxel se decodifica aquí (4, 8 o 16 bpp), igual que
// `assets::tim::Vram::texel`.

// 0: pasada opaca (lo opaco y los téxeles sin semitransparencia de las caras semitransparentes).
// 1: pasada semitransparente (solo los téxeles con el bit STP de las caras semitransparentes).
override PASADA: u32 = 0u;
// Modo de mezcla de la pasada semitransparente: decide el alfa que usa la mezcla del pipeline.
// 0: fondo/2 + cara/2; 1: fondo + cara; 2: fondo − cara; 3: fondo + cara/4.
override MODO: u32 = 0u;

const CARA_SEMI: u32 = 1u;
const CARA_SIN_TEXTURA: u32 = 2u;
const CARA_CIELO: u32 = 4u;
const CARA_SIN_ANIM: u32 = 8u;
const CARA_MODELO: u32 = 16u;

struct Frame {
    view_proj: mat4x4<f32>,
    // Fila de la vista que da la SZ del GTE (profundidad × 2, como la matriz de la cámara original).
    view_z: vec4<f32>,
    // Color lejano de la niebla (0–255).
    far_color: vec4<f32>,
    // x: distancia de la niebla (`SceneDef.fogDist`; 0, sin niebla).
    fog: vec4<f32>,
    // x: distinto de 0 si hay colores animados.
    anim: vec4<u32>,
    anim_colors: array<vec4<f32>, 40>,
}

struct Object {
    model: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var vram: texture_2d<u32>;
@group(1) @binding(0) var<uniform> object: Object;

struct VsIn {
    // x, y, z en unidades del mundo de la PS1 (Y hacia abajo); w, banderas de la cara.
    @location(0) pos: vec4<i32>,
    @location(1) color: vec4<u32>,
    @location(2) uv: vec4<u32>,
    // u y v mínimas y máximas de la cara.
    @location(3) bounds: vec4<u32>,
    // CLUT y página en el formato de la orden de dibujo.
    @location(4) tex: vec2<u32>,
}

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) bounds: vec4<u32>,
    @location(3) @interpolate(flat) tex: vec2<u32>,
    @location(4) @interpolate(flat) flags: u32,
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let world = object.model * vec4<f32>(vec3<f32>(in.pos.xyz), 1.0);
    let flags = u32(in.pos.w) & 0xFFFFu;
    var out: VsOut;
    out.clip = frame.view_proj * world;
    let cielo = (flags & CARA_CIELO) != 0u;
    if cielo {
        // Detrás de todo lo demás (Z invertida: casi 0).
        out.clip.z = out.clip.w * 1e-7;
    }

    var c = vec3<f32>(in.color.rgb);
    // Colores animados: en los compartimentos, azul 0 y rojo < 0x28 (Compartment_DrawPolys); en los
    // modelos, verde también 0 (RenderObj_DrawTris). Toman el color animado número «rojo».
    let anim_ok = (flags & CARA_SIN_ANIM) == 0u && ((flags & CARA_MODELO) == 0u || in.color.g == 0u);
    if frame.anim.x != 0u && anim_ok && in.color.b == 0u && in.color.r < 40u {
        c = frame.anim_colors[in.color.r].rgb;
    }
    // Niebla por vértice, como DPCT con SetFogNear(fogDist, 0x190): p = 1,25 · (1 − fogDist / SZ).
    if frame.fog.x > 0.0 && !cielo {
        let sz = max(dot(frame.view_z, world), 1.0);
        let p = clamp(1.25 * (1.0 - frame.fog.x / sz), 0.0, 1.0);
        c = mix(c, frame.far_color.rgb, p);
    }
    out.color = c;
    out.uv = vec2<f32>(in.uv.xy);
    out.bounds = in.bounds;
    out.tex = in.tex;
    out.flags = flags;
    return out;
}

fn vram_at(x: u32, y: u32) -> u32 {
    return textureLoad(vram, vec2<i32>(i32(x & 1023u), i32(y & 511u)), 0).r;
}

// Téxel (u, v) de la página `tpage` con la paleta `clut`.
fn texel(tpage: u32, clut: u32, u: u32, v: u32) -> u32 {
    let px = (tpage & 0xFu) * 64u;
    let py = ((tpage >> 4u) & 1u) * 256u + v;
    let cx = (clut & 0x3Fu) * 16u;
    let cy = (clut >> 6u) & 0x1FFu;
    switch (tpage >> 7u) & 3u {
        case 0u: {
            let unit = vram_at(px + u / 4u, py);
            return vram_at(cx + ((unit >> ((u % 4u) * 4u)) & 0xFu), cy);
        }
        case 1u: {
            let unit = vram_at(px + u / 2u, py);
            return vram_at(cx + ((unit >> ((u % 2u) * 8u)) & 0xFFu), cy);
        }
        default: {
            return vram_at(px + u, py);
        }
    }
}

fn mezcla_alfa() -> f32 {
    if MODO == 0u {
        return 0.5;
    } else if MODO == 3u {
        return 0.25;
    }
    return 1.0;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let semi = (in.flags & CARA_SEMI) != 0u;

    if (in.flags & CARA_SIN_TEXTURA) != 0u {
        // Sin textura la cara entera es opaca o semitransparente.
        if (PASADA == 0u) == semi {
            discard;
        }
        return vec4<f32>(clamp(floor(in.color + 0.5), vec3<f32>(0.0), vec3<f32>(255.0)) / 255.0, mezcla_alfa());
    }

    let uv = clamp(floor(in.uv), vec2<f32>(in.bounds.xy), vec2<f32>(in.bounds.zw));
    let t = texel(in.tex.y, in.tex.x, u32(uv.x), u32(uv.y));
    // 0x0000 es transparente.
    if t == 0u {
        discard;
    }
    // En una cara semitransparente, solo los téxeles con el bit 15 (STP) se mezclan.
    let mezclado = semi && (t & 0x8000u) != 0u;
    if (PASADA == 1u) != mezclado {
        discard;
    }
    // Textura × color / 128 (0x80, neutro), en los 5 bits por canal de la GPU; el color de Gouraud es
    // entero en cada píxel.
    let tc = vec3<u32>(t & 31u, (t >> 5u) & 31u, (t >> 10u) & 31u);
    let col = vec3<u32>(clamp(floor(in.color + 0.5), vec3<f32>(0.0), vec3<f32>(255.0)));
    let m = min(tc * col / 128u, vec3<u32>(31u));
    // De 5 a 8 bits como `assets::tim::rgba5551`.
    return vec4<f32>(vec3<f32>((m << vec3<u32>(3u)) | (m >> vec3<u32>(2u))) / 255.0, mezcla_alfa());
}
