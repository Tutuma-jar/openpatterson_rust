//! El cielo: degradado, estrellas y luna (decomp: `sky.c`).

use std::f32::consts::TAU;

use glam::Vec3;

use crate::mundo::{FACE_SKY, MeshData, Tri, TriTex};

/// Colores de las 8 bandas del degradado, desde abajo: `[abajo, arriba]` de cada una.
pub type SkyBands = [[[u8; 3]; 2]; 8];

/// Paso de color por banda: `c · k / 4096` con la diferencia `c` sin signo (decomp: SKY_STEP).
fn step(c: [i32; 3], k: u32) -> [u8; 3] {
    c.map(|v| ((v as u32).wrapping_mul(k) >> 12) as u8)
}

/// El degradado del cielo para el color de la escena, el cabeceo del jugador (`PlayerCtl.pitch`, en
/// unidades de la PS1: 4096 por vuelta, arriba positivo) y el gris de la base (`relampago`: 0 sin
/// relámpago), como `Sky_FillGradient` y `Sky_FillGradientAlt`: unas bandas van de la base al color del
/// horizonte (la mitad del de la escena) y el resto de ahí al color de arriba; cuántas quedan abajo
/// depende del cabeceo.
pub fn sky_bands(color: [u8; 3], pitch: i32, relampago: u8) -> SkyBands {
    let x = i32::from(pitch as i16) >> 2;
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
    let base = [relampago; 3];
    let bajo = [0, 1, 2].map(|i| i32::from(half[i]) - i32::from(base[i]));
    let diff = [0, 1, 2].map(|i| i32::from(color[i]) - i32::from(half[i]));
    let shr = |c: [i32; 3], n: u32| c.map(|v| (v >> n) as u8);
    let mut bands: SkyBands = [[[0; 3]; 2]; 8];
    let mut n = 0;
    let mut d = [0u8; 3];
    let add = |a: [u8; 3], b: [u8; 3]| [0, 1, 2].map(|i| a[i].wrapping_add(b[i]));

    // Por debajo: de la base al color del horizonte en low + 1 bandas (0x249, 0x2AB, 0x333 y 0x555 son
    // 1/7, 1/6, 1/5 y 1/3).
    if low != 0 {
        d = match low {
            7 => shr(bajo, 3),
            6 => step(bajo, 0x249),
            5 => step(bajo, 0x2AB),
            4 => step(bajo, 0x333),
            3 => shr(bajo, 2),
            2 => step(bajo, 0x555),
            _ => shr(bajo, 1),
        };
        let mut c = base;
        for _ in 0..=low {
            bands[n] = [c, add(c, d)];
            c = add(c, d);
            n += 1;
        }
    }
    // Por encima: del color del horizonte al de arriba en las que quedan. Con 7 abajo, el paso es el
    // de las de abajo (así en el original).
    d = match low {
        0 => shr(diff, 3),
        1 => step(diff, 0x249),
        2 => step(diff, 0x2AB),
        3 => step(diff, 0x333),
        4 => shr(diff, 2),
        5 => step(diff, 0x555),
        6 => shr(diff, 1),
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

/// Los relámpagos del cielo de la misión 2, nivel 3 (`Sky_FillGradientAlt`): al azar, 2 de cada 256
/// pasos, la base del degradado se pone blanca; tras 6 pasos baja 0x10 por paso durante 14, y el
/// trueno suena al final. Su azar es cosmético, fuera de la simulación.
#[derive(Debug, Clone, Default)]
pub struct Relampagos {
    /// `g_LightningTimer` y `g_LightningLevel`.
    pub pasos: u16,
    pub nivel: u8,
}

impl Relampagos {
    /// Un paso: el gris de la base del degradado y si suena el trueno.
    pub fn paso(&mut self, rng: &mut Rand) -> (u8, bool) {
        let mut trueno = false;
        if self.pasos != 0 {
            let antes = self.pasos;
            self.pasos -= 1;
            if antes < 0xF {
                trueno = self.pasos == 1;
                self.nivel = self.nivel.saturating_sub(0x10);
            }
            (self.nivel, trueno)
        } else if (rng.rand() as u8) < 2 {
            self.pasos = 0x14;
            self.nivel = 0xFF;
            (0xFF, false)
        } else {
            (0, false)
        }
    }
}

/// El `rand` de la PS1 (aquí, para las estrellas: un generador cosmético, fuera de la simulación).
pub use sim::rand::Rand;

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
/// Stars_Init), con la altura en 16 bits con signo, que da la vuelta; las que salen por encima del
/// radio quedan en la vertical. El color en el original sale de leer memoria más allá de su tabla (casi siempre las
/// propias coordenadas): aquí, blanco azulado de brillo al azar.
pub fn stars(height: u8, rng: &mut Rand) -> Stars {
    let mut pos = Vec::with_capacity(STARS);
    let mut colors = Vec::with_capacity(STARS);
    for _ in 0..STARS {
        let y =
            i32::from(-((i32::from(height) << 8) + ((rng.rand() * 0x5FFF) >> 15) as i32) as i16);
        let r2 = (0x6FFF - y) * (y + 0x6FFF);
        let len = (r2.max(0) as f32).sqrt();
        let a = ((rng.rand() >> 3) & 0xFFF) as f32 * TAU / 4096.0;
        pos.push(Vec3::new(len * a.cos(), y as f32, len * a.sin()));
        let b = 0x60 + (rng.rand() % 0xA0) as u8;
        colors.push([b - b / 8, b - b / 16, b]);
    }
    Stars { pos, colors }
}

/// Malla de las estrellas: un píxel de la pantalla de 512 × 240 para cada una (`TILE_1`). Tres de cada
/// cuatro, algo más oscuras al azar en cada fotograma (el parpadeo de Sky_DrawStars).
pub fn stars_mesh(stars: &Stars, rng: &mut Rand) -> MeshData {
    let mut mesh = MeshData::new();
    // Un píxel a la distancia de las estrellas con el campo de visión del original: una línea de 240 de
    // alto y 1/512 de ancho (la pantalla de 4:3 mide 384 líneas de ancho).
    let px = 2.0 * crate::TAN_HALF_FOV_Y * STAR_RADIUS / 240.0;
    let ancho = px * 240.0 / 384.0;
    for (p, &c) in stars.pos.iter().zip(&stars.colors) {
        let mut c = c;
        if rng.rand() & 3 != 0 {
            c = c.map(|v| if v > 0x20 { v - 0x20 } else { v });
        }
        let n = p.normalize_or_zero();
        let u = n.cross(Vec3::Y).normalize_or(Vec3::X) * (ancho / 2.0);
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

/// La luna en (0, `y`, `z`) respecto al ojo, vista con `camera` (decomp: Moon_InitPrims, Moon_Draw):
/// se proyectan ese punto, el de su derecha (2/3 de su alto más allá en x) y el de abajo (z · 32 / 200
/// más abajo), y el cuadro es el rectángulo de la pantalla de esquina el primero y lados hasta la x del
/// segundo y la y del tercero, con su textura de la VRAM. Aquí, ese rectángulo puesto en el mundo a la
/// profundidad de la luna. `None` si al proyectar alguno de los tres la GTE da error (`flag` < 0): detrás o demasiado
/// cerca para dividir, o fuera de su alcance en el espacio de la vista o en la pantalla.
pub fn moon_mesh(y: i16, z: i16, camera: &crate::Camera) -> Option<MeshData> {
    let d = (i32::from(z) << 5) / 200;
    let w = (d * 0xAAB) >> 12;
    let (y, z) = (i32::from(y), i32::from(z));
    let f = camera.forward();
    let abajo = camera.down();
    let derecha = abajo.cross(f);
    // Coordenadas de la pantalla, normalizadas a la profundidad 1.
    let ver = |p: Vec3| {
        let hondo = p.dot(f);
        // El punto en el espacio de la vista de la GTE (`IR1`..`IR3`: las filas de la matriz de la vista van al doble,
        // la vertical a 5/8, y la derecha y la vertical encogidas por `escala`), que trunca hacia abajo: da error si
        // `IR1` o `IR2` no caben en 16 bits, si `SZ` no cabe en 0..0xFFFF o si no se puede dividir (`SZ` · 2 ≤ H, con
        // H = 0x190).
        let (ir1, ir2, sz) = (
            2.0 * camera.escala * p.dot(derecha),
            2.0 * 0.625 * camera.escala * p.dot(abajo),
            2.0 * hondo,
        );
        let i16 = -32768.0..32768.0;
        let cabe = i16.contains(&ir1) && i16.contains(&ir2) && (201.0..65536.0).contains(&sz);
        let (sx, sy) = (p.dot(derecha) / hondo, p.dot(abajo) / hondo);
        // `SX`, `SY` en la pantalla de 512 × 240 (proyección 0x190): la GTE los satura fuera de −1024..1023 ya con el
        // centro de la pantalla (256, 120) sumado.
        let (px, py) = (400.0 * ir1 / sz, 400.0 * ir2 / sz);
        let dentro = (-1024.0 - 256.0..1024.0 - 256.0).contains(&px)
            && (-1024.0 - 120.0..1024.0 - 120.0).contains(&py);
        (cabe && dentro).then_some((sx, sy))
    };
    let p0 = Vec3::new(0.0, y as f32, z as f32);
    let (x0, y0) = ver(p0)?;
    let (x1, _) = ver(Vec3::new(w as f32, y as f32, z as f32))?;
    let (_, y2) = ver(Vec3::new(0.0, (y + d) as f32, z as f32))?;
    let hondo = p0.dot(f);
    let punto = |sx: f32, sy: f32| {
        let q = (derecha * sx + abajo * sy + f) * hondo;
        [q.x as i16, q.y as i16, q.z as i16]
    };
    let (tl, tr, bl, br) = (punto(x0, y0), punto(x1, y0), punto(x0, y2), punto(x1, y2));
    // getTPage(0, 0, 0x3C0, 0) y getClut(0x3F0, 0xFE).
    let tpage = 0x3C0 / 64;
    let clut = (0xFE << 6) | (0x3F0 >> 4);
    let (u0, v0, u1, v1) = (0xC0, 0x60, 0xDF, 0x7F);
    let mut mesh = MeshData::new();
    // Las dos caras: el rectángulo se ve aunque la pantalla le dé la vuelta.
    for (pos, uv) in [
        ([tl, tr, bl], [[u0, v0], [u1, v0], [u0, v1]]),
        ([tr, br, bl], [[u1, v0], [u1, v1], [u0, v1]]),
        ([bl, tr, tl], [[u0, v1], [u1, v0], [u0, v0]]),
        ([bl, br, tr], [[u0, v1], [u1, v1], [u1, v0]]),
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
    Some(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn degradado_mirando_al_frente() {
        // Al frente: v = 0, y = 0, 5 bandas abajo (de 0 hacia la mitad en pasos de mitad · 0x333 / 4096)
        // y 3 arriba.
        let b = sky_bands([100, 50, 20], 0, 0);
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
        let count_low = |p: i32| {
            let b = sky_bands([200, 200, 200], p, 0);
            b.iter().take_while(|band| band[0][0] < 100).count()
        };
        assert!(count_low(400) < count_low(0));
        assert!(count_low(-400) > count_low(0));
    }

    #[test]
    fn luna_rectangulo_de_pantalla() {
        // Mirando al frente con cabeceo: sigue siendo un rectángulo de la pantalla (el alto y el ancho
        // no cambian con la x o la y de la esquina).
        let cam = crate::Camera {
            pitch: 0.3,
            ..Default::default()
        };
        let m = moon_mesh(-2000, 8000, &cam).expect("luna");
        let v: Vec<Vec3> = m
            .opacos()
            .iter()
            .map(|v| Vec3::new(v.pos[0].into(), v.pos[1].into(), v.pos[2].into()))
            .collect();
        let (f, d) = (cam.forward(), cam.down());
        let r = d.cross(f);
        let pant = |p: Vec3| (p.dot(r) / p.dot(f), p.dot(d) / p.dot(f));
        let (a, b, c) = (pant(v[0]), pant(v[1]), pant(v[2]));
        assert!((a.1 - b.1).abs() < 1e-3, "{a:?} {b:?}");
        assert!((a.0 - c.0).abs() < 1e-3, "{a:?} {c:?}");
        // Detrás de la cámara no se dibuja.
        let atras = crate::Camera {
            yaw: std::f32::consts::PI,
            ..Default::default()
        };
        assert!(moon_mesh(-2000, 8000, &atras).is_none());
    }

    #[test]
    fn relampago() {
        // La base blanca baja hacia el horizonte: el primer color es el del relámpago y la diferencia
        // negativa da la vuelta en 8 bits como en el original.
        let b = sky_bands([100, 50, 20], 0, 0xFF);
        assert_eq!(b[0][0], [0xFF; 3]);
        assert_eq!(b[4][1], b[5][0]);
        // Sin relámpago, nada cambia.
        assert_eq!(
            sky_bands([100, 50, 20], 0, 0),
            sky_bands([100, 50, 20], 0, 0)
        );
        // Seis pasos blanco, luego 14 de bajada; el trueno en el penúltimo.
        let mut r = Relampagos {
            pasos: 0x14,
            nivel: 0xFF,
        };
        let mut rng = Rand::new(1);
        let mut niveles = Vec::new();
        let mut truenos = 0;
        while r.pasos != 0 {
            let (n, t) = r.paso(&mut rng);
            niveles.push(n);
            truenos += usize::from(t);
            if t {
                assert_eq!(r.pasos, 1);
            }
        }
        assert_eq!(niveles.len(), 20);
        assert_eq!(&niveles[..6], &[0xFF; 6]);
        assert_eq!(niveles[6], 0xEF);
        assert_eq!(truenos, 1);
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
