//! El suelo bajo un punto (`src/level/floor.c`): en cada zona que lo contiene se baja por la rejilla
//! hasta una hoja y, entre sus triángulos que miran hacia arriba y cubren el punto visto desde arriba,
//! se elige uno; entre las zonas, el más cercano por debajo.
//!
//! Todo en enteros como el original: el punto va en unidades (`pos >> 16`, recortado a 16 bits) y las
//! alturas son las de `Floor_HeightAt`, recortadas a 16 bits.

use crate::escenario::{Eje, Escenario, Nodo, TriZona, Zona};
use crate::fijo::Vec3Fx;
use crate::gte::nclip;

/// La altura que significa «sin suelo» (`-0x7FFF` en el original).
pub(crate) const NINGUNO: i32 = -0x7FFF;

/// Hasta cuánto puede estar hundido el punto en un suelo para que cuente (`Floor_FindPoly`).
pub const HUNDIDO: i32 = 0x20;

/// El suelo bajo un punto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Suelo {
    /// Altura del suelo en unidades del mundo (+Y abajo).
    pub altura: i32,
    /// Normal del triángulo en 1.15.
    pub normal: [i16; 3],
    /// La celda de la hoja de la rejilla (`Obj.cell`).
    pub celda: u16,
    /// Es demasiado empinado, de unos 30° o más (`Zone_FloorAt` lo marca en `pad` de la normal; nadie
    /// lo lee en el original).
    pub empinado: bool,
}

/// `Zone_FloorAt`: un suelo que mira hacia arriba con `(−n.y << 4) / max(|n.x|, |n.z|) < 0x1C`.
pub fn empinado(n: [i16; 3]) -> bool {
    let y = i32::from(n[1]);
    let m = i32::from(n[0]).abs().max(i32::from(n[2]).abs());
    // `(s16) m`: con una normal de 16 bits, |n.x| y |n.z| caben salvo −32768, que da la vuelta.
    let m = i32::from(m as i16);
    y < 0 && m > 0 && (-y << 4) / m < 0x1C
}

/// Un punto en unidades, como el `SVECTOR` del original.
fn unidades(p: Vec3Fx) -> [i32; 3] {
    [p.x.0, p.y.0, p.z.0].map(|c| i32::from((c >> 16) as i16))
}

/// Si el punto cae dentro del triángulo visto desde arriba (`Floor_PointInTri`, 0x8005FC00). Descarta
/// los que miran hacia abajo y, por su caja en X-Z, los que quedan lejos (en el mínimo de X solo mira
/// v0: los datos lo ponen el primero).
pub fn dentro(p: [i32; 3], t: &TriZona) -> bool {
    let [v0, v1, v2] = t.v.map(|v| v.map(i32::from));
    let (x, z) = (p[0], p[2]);
    if t.n[1] > 0
        || x < v0[0]
        || v1[0].max(v2[0]) < x
        || z < v0[2].min(v1[2]).min(v2[2])
        || v0[2].max(v1[2]).max(v2[2]) < z
    {
        return false;
    }
    let (a, b, c, pt) = ([v0[0], v0[2]], [v1[0], v1[2]], [v2[0], v2[2]], [x, z]);
    nclip(a, b, pt) <= 0 && nclip(b, c, pt) <= 0 && nclip(c, a, pt) <= 0
}

/// La altura del plano del triángulo en el punto (`Floor_HeightAt`, 0x8005FDCC); casi vertical, la del
/// primer vértice.
pub fn altura(p: [i32; 3], t: &TriZona) -> i32 {
    let [nx, ny, nz] = t.n.map(i32::from);
    if ny.abs() > 0x100 {
        let s = nx
            .wrapping_mul(p[0])
            .wrapping_add(nz.wrapping_mul(p[2]))
            .wrapping_add(i32::from(t.d) << 15);
        i32::from((s.wrapping_neg() / ny) as i16)
    } else {
        i32::from(t.v[0][1])
    }
}

/// El suelo entre los triángulos de una hoja (`Floor_FindPoly`, 0x8005FEA0): valen los que quedan por
/// debajo del punto y aquellos en los que se ha hundido hasta [`HUNDIDO`]. Tras uno por debajo, entra
/// otro por debajo más alto o cualquier hundido; tras uno hundido, el más cercano en altura de los dos
/// tipos (el resultado depende del orden de la lista). Devuelve la altura y el triángulo.
pub fn en_hoja(z: &Zona, p: [i32; 3], lista: &[u16]) -> (i32, Option<u16>) {
    let (mut mejor, mut tri) = (NINGUNO, None);
    let (mut debajo_previo, mut cerca_previo) = (false, false);
    let mut mejor_d = 0x7FFF;
    for &i in lista {
        let Some(t) = z.tri(i) else { continue };
        if !dentro(p, &t) {
            continue;
        }
        let h = altura(p, &t);
        let y = p[1];
        let ad = (h - y).abs();
        let cerca = y >= h && h + HUNDIDO >= y;
        let debajo = !cerca && y < h;
        let tomar = (debajo || cerca)
            && if debajo_previo {
                !debajo || h < mejor
            } else {
                !cerca_previo || ad < mejor_d
            };
        if tomar {
            debajo_previo = debajo;
            cerca_previo = cerca;
            mejor_d = ad;
            mejor = h;
            tri = Some(i);
        }
    }
    (mejor, tri)
}

/// El suelo entre los triángulos de una hoja para el módulo de colisión (`Coll_FindPoly`): el de altura
/// más cercana a 16 por encima del punto, por arriba o por abajo; con `debajo`, solo los que quedan a su
/// altura o por debajo. En empate, el primero.
pub fn en_hoja_coll(z: &Zona, p: [i32; 3], lista: &[u16], debajo: bool) -> (i32, Option<u16>) {
    let (mut mejor, mut tri) = (NINGUNO, None);
    let mut mejor_d = 0x7FFF;
    for &i in lista {
        let Some(t) = z.tri(i) else { continue };
        if !dentro(p, &t) {
            continue;
        }
        let h = altura(p, &t);
        let d = (h + 16 - p[1]).abs();
        if d < mejor_d && (!debajo || h >= p[1]) {
            mejor_d = d;
            mejor = h;
            tri = Some(i);
        }
    }
    (mejor, tri)
}

/// Baja por la rejilla de la zona hasta la hoja del punto (`Zone_FindFloor`, 0x80060034) y busca en ella.
/// Devuelve la altura, la celda y el triángulo.
pub fn en_zona(z: &Zona, p: [i32; 3]) -> (i32, u16, Option<u16>) {
    en_rejilla(z, p, en_hoja)
}

/// Baja por la rejilla de la zona hasta la hoja del punto y elige en ella con `hoja`.
pub fn en_rejilla(
    z: &Zona,
    p: [i32; 3],
    hoja: impl Fn(&Zona, [i32; 3], &[u16]) -> (i32, Option<u16>),
) -> (i32, u16, Option<u16>) {
    let (mut x0, mut z0) = (i32::from(z.x0), i32::from(z.z0));
    let mut n = 0usize;
    // Una rejilla mal formada no puede colgar el paso: como mucho, tantos nodos como tiene.
    for _ in 0..=z.nodos.len() {
        match z.nodos.get(n) {
            None => break,
            Some(&Nodo::Hoja {
                desde,
                cuenta,
                celda,
            }) => {
                let (h, t) = hoja(z, p, z.lista(desde, cuenta));
                return (h, celda, t);
            }
            Some(&Nodo::Corte { eje, corte, lo, hi }) => {
                let (punto, borde) = match eje {
                    Eje::X => (p[0], &mut x0),
                    Eje::Z => (p[2], &mut z0),
                };
                let v = *borde + i32::from(corte);
                if punto < v {
                    n = lo as usize;
                } else {
                    *borde = v;
                    n = hi as usize;
                }
            }
        }
    }
    (NINGUNO, 0xFFFF, None)
}

/// El suelo bajo `pos` mirando todas las zonas que lo contienen (`World_FloorAt`, 0x8006028C): el más
/// cercano por debajo del punto o, si no hay, el más cercano en altura; la primera zona vale siempre.
///
/// Divergencia (research BY1): el original compara aquí la `y` del punto en 16.16 con alturas enteras,
/// así que con varias zonas gana el suelo más alto (por encima del origen) o la última zona; aquí se
/// compara en unidades, que es lo que buscaba.
pub fn suelo(esc: &Escenario, pos: Vec3Fx) -> Option<Suelo> {
    buscar(esc, pos).0
}

/// La celda de `pos` (`Obj.cell` tras `Obj_FindFloor`): la de la hoja de la zona elegida por
/// [`suelo`], aunque en ella no haya suelo bajo el punto (la primera zona se toma siempre); `0xFFFF`
/// si ninguna zona lo contiene.
pub fn celda(esc: &Escenario, pos: Vec3Fx) -> u16 {
    buscar(esc, pos).1
}

pub fn buscar(esc: &Escenario, pos: Vec3Fx) -> (Option<Suelo>, u16) {
    let p = unidades(pos);
    let (px, pz) = (pos.x.0 >> 16, pos.z.0 >> 16);
    let y = p[1];
    let mut mejor = NINGUNO;
    let mut out = None;
    let mut celda_out = 0xFFFF;
    for z in esc.zonas.iter().filter(|z| z.contiene(px, pz)) {
        let (r, celda, tri) = en_zona(z, p);
        let tomar = if mejor == NINGUNO {
            true
        } else if r != NINGUNO {
            if y < r && y < mejor {
                r < mejor
            } else {
                r - y < (mejor - y).abs()
            }
        } else {
            false
        };
        if tomar {
            mejor = r;
            celda_out = celda;
            out = tri.and_then(|t| z.tri(t)).map(|t| Suelo {
                altura: r,
                normal: t.n,
                celda,
                empinado: empinado(t.n),
            });
        }
    }
    (if mejor == NINGUNO { None } else { out }, celda_out)
}

/// El suelo bajo `pos` para el módulo de colisión (`Coll_WorldFloorAt`): en cada zona que lo
/// contiene, la regla de [`en_hoja_coll`]; entre zonas gana el más bajo. Devuelve la altura en
/// unidades o `-0x7FFF` sin suelo.
pub fn suelo_coll(esc: &Escenario, pos: Vec3Fx, debajo: bool) -> i32 {
    let p = unidades(pos);
    let (px, pz) = (pos.x.0 >> 16, pos.z.0 >> 16);
    esc.zonas
        .iter()
        .filter(|z| z.contiene(px, pz))
        .map(|z| en_rejilla(z, p, |z, p, l| en_hoja_coll(z, p, l, debajo)).0)
        .fold(NINGUNO, i32::max)
}

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;
    use crate::escenario::Tri;
    use crate::fijo::Fx;

    /// Un triángulo de prueba: vértices, normal y `d`.
    pub type TriPrueba = ([[i16; 3]; 3], [i16; 3], i16);

    /// Una zona de prueba: una hoja con los triángulos dados (v0 el de menor X y en el sentido en que
    /// NCLIP sale ≤ 0 en (x, z)), cada uno con su normal y `d`.
    pub fn zona(rect: [i16; 4], tris: &[TriPrueba]) -> Zona {
        let mut z = Zona {
            x0: rect[0],
            z0: rect[1],
            x1: rect[2],
            z1: rect[3],
            nodos: vec![Nodo::Hoja {
                desde: 0,
                cuenta: tris.len() as u32,
                celda: 7,
            }],
            ..Default::default()
        };
        for (i, (v, n, d)) in tris.iter().enumerate() {
            let b = z.vertices.len() as u16;
            z.vertices.extend_from_slice(v);
            z.normales.push(*n);
            z.tris.push(Tri {
                v: [b, b + 1, b + 2],
                normal: i as u16,
                d: *d,
            });
            z.indices.push(i as u16);
        }
        z
    }

    /// Un cuadrado horizontal a la altura `y` en [x0, x1] × [z0, z1], en dos triángulos con v0 el de
    /// menor X.
    pub fn suelo_plano(x0: i16, z0: i16, x1: i16, z1: i16, y: i16) -> [TriPrueba; 2] {
        // Plano y = h: n = (0, −1, 0) → −32768·y + d·32768 = 0 → d = y. Con −32767 por redondeo, la
        // altura sale −(d<<15)/−32767 ≈ y; se usa −0x8000 para que sea exacta.
        let n = [0, i16::MIN, 0];
        [
            ([[x0, y, z0], [x1, y, z1], [x1, y, z0]], n, y),
            ([[x0, y, z0], [x0, y, z1], [x1, y, z1]], n, y),
        ]
    }

    pub fn pos(x: i32, y: i32, z: i32) -> Vec3Fx {
        Vec3Fx::new(Fx::ent(x), Fx::ent(y), Fx::ent(z))
    }

    #[test]
    fn suelo_plano_y_fuera() {
        let esc = Escenario {
            zonas: vec![zona(
                [0, 0, 1000, 1000],
                &suelo_plano(0, 0, 1000, 1000, 100),
            )],
            ..Default::default()
        };
        let s = suelo(&esc, pos(500, 0, 300)).expect("suelo");
        assert_eq!((s.altura, s.celda), (100, 7));
        assert_eq!(s.normal, [0, i16::MIN, 0]);
        // Las dos mitades del cuadrado.
        assert_eq!(suelo(&esc, pos(900, 0, 100)).map(|s| s.altura), Some(100));
        assert_eq!(suelo(&esc, pos(100, 0, 900)).map(|s| s.altura), Some(100));
        // Hundido hasta 32 vale; más, no.
        assert_eq!(suelo(&esc, pos(500, 132, 300)).map(|s| s.altura), Some(100));
        assert_eq!(suelo(&esc, pos(500, 133, 300)), None);
        // Fuera de la zona.
        assert_eq!(suelo(&esc, pos(1500, 0, 300)), None);
    }

    #[test]
    fn suelo_de_colision() {
        // Dos pisos en una zona (0 y −300) y otra zona solapada con suelo a 200.
        let mut tris = suelo_plano(0, 0, 1000, 1000, 0).to_vec();
        tris.extend(suelo_plano(0, 0, 1000, 1000, -300));
        let esc = Escenario {
            zonas: vec![
                zona([0, 0, 1000, 1000], &tris),
                zona([500, 0, 1000, 1000], &suelo_plano(500, 0, 1000, 1000, 200)),
            ],
            ..Default::default()
        };
        // Hundido 100 en el de abajo: lo encuentra (el del módulo del suelo, no).
        assert_eq!(suelo_coll(&esc, pos(200, 100, 500), false), 0);
        assert_eq!(suelo(&esc, pos(200, 100, 500)), None);
        // Sin suelo debajo, la celda sigue siendo la de la hoja (`World_FloorAt`).
        assert_eq!(celda(&esc, pos(200, 100, 500)), 7);
        assert_eq!(celda(&esc, pos(2000, 0, 500)), 0xFFFF);
        // El más cercano a 16 por encima, por arriba o por abajo; con `debajo`, solo por debajo.
        assert_eq!(suelo_coll(&esc, pos(200, -200, 500), false), -300);
        assert_eq!(suelo_coll(&esc, pos(200, -200, 500), true), 0);
        assert_eq!(suelo_coll(&esc, pos(200, 100, 500), true), NINGUNO);
        // Entre zonas, el más bajo.
        assert_eq!(suelo_coll(&esc, pos(700, -400, 500), false), 200);
    }

    #[test]
    fn suelo_empinado() {
        // Plano, y la rampa de 1 en 2 (unos 27°), no; a 45°, sí.
        assert!(!empinado([0, i16::MIN, 0]));
        assert!(!empinado([-14654, -29308, 0]));
        assert!(empinado([-23170, -23170, 0]));
        // Una pared o un techo, no.
        assert!(!empinado([i16::MAX, 0, 0]));
        assert!(!empinado([0, i16::MAX, 0]));
    }

    #[test]
    fn rampa() {
        // Sube 1 por cada 2 en X: y = 100 − x/2, normal hacia arriba ∝ (−1, −2, 0); d tal que el plano
        // pase por (0, 100, 0).
        let n: [i16; 3] = [-14654, -29308, 0];
        let d = (-(i32::from(n[1]) * 100) / 32768) as i16;
        let tris = [
            ([[0, 100, 0], [1000, -400, 1000], [1000, -400, 0]], n, d),
            ([[0, 100, 0], [0, 100, 1000], [1000, -400, 1000]], n, d),
        ];
        let esc = Escenario {
            zonas: vec![zona([0, 0, 1000, 1000], &tris)],
            ..Default::default()
        };
        for x in [0, 200, 400, 600] {
            let h = suelo(&esc, pos(x, -1000, 500)).expect("suelo").altura;
            assert!((h - (100 - x / 2)).abs() <= 2, "x {x}: {h}");
        }
    }

    #[test]
    fn dos_pisos() {
        // Dos suelos en la misma hoja: 0 y −300 (el de arriba).
        let mut tris = suelo_plano(0, 0, 1000, 1000, 0).to_vec();
        tris.extend(suelo_plano(0, 0, 1000, 1000, -300));
        let esc = Escenario {
            zonas: vec![zona([0, 0, 1000, 1000], &tris)],
            ..Default::default()
        };
        // Por encima de los dos: el más alto.
        assert_eq!(
            suelo(&esc, pos(500, -400, 500)).map(|s| s.altura),
            Some(-300)
        );
        // Entre los dos: el de abajo.
        assert_eq!(suelo(&esc, pos(500, -100, 500)).map(|s| s.altura), Some(0));
        // Hundido 10 en el de arriba: ese.
        assert_eq!(
            suelo(&esc, pos(500, -290, 500)).map(|s| s.altura),
            Some(-300)
        );
    }

    #[test]
    fn rejilla_y_zonas() {
        // Una zona partida en X a 500: a la izquierda suelo a 0, a la derecha a −50.
        let mut z = zona([0, 0, 1000, 1000], &[]);
        let izq = suelo_plano(0, 0, 500, 1000, 0);
        let der = suelo_plano(500, 0, 1000, 1000, -50);
        for (i, (v, n, d)) in izq.iter().chain(der.iter()).enumerate() {
            let b = z.vertices.len() as u16;
            z.vertices.extend_from_slice(v);
            z.normales.push(*n);
            z.tris.push(Tri {
                v: [b, b + 1, b + 2],
                normal: i as u16,
                d: *d,
            });
            z.indices.push(i as u16);
        }
        z.nodos = vec![
            Nodo::Corte {
                eje: Eje::X,
                corte: 500,
                lo: 1,
                hi: 2,
            },
            Nodo::Hoja {
                desde: 0,
                cuenta: 2,
                celda: 1,
            },
            Nodo::Hoja {
                desde: 2,
                cuenta: 2,
                celda: 2,
            },
        ];
        let esc = Escenario {
            zonas: vec![z],
            ..Default::default()
        };
        assert_eq!(
            suelo(&esc, pos(100, -10, 100)).map(|s| (s.altura, s.celda)),
            Some((0, 1))
        );
        assert_eq!(
            suelo(&esc, pos(700, -60, 100)).map(|s| (s.altura, s.celda)),
            Some((-50, 2))
        );

        // Otra zona solapada con un suelo más alto: gana el más cercano por debajo del punto.
        let mut esc = esc;
        esc.zonas.push(zona(
            [0, 0, 1000, 1000],
            &suelo_plano(0, 0, 1000, 1000, -200),
        ));
        assert_eq!(
            suelo(&esc, pos(100, -250, 100)).map(|s| s.altura),
            Some(-200)
        );
        assert_eq!(suelo(&esc, pos(100, -10, 100)).map(|s| s.altura), Some(0));
    }
}
