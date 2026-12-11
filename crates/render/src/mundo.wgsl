// Triángulos texturizados del mundo como los de la GPU de la PlayStation. Va detrás de `psx.wgsl`, que
// tiene la VRAM, el téxel y la mezcla.

const CARA_CIELO: u32 = 4u;
const CARA_SIN_ANIM: u32 = 8u;
const CARA_MODELO: u32 = 16u;
const CARA_LUZ: u32 = 32u;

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
    // La luz dinámica: posición y radio al cuadrado; color y, en w, 1 si la hay.
    luz_pos: vec4<f32>,
    luz_color: vec4<f32>,
    anim_colors: array<vec4<f32>, 40>,
}

struct Object {
    model: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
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
    // La luz dinámica en los vértices de los compartimentos (`CompTri_Shade`): su color por
    // 1 − d² / radio², truncado, hasta 255.
    if frame.luz_color.w > 0.0 && (flags & CARA_LUZ) != 0u {
        let d = world.xyz - frame.luz_pos.xyz;
        let d2 = dot(d, d);
        if d2 <= frame.luz_pos.w {
            let f = 1.0 - d2 / frame.luz_pos.w;
            c = min(c + floor(f * frame.luz_color.rgb), vec3<f32>(255.0));
        }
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

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let p = pixel_psx(in.flags, in.color, in.uv, in.bounds, in.tex);
    if p.a < 0.0 {
        discard;
    }
    return p;
}
