//! El choque con los objetos fijos y entre jugadores (`src/level/obj_collide.c`). Después de mover a
//! todos, cada pareja cuyas esferas de límites se tocan se prueba (`Obj_CollideAll`): contra la caja de
//! seis planos de un objeto, el jugador se apoya en la cara de arriba o se le saca de los lados
//! (`Obj_Collide`); contra un soldado, se aparta lo que se meten (`Player_OnTouch`), y contra otro
//! jugador, con la fórmula de la pantalla partida (`Player_OnTouch` de LEVEL2P).
//!
//! Todo en enteros: puntos en unidades recortadas a 16 bits (`SVECTOR`), giros con matrices 4.12 de
//! la GTE y productos de 32 bits.

use serde::{Deserialize, Serialize};

use crate::entidad::{Entidad, Handle};
use crate::fijo::{Fx, Vec3Fx};
use crate::gte::{Matriz, girar, punto, rot_yxz};
use crate::jugador::Jugador;
pub use crate::jugador::RADIO;

/// Radio de la esfera de límites del jugador (`boundRadius`, `Player_Init`).
pub const RADIO_LIMITES: i32 = 200;
/// Radio con el que el jugador choca con los lados de una caja (`wallRadius`).
pub const RADIO_PARED: i32 = 0x80;
/// El centro de la esfera de límites sobre los pies, de pie (`boundLocal.vy`); agachado, en los pies.
pub const CENTRO_DE_PIE: i32 = -100;
/// Lo que se aparta como mucho un jugador de un soldado en un paso (`Player_OnTouch`).
pub const EMPUJE_MAX: i32 = 0x41;
/// Entre jugadores (`Player_OnTouch` de LEVEL2P): a partir de qué distancia en planta (aproximada,
/// 16.16) se separan, el numerador del empuje y su tope por eje.
const SEPARA_LEJOS: i32 = 0x012C_0000;
const SEPARA_K: i32 = 0x9600;
/// Pública para las pruebas del oráculo.
pub const SEPARA_MAX: i32 = 0x32_0000;

/// Un objeto del escenario creado por su guion (`Prop_Create`, `BoxProp_Create`…).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Objeto {
    /// Su definición en [`crate::escenario::Escenario::objetos`].
    pub def: u16,
    pub entidad: Handle,
    /// Salud, 16.16 (`Obj.health`).
    pub vida: i32,
    /// `OBJ_DEAD`: se ha quedado sin salud.
    pub muerto: bool,
    /// `OBJ_BROKEN`: ya ha contado como roto y soltado lo suyo.
    pub roto: bool,
    /// Su programa de animación, si su modelo tiene.
    pub anim: Option<crate::anim::Animador>,
    /// Lo que gira por paso (`Obj.spin`, 16.16 de 4096 por vuelta), su velocidad en sus ejes
    /// (`Obj.vel`, sin el avance) y su avance (`Obj.speed`): los ponen sus órdenes 4 y 34–37 y los
    /// aplica `Obj_Move` a los que no están quietos (`TYPE_ANIM_PROP`, `TYPE_SOLID_PROP`, `TYPE_V2`).
    /// Al V2 en picado le pone `vel.y` su paso (`V2_Update`).
    pub giro: [i32; 3],
    pub vel: [i32; 3],
    pub rapidez: i32,
    /// La clase de sus piezas (`ObjPart.kind`, `PART_*`), que cambia su orden 12: la de la
    /// ametralladora fija dice si se puede subir a ella (no con `PART_OFF`).
    pub piezas: i32,
    /// Lo del V2: sus emisores y su luz.
    #[serde(default)]
    pub v2: Option<Box<crate::v2::EstadoV2>>,
}

/// Lo que la animación de un objeto del escenario pide al mundo: sus variables de sistema, los
/// sonidos (orden 2) y los mensajes que manda con él como emisor (orden 67).
#[derive(Debug, Clone, Default)]
pub struct EntornoObjeto {
    pub s: crate::anim::Sistema,
    pub sonidos: Vec<crate::anim::PideSonido>,
    pub mensajes: Vec<i32>,
    /// Los ángulos del objeto (`Obj.rot`, 16.16), su giro, su velocidad y su avance: los cambian
    /// las órdenes 4 y 34–37.
    pub rot: [i32; 3],
    pub giro: [i32; 3],
    pub vel: [i32; 3],
    pub rapidez: i32,
    /// La clase de sus piezas, sus zonas y la de partida (orden 12, `AnimCmd_SetPartKinds`).
    pub piezas: i32,
    pub zonas: i32,
    pub piezas_base: i32,
}

impl crate::anim::Entorno for EntornoObjeto {
    fn sistema(&self, n: i32) -> i32 {
        match n {
            // Sin cámara en la simulación: se da por dibujado.
            crate::anim::sys::DIBUJADO => 1,
            _ => self.s.sistema(n),
        }
    }

    fn botones(&self) -> Option<[u32; 2]> {
        self.s.mando
    }

    /// Al arrancar otra animación en el canal 0, sus piezas vuelven a su clase de partida
    /// (`Obj_SetPartKinds(obj, -1, -1, -1, -1)`).
    fn arrancada(&mut self, canal: usize) {
        if canal == 0 {
            self.piezas = self.piezas_base;
        }
    }

    fn orden(
        &mut self,
        a: &mut crate::anim::Animador,
        o: &[u32],
        _rand: &mut crate::rand::Rand,
    ) -> Option<u32> {
        let h = o.first().copied().unwrap_or(0);
        let mk = (h >> 16) & 0xFF;
        let w = |i: usize| o.get(i).copied().unwrap_or(0) as i32;
        let banderas = h & 0xFF;
        match h >> 24 {
            // `AnimCmd_SetSpeed`: avance, velocidad en y y, si la trae, en x.
            4 => {
                if banderas & 0x4 == 0 {
                    self.rapidez = a.arg(1, mk, w(1), self);
                }
                if banderas & 0x8 == 0 {
                    self.vel[1] = a.arg(2, mk, w(2), self);
                }
                if banderas & 0x2 != 0 {
                    Some(2)
                } else {
                    if banderas & 0x10 == 0 {
                        self.vel[0] = a.arg(3, mk, w(3), self);
                    }
                    Some(3)
                }
            }
            // `AnimCmd_SetSpin`, `AddSpin`, `SetRot`, `AddRot`.
            0x22..=0x25 => {
                let op = h >> 24;
                let v = [
                    a.arg(1, mk, w(1), self),
                    a.arg(2, mk, w(2), self),
                    a.arg(3, mk, w(3), self),
                ];
                let dst = if op <= 0x23 {
                    &mut self.giro
                } else {
                    &mut self.rot
                };
                for k in 0..3 {
                    dst[k] = if op & 1 == 0 {
                        v[k]
                    } else {
                        dst[k].wrapping_add(v[k])
                    };
                }
                Some(3)
            }
            // `AnimCmd_SetPartKinds` (`Obj_SetPartKinds`): la clase de las piezas de las zonas del
            // primer argumento; el radio y el daño no se usan.
            0xC => {
                let clase = if banderas & 0x2 != 0 {
                    -1
                } else if banderas & 0x1 != 0 {
                    a.arg(2, mk, w(2), self)
                } else {
                    0
                };
                if self.zonas & a.arg(1, mk, w(1), self) != 0 {
                    if clase > 0 {
                        self.piezas = clase;
                    } else if clase < 0 {
                        self.piezas = self.piezas_base;
                    }
                }
                Some(4)
            }
            2 => {
                let p = crate::anim::PideSonido::de(a, o, self);
                if p.muestra >= 0 {
                    self.sonidos.push(p);
                }
                Some(5)
            }
            0x43 => {
                let mk = (h >> 16) & 0xFF;
                self.mensajes.push(a.arg(1, mk, (h & 0xFFFF) as i32, self));
                Some(0)
            }
            _ => None,
        }
    }
}

/// Un plano de una caja (`BoxPlane`): `n · p >> 15 = d` en el espacio del objeto, con la normal hacia
/// fuera. Cuenta solo si el jugador está en su lado de la caja según los otros planos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plano {
    /// La cara de arriba (`PLANE_FLOOR`): se puede estar encima. Si no, pared (`PLANE_WALL`).
    pub suelo: bool,
    pub n: [i16; 3],
    pub d: i16,
    /// Bits de los planos que tienen que tener el centro detrás (`insideMask`, `insideVal`).
    pub dentro: (u8, u8),
    /// Bits de los planos que tienen que estar cerca (`nearMask`, `nearVal`).
    pub cerca: (u8, u8),
}

/// La caja de choque de un objeto fijo del escenario (`TYPE_PROP`, `TYPE_SOLID_PROP`, `TYPE_BOX`,
/// `TYPE_BOX2`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caja {
    /// Posición del objeto en unidades.
    pub pos: [i16; 3],
    /// Ángulos del objeto (4096 por vuelta).
    pub rot: [i16; 3],
    /// Las esquinas de la caja en el espacio del objeto (`boxLo`, `boxHi`).
    pub lo: [i16; 3],
    pub hi: [i16; 3],
    /// La esfera de límites: centro en el mundo y radio, y el centro en el espacio del objeto
    /// (`boundLocal`).
    pub centro: [i16; 3],
    pub local: [i16; 3],
    pub radio: i32,
    pub planos: [Plano; 6],
    /// El objeto del escenario ([`crate::escenario::Escenario::objetos`]) de quien es: entonces solo
    /// choca mientras ese objeto existe. `None`, siempre.
    pub objeto: Option<u16>,
    /// Del objeto al mundo (`Obj.m`, sin la escala) y del mundo al objeto (los ángulos negados).
    pub(crate) al_mundo: Matriz,
    al_objeto: Matriz,
}

impl Caja {
    /// La caja entre las esquinas `a` y `b` de un objeto en `pos` con ángulos `rot`
    /// (`Obj_SetBoxFromPoints`, sin margen, y `Obj_UpdateBounds`).
    pub fn new(pos: [i16; 3], rot: [i16; 3], a: [i16; 3], b: [i16; 3]) -> Self {
        let d: [i32; 3] = std::array::from_fn(|k| (i32::from(b[k]) - i32::from(a[k])).abs());
        let radio = (d[0].max(d[1]).max(d[2]) + 0x1E) >> 1;
        let local: [i16; 3] = std::array::from_fn(|k| (i32::from(a[k]) + (d[k] >> 1)) as i16);
        let m = 0x7FFF;
        let plano = |suelo, n, d: i16, dentro, cerca| Plano {
            suelo,
            n,
            d: d.wrapping_abs().wrapping_sub(1),
            dentro,
            cerca,
        };
        let planos = [
            plano(true, [0, -m, 0], a[1], (0x3D, 0x3C), (0, 0)),
            plano(false, [0, m, 0], b[1], (0, 0), (0x3E, 0x3C)),
            plano(false, [-m, 0, 0], a[0], (0, 0), (0x33, 0x33)),
            plano(false, [m, 0, 0], b[0], (0, 0), (0x33, 0x33)),
            plano(false, [0, 0, -m], a[2], (0, 0), (0xF, 0xF)),
            plano(false, [0, 0, m], b[2], (0, 0), (0xF, 0xF)),
        ];
        let al_mundo = rot_yxz(rot.map(i32::from));
        let al_objeto = rot_yxz(rot.map(|r| -i32::from(r)));
        let c = girar(&al_mundo, local);
        Self {
            pos,
            rot,
            lo: a,
            hi: b,
            centro: std::array::from_fn(|k| (i32::from(pos[k]) + c[k]) as i16),
            local,
            radio,
            planos,
            objeto: None,
            al_mundo,
            al_objeto,
        }
    }

    /// Dónde corta el segmento de `a` a `b` (unidades del mundo) la caja: la fracción del recorrido, en
    /// 1/65536, del primer punto dentro; `None` si no la toca. Es el choque de un proyectil con la caja
    /// de seis planos de un objeto (`Obj_CollideAll`, `Prop_OnTouch`), con el segmento en lugar de la
    /// esfera del proyectil.
    pub fn corte(&self, a: [i32; 3], b: [i32; 3]) -> Option<i64> {
        self.corte_cara(a, b).map(|(t, _)| t)
    }

    /// [`Caja::corte`] y la normal (4.12, en el mundo) de la cara por la que entra, hacia fuera; la
    /// nula si `a` ya está dentro.
    pub fn corte_cara(&self, a: [i32; 3], b: [i32; 3]) -> Option<(i64, [i16; 3])> {
        let local = |p: [i32; 3]| -> [i64; 3] {
            let r: [i32; 3] = std::array::from_fn(|k| p[k] - i32::from(self.pos[k]));
            girar32(&self.al_objeto, r)
        };
        let (la, lb) = (local(a), local(b));
        const UNO: i64 = 1 << 16;
        let (mut t0, mut t1) = (0i64, UNO);
        let mut cara = [0i16; 3];
        for k in 0..3 {
            let (lo, hi) = {
                let (x, y) = (i64::from(self.lo[k]), i64::from(self.hi[k]));
                (x.min(y), x.max(y))
            };
            let d = lb[k] - la[k];
            if d == 0 {
                if la[k] < lo || la[k] > hi {
                    return None;
                }
                continue;
            }
            let (mut e, mut s) = ((lo - la[k]) * UNO / d, (hi - la[k]) * UNO / d);
            if e > s {
                std::mem::swap(&mut e, &mut s);
            }
            if e > t0 {
                t0 = e;
                cara = [0; 3];
                cara[k] = if d > 0 { -0x1000 } else { 0x1000 };
            }
            t1 = t1.min(s);
            if t0 > t1 {
                return None;
            }
        }
        let n = girar(&self.al_mundo, cara).map(|c| c.clamp(-0x8000, 0x7FFF) as i16);
        Some((t0, n))
    }

    /// Una dirección del mundo en el espacio del objeto (`Obj_DirToLocal`).
    pub fn dir_local(&self, v: [i16; 3]) -> [i16; 3] {
        girar(&self.al_objeto, v).map(|c| c as i16)
    }

    /// Un punto del mundo en el espacio del objeto (`Obj_PointsToLocal`).
    pub fn a_local(&self, p: [i16; 3]) -> [i16; 3] {
        let r: [i16; 3] =
            std::array::from_fn(|k| (i32::from(p[k]) - i32::from(self.pos[k])) as i16);
        girar(&self.al_objeto, r).map(|c| c as i16)
    }
}

/// `girar` sin recortar el vector a 16 bits (los proyectiles pueden estar lejos del objeto).
fn girar32(m: &Matriz, v: [i32; 3]) -> [i64; 3] {
    m.map(|f| {
        (0..3)
            .map(|k| i64::from(f[k]) * i64::from(v[k]))
            .sum::<i64>()
            >> 12
    })
}

/// Parte entera de una posición, recortada a 16 bits.
pub fn unidades(p: Vec3Fx) -> [i16; 3] {
    [p.x, p.y, p.z].map(|c| (c.0 >> 16) as i16)
}

/// El centro de la esfera de límites del jugador (`bound`): en los mapas de partida, el que lleva arrastrado
/// ([`Limites`]); en los niveles, el de [`limites_en_su_sitio`].
pub fn limites(j: &Jugador, e: &Entidad) -> [i16; 3] {
    match &j.partida.limites {
        Some(l) => l.centro,
        None => limites_en_su_sitio(j, e),
    }
}

/// El centro que calcula `Obj_UpdateBounds` (obj_collide.c:1230): `boundLocal.vy` sobre los pies
/// ([`Jugador::centro_limites`]). Su giro no lo mueve: solo tiene altura.
pub fn limites_en_su_sitio(j: &Jugador, e: &Entidad) -> [i16; 3] {
    let mut c = unidades(e.pos);
    c[1] = c[1].wrapping_add(j.centro_limites);
    c
}

/// Cada cuántos pasos se recalcula de todos modos la esfera de límites en LEVEL2P (`Obj_TrackBounds`,
/// obj_collide.c:1330).
pub const PASOS_LIMITES: u32 = 0x1E;

/// La esfera de límites de un jugador o de una granada en LEVEL2P. `Obj_UpdateBounds` (obj_collide.c:1266) solo la pone en su sitio
/// al aparecer, cuando la toca otra o la cruza una bala (objects.c:1361 y 1418) y cada [`PASOS_LIMITES`] pasos;
/// entre medias, `Obj_TrackBounds` (obj_collide.c:1324) la arrastra.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Limites {
    /// `bound`.
    pub centro: [i16; 3],
    /// El paso en que se puso en su sitio por última vez (`boundsStamp`).
    pub paso: u32,
}

impl Limites {
    /// `Obj_TrackBounds` en el paso `paso`, con el jugador `j` movido de `antes` (`prevPos`) a donde está: suma lo
    /// andado en cada eje, redondeado hacia abajo, así que se va apartando de su sitio.
    pub fn arrastrar(&mut self, j: &Jugador, e: &Entidad, antes: Vec3Fx, paso: u32) {
        if paso.wrapping_sub(self.paso) >= PASOS_LIMITES {
            self.poner(j, e, paso);
            return;
        }
        let d = [
            e.pos.x.0.wrapping_sub(antes.x.0),
            e.pos.y.0.wrapping_sub(antes.y.0),
            e.pos.z.0.wrapping_sub(antes.z.0),
        ];
        for (c, d) in self.centro.iter_mut().zip(d) {
            *c = c.wrapping_add((d >> 16) as i16);
        }
    }

    /// `Obj_UpdateBounds` en el paso `paso`: en su sitio, una vez por paso.
    pub fn poner(&mut self, j: &Jugador, e: &Entidad, paso: u32) {
        if self.paso != paso {
            *self = Self {
                centro: limites_en_su_sitio(j, e),
                paso,
            };
        }
    }
}

impl crate::mundo::Mundo {
    /// La esfera de límites de los jugadores que aún no la llevan (los que entran y los que acaban de volver), antes
    /// de moverse: `Player_NewLife` (level2p/main_loop.c:361) la pone en su sitio con el sello del paso anterior.
    pub(crate) fn empezar_limites(&mut self) {
        let paso = self.paso.wrapping_sub(1);
        for j in &mut self.jugadores {
            if j.partida.limites.is_none()
                && let Some(e) = self.entidades.get(j.entidad)
            {
                let centro = limites_en_su_sitio(j, e);
                j.partida.limites = Some(Limites { centro, paso });
            }
        }
    }

    /// `Obj_TrackBounds` de cada jugador tras moverse desde `antes`.
    pub(crate) fn arrastrar_limites(&mut self, antes: &[Vec3Fx]) {
        for (j, &antes) in self.jugadores.iter_mut().zip(antes) {
            if let Some(mut l) = j.partida.limites
                && let Some(e) = self.entidades.get(j.entidad)
            {
                l.arrastrar(j, e, antes, self.paso);
                j.partida.limites = Some(l);
            }
        }
    }

    /// `Obj_UpdateBounds` del jugador `i`, cuando algo toca su esfera o una bala la cruza.
    pub(crate) fn poner_limites(&mut self, i: usize) {
        let j = &mut self.jugadores[i];
        if let Some(mut l) = j.partida.limites
            && let Some(e) = self.entidades.get(j.entidad)
        {
            l.poner(j, e, self.paso);
            j.partida.limites = Some(l);
        }
    }

    /// Si la esfera del jugador `i`, vivo o muerto, toca la de centro `centro` y radio `radio` (un recogible, una
    /// granada, una explosión), y entonces la pone en su sitio (level/objects.c:1351-1362). Devuelve si la toca; sin
    /// esfera (fuera de los mapas de partida), no.
    pub(crate) fn tocar_limites(&mut self, i: usize, centro: [i16; 3], radio: i32) -> bool {
        let j = &self.jugadores[i];
        let toca = j
            .partida
            .limites
            .is_some_and(|l| se_tocan(centro, radio, l.centro, j.armas.radio_limites));
        if toca {
            self.poner_limites(i);
        }
        toca
    }
}

/// Si dos esferas se tocan (`Obj_BoundsTouch`), con los cuadrados de 16 bits de la GTE y su suma de 32.
pub fn se_tocan(a: [i16; 3], ra: i32, b: [i16; 3], rb: i32) -> bool {
    if ra == 0 || rb == 0 {
        return false;
    }
    let s = (0..3)
        .map(|k| {
            let d = i64::from(b[k].wrapping_sub(a[k]));
            (d * d) as i32
        })
        .fold(0i32, i32::wrapping_add);
    let r = ra + rb;
    r.wrapping_mul(r).wrapping_sub(s) > 0
}

/// Longitud aproximada (`inl_Dist`): el eje mayor más un cuarto de los otros dos.
pub fn distancia(v: [i16; 3]) -> i32 {
    let mut a = v.map(|c| i32::from(c).abs());
    a.sort_unstable();
    a[2] + ((a[0] + a[1]) >> 2)
}

/// Bits de lo que devuelve `Obj_Collide` (`COLL_*`).
pub mod choque {
    /// Venía por el aire y se ha posado en la caja (`COLL_FLOOR`).
    pub const SUELO: u8 = 0x1;
    /// Ha dado contra un lado yendo hacia él (`COLL_WALL`).
    pub const PARED: u8 = 0x2;
}

/// Lo que `Obj_Collide` lee y cambia de quien choca con una caja: el jugador o un personaje.
#[derive(Debug, Clone, Copy)]
pub struct Movil {
    pub pos: Vec3Fx,
    /// El centro de su esfera de límites (`bound`) y su radio.
    pub centro: [i16; 3],
    pub radio_limites: i32,
    /// El radio con el que choca con los lados (`wallRadius`) y su altura (`height`), en unidades.
    pub radio_pared: i32,
    pub altura: i32,
    /// Su velocidad del paso en el mundo, ya girada (o lo que se ha movido).
    pub vel: [i16; 3],
    /// `vel.y`, 16.16.
    pub vel_y: i32,
    pub en_suelo: bool,
    /// Va encima de un objeto (`RIDE_ON`).
    pub sobre: bool,
}

/// El resultado de un choque con una caja.
#[derive(Debug, Clone, Copy, Default)]
pub struct Toque {
    /// [`choque`].
    pub bits: u8,
    /// Al dar contra un lado: la normal del lado en el mundo (1.15 girada).
    pub normal: [i16; 3],
    /// Lo que sube `move.y` (16.16) si chocó sin estar en el suelo con un lado inclinado.
    pub subida: i32,
}

/// `Obj_Collide` (0x8004B6DC) sin forzar: si las esferas de límites se tocan, apoya a `m` en la cara
/// de arriba de la caja o lo saca de un lado lo que penetra y, si iba hacia él, lo para (vale 0 su
/// `vel.y` según el caso; el avance y `vel.x`, `vel.z` los para quien llama si el toque lleva
/// [`choque::PARED`]).
pub fn chocar_movil(caja: &Caja, m: &mut Movil) -> Toque {
    let mut t = Toque::default();
    if !se_tocan(m.centro, m.radio_limites, caja.centro, caja.radio) {
        return t;
    }
    let y = (m.pos.y.0 >> 16) as i16;
    let pies = caja.a_local([m.centro[0], y, m.centro[2]]);
    let cabeza = caja.a_local([m.centro[0], y.wrapping_sub(m.altura as i16), m.centro[2]]);
    let c = caja.a_local(m.centro);
    let vel = caja.dir_local(m.vel);
    if m.sobre {
        return t;
    }
    let dist = |n: [i16; 3], p: [i16; 3], d: i16| (punto(n.map(i32::from), p) >> 15) - i32::from(d);
    let mut dc = [0; 6];
    let mut de = [0; 6];
    let (mut cerca, mut detras, mut pegado) = (0u8, 0u8, 0u8);
    let largo = distancia(vel);
    for (i, p) in caja.planos.iter().enumerate() {
        let bit = 1 << i;
        dc[i] = dist(p.n, c, p.d);
        de[i] = dist(p.n, if p.n[1] < 0 { pies } else { cabeza }, p.d);
        if dc[i] < 0 {
            cerca |= bit;
            detras |= bit;
        } else if m.radio_limites >= dc[i] || dc[i] - largo <= 0 {
            cerca |= bit;
        }
        if m.radio_pared >= de[i] {
            pegado |= bit;
        }
    }
    for (i, p) in caja.planos.iter().enumerate() {
        let bit = 1 << i;
        let en_su_lado =
            cerca & bit != 0 && detras & p.dentro.0 == p.dentro.1 && cerca & p.cerca.0 == p.cerca.1;
        if p.suelo && m.vel_y >= 0 && en_su_lado {
            // Encima: a la altura del plano en (x, z), parado en vertical y apoyado en el objeto.
            let [nx, ny, nz] = p.n.map(i32::from);
            let num =
                (i32::from(p.d) << 15).wrapping_sub(nx * i32::from(c[0]) + nz * i32::from(c[2]));
            let h = num / ny;
            m.pos.y = Fx((i32::from(caja.pos[1]) << 16).wrapping_add(h << 16));
            m.vel_y = 0;
            m.sobre = true;
            if !m.en_suelo {
                t.bits |= choque::SUELO;
            }
            m.en_suelo = true;
        }
        if !p.suelo
            && vel != [0; 3]
            && en_su_lado
            && dc[i] >= 0
            && pegado & p.cerca.0 == cerca & p.cerca.0
        {
            let pen = m.radio_pared - de[i];
            if pen > 0 && c[1] >= caja.lo[1] {
                // Se le saca lo que penetra por la normal, en el mundo.
                let fuera = |n: i16| ((i32::from(n) * pen * 2 + 0x8000) >> 16) as i16;
                let out = girar(&caja.al_mundo, [fuera(p.n[0]), 0, fuera(p.n[2])]);
                m.pos.x += Fx(out[0] << 16);
                m.pos.z += Fx(out[2] << 16);
                // Si iba hacia el plano, se para.
                if punto(vel.map(i32::from), p.n) >> 12 < 0 {
                    if p.n[1] > 0 && m.vel_y <= 0 {
                        if !m.en_suelo {
                            t.subida = t
                                .subida
                                .wrapping_add((i32::from(p.n[1]) * pen * 2 + 0x8000) & !0xFFFF);
                        }
                        m.vel_y = 0;
                    }
                    t.bits |= choque::PARED;
                    t.normal = girar(&caja.al_mundo, p.n).map(|v| v.clamp(-0x8000, 0x7FFF) as i16);
                }
            }
        }
    }
    t
}

/// El choque del jugador con una caja (`Obj_Collide`, sin forzar). `centro` es su esfera de límites
/// del paso y `antes` su posición antes de moverse.
pub fn chocar(caja: &Caja, j: &mut Jugador, e: &mut Entidad, centro: [i16; 3], antes: Vec3Fx) {
    // La velocidad del paso (el avance cuenta dos veces: `speed + vel.z`, con `vel.z = speed`), girada
    // con la guiñada del cuerpo; parado, lo que se ha movido.
    let mut vel = [
        j.vel.x.0 >> 16,
        j.vel.y.0 >> 16,
        j.avance.0.wrapping_add(j.vel.z.0) >> 16,
    ]
    .map(|v| v as i16);
    if vel == [0; 3] {
        let (p, q) = (unidades(e.pos), unidades(antes));
        vel = std::array::from_fn(|k| p[k].wrapping_sub(q[k]));
    } else {
        let m = rot_yxz([0, j.giro.unidades()[1], e.rot[2].unidades()]);
        vel = girar(&m, vel).map(|v| v.clamp(-0x8000, 0x7FFF) as i16);
    }
    let mut m = Movil {
        pos: e.pos,
        centro,
        radio_limites: j.armas.radio_limites,
        radio_pared: RADIO_PARED,
        altura: j.altura,
        vel,
        vel_y: j.vel.y.0,
        en_suelo: j.en_suelo,
        sobre: j.sobre,
    };
    let t = chocar_movil(caja, &mut m);
    e.pos = m.pos;
    j.vel.y = Fx(m.vel_y);
    j.en_suelo = m.en_suelo;
    j.sobre = m.sobre;
    j.mov.y += Fx(t.subida);
    if t.bits & choque::PARED != 0 {
        j.avance = Fx::CERO;
        j.vel.x = Fx::CERO;
        j.vel.z = Fx::CERO;
    }
    // `Player_OnTouch`: si `Obj_Collide` avisa (la pared que lo para o el suelo en que cae), la matriz del cuerpo
    // se rehace donde lo ha dejado; si solo lo saca de la pared, se queda en la de antes.
    if t.bits != 0 {
        j.giro.pos = e.pos;
    }
}

/// Un vector de 16 bits a longitud 4096 (`VectorNormalSS`, con la tabla de `1/√` de libgte).
fn normalizar(v: [i16; 3]) -> [i32; 3] {
    crate::trig::vector_normal(v.map(i32::from)).0
}

/// El jugador `j` (en `pos`) se aparta del que está en `otro` (de radio `radio`) lo que se meten el
/// uno en el otro, 65 como mucho, en el paso siguiente (`Player_OnTouch` con un soldado), y se para.
pub fn apartar(j: &mut Jugador, pos: Vec3Fx, otro: Vec3Fx, radio: i32) {
    let (a, b) = (unidades(pos), unidades(otro));
    let d = [b[0].wrapping_sub(a[0]), 0, b[2].wrapping_sub(a[2])];
    let pen = radio + RADIO - distancia(d);
    if pen <= 0 {
        return;
    }
    let n = normalizar(d);
    let pen = pen.min(EMPUJE_MAX);
    j.mov.x += Fx(((-n[0] * pen) >> 12) << 16);
    j.mov.z += Fx(((-n[2] * pen) >> 12) << 16);
    j.avance = Fx::CERO;
    j.vel.x = Fx::CERO;
    j.vel.z = Fx::CERO;
}

/// Distancia aproximada en planta (`inl_ApproxLen2`): |x| + |z| menos la mitad del menor. Pública para las
/// pruebas del oráculo.
pub fn distancia_planta(x: i32, z: i32) -> i32 {
    let (x, z) = (x.wrapping_abs(), z.wrapping_abs());
    x.wrapping_add(z).wrapping_sub(x.min(z) >> 1)
}

/// Dos jugadores que se tocan se separan (`Player_OnTouch` de LEVEL2P, que lo resuelve el primero de
/// la pareja, `a`, en `pa`; `b` está en `pb`): a menos de 300 en planta, los dos por igual y más cuanto
/// más cerca, hasta 50 por eje, sin frenarlos. En el original, con menos de 1 de distancia, divide por
/// 0; aquí cuenta como 1. Devuelve si se separan (lo que devuelve `Player_OnTouch`).
pub fn separar(a: &mut Jugador, b: &mut Jugador, pa: Vec3Fx, pb: Vec3Fx) -> bool {
    let dx = pa.x.0.wrapping_sub(pb.x.0);
    let dz = pa.z.0.wrapping_sub(pb.z.0);
    let d = distancia_planta(dx, dz);
    if d > SEPARA_LEJOS {
        return false;
    }
    let k = SEPARA_K / (d >> 16).max(1);
    let eje = |v: i32| {
        let r = (v >> 2).wrapping_mul(k).wrapping_abs();
        let s = (r >> 6) + (r >> 10);
        // Con `v` negativo, `s + v/2`, que se resta al primero: hacia fuera en los dos casos.
        let empuje = if v > 0 { s - (v >> 1) } else { s + (v >> 1) };
        let empuje = empuje.min(SEPARA_MAX);
        if v > 0 { empuje } else { -empuje }
    };
    let (ex, ez) = (eje(dx), eje(dz));
    a.mov.x += Fx(ex);
    a.mov.z += Fx(ez);
    b.mov.x -= Fx(ex);
    b.mov.z -= Fx(ez);
    true
}

/// `Obj_Hurt` sobre la salud `vida` (16.16) de un objeto con `invulnerable` pasos de invulnerabilidad
/// (`invulnFrames`): si le queda alguno no hace nada (tampoco la flecha del golpe ni su cuenta) y
/// devuelve `None`; si no, resta el daño y devuelve si se ha quedado a cero o menos, con la salud en 0.
pub fn herir(vida: &mut i32, invulnerable: i32, dano: i32) -> Option<bool> {
    if invulnerable > 0 {
        return None;
    }
    *vida = vida.wrapping_sub(dano);
    if *vida <= 0 {
        *vida = 0;
        return Some(true);
    }
    Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comando::Comando;
    use crate::escenario::Escenario;
    use crate::fijo::Angulo;
    use crate::jugador::Inicio;
    use crate::mundo::Mundo;
    use crate::suelo::pruebas::{suelo_plano, zona};

    /// Suelo a 0 y una caja de 200 × `alto` × 200 centrada en (0, 0, 500).
    fn con_caja(alto: i16) -> Escenario {
        Escenario {
            zonas: vec![zona(
                [-3000, -3000, 3000, 3000],
                &suelo_plano(-3000, -3000, 3000, 3000, 0),
            )],
            cajas: vec![Caja::new(
                [0, 0, 500],
                [0; 3],
                [-100, -alto, -100],
                [100, 0, 100],
            )],
            ..Default::default()
        }
    }

    fn jugador(m: &mut Mundo, x: i32, y: i32, z: i32, guinada: i32) {
        m.add_jugador(Inicio {
            pos: Vec3Fx::new(Fx::ent(x), Fx::ent(y), Fx::ent(z)),
            guinada: Angulo::de_unidades(guinada),
            cabeceo: Angulo(0),
        });
    }

    fn pos(m: &Mundo, i: usize) -> [i32; 3] {
        let p = m.entidad_jugador(i).unwrap().pos;
        [p.x, p.y, p.z].map(|c| c.0 >> 16)
    }

    fn andar(a: i8) -> Comando {
        Comando {
            andar: a,
            ..Default::default()
        }
    }

    /// `Obj_TrackBounds` y `Obj_UpdateBounds` (level2p/obj_collide.c:1323-1335 y 1266).
    #[test]
    fn la_esfera_se_arrastra_y_vuelve_a_su_sitio() {
        let mut m = Mundo::new(1);
        jugador(&mut m, 0, 0, 0, 0);
        let j = m.jugadores[0].clone();
        let mut e = m.entidad_jugador(0).unwrap().clone();
        let mut l = Limites {
            centro: limites_en_su_sitio(&j, &e),
            paso: 10,
        };
        let y = l.centro[1];
        // Medio paso atrás en x y un paso y medio en z: lo andado se redondea hacia abajo en cada paso.
        let mut paso = 10;
        for n in 1..30i16 {
            let antes = e.pos;
            e.pos.x.0 -= 0x8000;
            e.pos.z.0 += 0x1_8000;
            paso += 1;
            l.arrastrar(&j, &e, antes, paso);
            assert_eq!((l.centro, l.paso), ([-n, y, n], 10), "{n}");
        }
        // A los 30 pasos, en su sitio.
        let antes = e.pos;
        paso += 1;
        l.arrastrar(&j, &e, antes, paso);
        assert_eq!((l.centro, l.paso), ([-15, y, 43], 40));
        // Tocada, también, una sola vez por paso.
        e.pos.x.0 = 5 << 16;
        l.poner(&j, &e, paso);
        assert_eq!(l.centro[0], -15);
        l.poner(&j, &e, paso + 1);
        assert_eq!((l.centro[0], l.paso), (5, 41));
    }

    /// Una caja que toca su esfera la pone en su sitio en ese paso (`Obj_UpdateBounds`, level2p/objects.c:1361).
    #[test]
    fn la_caja_pone_la_esfera_en_su_sitio() {
        let mut esc = con_caja(120);
        esc.partida.activa = true;
        for (z, toca) in [(300, true), (-1000, false)] {
            let mut m = Mundo::new(1);
            jugador(&mut m, 0, 0, z, 0);
            for _ in 0..3 {
                m.paso(&esc, &[Comando::default()]);
            }
            let l = m.jugadores[0].partida.limites.unwrap();
            assert_eq!(l.paso == m.paso, toca, "{z}");
        }
    }

    /// En los mapas de partida la llevan todos los jugadores, y al volver a la vida empieza en su sitio
    /// (`Player_NewLife`, level2p/main_loop.c:361); en los niveles, siempre en su sitio.
    #[test]
    fn la_esfera_arrastrada_solo_en_la_partida() {
        for activa in [false, true] {
            let mut esc = con_caja(120);
            esc.partida.activa = activa;
            let mut m = Mundo::new(1);
            jugador(&mut m, 0, 0, -2000, 0);
            jugador(&mut m, 2000, 0, 0, 0);
            let ver = |m: &Mundo| {
                let (j, e) = (&m.jugadores[0], m.entidad_jugador(0).unwrap());
                (limites(j, e), limites_en_su_sitio(j, e))
            };
            let lado = Comando {
                andar: 127,
                lateral: -127,
                guinada: 5 << 16,
                ..Default::default()
            };
            let (inicio, mut aparte) = (ver(&m).1, 0);
            for n in 1..20 {
                m.paso(&esc, &[lado, Comando::default()]);
                let (a, b) = ver(&m);
                aparte += u32::from(a != b);
                // Le sigue, a menos de una unidad por paso.
                assert!((0..3).all(|k| (b[k] - a[k]).abs() <= n), "{a:?} {b:?}");
            }
            assert!((ver(&m).1[2] - inicio[2]).abs() > 50);
            assert_eq!(aparte > 10, activa, "{aparte}");
            assert_eq!(m.jugadores[0].partida.limites.is_some(), activa);
            let mut e = m.entidad_jugador(0).unwrap().clone();
            m.jugadores[0].reaparecer(&mut e);
            m.paso(&esc, &[Comando::default(); 2]);
            let (a, b) = ver(&m);
            assert_eq!(a, b);
        }
    }

    #[test]
    fn un_soldado_no_atraviesa_la_caja() {
        // Un personaje (radios del soldado) que avanza 20 por paso hacia el lado z = 401 de la caja: se
        // le saca hasta quedar a `wallRadius` del lado y el choque dice que dio contra él.
        let esc = con_caja(120);
        let caja = &esc.cajas[0];
        let mut z = 300;
        let mut paredes = 0;
        for _ in 0..10 {
            z += 20;
            let mut m = Movil {
                pos: Vec3Fx::new(Fx::CERO, Fx::CERO, Fx::ent(z)),
                centro: [0, -0x78, z as i16],
                radio_limites: 0x96,
                radio_pared: 0x3C,
                altura: 0xC8,
                vel: [0, 0, 20],
                vel_y: 0,
                en_suelo: true,
                sobre: false,
            };
            let t = chocar_movil(caja, &mut m);
            z = m.pos.z.0 >> 16;
            if t.bits & choque::PARED != 0 {
                paredes += 1;
                assert_eq!(t.normal[2], -0x7FFF);
            }
        }
        assert!(paredes > 0);
        assert!((330..=345).contains(&z), "{z}");
    }

    /// `Player_OnTouch`: `Obj_UpdateMatrix` solo si `Obj_Collide` avisa. De la matriz salen los puntos del arma.
    #[test]
    fn la_matriz_del_cuerpo_tras_chocar() {
        let esc = con_caja(120);
        let choca = |antes: i32, avance: i32| {
            let mut m = Mundo::new(1);
            jugador(&mut m, 0, 0, 330, 0);
            let h = m.jugadores[0].entidad;
            let (j, e) = (&mut m.jugadores[0], m.entidades.get_mut(h).unwrap());
            j.avance = Fx::ent(avance);
            j.giro.pos = e.pos;
            let en = e.pos;
            let centro = limites(j, e);
            let antes = Vec3Fx::new(Fx::CERO, Fx::CERO, Fx::ent(antes));
            chocar(&esc.cajas[0], j, e, centro, antes);
            assert!(e.pos.z < en.z, "no lo saca de la pared");
            (j.giro.pos == e.pos, j.giro.pos == en)
        };
        // Va hacia la pared: lo para y la matriz se rehace donde lo deja.
        assert_eq!(choca(310, 20), (true, false));
        // Se aleja de ella: solo lo saca y la matriz se queda donde estaba.
        assert_eq!(choca(350, 0), (false, true));
    }

    #[test]
    fn la_caja_lo_para() {
        let esc = con_caja(120);
        let mut m = Mundo::new(1);
        jugador(&mut m, 0, 0, 0, 0);
        for _ in 0..40 {
            m.paso(&esc, &[andar(127)]);
        }
        // El lado está en z = 401: se queda a unos 128 (`wallRadius`) de él, sin subirse.
        let p = pos(&m, 0);
        assert!((250..=290).contains(&p[2]), "{p:?}");
        assert_eq!(p[1], 0);
    }

    #[test]
    fn la_caja_de_un_objeto_que_se_mueve_le_sigue() {
        // La caja de una puerta (`TYPE_SOLID_PROP`) está donde esté su entidad: apartada, ya no para.
        let mut esc = con_caja(120);
        esc.cajas[0].objeto = Some(0);
        esc.objetos = vec![crate::escenario::DefObjeto {
            pos: [0, 0, 500],
            caja: Some(0),
            mueve: true,
            gira: false,
            vida: 1,
            ..Default::default()
        }];
        let mut m = Mundo::new(1);
        jugador(&mut m, 0, 0, 0, 0);
        let h = m.add_objeto(&esc, 0).unwrap();
        // Gira un cuarto de vuelta sobre su sitio y sigue parando; desplazada, no.
        m.entidades.get_mut(h).unwrap().rot[1] = Angulo::de_unidades(1024);
        for _ in 0..40 {
            m.paso(&esc, &[andar(127)]);
        }
        assert!((250..=290).contains(&pos(&m, 0)[2]), "{:?}", pos(&m, 0));
        m.entidades.get_mut(h).unwrap().pos.x = Fx::ent(1000);
        for _ in 0..40 {
            m.paso(&esc, &[andar(127)]);
        }
        assert!(pos(&m, 0)[2] > 700, "{:?}", pos(&m, 0));
    }

    #[test]
    fn sube_a_una_caja_baja_y_la_cruza() {
        // Con la cara de arriba por debajo del centro (a 100 de los pies), los lados no lo paran y se
        // apoya encima al entrar.
        let esc = con_caja(60);
        let mut m = Mundo::new(1);
        jugador(&mut m, 0, 0, 0, 0);
        let mut ys = vec![];
        for _ in 0..40 {
            m.paso(&esc, &[andar(127)]);
            ys.push(pos(&m, 0)[1]);
        }
        assert!(ys.contains(&-59), "{ys:?}");
        // Al salir por el otro lado cae al suelo.
        assert_eq!(*ys.last().unwrap(), 0, "{ys:?}");
        assert!(pos(&m, 0)[2] > 700);
    }

    #[test]
    fn cae_encima_y_se_queda() {
        let esc = con_caja(120);
        let mut m = Mundo::new(1);
        jugador(&mut m, 0, -400, 500, 0);
        m.jugadores[0].en_suelo = false;
        for _ in 0..30 {
            m.paso(&esc, &[Comando::default()]);
        }
        assert_eq!(pos(&m, 0)[1], -119);
        assert!(m.jugadores[0].en_suelo && m.jugadores[0].sobre);
        // Y al andar fuera, baja al suelo.
        for _ in 0..30 {
            m.paso(&esc, &[andar(127)]);
        }
        assert_eq!(pos(&m, 0)[1], 0);
        assert!(!m.jugadores[0].sobre);
    }

    #[test]
    fn dos_jugadores_de_frente_no_se_atraviesan() {
        let esc = con_caja(120);
        let mut m = Mundo::new(1);
        jugador(&mut m, -1000, 0, -1000, 0);
        jugador(&mut m, -1000, 0, -400, 2048);
        let mut minimo = i32::MAX;
        for _ in 0..40 {
            m.paso(&esc, &[andar(127), andar(127)]);
            let (a, b) = (pos(&m, 0), pos(&m, 1));
            assert!(a[2] < b[2], "{a:?} {b:?}");
            minimo = minimo.min(b[2] - a[2]);
        }
        // Los dos a 35 por paso: se quedan donde la separación de los dos, 318 − d, es 70.
        assert!((230..=270).contains(&minimo), "{minimo}");
    }

    #[test]
    fn contra_un_jugador_quieto_se_queda_a_unos_285() {
        // `Player_OnTouch` de LEVEL2P: lo que se separan los dos, 318 − d, es lo que anda (35).
        let esc = con_caja(120);
        let mut m = Mundo::new(1);
        jugador(&mut m, -1000, 0, -1000, 0);
        jugador(&mut m, -1000, 0, -400, 0);
        for _ in 0..60 {
            m.paso(&esc, &[andar(127), Comando::default()]);
        }
        let d = pos(&m, 1)[2] - pos(&m, 0)[2];
        assert!((270..=300).contains(&d), "{d}");
        // El empujado no se frena: sigue a la misma distancia mientras el otro anda.
        let antes = pos(&m, 1)[2];
        m.paso(&esc, &[andar(127), Comando::default()]);
        assert!(pos(&m, 1)[2] > antes);
    }

    #[test]
    fn un_jugador_muerto_no_aparta() {
        let esc = con_caja(120);
        let mut m = Mundo::new(1);
        jugador(&mut m, -1000, 0, -1000, 0);
        jugador(&mut m, -1000, 0, -400, 0);
        m.jugadores[1].herir(i32::MAX);
        for _ in 0..30 {
            m.paso(&esc, &[andar(127), Comando::default()]);
        }
        assert!(m.jugadores[1].muerte > 0);
        // Lo atraviesa, y el muerto se queda donde cayó.
        assert!(pos(&m, 0)[2] > -400, "{:?}", pos(&m, 0));
        assert_eq!(pos(&m, 1)[2], -400);
    }

    #[test]
    fn la_separacion_entre_jugadores() {
        let en = |z: i32| Vec3Fx::new(Fx::CERO, Fx::CERO, Fx::ent(z));
        let h = Handle {
            indice: 0,
            generacion: 0,
        };
        let nuevo = || Jugador::new(h, Inicio::default());
        let (mut a, mut b) = (nuevo(), nuevo());
        // A más de 300 en planta, nada.
        separar(&mut a, &mut b, en(301), en(0));
        assert_eq!((a.mov.z, b.mov.z), (Fx::CERO, Fx::CERO));
        // A 200: |dz|·(0x9600/200)/4·(1/64 + 1/1024) − 100 = 59, con tope de 50 por eje.
        separar(&mut a, &mut b, en(200), en(0));
        assert_eq!((a.mov.z, b.mov.z), (Fx::ent(50), Fx::ent(-50)));
        // A 280, hacia el otro lado: 280·(0x9600/280 = 137)·17/4096 − 140 ≈ 19,2.
        let (mut a, mut b) = (nuevo(), nuevo());
        separar(&mut a, &mut b, en(0), en(280));
        assert_eq!(a.mov.z.0 >> 16, -20);
        assert_eq!(a.mov.z, -b.mov.z);
        // Encima del otro no divide por 0.
        separar(&mut a, &mut b, en(0), en(0));
    }

    #[test]
    fn la_caja_girada_para_en_su_lado() {
        // Girada un cuarto de vuelta, sus lados siguen alineados con los ejes: lo mismo que sin girar.
        let mut esc = con_caja(120);
        esc.cajas[0] = Caja::new([0, 0, 500], [0, 1024, 0], [-100, -120, -100], [100, 0, 100]);
        let mut m = Mundo::new(1);
        jugador(&mut m, 0, 0, 0, 0);
        for _ in 0..40 {
            m.paso(&esc, &[andar(127)]);
        }
        let p = pos(&m, 0);
        assert!((250..=290).contains(&p[2]), "{p:?}");
    }
}
