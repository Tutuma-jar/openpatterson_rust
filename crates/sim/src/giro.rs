//! El giro del cuerpo del jugador (`Obj.rot`), que lleva el arma: en los modos de control de tiro a tiro y
//! automática gira paso a paso hacia el punto de la mira (`Player_UpdateAim`), con la vista (`PlayerCtl.yaw` y
//! `pitch`) por delante, y en los demás copia la vista.

use serde::{Deserialize, Serialize};

use crate::camara::Vista;
use crate::fijo::{Angulo, Vec3Fx};
use crate::jugador::modo;
use crate::trig::{raiz0, ratan2, vector_normal};

/// El tope del cabeceo del arma hacia un blanco lejano (player.c:2200-2203).
const CABECEO_ARMA_MAX: i32 = 0x2AA_0000;

/// Lo que un blanco puede quedar más allá del arma y contar aún como cerca (`camDist < gunDist + 0x140000`,
/// player.c:2140, con las distancias de 16.16 partidas por 4): 80 unidades.
const MARGEN_CERCA: i32 = 0x14_0000;

/// El giro del cuerpo de un jugador. Los pares son cabeceo y guiñada (`x`, `y`), en 16.16 de 4096 por vuelta; la
/// guiñada, dentro de la vuelta (el original la acumula sin darla).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Giro {
    /// Hacia dónde mira el cuerpo (`Obj.rot`).
    pub rot: [i32; 2],
    /// Lo que gira al moverse en este paso (`Obj.spin`).
    pub spin: [i32; 2],
    /// Lo que el cuerpo se aparta de la vista y su desvío de la mira (`pitchOff`, `yawOff`): lo mantiene mientras la
    /// animación del arma suelta la mira.
    pub desfase: [i32; 2],
    /// El punto al que apunta la mira (`PlayerCtl.aim`) y de dónde salen las balas que van hacia él (`aimFrom`).
    pub blanco: Vec3Fx,
    pub desde: Vec3Fx,
    /// Dónde quedó la matriz del cuerpo (`Obj.m`): la posición tras moverse y antes de los choques
    /// (`Obj_UpdateMatrix` en `Obj_UpdateAll`, y luego `Obj_CollideAll`), salvo si uno lo para (`Player_OnTouch`). De ella salen los puntos del arma.
    pub pos: Vec3Fx,
    /// La última pose del arma que se dibujó, animación y fotograma (`RenderObj.pose`): sin dibujarla (con el zum, en
    /// el arma fija) se queda la de antes.
    pub pose: (i16, i16),
}

/// Los datos de [`Giro::mirar`]: lo que `Player_UpdateAim` lee del jugador, de su cámara y de su arma.
#[derive(Debug, Clone, Copy)]
pub struct Mira<'a> {
    /// El ojo (`cam->pos`, 16.16).
    pub ojo: Vec3Fx,
    /// La matriz de la vista de la cámara (`CameraCtl.xform.m`).
    pub vista: &'a Vista,
    /// La distancia de proyección de la GTE ([`proyeccion`]) y la línea del centro de la pantalla (0x78; 0x3C en LEVEL2P).
    pub proyeccion: i32,
    pub centro_y: i32,
    /// La mira en la pantalla (`crossX`, `crossY`).
    pub cruz: [i32; 2],
    /// El blanco (`tgt`), la cola y la boca del arma (`rear` y `tip` de `Weapon_GetBarrelPoints`), en unidades.
    pub blanco: [i32; 3],
    pub cola: [i32; 3],
    pub boca: [i32; 3],
    /// Con el zum suave (`PL_SMOOTH_ZOOM`) las balas salen siempre del ojo.
    pub zoom_suave: bool,
}

/// La distancia de proyección que tiene puesta la GTE al apuntar con el zum `zoom`: en LEVEL, la del último dibujo
/// (`Frame_Begin`: `g_DrawCtx.projDist = ctl->zoom`); en LEVEL2P (`dos`), siempre 0x190, que es la que deja el marcador
/// al acabar el dibujo (level2p/display.c:175).
pub fn proyeccion(zoom: i32, dos: bool) -> i32 {
    if dos { 0x190 } else { zoom }
}

/// `a` en la media vuelta más cercana: lo que hay de una guiñada a otra por el lado corto.
fn corto(a: i32) -> i32 {
    let a = a & (Angulo::VUELTA - 1);
    if a >= Angulo::VUELTA / 2 {
        a - Angulo::VUELTA
    } else {
        a
    }
}

/// Hacia donde apunta la vista `vista` (cabeceo y guiñada) en el modo de control `m`: en los de la mira móvil (0 y 1),
/// con el desvío de la mira (`aimYaw`, `aimPitch`; player.c:2004-2008).
pub fn hacia(m: u8, vista: [i32; 2], desvio: [i32; 2]) -> [i32; 2] {
    if m < modo::APUNTAR_PRECISION {
        [
            vista[0].wrapping_sub(desvio[1].wrapping_mul(4)),
            vista[1].wrapping_add(desvio[0].wrapping_mul(8)),
        ]
    } else {
        vista
    }
}

/// `inl_DistXZ`: la suma menos la mitad de la menor.
fn dist_xz(dx: i32, dz: i32) -> i32 {
    let (dx, dz) = (dx.wrapping_abs(), dz.wrapping_abs());
    dx.wrapping_add(dz).wrapping_sub(dx.min(dz) >> 1)
}

/// `inl_LenXZ`: el largo en planta por la tabla de `SquareRoot0`.
fn largo_xz(v: [i32; 3]) -> i32 {
    raiz0(
        v[0].wrapping_mul(v[0])
            .wrapping_add(v[2].wrapping_mul(v[2])),
    )
}

/// `RTPS` con la matriz de la vista `v`, la distancia de proyección `h` y el centro (`0x100`, `cy`): dónde cae `p` en
/// la pantalla.
fn proyectar(v: &Vista, h: i32, cy: i32, p: [i32; 3]) -> [i32; 2] {
    let mac: [i64; 3] = std::array::from_fn(|f| {
        ((i64::from(v.t[f]) << 12)
            + (0..3)
                .map(|k| i64::from(v.m[f][k]) * i64::from(p[k] as i16))
                .sum::<i64>())
            >> 12
    });
    let ir = |x: i64| x.clamp(-0x8000, 0x7FFF);
    let q = i64::from(crate::gte::dividir(h, mac[2].clamp(0, 0xFFFF) as i32));
    [(mac[0], 0x100), (mac[1], i64::from(cy))]
        .map(|(m, c)| (((q * ir(m)) + (c << 16)) >> 16).clamp(-0x400, 0x3FF) as i32)
}

/// Lo que el arma gira en un paso de los `a` (4096 por vuelta) que le faltan hasta un blanco a `dist` (16.16): menos
/// cuanto más cerca (`SCALE_BY_DIST`), y un cuarto de lo que quede por debajo de 8.
fn suavizar(a: i32, dist: i32) -> i32 {
    let mut a = a & 0xFFF;
    if a > 0x800 {
        a -= 0x1000;
    }
    if dist <= 0x257_FFFF {
        a >>= 2;
    } else if dist <= 0x63F_FFFF {
        a >>= 1;
    } else if dist <= 0xC7F_FFFF {
        a -= a >> 2;
    }
    if a.abs() < 8 { a >> 2 } else { a }
}

impl Giro {
    /// Parado en `pos` mirando a `cabeceo` y `guinada`, como al nacer (`Player_PlaceAtStart`).
    pub fn new(pos: Vec3Fx, cabeceo: Angulo, guinada: Angulo) -> Self {
        Self {
            rot: [cabeceo.0, guinada.0 & (Angulo::VUELTA - 1)],
            spin: [0; 2],
            desfase: [0; 2],
            blanco: Vec3Fx::CERO,
            desde: Vec3Fx::CERO,
            pos,
            pose: (-1, -1),
        }
    }

    /// El cabeceo y la guiñada en unidades (`rot >> 16`).
    pub fn unidades(&self) -> [i32; 2] {
        self.rot.map(|r| r >> 16)
    }

    /// La matriz del cuerpo (`Obj_UpdateMatrix`, sin alabeo).
    pub fn matriz(&self) -> crate::gte::Matriz {
        let [x, y] = self.unidades();
        crate::gte::rot_yxz([x, y, 0])
    }

    /// Mira a `rot` (cabeceo y guiñada).
    pub fn poner(&mut self, rot: [i32; 2]) {
        self.rot = [rot[0], rot[1] & (Angulo::VUELTA - 1)];
    }

    /// Coloca el cuerpo mirando a `rot`, con la vista ya ahí (`Player_PlaceAtStart` y `Player_PickSpawnPoint`,
    /// level/spawn.c:426-427 y 500-501): `spin` sigue como estaba y pasa a ser el desfase
    /// (`yawOff = rot.y + spin.y − yaw`).
    pub fn colocar(&mut self, rot: [i32; 2]) {
        self.poner(rot);
        self.desfase = self.spin;
    }

    /// Gira `d` más.
    pub fn sumar(&mut self, d: [i32; 2]) {
        self.poner([
            self.rot[0].wrapping_add(d[0]),
            self.rot[1].wrapping_add(d[1]),
        ]);
    }

    /// El cuerpo copia la vista (`Player_Control` en los modos que no llaman a `Player_UpdateAim`, player.c:2553-2554),
    /// sin girar por su cuenta (`spin` a 0 al cambiar de modo, player.c:2495-2497).
    pub fn seguir(&mut self, vista: [i32; 2]) {
        self.poner(vista);
        self.spin = [0; 2];
    }

    /// El principio de `Obj_Move`: gira lo de este paso (objects.c:1509-1512).
    pub fn mover(&mut self) {
        self.sumar(self.spin);
    }

    /// Con `PL_ANIM_NO_AIM` (player.c:2002-2011): el cuerpo sigue a donde apunta la vista (`hacia`, de [`hacia`]) con
    /// el desfase que tenía.
    pub fn sin_mira(&mut self, hacia: [i32; 2]) {
        self.spin = [
            hacia[0]
                .wrapping_add(self.desfase[0])
                .wrapping_sub(self.rot[0]),
            corto(
                hacia[1]
                    .wrapping_add(self.desfase[1])
                    .wrapping_sub(self.rot[1]),
            ),
        ];
    }

    /// El final de `Player_UpdateAim` (player.c:2126-2213): el blanco y de dónde salen las balas, y lo que gira el
    /// arma hacia él. Con el blanco cerca, hasta que la boca caiga en la mira en la pantalla; lejos, el ángulo entre el
    /// eje del arma y la línea al blanco, con el cabeceo limitado. Lo girado queda como desfase de `hacia` ([`hacia`]).
    /// Devuelve si el blanco está cerca (`PL_AIM_NEAR`).
    pub fn mirar(&mut self, m: &Mira<'_>, hacia: [i32; 2]) -> bool {
        self.blanco = Vec3Fx::de_unidades(m.blanco.map(|c| c as i16));
        let canon = Vec3Fx::de_unidades(m.boca.map(|c| c as i16));
        let ojo = [m.ojo.x.0, m.ojo.y.0, m.ojo.z.0];
        let menos = |p: Vec3Fx| {
            [
                ojo[0].wrapping_sub(p.x.0),
                ojo[1].wrapping_sub(p.y.0),
                ojo[2].wrapping_sub(p.z.0),
            ]
        };
        let (al_blanco, al_arma) = (menos(self.blanco), menos(canon));
        let cerca = dist_xz(al_blanco[0] >> 2, al_blanco[2] >> 2)
            < dist_xz(al_arma[0] >> 2, al_arma[2] >> 2).wrapping_add(MARGEN_CERCA);
        self.desde = if cerca || m.zoom_suave { m.ojo } else { canon };
        self.spin = if cerca {
            let [sx, sy] = proyectar(m.vista, m.proyeccion, m.centro_y, m.boca);
            let (x, y) = (m.cruz[0] - sx, sy - m.cruz[1]);
            [
                if y.abs() >= 9 {
                    (y + (y >> 2)) << 16
                } else if y.abs() >= 5 {
                    y << 16
                } else {
                    (y << 16) >> 1
                },
                if x.abs() >= 9 {
                    x << 16
                } else {
                    (x << 16) >> 1
                },
            ]
        } else {
            let dist = crate::proyectil::distancia_aprox(al_blanco);
            let desde_cola = |p: [i32; 3]| {
                vector_normal(std::array::from_fn(|k| p[k].wrapping_sub(m.cola[k]))).0
            };
            let (a, b) = (desde_cola(m.boca), desde_cola(m.blanco));
            let y = suavizar(ratan2(a[2], a[0]) - ratan2(b[2], b[0]), dist);
            let x = suavizar(ratan2(a[1], largo_xz(a)) - ratan2(b[1], largo_xz(b)), dist);
            let r = self.rot[0];
            let meta = r
                .wrapping_add(x << 16)
                .clamp(-CABECEO_ARMA_MAX, CABECEO_ARMA_MAX);
            [
                (r.wrapping_add(meta.wrapping_mul(7)) >> 3).wrapping_sub(r),
                y << 16,
            ]
        };
        self.desfase = [
            self.rot[0]
                .wrapping_add(self.spin[0])
                .wrapping_sub(hacia[0]),
            corto(
                self.rot[1]
                    .wrapping_add(self.spin[1])
                    .wrapping_sub(hacia[1]),
            ),
        ];
        cerca
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const U: i32 = 0x1_0000;

    fn quieto() -> Giro {
        Giro::new(Vec3Fx::CERO, Angulo(0), Angulo(0))
    }

    /// Una vista desde el origen hacia +Z, con las dos primeras filas × 1 y la profundidad × 2 (`Camera_BuildMatrix`).
    fn vista() -> Vista {
        Vista {
            m: [[0x1000, 0, 0], [0, 0x1000, 0], [0, 0, 0x2000]],
            t: [0; 3],
        }
    }

    fn mira(vista: &Vista, blanco: [i32; 3]) -> Mira<'_> {
        Mira {
            ojo: Vec3Fx::CERO,
            vista,
            proyeccion: 200,
            centro_y: 0x78,
            cruz: [0x100, 0x78],
            blanco,
            cola: [0, 40, 40],
            boca: [0, 40, 100],
            zoom_suave: false,
        }
    }

    /// Con el blanco cerca gira lo que le falta a la boca para caer en la mira, en puntos de la pantalla
    /// (player.c:2144-2164): entero o un cuarto más desde 9 y, por debajo de 5 (9 de lado), la mitad; las balas salen
    /// del ojo.
    #[test]
    fn cerca_lleva_la_boca_a_la_mira() {
        let v = vista();
        // La boca cae en (0x100, 0x78 + 40 · 200 / 200): 40 por debajo del centro.
        let mut g = quieto();
        assert!(g.mirar(&mira(&v, [0, 0, 150]), [0, 0]));
        assert_eq!(g.spin, [50 * U, 0]);
        assert_eq!(g.desfase, [50 * U, 0]);
        assert_eq!(g.desde, Vec3Fx::CERO);
        for (x, y, giro) in [
            (0x100 + 9, 0x78 + 40 - 5, [5 * U, 9 * U]),
            (0x100 - 8, 0x78 + 40 + 4, [-2 * U, -4 * U]),
            (0x100 + 3, 0x78 + 40 + 9, [-12 * U, 3 * U / 2]),
        ] {
            let mut g = quieto();
            let m = Mira {
                cruz: [x, y],
                ..mira(&v, [0, 0, 150])
            };
            assert!(g.mirar(&m, [0, 0]));
            assert_eq!(g.spin, giro, "{x} {y}");
        }
    }

    /// Lo cerca se mide desde el arma: hasta 80 unidades más allá de la boca (player.c:2140).
    #[test]
    fn cerca_llega_a_80_mas_alla_de_la_boca() {
        let v = vista();
        for (z, cerca) in [(179, true), (180, false)] {
            let mut g = quieto();
            assert_eq!(g.mirar(&mira(&v, [0, 0, z]), [0, 0]), cerca, "{z}");
            let desde = if cerca { [0; 3] } else { [0, 40, 100] };
            assert_eq!(g.desde, Vec3Fx::de_unidades(desde));
            // Con el zum suave, siempre del ojo.
            let m = Mira {
                zoom_suave: true,
                ..mira(&v, [0, 0, z])
            };

            let mut g = quieto();
            g.mirar(&m, [0, 0]);
            assert_eq!(g.desde, Vec3Fx::CERO);
        }
    }

    /// Lo que se frena según lo lejos que está el blanco (`SCALE_BY_DIST`, player.c:2171-2198), por el lado corto.
    #[test]
    fn suaviza_segun_la_distancia() {
        for (a, dist, r) in [
            (100, 0x257_FFFF, 25),
            (100, 0x258_0000, 50),
            (100, 0x640_0000, 75),
            (100, 0xC80_0000, 100),
            (0x1000 - 100, 0xC80_0000, -100),
            (7, 0xC80_0000, 1),
            (-7, 0xC80_0000, -2),
        ] {
            assert_eq!(suavizar(a, dist), r, "{a} {dist:#x}");
        }
    }

    /// Con `PL_ANIM_NO_AIM` el cuerpo alcanza en un paso a la vista más el desfase, por el lado corto; `seguir` la copia
    /// sin girar y sin perder el desfase.
    #[test]
    fn sin_mira_conserva_el_desfase() {
        let mut g = Giro::new(Vec3Fx::CERO, Angulo(0), Angulo::de_unidades(4090));
        g.desfase = [3 * U, -20 * U];
        g.sin_mira([10 * U, 30 * U]);
        assert_eq!(g.spin, [13 * U, 16 * U]);
        g.mover();
        assert_eq!(g.rot, [13 * U, 10 * U]);
        g.seguir([5 * U, 6 * U]);
        assert_eq!((g.rot, g.spin), ([5 * U, 6 * U], [0, 0]));
        assert_eq!(g.desfase, [3 * U, -20 * U]);
    }

    /// En los modos de la mira móvil la vista cuenta con el desvío de la mira (player.c:2004-2008).
    #[test]
    fn hacia_lleva_el_desvio_de_la_mira() {
        assert_eq!(hacia(0, [100, 200], [3, 5]), [80, 224]);
        assert_eq!(hacia(1, [100, 200], [3, 5]), [80, 224]);
        assert_eq!(hacia(7, [100, 200], [3, 5]), [100, 200]);
    }
}
