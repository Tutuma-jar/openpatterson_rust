//! El choque con las paredes (`src/level/walls.c`): se recogen los triángulos de las zonas que toca la
//! columna del objeto y miran contra su movimiento, y se saca la posición de los planos que atraviesa,
//! solo en X y Z, hasta quedar a `radio + 4` de cada uno: así se desliza a lo largo de las paredes.
//!
//! Todo en enteros como el original: las posiciones de las pruebas van en unidades recortadas a 16
//! bits (`SVECTOR`) y las distancias a los planos en 16.16 con productos de 32 bits.

use crate::escenario::{Eje, Escenario, Nodo, TriZona, Zona};
use crate::fijo::{Fx, Vec3Fx};
use crate::gte::{nclip, punto};

/// Cuántos planos recoge cada zona como mucho (`Obj_SlideOnWalls`: `list[0x20]`).
const MAX_PLANOS: usize = 0x20;

/// Las ramas pendientes que guarda la recorrida de una zona; las que no caben se pierden
/// (`Walls_CollectInZone`: `stk[8]`).
const PILA: usize = 8;

/// El plano de un triángulo: normal en 1.15 y distancia en unidades.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plano {
    pub n: [i16; 3],
    pub d: i16,
}

/// Cómo acaba el deslizamiento (`*outHit` de `Obj_SlideOnWalls`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choque {
    /// No había paredes cerca (0).
    Ninguno,
    /// Después de sacarla, la posición sigue atravesando alguna (1): se vuelve a la segura.
    Dentro,
    /// No atraviesa ninguna: nunca lo hizo o ya no (2).
    Fuera,
}

/// El resultado de [`deslizar`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deslizamiento {
    /// Planos que quedan cerca de la posición nueva (0 si no atravesaba ninguno): con alguno, el
    /// objeto ha chocado.
    pub planos: usize,
    pub choque: Choque,
}

/// Una pared que ve la IA que bordea paredes (`AiWallHit`): su normal (1.15) y `d`, la distancia al
/// centro de la columna (`|pos · n + d|`, sin escalar, así en el original) y el producto vectorial del
/// frente por la normal en Y (1.15): de qué lado queda.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct ParedIa {
    pub n: [i16; 3],
    pub d: i16,
    pub dist: i32,
    pub cruce: i32,
}

/// La sonda de la IA que bordea paredes (`AI_WALLS` en `Obj_SlideOnWalls`): el radio con el que mira
/// (`wallProbe` de su lado; como poco el del objeto) y hacia dónde (su frente en planta, 4.12, o el
/// contrario con `wallReverse`). Sale con la pared más cercana delante y a cada lado.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sonda {
    pub radio: i32,
    pub frente: [i32; 3],
    /// Delante, al lado 1 (cruce positivo) y al lado 2.
    pub paredes: [Option<ParedIa>; 3],
}

/// Un punto en unidades recortadas a 16 bits.
fn sv(p: [i32; 3]) -> [i32; 3] {
    p.map(|c| i32::from(c as i16))
}

/// Si el triángulo de pared toca el rectángulo del objeto (2·`radio` de ancho y `alto` desde `pos`
/// hacia abajo) proyectados al plano vertical que más se ve de frente (`Wall_TriNear`, 0x8007711C): para
/// cada lado del triángulo, la esquina del rectángulo que más entra queda dentro (NCLIP); el sentido
/// según hacia dónde mira la normal.
pub fn tri_cerca(pos: [i32; 3], radio: i32, alto: i32, t: &TriZona) -> bool {
    let h = alto >> 1;
    let cy = pos[1] + h;
    let [nx, _, nz] = t.n.map(i32::from);
    // Eje horizontal de la proyección (x si la normal va más en z) y sentido.
    let (k, s) = if nx.abs() < nz.abs() {
        (0, if nz < 0 { 1 } else { -1 })
    } else {
        (2, if nx > 0 { 1 } else { -1 })
    };
    let px = pos[k];
    let v = t.v.map(|v| [i32::from(v[k]), i32::from(v[1])]);
    let esquina = |p: [i32; 2], q: [i32; 2]| {
        [
            if q[1] < p[1] {
                px + s * radio
            } else {
                px - s * radio
            },
            if q[0] < p[0] { cy - s * h } else { cy + s * h },
        ]
    };
    let dentro = |r: i32| if s > 0 { r >= 0 } else { r <= 0 };
    dentro(nclip(v[0], v[1], esquina(v[0], v[1])))
        && dentro(nclip(v[1], v[2], esquina(v[1], v[2])))
        && dentro(nclip(v[2], v[0], esquina(v[2], v[0])))
}

/// Si el triángulo toca el cilindro de radio `r` que baja `h` desde `p` (`Wall_TestTri`, 0x800776C0).
/// Con `saltar_suelos`, los suelos (normal hacia −Y y más vertical que horizontal) no cuentan. Basta un
/// vértice dentro del cilindro; si no, las paredes van por [`tri_cerca`] y el resto mira si el centro
/// cae en la planta del triángulo ensanchada en `r`.
pub fn toca_tri(p: [i32; 3], r: i32, h: i32, saltar_suelos: bool, t: &TriZona) -> bool {
    let v = t.v.map(|v| v.map(i32::from));
    let (px, py, pz) = (p[0], p[1], p[2]);
    // Fuera de la caja X-Z ensanchada o entero por encima o por debajo.
    if fuera_xz(px, pz, r, &v) {
        return false;
    }
    let ys = [v[0][1], v[1][1], v[2][1]];
    let (lo, hi) = (
        ys.into_iter().min().unwrap_or(0),
        ys.into_iter().max().unwrap_or(0),
    );
    if hi < py {
        return false;
    }
    let top = py + h;
    if top < lo {
        return false;
    }
    let n = t.n.map(i32::from);
    let pared = n[1].abs() < n[0].abs().max(n[2].abs());
    let radio2 = (i64::from(r as i16).pow(2)) as u32;
    for w in &v {
        if w[1] < top && py < w[1] {
            let dx = i64::from((w[0] - px) as i16);
            let dz = i64::from((w[2] - pz) as i16);
            if ((dx * dx + dz * dz) as u32) < radio2 {
                return pared || !(saltar_suelos && n[1] < 0);
            }
        }
    }
    if pared {
        return tri_cerca(p, r, h, t);
    }
    if saltar_suelos && n[1] < 0 {
        return false;
    }
    // Suelo o techo: el centro dentro de los tres lados, cada uno desplazado `r` hacia fuera.
    let s = if n[1] < 0 { r } else { -r };
    let esquina = |a: [i32; 3], b: [i32; 3]| {
        [
            if b[2] < a[2] { px - s } else { px + s },
            if b[0] < a[0] { pz + s } else { pz - s },
        ]
    };
    let dentro = |x: i32| if n[1] < 0 { x <= 0 } else { x >= 0 };
    let a = v.map(|w| [w[0], w[2]]);
    dentro(nclip(a[0], a[1], esquina(v[0], v[1])))
        && dentro(nclip(a[1], a[2], esquina(v[1], v[2])))
        && dentro(nclip(a[2], a[0], esquina(v[2], v[0])))
}

/// Si el cuadrado de centro (`px`, `pz`) y lado 2·`r` queda fuera de la caja X-Z del triángulo
/// (`inl_OutsideXZ`): el mínimo en X solo mira `v0` (los vértices van por X).
pub fn fuera_xz(px: i32, pz: i32, r: i32, v: &[[i32; 3]; 3]) -> bool {
    let zs = [v[0][2], v[1][2], v[2][2]];
    px + r < v[0][0]
        || px - r > v[1][0].max(v[2][0])
        || pz + r < zs.into_iter().min().unwrap_or(0)
        || pz - r > zs.into_iter().max().unwrap_or(0)
}

/// Si la columna del objeto (de `pos` hacia abajo `h`, de lado 2·`r`) cruza el plano
/// (`Wall_BoxTouchesPlane`, 0x80078350): su eje lo cruza o, con el eje delante, la columna de la
/// esquina más metida lo cruza o queda detrás.
pub fn caja_toca(pos: [i32; 3], r: i32, h: i32, pl: Plano) -> bool {
    let d = i32::from(pl.d);
    let alto = h.wrapping_mul(i32::from(pl.n[1])) >> 15;
    let a = (punto(pos, pl.n) >> 15).wrapping_add(d);
    if (a ^ a.wrapping_add(alto)) < 0 {
        return true;
    }
    if a < 0 {
        return false;
    }
    let esquina = [
        if pl.n[0] > 0 { pos[0] - r } else { pos[0] + r },
        pos[1],
        if pl.n[2] > 0 { pos[2] - r } else { pos[2] + r },
    ];
    let b = (punto(esquina, pl.n) >> 15).wrapping_add(d);
    (b ^ b.wrapping_add(alto)) < 0 || (b ^ a) < 0
}

/// Los planos de una zona que toca la columna y miran contra `dir` (sin `dir`, el modo 0 de la IA:
/// todos) (`Walls_CollectInZone`, 0x800787C0, y `Walls_CollectTris`, 0x8007848C): baja por la rejilla
/// con el círculo del objeto, guardando para después la otra mitad de los cortes que cruza. Hasta
/// [`MAX_PLANOS`], sin repetir triángulo. Con cada plano, su triángulo y su número en la zona.
pub fn en_zona(
    z: &Zona,
    pos: [i32; 3],
    r: i32,
    h: i32,
    dir: Option<[i32; 3]>,
    saltar: bool,
) -> Vec<(u16, Plano, TriZona)> {
    let mut out = Vec::new();
    let (x, zz) = (pos[0], pos[2]);
    let (mut x0, mut z0) = (i32::from(z.x0), i32::from(z.z0));
    let mut pila: Vec<(usize, i32, i32)> = Vec::with_capacity(PILA);
    let mut n = 0usize;
    // Una rejilla mal formada no puede colgar el paso.
    for _ in 0..=4 * z.nodos.len() + 4 {
        match z.nodos.get(n) {
            Some(&Nodo::Corte { eje, corte, lo, hi }) => {
                let (c, borde) = match eje {
                    Eje::X => (x, &mut x0),
                    Eje::Z => (zz, &mut z0),
                };
                let mid = *borde + i32::from(corte);
                if c - r < mid {
                    if mid < c + r && pila.len() < PILA {
                        let (sx, sz) = match eje {
                            Eje::X => (mid, z0),
                            Eje::Z => (x0, mid),
                        };
                        pila.push((hi as usize, i32::from(sx as i16), i32::from(sz as i16)));
                    }
                    n = lo as usize;
                } else {
                    *borde = mid;
                    n = hi as usize;
                }
                continue;
            }
            Some(&Nodo::Hoja { desde, cuenta, .. })
                if en_hoja(
                    z,
                    z.lista(desde, cuenta),
                    pos,
                    r,
                    h,
                    dir,
                    saltar,
                    &mut out,
                    MAX_PLANOS,
                ) =>
            {
                return out;
            }
            Some(&Nodo::Hoja { .. }) | None => {}
        }
        let Some((nodo, sx, sz)) = pila.pop() else {
            break;
        };
        (n, x0, z0) = (nodo, sx, sz);
    }
    out
}

/// Los triángulos de la lista de una hoja que toca la columna y miran contra `dir` (sin `dir`, todos),
/// añadidos a `out` sin repetir triángulo (`Walls_CollectTris`, 0x8007848C). Devuelve si `out` llegó a
/// `max` (y entonces para).
#[allow(clippy::too_many_arguments)]
pub fn en_hoja(
    z: &Zona,
    lista: &[u16],
    pos: [i32; 3],
    r: i32,
    h: i32,
    dir: Option<[i32; 3]>,
    saltar: bool,
    out: &mut Vec<(u16, Plano, TriZona)>,
    max: usize,
) -> bool {
    for &i in lista {
        let Some(t) = z.tri(i) else { continue };
        if !toca_tri(pos, r, h, saltar, &t) {
            continue;
        }
        let pl = Plano { n: t.n, d: t.d };
        if dir.is_some_and(|d| punto(d, pl.n) >= 0) || !caja_toca(pos, r, h, pl) {
            continue;
        }
        if out.iter().all(|&(j, ..)| j != i) {
            out.push((i, pl, t));
            if out.len() >= max {
                return true;
            }
        }
    }
    false
}

/// Si (x, z) está en la zona o a menos de `r` de su esquina más cercana (`Walls_ZoneNear`, 0x80078AA4):
/// en cada eje, el borde más cercano aunque el punto quede entre los dos.
pub fn zona_cerca(z: &Zona, x: i32, zz: i32, r: i32) -> bool {
    if z.contiene(x, zz) {
        return true;
    }
    let cerca = |c: i32, lo: i32, hi: i32| {
        if lo < c {
            if c < hi {
                if c - lo > hi - c { hi } else { lo }
            } else {
                hi
            }
        } else {
            lo
        }
    };
    let dx = x - cerca(x, i32::from(z.x0), i32::from(z.x1));
    let dz = zz - cerca(zz, i32::from(z.z0), i32::from(z.z1));
    dz.wrapping_mul(dz).wrapping_add(dx.wrapping_mul(dx)) < r.wrapping_mul(r)
}

/// Los planos de todas las zonas cercanas (`Walls_Collect`, 0x80078E2C): cada zona admite
/// [`MAX_PLANOS`] y se para tras la zona que llega a ese número. Con cada plano, su triángulo y su
/// número en la zona.
pub fn recoger(
    esc: &Escenario,
    pos: [i32; 3],
    r: i32,
    h: i32,
    dir: Option<[i32; 3]>,
) -> Vec<(u16, Plano, TriZona)> {
    let mut out = Vec::new();
    for z in &esc.zonas {
        if zona_cerca(z, pos[0], pos[2], r) {
            out.extend(en_zona(z, pos, r, h, dir, true));
            if out.len() >= MAX_PLANOS {
                break;
            }
        }
    }
    out
}

/// Distancia con signo de `pos` al plano menos `off`, en 16.16; en un techo (normal hacia abajo), desde
/// `h` por encima de `pos` (`Wall_PlaneDist`, 0x80078BCC).
pub fn distancia(pl: Plano, pos: Vec3Fx, h: i32, off: i32) -> i32 {
    let [nx, ny, nz] = pl.n.map(i32::from);
    let y = if ny < 0 {
        pos.y.0 >> 15
    } else {
        (pos.y.0 >> 15).wrapping_sub(h * 2)
    };
    nx.wrapping_mul(pos.x.0 >> 15)
        .wrapping_add(nz.wrapping_mul(pos.z.0 >> 15))
        .wrapping_add(ny.wrapping_mul(y))
        .wrapping_add(i32::from(pl.d) << 16)
        .wrapping_sub(off << 16)
}

/// Saca `pos` del plano en X y Z hasta `off` (`Wall_PushOut`, 0x80078C4C).
pub fn empujar(pl: Plano, pos: &mut Vec3Fx, h: i32, off: i32) {
    let d = distancia(pl, *pos, h, off) >> 8;
    pos.x -= Fx((i32::from(pl.n[0]) >> 7).wrapping_mul(d));
    pos.z -= Fx((i32::from(pl.n[2]) >> 7).wrapping_mul(d));
}

/// De los planos que tienen `pos` a menos de `off`, el de menor distancia con signo a `previa`
/// (`Wall_PickPlane`, 0x80078D1C).
pub fn elegir(planos: &[Plano], previa: Vec3Fx, pos: Vec3Fx, off: i32, h: i32) -> Option<usize> {
    let mut mejor = None;
    let mut mejor_d = i32::MAX;
    for (i, &pl) in planos.iter().enumerate() {
        if distancia(pl, pos, h, off) < 0 {
            let d = distancia(pl, previa, h, 0);
            if d < mejor_d {
                mejor_d = d;
                mejor = Some(i);
            }
        }
    }
    mejor
}

/// El choque del movimiento con las paredes (`Obj_SlideOnWalls`, 0x80078F60) sin la IA: ver
/// [`deslizar_ia`].
pub fn deslizar(
    esc: &Escenario,
    pos: &mut Vec3Fx,
    desde: Vec3Fx,
    dir: [i32; 3],
    radio: i32,
    altura: i32,
) -> Deslizamiento {
    deslizar_ia(esc, pos, desde, dir, radio, altura, None)
}

/// Las paredes que ve la IA que bordea paredes (la rama `AI_WALLS` de `Obj_SlideOnWalls`): de los
/// planos de la sonda casi verticales y que no le quedan de espaldas, el más cercano de frente (cruce
/// de hasta ±0x5000) y a cada lado.
fn ver_paredes(planos: &[(u16, Plano, TriZona)], pos: [i32; 3], sonda: &mut Sonda) {
    let f = sonda.frente;
    let mut mejor = [i32::MAX; 3];
    for &(_, pl, _) in planos {
        let e = pl.n.map(i32::from);
        if e[1].abs() >= 0x5A80 || punto(f, pl.n) >> 12 >= 0x2EE0 {
            continue;
        }
        let cruce = f[2]
            .wrapping_mul(e[0])
            .wrapping_sub(f[0].wrapping_mul(e[2]))
            >> 12;
        let dist = punto(pos, pl.n)
            .wrapping_add(i32::from(pl.d))
            .wrapping_abs();
        let k = if cruce.abs() <= 0x5000 {
            0
        } else if cruce > 0 {
            1
        } else {
            2
        };
        if dist < mejor[k] {
            mejor[k] = dist;
            sonda.paredes[k] = Some(ParedIa {
                n: pl.n,
                d: pl.d,
                dist,
                cruce,
            });
        }
    }
}

/// El choque del movimiento con las paredes (`Obj_SlideOnWalls`, 0x80078F60):
/// `pos` es la posición nueva de los pies, `desde` la segura de antes y `dir` el desplazamiento en
/// unidades. Recoge los planos de la columna (de los pies − (`altura` − 16) a los pies − 4), saca la
/// posición de los que atraviesa (el más cercano a `desde` primero, hasta n + 1 veces) y mira si aún
/// atraviesa alguno. Esa segunda recogida cuelga la columna de los pies hacia abajo, no de la cabeza
/// como la primera (así en el original).
///
/// Con `sonda` (la IA que bordea paredes), la primera recogida es la de la sonda, sin mirar hacia
/// dónde va ([`ver_paredes`]), y para el choque se quedan los planos que toca la columna del objeto y
/// miran contra su movimiento. Basta con que la sonda vea alguno para que no sea [`Choque::Ninguno`].
pub fn deslizar_ia(
    esc: &Escenario,
    pos: &mut Vec3Fx,
    desde: Vec3Fx,
    dir: [i32; 3],
    radio: i32,
    altura: i32,
    sonda: Option<&mut Sonda>,
) -> Deslizamiento {
    let hh = altura - 0x10;
    let ninguno = Deslizamiento {
        planos: 0,
        choque: Choque::Ninguno,
    };
    let cabeza = sv([pos.x.0 >> 16, (pos.y.0 >> 16) - hh, pos.z.0 >> 16]);
    let planos: Vec<Plano> = match sonda {
        Some(sonda) => {
            let todos = recoger(esc, cabeza, sonda.radio.max(radio), hh - 4, None);
            if todos.is_empty() {
                return ninguno;
            }
            ver_paredes(&todos, cabeza, sonda);
            let quedan: Vec<Plano> = todos
                .iter()
                .filter(|(_, pl, t)| {
                    toca_tri(cabeza, radio, hh - 4, true, t)
                        && punto(sv(dir), pl.n) < 0
                        && caja_toca(cabeza, radio, hh - 4, *pl)
                })
                .map(|&(_, pl, _)| pl)
                .collect();
            // `cnt` cuenta también los que se quitan.
            return empujar_planos(esc, pos, desde, &quedan, todos.len() as i32, radio, hh);
        }
        None => recoger(esc, cabeza, radio, altura - 0x14, Some(sv(dir)))
            .into_iter()
            .map(|(_, p, _)| p)
            .collect(),
    };
    if planos.is_empty() {
        return ninguno;
    }
    empujar_planos(esc, pos, desde, &planos, planos.len() as i32, radio, hh)
}

/// Saca la posición de los planos que atraviesa (hasta `cuenta` + 1 veces) y mira si aún atraviesa
/// alguno.
fn empujar_planos(
    esc: &Escenario,
    pos: &mut Vec3Fx,
    desde: Vec3Fx,
    planos: &[Plano],
    cuenta: i32,
    radio: i32,
    hh: i32,
) -> Deslizamiento {
    let mut quedan = cuenta;
    let mut empujado = false;
    while let Some(k) = elegir(planos, desde, *pos, radio, hh) {
        empujado = true;
        empujar(planos[k], pos, hh, radio + 4);
        quedan -= 1;
        if quedan < 0 {
            break;
        }
    }
    let fuera = Deslizamiento {
        planos: 0,
        choque: Choque::Fuera,
    };
    if !empujado {
        return fuera;
    }
    let dv = sv([
        (pos.x.0 >> 16) - (desde.x.0 >> 16),
        (pos.y.0 >> 16) - (desde.y.0 >> 16),
        (pos.z.0 >> 16) - (desde.z.0 >> 16),
    ]);
    let pies = sv([pos.x.0 >> 16, pos.y.0 >> 16, pos.z.0 >> 16]);
    let planos: Vec<Plano> = recoger(esc, pies, radio, hh - 4, Some(dv))
        .into_iter()
        .map(|(_, p, _)| p)
        .collect();
    if planos.is_empty() {
        return fuera;
    }
    Deslizamiento {
        planos: planos.len(),
        choque: if elegir(&planos, desde, *pos, radio, hh).is_some() {
            Choque::Dentro
        } else {
            Choque::Fuera
        },
    }
}

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;
    use crate::suelo::pruebas::{TriPrueba, pos, suelo_plano, zona};

    /// Una pared vertical en z = `z`, de x 0 a 1000 y de y −1000 a 0, que mira hacia −Z.
    pub fn pared_z(z: i16) -> [TriPrueba; 2] {
        let n = [0, 0, i16::MIN];
        [
            ([[0, 0, z], [0, -1000, z], [1000, 0, z]], n, z),
            ([[0, -1000, z], [1000, -1000, z], [1000, 0, z]], n, z),
        ]
    }

    /// Suelo a 0 en [0, 1000]² y la pared en z = 500.
    pub fn sala() -> Escenario {
        let mut tris = suelo_plano(0, 0, 1000, 1000, 0).to_vec();
        tris.extend(pared_z(500));
        Escenario {
            zonas: vec![zona([0, 0, 1000, 1000], &tris)],
            ..Default::default()
        }
    }

    fn mover(esc: &Escenario, desde: [i32; 2], a: [i32; 2]) -> (Vec3Fx, Deslizamiento) {
        let d = pos(desde[0], 0, desde[1]);
        let mut p = pos(a[0], 0, a[1]);
        let r = deslizar(
            esc,
            &mut p,
            d,
            [a[0] - desde[0], 0, a[1] - desde[1]],
            100,
            240,
        );
        (p, r)
    }

    #[test]
    fn se_para_a_104_de_la_pared() {
        let esc = sala();
        let (p, r) = mover(&esc, [300, 380], [300, 415]);
        assert_eq!((p.x, p.z), (Fx::ent(300), Fx::ent(396)));
        assert_eq!(r.choque, Choque::Fuera);
        // Lejos de la pared, nada.
        let (p, r) = mover(&esc, [300, 100], [300, 135]);
        assert_eq!(p.z, Fx::ent(135));
        assert_eq!(r.choque, Choque::Ninguno);
    }

    #[test]
    fn la_sonda_ve_la_pared_de_delante() {
        let esc = sala();
        // A 200 de la pared mirando hacia ella: la sonda de 300 la ve, el cuerpo de 100 no la toca.
        let mut sonda = Sonda {
            radio: 300,
            frente: [0, 0, 0x1000],
            paredes: [None; 3],
        };
        let mut p = pos(300, 0, 300);
        let r = deslizar_ia(
            &esc,
            &mut p,
            pos(300, 0, 290),
            [0, 0, 10],
            100,
            240,
            Some(&mut sonda),
        );
        assert_eq!(p.z, Fx::ent(300));
        assert_eq!(r.choque, Choque::Fuera);
        let w = sonda.paredes[0].expect("pared delante");
        assert_eq!((w.n, w.cruce), ([0, 0, i16::MIN], 0));
        assert!(sonda.paredes[1].is_none() && sonda.paredes[2].is_none());
        // Mirando a lo largo de ella (+X), queda a un lado.
        let mut sonda = Sonda {
            radio: 300,
            frente: [0x1000, 0, 0],
            paredes: [None; 3],
        };
        let mut p = pos(300, 0, 300);
        deslizar_ia(
            &esc,
            &mut p,
            pos(290, 0, 300),
            [10, 0, 0],
            100,
            240,
            Some(&mut sonda),
        );
        assert!(sonda.paredes[0].is_none());
        assert_eq!(sonda.paredes[1].map(|w| w.cruce), Some(0x8000));
        // Sin sonda, nada.
        let mut p = pos(300, 0, 300);
        let r = deslizar(&esc, &mut p, pos(300, 0, 290), [0, 0, 10], 100, 240);
        assert_eq!(r.choque, Choque::Ninguno);
    }

    #[test]
    fn se_desliza_en_diagonal() {
        let (p, _) = mover(&sala(), [300, 380], [325, 405]);
        assert_eq!((p.x, p.z), (Fx::ent(325), Fx::ent(396)));
    }

    #[test]
    fn quieto_o_alejandose_no_choca() {
        let esc = sala();
        // Ya dentro del radio, sin moverse: el plano no mira contra el movimiento.
        let (p, r) = mover(&esc, [300, 450], [300, 450]);
        assert_eq!((p.z, r.choque), (Fx::ent(450), Choque::Ninguno));
        // Alejándose.
        let (p, r) = mover(&esc, [300, 450], [300, 420]);
        assert_eq!((p.z, r.choque), (Fx::ent(420), Choque::Ninguno));
    }

    #[test]
    fn esquina() {
        // Otra pared en x = 500 que mira hacia −X.
        let n = [i16::MIN, 0, 0];
        let mut esc = sala();
        let z = &mut esc.zonas[0];
        for v in [
            [[500, 0, 0], [500, 0, 1000], [500, -1000, 0]],
            [[500, -1000, 0], [500, 0, 1000], [500, -1000, 1000]],
        ] {
            let b = z.vertices.len() as u16;
            z.vertices.extend_from_slice(&v);
            z.normales.push(n);
            z.tris.push(crate::escenario::Tri {
                v: [b, b + 1, b + 2],
                normal: (z.normales.len() - 1) as u16,
                d: 500,
            });
            z.indices.push((z.tris.len() - 1) as u16);
        }
        if let Some(Nodo::Hoja { cuenta, .. }) = z.nodos.first_mut() {
            *cuenta = z.indices.len() as u32;
        }
        let (p, r) = mover(&esc, [380, 380], [420, 420]);
        assert_eq!((p.x, p.z), (Fx::ent(396), Fx::ent(396)));
        assert_eq!(r.choque, Choque::Fuera);
    }

    #[test]
    fn por_encima_de_la_pared_no_choca() {
        // Los pies a −1300: la columna queda entera por encima de la pared.
        let esc = sala();
        let d = pos(300, -1300, 380);
        let mut p = pos(300, -1300, 415);
        let r = deslizar(&esc, &mut p, d, [0, 0, 35], 100, 240);
        assert_eq!((p.z, r.choque), (Fx::ent(415), Choque::Ninguno));
    }
}
