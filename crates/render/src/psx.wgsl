// Lo común a los shaders que dibujan como la GPU de la PlayStation (el mundo y el HUD): la VRAM entera es
// una textura de 16 bits y cada primitiva lleva su página y su paleta; el téxel se decodifica aquí (4, 8 o
// 16 bpp), igual que `assets::tim::Vram::texel`. Va detrás de `tramado.wgsl` y se antepone a `mundo.wgsl` y a `hud.wgsl`.

// 0: pasada opaca (lo opaco y los téxeles sin semitransparencia de las primitivas semitransparentes).
// 1: pasada semitransparente (solo los téxeles con el bit STP de las primitivas semitransparentes).
override PASADA: u32 = 0u;
// Modo de mezcla de la pasada semitransparente: decide el alfa que usa la mezcla del pipeline.
// 0: fondo/2 + cara/2; 1: fondo + cara; 2: fondo − cara; 3: fondo + cara/4; 4, que no es de la PS1: fondo × cara.
override MODO: u32 = 0u;

const CARA_SEMI: u32 = 1u;
const CARA_SIN_TEXTURA: u32 = 2u;

@group(0) @binding(1) var vram: texture_2d<u32>;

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

// Color de un píxel de una primitiva con banderas `flags` en la pasada `PASADA`. Con alfa negativo, el
// píxel no va en esta pasada (el que llama hace `discard`). Sale con los 5 bits por canal del búfer de la PS1,
// tramado si lo pide `tramada`, con lo que tapa de su pantalla (`celdas`); también el de una cara semitransparente,
// antes de mezclarlo, como en la GPU. Todo eso, según `FUERZA`.
fn pixel_psx(
    flags: u32,
    color: vec3<f32>,
    uv_in: vec2<f32>,
    bounds: vec4<u32>,
    tex: vec2<u32>,
    tramada: bool,
    celdas: vec4<f32>,
) -> vec4<f32> {
    let semi = (flags & CARA_SEMI) != 0u;
    // El color de Gouraud es entero en cada píxel.
    let col = vec3<u32>(clamp(floor(color + 0.5), vec3<f32>(0.0), vec3<f32>(255.0)));

    if (flags & CARA_SIN_TEXTURA) != 0u {
        // Sin textura la primitiva entera es opaca o semitransparente.
        if (PASADA == 0u) == semi {
            return vec4<f32>(-1.0);
        }
        if MODO == 4u {
            return vec4<f32>(vec3<f32>(col) / 255.0, 1.0);
        }
        return vec4<f32>(a_5_bits(col, tramada, celdas), mezcla_alfa());
    }

    let uv = clamp(floor(uv_in), vec2<f32>(bounds.xy), vec2<f32>(bounds.zw));
    let t = texel(tex.y, tex.x, u32(uv.x), u32(uv.y));
    // 0x0000 es transparente.
    if t == 0u {
        return vec4<f32>(-1.0);
    }
    // En una primitiva semitransparente, solo los téxeles con el bit 15 (STP) se mezclan.
    let mezclado = semi && (t & 0x8000u) != 0u;
    if (PASADA == 1u) != mezclado {
        return vec4<f32>(-1.0);
    }
    // Textura × color / 16 (0x80, neutro): 8 bits, como lo tiene la GPU antes de tramar.
    let tc = vec3<u32>(t & 31u, (t >> 5u) & 31u, (t >> 10u) & 31u);
    let c = min((tc * col) >> vec3<u32>(4u), vec3<u32>(255u));
    return vec4<f32>(a_5_bits(c, tramada, celdas), mezcla_alfa());
}

fn a_5_bits(c: vec3<u32>, tramada: bool, celdas: vec4<f32>) -> vec3<f32> {
    if tramada {
        return tramar(c, celdas);
    }
    return truncar(c);
}
