//! El cielo: degradado, estrellas y luna (decomp: `sky.c`).

use std::f32::consts::TAU;

use glam::Vec3;

use crate::mundo::{FACE_SKY, MeshData, Tri, TriTex};

/// Colores de las 8 bandas del degradado, desde abajo: `[abajo, arriba]` de cada una.
pub type SkyBands = [[[u8; 3]; 2]; 8];

/// Paso de color por banda: `c · k / 4096` (decomp: SKY_STEP).
fn step(c: [u8; 3], k: u32) -> [u8; 3] {
    c.map(|v| ((u32::from(v) * k) >> 12) as u8)
}

/// El degradado del cielo para el color de la escena y el cabeceo de la mirada (radianes, arriba
/// positivo), como `Sky_FillGradient`: unas bandas van del negro al color del horizonte (la mitad del
/// de la escena) y el resto de ahí al color de arriba; cuántas quedan abajo depende del cabeceo.
pub fn sky_bands(color: [u8; 3], pitch: f32) -> SkyBands {
    // Cabeceo en unidades de la PS1 (4096 por vuelta), / 4 y limitado.
    let units = (pitch * 4096.0 / TAU) as i32;
    let x = units >> 2;
    let v = if x > 0x7F {
        0x7F
    } else if x < -0x7F {
        -0x80
    } else {
        x
    };
    let y = (v + 1) >> 5;
    let low = if y >= 0 { 4 - y } else { 3 - y } as u32;

    let half = color.map(|c| c >> 1);
    let diff = [0, 1, 2].map(|i| color[i] - half[i]);
    let mut bands: SkyBands = [[[0; 3]; 2]; 8];
    let mut n = 0;
    let mut d = [0u8; 3];
    let add = |a: [u8; 3], b: [u8; 3]| [0, 1, 2].map(|i| a[i].wrapping_add(b[i]));

    // Por debajo: del negro al color del horizonte en low + 1 bandas (0x249, 0x2AB, 0x333 y 0x555 son
    // 1/7, 1/6, 1/5 y 1/3).
    if low != 0 {
        d = match low {
            7 => half.map(|c| c >> 3),
            6 => step(half, 0x249),
            5 => step(half, 0x2AB),
            4 => step(half, 0x333),
            3 => half.map(|c| c >> 2),
            2 => step(half, 0x555),
            _ => half.map(|c| c >> 1),
        };
        let mut c = [0u8; 3];
        for _ in 0..=low {
            bands[n] = [c, add(c, d)];
            c = add(c, d);
            n += 1;
        }
    }
    // Por encima: del color del horizonte al de arriba en las que quedan. Con 7 abajo, el paso es el
    // de las de abajo (así en el original).
    d = match low {
        0 => diff.map(|c| c >> 3),
        1 => step(diff, 0x249),
        2 => step(diff, 0x2AB),
        3 => step(diff, 0x333),
        4 => diff.map(|c| c >> 2),
        5 => step(diff, 0x555),
        6 => diff.map(|c| c >> 1),
        _ => d,
    };
    let mut c = half;
    for _ in 0..7u32.saturating_sub(low) {
        bands[n] = [c, add(c, d)];
        c = add(c, d);
        n += 1;
    }
    // Con 0 abajo quedan 7 bandas: la de arriba repite el último color (en el original, la del
    // fotograma anterior).
    while n < 8 {
        bands[n] = [c, c];
        n += 1;
    }
    bands
}

/// Generador como el `rand` de la PS1 (0–0x7FFF), con su misma fórmula.
#[derive(Debug, Clone)]
pub struct Rand(u32);

impl Rand {
    pub fn new(seed: u32) -> Self {
        Self(seed)
    }

    pub fn rand(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(0x41C6_4E6D).wrapping_add(12345);
        (self.0 >> 16) & 0x7FFF
    }
}

/// Número de estrellas (decomp: InitMoon).
pub const STARS: usize = 255;
/// Radio de la esfera de las estrellas.
const STAR_RADIUS: f32 = 0x6FFF as f32;

/// Las estrellas del cielo: posición respecto al ojo y color.
#[derive(Debug, Clone)]
pub struct Stars {
    pub pos: Vec<Vec3>,
    pub colors: Vec<[u8; 3]>,
}

/// Reparte las estrellas al azar por la esfera de radio 0x6FFF, por encima de `height` × 256 (decomp:
/// Stars_Init); las que salen por encima del radio quedan en la vertical. El color en el original sale de leer memoria más allá de su tabla (casi siempre las
/// propias coordenadas): aquí, blanco azulado de brillo al azar.
pub fn stars(height: u8, rng: &mut Rand) -> Stars {
    let mut pos = Vec::with_capacity(STARS);
    let mut colors = Vec::with_capacity(STARS);
    for _ in 0..STARS {
        let y = -((i32::from(height) << 8) + ((rng.rand() * 0x5FFF) >> 15) as i32);
        let r2 = (0x6FFF - y) * (y + 0x6FFF);
        let len = (r2.max(0) as f32).sqrt();
        let a = ((rng.rand() >> 3) & 0xFFF) as f32 * TAU / 4096.0;
        pos.push(Vec3::new(len * a.cos(), y as f32, len * a.sin()));
        let b = 0x60 + (rng.rand() % 0xA0) as u8;
        colors.push([b - b / 8, b - b / 16, b]);
    }
    Stars { pos, colors }
}

/// Malla de las estrellas: un cuadrado del tamaño de un píxel de 240 líneas para cada una. Tres de cada
/// cuatro, algo más oscuras al azar en cada fotograma (el parpadeo de Sky_DrawStars).
pub fn stars_mesh(stars: &Stars, rng: &mut Rand) -> MeshData {
    let mut mesh = MeshData::new();
    // Un píxel a la distancia de las estrellas con el campo de visión del original.
    let px = 2.0 * crate::TAN_HALF_FOV_Y * STAR_RADIUS / 240.0;
    for (p, &c) in stars.pos.iter().zip(&stars.colors) {
        let mut c = c;
        if rng.rand() & 3 != 0 {
            c = c.map(|v| if v > 0x20 { v - 0x20 } else { v });
        }
        let n = p.normalize_or_zero();
        let u = n.cross(Vec3::Y).normalize_or(Vec3::X) * (px / 2.0);
        let v = n.cross(u).normalize_or(Vec3::Z) * (px / 2.0);
        let q = [*p - u - v, *p + u - v, *p + u + v, *p - u + v]
            .map(|q| [q.x as i16, q.y as i16, q.z as i16]);
        // Las dos caras: se ven desde dentro sea cual sea el sentido.
        for tri in [
            [q[0], q[1], q[2]],
            [q[0], q[2], q[3]],
            [q[2], q[1], q[0]],
            [q[3], q[2], q[0]],
        ] {
            mesh.push_flags(
                &Tri {
                    pos: tri,
                    color: [c; 3],
                    tex: None,
                    blend: None,
                },
                FACE_SKY,
            );
        }
    }
    mesh
}

/// La luna en (0, `y`, `z`) respecto al ojo: un cuadro de alto z · 32 / 200 y ancho 2/3 de eso, con su
/// textura de la VRAM (decomp: Moon_InitPrims).
pub fn moon_mesh(y: i16, z: i16) -> MeshData {
    let d = (i32::from(z) << 5) / 200;
    let w = (d * 0xAAB) >> 12;
    let (y, z) = (i32::from(y), i32::from(z));
    let p = |x: i32, y: i32| [x as i16, y as i16, z as i16];
    let (tl, tr, bl, br) = (p(0, y), p(w, y), p(0, y + d), p(w, y + d));
    // getTPage(0, 0, 0x3C0, 0) y getClut(0x3F0, 0xFE).
    let tpage = 0x3C0 / 64;
    let clut = (0xFE << 6) | (0x3F0 >> 4);
    let (u0, v0, u1, v1) = (0xC0, 0x60, 0xDF, 0x7F);
    let mut mesh = MeshData::new();
    for (pos, uv) in [
        ([tl, tr, bl], [[u0, v0], [u1, v0], [u0, v1]]),
        ([tr, br, bl], [[u1, v0], [u1, v1], [u0, v1]]),
    ] {
        mesh.push_flags(
            &Tri {
                pos,
                color: [[0x80; 3]; 3],
                tex: Some(TriTex { uv, clut, tpage }),
                blend: None,
            },
            FACE_SKY,
        );
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn degradado_mirando_al_frente() {
        // Al frente: v = 0, y = 0, 5 bandas abajo (de 0 hacia la mitad en pasos de mitad · 0x333 / 4096)
        // y 3 arriba.
        let b = sky_bands([100, 50, 20], 0.0);
        assert_eq!(b[0], [[0, 0, 0], [9, 4, 1]]);
        assert_eq!(b[4][0], [36, 16, 4]);
        // Arriba: desde la mitad, pasos de (color − mitad) / 4.
        assert_eq!(b[5][0], [50, 25, 10]);
        assert_eq!(b[5][1], [62, 31, 12]);
        // Contiguas.
        for i in 0..7 {
            if i != 4 {
                assert_eq!(b[i][1], b[i + 1][0], "banda {i}");
            }
        }
    }

    #[test]
    fn mirar_arriba_baja_el_horizonte() {
        let count_low = |p: f32| {
            let b = sky_bands([200, 200, 200], p);
            b.iter().take_while(|band| band[0][0] < 100).count()
        };
        assert!(count_low(0.6) < count_low(0.0));
        assert!(count_low(-0.6) > count_low(0.0));
    }

    #[test]
    fn rand_como_la_ps1() {
        let mut r = Rand::new(1);
        // 1 · 0x41C64E6D + 12345 = 0x41C67EA6 → 0x41C6.
        assert_eq!(r.rand(), 0x41C6);
    }

    #[test]
    fn estrellas_por_encima_y_en_la_esfera() {
        let s = stars(32, &mut Rand::new(7));
        assert_eq!(s.pos.len(), STARS);
        for p in &s.pos {
            assert!(p.y <= -32.0 * 256.0);
            // Más arriba que el radio, la raíz es de un negativo: en el original, en vertical.
            if p.y > -STAR_RADIUS {
                assert!((p.length() - STAR_RADIUS).abs() < 2.0, "{p}");
            } else {
                assert_eq!((p.x, p.z), (0.0, 0.0));
            }
        }
    }
}
