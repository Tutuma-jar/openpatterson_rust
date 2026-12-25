// El paso de 8 a 5 bits por canal del búfer de la PlayStation, con el tramado de su GPU o sin él. Se antepone a
// `cielo.wgsl` y a `psx.wgsl`, detrás de la constante `FUERZA` (`Tramado::fuerza`): cuánto se nota, de 0 (el color
// completo, sin tramar ni truncar) a 1 (el de la consola).
//
// La GPU suma al color de 8 bits el valor de la matriz que toca al píxel (x & 3, y & 3), lo satura y le quita los
// 3 bits bajos (psx-spx, «24bit RGB to 15bit RGB Dithering»). Traman las caras con Gouraud o con textura por color
// y todas las líneas; no, las caras de color plano, los rectángulos (`TILE`, `SPRT`) ni los rellenos.

// Una fila por línea.
const TRAMA_0: vec4<f32> = vec4<f32>(-4.0, 0.0, -3.0, 1.0);
const TRAMA_1: vec4<f32> = vec4<f32>(2.0, -2.0, 3.0, -1.0);
const TRAMA_2: vec4<f32> = vec4<f32>(-3.0, 1.0, -4.0, 0.0);
const TRAMA_3: vec4<f32> = vec4<f32>(3.0, -1.0, 2.0, -2.0);

// De 5 a 8 bits como `assets::tim::rgba5551`.
fn a_8_bits(m: vec3<u32>) -> vec3<f32> {
    return vec3<f32>((m << vec3<u32>(3u)) | (m >> vec3<u32>(2u))) / 255.0;
}

// El color de 8 bits `v` sin truncar, de 0 a 1. El blanco de una textura con el color neutro (31 · 8 = 248) es 1, como
// en `a_8_bits`.
fn completo(v: vec3<u32>) -> vec3<f32> {
    return min(vec3<f32>(v) / 248.0, vec3<f32>(1.0));
}

// El color de 8 bits `v` truncado a 5, sin tramar.
fn truncar(v: vec3<u32>) -> vec3<f32> {
    return mix(completo(v), a_8_bits(v >> vec3<u32>(3u)), FUERZA);
}

// El trozo de la pantalla del original (512 × 240) que tapa el píxel de la ventana de centro `p`: x e y de donde
// empieza y de donde acaba. `trama`: escala y origen.
fn celdas(p: vec2<f32>, trama: vec4<f32>) -> vec4<f32> {
    return vec4<f32>((p - 0.5) * trama.xy + trama.zw, (p + 0.5) * trama.xy + trama.zw);
}

// Qué parte del tramo de `a` a `b` cae en celdas con cada resto módulo 4.
fn reparto(a: f32, b: f32) -> vec4<f32> {
    let resto = vec4<f32>(0.0, 1.0, 2.0, 3.0);
    let ka = floor((a - resto) / 4.0);
    let kb = floor((b - resto) / 4.0);
    let ca = ka + clamp(a - resto - ka * 4.0, vec4<f32>(0.0), vec4<f32>(1.0));
    let cb = kb + clamp(b - resto - kb * 4.0, vec4<f32>(0.0), vec4<f32>(1.0));
    return (cb - ca) / (b - a);
}

// El color de 8 bits `v` (0–255, entero) tramado, de 0 a 1. Un píxel de la ventana que pisa varias celdas lleva su
// media, según lo que tapa de cada una: así las celdas miden lo mismo a cualquier tamaño de ventana, sin rayas ni
// muaré donde no es múltiplo de la pantalla del original.
fn tramar(v: vec3<u32>, celdas: vec4<f32>) -> vec3<f32> {
    if FUERZA == 0.0 {
        return completo(v);
    }
    let base = v >> vec3<u32>(3u);
    let resto = v & vec3<u32>(7u);
    // La matriz va de −4 a 3: el color acaba en su nivel o, según el resto, en el de debajo o en el de encima. Queda
    // en el más alto de los dos donde la matriz llega al umbral.
    let baja = resto < vec3<u32>(4u);
    let abajo = select(base, max(base, vec3<u32>(1u)) - 1u, baja);
    let arriba = select(min(base + 1u, vec3<u32>(31u)), base, baja);
    let umbral = select(vec3<f32>(8.0), vec3<f32>(0.0), baja) - vec3<f32>(resto);

    let wx = reparto(celdas.x, celdas.z);
    let wy = reparto(celdas.y, celdas.w);
    var f: vec3<f32>;
    for (var i = 0u; i < 3u; i++) {
        let u = vec4<f32>(umbral[i]);
        let filas = vec4<f32>(
            dot(step(u, TRAMA_0), wx),
            dot(step(u, TRAMA_1), wx),
            dot(step(u, TRAMA_2), wx),
            dot(step(u, TRAMA_3), wx),
        );
        f[i] = dot(filas, wy);
    }
    let tramado = mix(a_8_bits(abajo), a_8_bits(arriba), clamp(f, vec3<f32>(0.0), vec3<f32>(1.0)));
    return mix(completo(v), tramado, FUERZA);
}
