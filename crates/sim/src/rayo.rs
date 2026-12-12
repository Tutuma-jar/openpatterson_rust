//! Segmentos contra el escenario, las esferas, las piezas y las cajas: lo que usan los proyectiles y la
//! puntería (`src/level/collide.c` y `obj_collide.c`).
//!
//! - [`mundo`]: contra los triángulos de las zonas (`World_TraceLine` 0x8003EF5C, `Coll_TraceTree`,
//!   `Coll_RayTris`). Un triángulo solo choca por delante: el sentido del segmento importa.
//! - [`esfera`]: la recta contra una esfera (`Obj_TraceSphere` 0x8004CBC8).
//! - [`piezas`]: la recta contra las piezas de un objeto, la primera en orden de pieza que se corta y no
//!   la más cercana (`Obj_RayParts` 0x8004C968; research BY1/BY2).
//! - [`Caja::segmento`]: contra la caja de planos de un objeto fijo (`Obj_TraceLine`).
//!
//! Todo en enteros, con los anchos de la GTE: puntos `SVECTOR` de 16 bits, productos de 32 y los
//! registros IR saturados a 16 bits.

use crate::escenario::{Eje, Escenario, Nodo, Zona};
use crate::fijo::Vec3Fx;
use crate::gte::{girar, punto};
use crate::objetos::Caja;

/// Fracción del segmento (4.12) de «sin choque» (`CollRay.limit` al empezar).
pub const SIN_CHOQUE: i32 = 0x7FFF;
/// Profundidad de la pila de `Coll_TraceTree`: lo que no cabe se pierde.
const PILA: usize = 8;
/// Clase de pieza que no choca (`PART_OFF`).
pub const PIEZA_APAGADA: i32 = 7;

/// Un choque con el escenario.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChoqueMundo {
    /// La zona y el triángulo de la zona.
    pub zona: usize,
    pub tri: u16,
    pub punto: [i16; 3],
    /// La normal del triángulo (1.15) y su `d` (`outNrm.pad`).
    pub normal: [i16; 3],
    pub d: i16,
    /// Fracción del segmento hasta el choque, en 4.12.
    pub dist: i32,
}

/// Un IR de la GTE: 16 bits con saturación (`lm = 0`).
fn ir(v: i64) -> i16 {
    v.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16
}

/// `inl_Scale`: `d · t >> 12` con `gpf12` (IR0 de 16 bits y el resultado saturado a 16).
pub fn escala(t: i32, d: [i16; 3]) -> [i16; 3] {
    d.map(|c| ir((i64::from(t as i16) * i64::from(c)) >> 12))
}

/// `a − b` en 16 bits, como `inl_SubSV`.
pub fn resta(a: [i16; 3], b: [i16; 3]) -> [i16; 3] {
    std::array::from_fn(|k| a[k].wrapping_sub(b[k]))
}

/// `OP` con desplazamiento de 12 (`gte_op12`): `a × b >> 12`, saturado a 16 bits.
pub fn cruz(a: [i16; 3], b: [i16; 3]) -> [i16; 3] {
    let [ax, ay, az] = a.map(i64::from);
    let [bx, by, bz] = b.map(i64::from);
    [
        ir((ay * bz - az * by) >> 12),
        ir((az * bx - ax * bz) >> 12),
        ir((ax * by - ay * bx) >> 12),
    ]
}

/// La suma de los cuadrados de la GTE (`gte_sqr0`, MAC1–3 de 32 bits sumados en 32).
fn cuadrados(v: [i16; 3]) -> i32 {
    v.iter()
        .map(|&c| i32::from(c).wrapping_mul(i32::from(c)))
        .fold(0i32, i32::wrapping_add)
}

/// Parte entera de una posición en 16.16, recortada a 16 bits.
fn unidades(p: Vec3Fx) -> [i16; 3] {
    [p.x, p.y, p.z].map(|c| (c.0 >> 16) as i16)
}

/// Un rayo contra los triángulos de una hoja (`Coll_RayTris`, 0x8003E4C8): el corte más cercano que el
/// mejor de hasta ahora (`limite`), entrando por delante y dentro de las tres aristas.
pub fn en_hoja(
    z: &Zona,
    p0: [i16; 3],
    p1: [i16; 3],
    lista: &[u16],
    limite: &mut i32,
) -> Option<ChoqueMundo> {
    let (min_y, max_y) = (p0[1].min(p1[1]), p0[1].max(p1[1]));
    let dir = resta(p1, p0);
    let mut out = None;
    for &i in lista {
        let Some(t) = z.tri(i) else { continue };
        let lo = t.v.iter().map(|v| v[1]).min().unwrap_or(0);
        let hi = t.v.iter().map(|v| v[1]).max().unwrap_or(0);
        if min_y > hi || max_y < lo {
            continue;
        }
        let n = t.n.map(i32::from);
        let d0 = (punto(n, p0) >> 15) + i32::from(t.d);
        let d1 = (punto(n, p1) >> 15) + i32::from(t.d);
        if d0 < 0 || (d0 ^ d1) >= 0 {
            continue;
        }
        let (a, b) = (d0.abs(), d1.abs());
        let f = (a << 12) / (a + b);
        if f >= *limite {
            continue;
        }
        let paso = escala(f, dir);
        let corte: [i16; 3] = std::array::from_fn(|k| paso[k].wrapping_add(p0[k]));
        let fuera = [(0, 1), (1, 2), (2, 0)].iter().any(|&(a, b)| {
            let c = cruz(resta(corte, t.v[a]), resta(t.v[b], t.v[a]));
            punto(n, c) < 0
        });
        if fuera {
            continue;
        }
        *limite = f;
        out = Some(ChoqueMundo {
            zona: 0,
            tri: i,
            punto: corte,
            normal: t.n,
            d: t.d,
            dist: f,
        });
    }
    out
}

/// Un tramo apilado de `Coll_TraceTree`: el nodo y el tramo del segmento que le toca.
#[derive(Clone, Copy)]
struct Tramo {
    nodo: u32,
    x0: i32,
    z0: i32,
    s: [i32; 2],
    e: [i32; 2],
}

/// `a + (b − a) · k >> 16` (`inl_Lerp`).
pub fn lerp(a: i32, b: i32, k: i32) -> i32 {
    a.wrapping_add((b.wrapping_sub(a)).wrapping_mul(k) >> 16)
}

/// Recorre la rejilla de una zona con el segmento (`Coll_TraceTree`, 0x8003E6E8): baja por el lado en el
/// que empieza el tramo y apila el resto si cruza el corte; en la primera hoja con choque, acaba.
pub fn en_zona(z: &Zona, p0: [i16; 3], p1: [i16; 3]) -> Option<ChoqueMundo> {
    let mut pila: Vec<Tramo> = Vec::with_capacity(PILA);
    let mut limite = SIN_CHOQUE;
    let mut t = Tramo {
        nodo: 0,
        x0: i32::from(z.x0),
        z0: i32::from(z.z0),
        s: [i32::from(p0[0]), i32::from(p0[2])],
        e: [i32::from(p1[0]), i32::from(p1[2])],
    };
    // Una rejilla mal formada no cuelga el paso: un número de vueltas acotado.
    for _ in 0..(z.nodos.len() + 1) * (PILA + 1) * 2 {
        match *z.nodos.get(t.nodo as usize)? {
            Nodo::Hoja { desde, cuenta, .. } => {
                if let Some(c) = en_hoja(z, p0, p1, z.lista(desde, cuenta), &mut limite) {
                    return Some(c);
                }
                t = pila.pop()?;
            }
            Nodo::Corte { eje, corte, lo, hi } => {
                let k = match eje {
                    Eje::X => 0,
                    Eje::Z => 1,
                };
                let borde = if k == 0 { t.x0 } else { t.z0 };
                let mid = borde + i32::from(corte);
                let (s, e) = (t.s[k], t.e[k]);
                let otro = 1 - k;
                // La fracción del tramo en el corte y la otra coordenada ahí.
                let partir = |t: &Tramo| {
                    let mut d = e - s;
                    if d != 0 {
                        d = ((mid - s) << 16) / d;
                    }
                    lerp(t.s[otro], t.e[otro], d)
                };
                if s < mid {
                    if mid < e && pila.len() < PILA {
                        let c = partir(&t);
                        let mut resto = t;
                        resto.nodo = hi;
                        resto.s[k] = mid;
                        resto.s[otro] = c;
                        if k == 0 {
                            resto.x0 = mid;
                        } else {
                            resto.z0 = mid;
                        }
                        pila.push(resto);
                        t.e[k] = mid;
                        t.e[otro] = c;
                    }
                    t.nodo = lo;
                } else {
                    if e < mid && pila.len() < PILA {
                        let c = partir(&t);
                        let mut resto = t;
                        resto.nodo = lo;
                        resto.s[k] = mid;
                        resto.s[otro] = c;
                        pila.push(resto);
                        t.e[k] = mid;
                        t.e[otro] = c;
                    }
                    if k == 0 {
                        t.x0 = mid;
                    } else {
                        t.z0 = mid;
                    }
                    t.nodo = hi;
                }
            }
        }
    }
    None
}

/// Si el segmento de `a` a `b` cruza los bordes de la zona (`Zone_TouchesSegment`). Como en el original,
/// cada borde se mira en un solo sentido: un segmento que va al revés no cuenta.
pub fn cruza(z: &Zona, a: [i32; 2], b: [i32; 2]) -> bool {
    let ([ax, az], [bx, bz]) = (a, b);
    let (dx, dz) = (bx - ax, bz - az);
    let lado = |x: i32, zz: i32| {
        (zz - az)
            .wrapping_mul(dx)
            .wrapping_sub((x - ax).wrapping_mul(dz))
    };
    let (x0, x1, z0, z1) = (
        i32::from(z.x0),
        i32::from(z.x1),
        i32::from(z.z0),
        i32::from(z.z1),
    );
    let (s11, s10, s01, s00) = (lado(x1, z1), lado(x1, z0), lado(x0, z1), lado(x0, z0));
    ((s11 ^ s10) <= 0 && x1 < ax && bx < x1)
        || ((s11 ^ s01) <= 0 && z1 < az && bz < z1)
        || ((s00 ^ s01) <= 0 && x0 < ax && bx < x0)
        || ((s00 ^ s10) <= 0 && z0 < az && bz < z0)
}

/// El segmento de `desde` a `hasta` contra las zonas que tocan sus extremos o lo cruzan: el choque más
/// cercano a `desde` (`World_TraceLine(hasta, desde, …)`).
pub fn mundo(esc: &Escenario, desde: Vec3Fx, hasta: Vec3Fx) -> Option<ChoqueMundo> {
    let plano = |p: Vec3Fx| [p.x.0 >> 16, p.z.0 >> 16];
    let (a, b) = (plano(desde), plano(hasta));
    let (p0, p1) = (unidades(desde), unidades(hasta));
    let mut mejor: Option<ChoqueMundo> = None;
    for (i, z) in esc.zonas.iter().enumerate() {
        if !(z.contiene(b[0], b[1]) || z.contiene(a[0], a[1]) || cruza(z, b, a)) {
            continue;
        }
        if let Some(mut c) = en_zona(z, p0, p1)
            && c.dist < mejor.map_or(SIN_CHOQUE, |m| m.dist)
        {
            c.zona = i;
            mejor = Some(c);
        }
    }
    mejor
}

/// La distancia al cuadrado de `centro` a la recta que pasa por `origen` con dirección unitaria `dir`
/// (4.12), con los anchos de la GTE.
fn a_la_recta(v: [i16; 3], dir: [i16; 3]) -> i32 {
    cuadrados(cruz(v, dir))
}

/// La recta que pasa por `desde` con dirección unitaria `dir` (4.12), por delante o por detrás, contra la
/// esfera de centro `centro` y radio `radio` (`Obj_TraceSphere`): la distancia aproximada al centro (el
/// eje mayor más un cuarto de los otros dos), o `None` si no la corta.
pub fn esfera(desde: Vec3Fx, centro: [i16; 3], radio: i32, dir: [i16; 3]) -> Option<i32> {
    if radio == 0 {
        return None;
    }
    let a = [desde.x, desde.y, desde.z].map(|c| c.0 >> 16);
    let d: [i32; 3] = std::array::from_fn(|k| i32::from(centro[k]) - i32::from(a[k] as i16));
    if radio.wrapping_mul(radio) < a_la_recta(d.map(|c| c as i16), dir) {
        return None;
    }
    let mut v = d.map(i32::abs);
    if v[0] < v[1] {
        v.swap(0, 1);
    }
    if v[0] < v[2] {
        v.swap(0, 2);
    }
    Some(v[0] + ((v[1] + v[2]) >> 2))
}

/// Una pieza de choque de un objeto, ya en el mundo (`ObjPart`: `pos`, `radiusSq`, `kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pieza {
    pub pos: [i32; 3],
    pub radio_sq: i32,
    /// `PART_*`; [`PIEZA_APAGADA`] no choca.
    pub clase: i32,
}

/// La recta que sale de `desde` con dirección unitaria `dir` (4.12) contra las piezas
/// (`Obj_RayParts`): la primera en orden de pieza que corta, no la más cercana. Una pieza cuenta si el
/// origen está dentro, o si está por delante, a no más de `max_sq` (d² − r²) y la recta pasa a menos
/// de su radio.
pub fn piezas(desde: Vec3Fx, dir: [i16; 3], max_sq: i32, piezas: &[Pieza]) -> Option<usize> {
    let s = unidades(desde);
    piezas.iter().position(|p| {
        if p.clase == PIEZA_APAGADA {
            return false;
        }
        let d: [i32; 3] = std::array::from_fn(|k| p.pos[k].wrapping_sub(i32::from(s[k])));
        let ds = d.map(|c| c as i16);
        let t = cuadrados(ds).wrapping_sub(p.radio_sq);
        if t <= 0 {
            return true;
        }
        punto(ds.map(i32::from), dir) > 0 && t <= max_sq && p.radio_sq >= a_la_recta(ds, dir)
    })
}

/// Un choque con la caja de un objeto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChoqueCaja {
    /// Lo que el extremo de salida está por fuera del plano cortado (`side[i][0]`): sirve para
    /// comparar entre planos, no es una fracción.
    pub dist: i32,
    pub punto: [i16; 3],
    pub normal: [i16; 3],
    /// Si es la cara de arriba (`PLANE_FLOOR`).
    pub suelo: bool,
}

impl Caja {
    /// El segmento de `p0` a `p1` contra la caja (`Obj_TraceLine`, 0x8004B9A0): el plano cruzado desde
    /// fuera más cercano a `p0` donde el punto queda por dentro de los planos que lo limitan; punto y
    /// normal en el mundo.
    pub fn segmento(&self, p0: [i16; 3], p1: [i16; 3]) -> Option<ChoqueCaja> {
        let (from, to) = (self.a_local(p0), self.a_local(p1));
        let dir = resta(to, from);
        let lados: Vec<(i32, i32)> = self
            .planos
            .iter()
            .map(|pl| {
                let n = pl.n.map(i32::from);
                (
                    (punto(n, from) >> 15) - i32::from(pl.d),
                    (punto(n, to) >> 15) - i32::from(pl.d),
                )
            })
            .collect();
        let mut mejor: Option<(i32, usize, [i16; 3])> = None;
        for (i, pl) in self.planos.iter().enumerate() {
            let (a, b) = lados[i];
            if (a ^ b) >= 0 || a < 0 {
                continue;
            }
            let entra = a.abs();
            if entra >= mejor.map_or(i32::MAX, |m| m.0) {
                continue;
            }
            let f = (entra << 12) / (entra + b.abs());
            let at: [i16; 3] = std::array::from_fn(|k| {
                ir((i64::from(f) * i64::from(dir[k])) >> 12).wrapping_add(from[k])
            });
            let limita = pl.dentro.0 | pl.cerca.0;
            let fuera = self.planos.iter().enumerate().any(|(j, o)| {
                j != i
                    && limita & (1 << j) != 0
                    && (punto(o.n.map(i32::from), at) >> 15) - i32::from(o.d) >= 0
            });
            if !fuera {
                mejor = Some((entra, i, at));
            }
        }
        let (dist, i, at) = mejor?;
        let pl = &self.planos[i];
        let m = self.al_mundo;
        let p = girar(&m, at);
        Some(ChoqueCaja {
            dist,
            punto: std::array::from_fn(|k| (p[k] + i32::from(self.pos[k])) as i16),
            normal: girar(&m, pl.n).map(|c| c as i16),
            suelo: pl.suelo,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paredes::pruebas::sala;
    use crate::suelo::pruebas::{pos, suelo_plano, zona};

    #[test]
    fn el_suelo_corta_por_delante() {
        let esc = Escenario {
            zonas: vec![zona([0, 0, 1000, 1000], &suelo_plano(0, 0, 1000, 1000, 0))],
            ..Default::default()
        };
        // De arriba (y < 0) abajo: entra por delante y corta en y = 0, a la mitad.
        let c = mundo(&esc, pos(500, -100, 500), pos(500, 100, 500)).expect("choque");
        assert_eq!((c.punto, c.dist, c.zona), ([500, 0, 500], 0x800, 0));
        assert_eq!(c.normal, [0, i16::MIN, 0]);
        // Al revés no choca: un triángulo solo choca por delante.
        assert_eq!(mundo(&esc, pos(500, 100, 500), pos(500, -100, 500)), None);
        // Fuera del triángulo, tampoco.
        assert_eq!(mundo(&esc, pos(1500, -100, 500), pos(1500, 100, 500)), None);
    }

    #[test]
    fn la_pared_de_la_sala() {
        let esc = sala();
        // La pared está en z = 500 mirando a −z: de z 300 a 700 choca en 500.
        let c = mundo(&esc, pos(200, -50, 300), pos(200, -50, 700)).expect("choque");
        assert_eq!(c.punto[2], 500);
        assert_eq!(c.dist, 0x800);
        assert_eq!(mundo(&esc, pos(200, -50, 700), pos(200, -50, 300)), None);
    }

    #[test]
    fn el_mas_cercano_de_varias_zonas() {
        let esc = Escenario {
            zonas: vec![
                zona([0, 0, 1000, 1000], &suelo_plano(0, 0, 1000, 1000, 50)),
                zona([0, 0, 1000, 1000], &suelo_plano(0, 0, 1000, 1000, 0)),
            ],
            ..Default::default()
        };
        let c = mundo(&esc, pos(500, -100, 500), pos(500, 100, 500)).expect("choque");
        assert_eq!((c.zona, c.punto[1]), (1, 0));
    }

    #[test]
    fn la_rejilla_parte_el_segmento() {
        // Dos hojas cortadas en x = 500: la de la izquierda vacía, la de la derecha con el suelo. El
        // segmento empieza a la izquierda y baja hacia la derecha: el resto se apila y se mira después.
        let mut z = zona([0, 0, 1000, 1000], &suelo_plano(500, 0, 1000, 1000, 0));
        let n = z.indices.len() as u32;
        z.nodos = vec![
            Nodo::Corte {
                eje: Eje::X,
                corte: 500,
                lo: 1,
                hi: 2,
            },
            Nodo::Hoja {
                desde: 0,
                cuenta: 0,
                celda: 0,
            },
            Nodo::Hoja {
                desde: 0,
                cuenta: n,
                celda: 1,
            },
        ];
        let esc = Escenario {
            zonas: vec![z],
            ..Default::default()
        };
        let c = mundo(&esc, pos(100, -100, 500), pos(900, 100, 500)).expect("choque");
        assert_eq!(c.punto, [500, 0, 500]);
    }

    #[test]
    fn esfera_delante_y_detras() {
        let dir = [0, 0, 4096];
        assert_eq!(esfera(pos(0, 0, 0), [10, 0, 1000], 50, dir), Some(1002));
        // Detrás también cuenta.
        assert!(esfera(pos(0, 0, 0), [0, 0, -1000], 50, dir).is_some());
        assert_eq!(esfera(pos(0, 0, 0), [100, 0, 1000], 50, dir), None);
        assert_eq!(esfera(pos(0, 0, 0), [0, 0, 1000], 0, dir), None);
    }

    #[test]
    fn piezas_en_orden_de_pieza() {
        let p = |z: i32, clase: i32| Pieza {
            pos: [0, 0, z],
            radio_sq: 30 * 30,
            clase,
        };
        let dir = [0, 0, 4096];
        let lejos = 2000 * 2000;
        // La primera de la lista aunque esté más lejos.
        assert_eq!(
            piezas(pos(0, 0, 0), dir, lejos, &[p(800, 1), p(400, 1)]),
            Some(0)
        );
        // Apagada no cuenta; detrás tampoco.
        assert_eq!(
            piezas(
                pos(0, 0, 0),
                dir,
                lejos,
                &[p(800, PIEZA_APAGADA), p(-400, 1)]
            ),
            None
        );
        // Más allá de max_sq, no.
        assert_eq!(piezas(pos(0, 0, 0), dir, 100 * 100, &[p(800, 1)]), None);
        // Con el origen dentro, sí aunque no mire hacia ella.
        assert_eq!(piezas(pos(0, 0, 10), [4096, 0, 0], 0, &[p(0, 1)]), Some(0));
    }

    #[test]
    fn caja_por_arriba_y_por_un_lado() {
        let caja = Caja::new([0, 0, 0], [0, 0, 0], [-100, -200, -100], [100, 0, 100]);
        // Desde arriba: la cara de arriba (y = −200).
        let c = caja.segmento([0, -400, 0], [0, -100, 0]).expect("choque");
        assert!(c.suelo);
        assert_eq!(c.punto[1], -201);
        // Desde un lado.
        let c = caja.segmento([-300, -50, 0], [0, -50, 0]).expect("choque");
        assert!(!c.suelo);
        assert_eq!(c.normal[0], -0x7FFF);
        // Pasando por fuera, nada.
        assert_eq!(caja.segmento([-300, -50, 500], [300, -50, 500]), None);
    }
}
