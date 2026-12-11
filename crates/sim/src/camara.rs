//! La cámara de la muerte (`Player_Die`, `Camera_Update` en `CAM_ANIM`, `Player_UpdateDead`). Al morir,
//! el objeto cámara, con su propio modelo con esqueleto (`MODEL_CAMERA`), pasa al modo animado: su
//! programa, que hasta entonces espera mirando su variable 2, arranca la animación de muerte que le da
//! esa variable (agachado, por una explosión o una al azar), se mueve con ella y con la gravedad, y al
//! acabar vuelve a esperar con la variable a −1, que es cuando empieza el fundido a negro. El ojo y lo
//! que mira salen de su articulación de cámara (`throwJoint`) y se acercan a ellos poco a poco
//! (`Camera_StepOffsets` con `offShift` 3).

use serde::{Deserialize, Serialize};

use crate::anim::{Animador, Entorno, PideSonido};
use crate::entidad::Entidad;
use crate::escenario::{Escenario, ModeloCamara};
use crate::fijo::{Fx, Vec3Fx};
use crate::gte::{girar, rot_yxz};
use crate::jugador::Jugador;
use crate::paredes::deslizar;
use crate::rand::Rand;
use crate::suelo::suelo;

/// Lo que suma la gravedad por paso y su tope (`Obj_Move`).
const GRAVEDAD: i32 = 0x2_0000;
const CAIDA_MAX: i32 = 0x4B_0000;
/// `Obj.flags` de la cámara al morir: `OBJ_CAMERA | OBJ_COLLIDES | OBJ_GRAVITY | OBJ_ANIM_MOTION`.
const BANDERAS: u32 = 0x2 | 0x8 | 0x20 | 0x1000;
/// `ST_BUMPED`: aterrizó (`Obj_StopOnHit`).
const ST_TOPA: u32 = 0x2;
/// La variable del programa con la animación de muerte (`vars[2]`); −1, ha acabado.
pub const VAR_MUERTE: usize = 2;
/// Lo poco que se acercan el ojo y la mirada a sus metas cada paso (`offShift`).
const DESPLAZAMIENTO: u32 = 3;
/// La altura mínima del ojo sobre el suelo (`Camera_Follow`).
const OJO_MIN: i32 = 0x55;

/// La cámara de la muerte de un jugador.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CamaraMuerte {
    pub anim: Animador,
    pub pos: Vec3Fx,
    pub segura: Vec3Fx,
    /// `Obj.rot`, 16.16 de 4096 por vuelta.
    pub rot: [i32; 3],
    pub vel: [i32; 3],
    pub rapidez: i32,
    /// El avance de la pose de este paso (`Obj.move`).
    pub mov: [i32; 3],
    pub en_suelo: bool,
    pub suelo_y: i32,
    /// Ojo y mirada en los ejes de la cámara (`eyeOff`, `lookOff`, 16.16) y sus metas.
    pub ojo: [i32; 3],
    pub mira: [i32; 3],
    pub meta_ojo: [i32; 3],
    pub meta_mira: [i32; 3],
    /// El ojo y el punto que mira en el mundo (`animEye`, `look`), en unidades.
    pub vista_ojo: [i32; 3],
    pub vista_mira: [i32; 3],
    /// Lo que ha pedido sonar su programa en este paso.
    pub sonidos: Vec<PideSonido>,
}

/// Lo que el programa de la cámara pide al mundo.
struct EntornoCamara<'a> {
    s: crate::anim::Sistema,
    modelo: &'a ModeloCamara,
    rot: [i32; 3],
    mov: [i32; 3],
    vel: [i32; 3],
    rapidez: i32,
    en_suelo: bool,
    sonidos: Vec<PideSonido>,
}

impl Entorno for EntornoCamara<'_> {
    fn sistema(&self, n: i32) -> i32 {
        self.s.sistema(n)
    }

    /// `Obj_ApplyAnimMotion`: el avance del fotograma, girado con la cámara.
    fn fotograma(&mut self, a: &Animador) {
        if a.flags & 0x1000 == 0 || a.pose.fotograma < 0 {
            return;
        }
        let Some(f) = crate::enemigo::foto_de(&self.modelo.actor, a) else {
            return;
        };
        if f.avance[1] < 0 {
            self.en_suelo = false;
        }
        let m = rot_yxz(self.rot.map(|r| r >> 16));
        let w = girar(&m, f.avance);
        for k in 0..3 {
            self.mov[k] = self.mov[k].wrapping_add(w[k] << 16);
        }
    }

    fn orden(&mut self, a: &mut Animador, o: &[u32], _rand: &mut Rand) -> Option<u32> {
        let h = o.first().copied().unwrap_or(0);
        let mk = (h >> 16) & 0xFF;
        let w = |i: usize| o.get(i).copied().unwrap_or(0) as i32;
        let banderas = h & 0xFF;
        match h >> 24 {
            2 => {
                let p = PideSonido::de(a, o, self);
                if p.muestra >= 0 {
                    self.sonidos.push(p);
                }
                Some(5)
            }
            // `AnimCmd_SetSpeed`.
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
            // Deja el suelo.
            0x12 => {
                self.en_suelo = false;
                Some(0)
            }
            _ => None,
        }
    }
}

impl CamaraMuerte {
    /// `Player_Die` con la cámara con esqueleto: la cámara (creada con el nivel, `Camera_Create`, que
    /// arranca su primera animación y da un paso de ella) se pone donde el jugador, con su guiñada, y
    /// recibe la animación de muerte: agachado, la 30; por una explosión (`cause` 0x31), la 20; si no,
    /// una de la 10 a la 12 o de la 0 a la 2, a partes iguales.
    pub fn new(modelo: &ModeloCamara, j: &Jugador, e: &Entidad, rand: &mut Rand) -> Self {
        let (pos, guinada, en_suelo) = (e.pos, e.rot[1].0, j.en_suelo);
        let m = &modelo.actor.anim;
        let mut anim = Animador::new(m, m.num_disparadores);
        let mut env = EntornoCamara {
            s: crate::anim::Sistema {
                id_modelo: modelo.actor.id,
                ..Default::default()
            },
            modelo,
            rot: [0, guinada, 0],
            mov: [0; 3],
            vel: [0; 3],
            rapidez: 0,
            en_suelo,
            sonidos: Vec::new(),
        };
        if anim.poner(m, i32::from(m.primera), true, 0) {
            anim.avanzar(m, &mut env, rand);
        }
        anim.flags = BANDERAS;
        let n = if j.agachado {
            30
        } else if j.causa == crate::enemigo::tipo::EXPLOSION {
            20
        } else if rand.hasta(100) < 50 {
            rand.hasta(3) + 10
        } else {
            rand.hasta(3)
        };
        if let Some(v) = anim.vars.get_mut(VAR_MUERTE) {
            *v = n;
        }
        let p = [pos.x.0 >> 16, pos.y.0 >> 16, pos.z.0 >> 16];
        // `Camera_ResetOffsets`, con el ojo a la altura del jugador.
        let ojo = [0, j.ojo << 16, 0];
        let mira = [0, ((ojo[1] >> 16) + 2) << 16, 0xC8 << 16];
        Self {
            anim,
            pos,
            segura: pos,
            rot: [0, guinada, 0],
            vel: [0; 3],
            rapidez: 0,
            mov: [0; 3],
            en_suelo,
            suelo_y: pos.y.0,
            ojo,
            mira,
            meta_ojo: ojo,
            meta_mira: mira,
            vista_ojo: [p[0], p[1] + (ojo[1] >> 16), p[2]],
            vista_mira: [p[0], p[1] + (mira[1] >> 16), p[2] + 0xC8],
            sonidos: Vec::new(),
        }
    }

    /// Si su animación de muerte ha acabado (vuelve a esperar con la variable 2 a −1).
    pub fn acabada(&self) -> bool {
        self.anim.vars.get(VAR_MUERTE) == Some(&-1)
    }

    /// Un paso (`Camera_Update` y `Obj_Move` de la cámara): su programa, el ojo y la mirada desde su
    /// articulación de cámara y su movimiento.
    pub fn paso(&mut self, esc: &Escenario, modelo: &ModeloCamara, rand: &mut Rand) {
        let m = &modelo.actor.anim;
        let mut env = EntornoCamara {
            s: crate::anim::Sistema {
                id_modelo: modelo.actor.id,
                mision: esc.mision,
                nivel: esc.nivel,
                ..Default::default()
            },
            modelo,
            rot: self.rot,
            mov: self.mov,
            vel: self.vel,
            rapidez: self.rapidez,
            en_suelo: self.en_suelo,
            sonidos: Vec::new(),
        };
        self.anim.disparadores(m, &mut env, rand);
        self.anim.avanzar(m, &mut env, rand);
        self.anim.estado = 0;
        self.anim.peticion = 0;
        self.mov = env.mov;
        self.vel = env.vel;
        self.rapidez = env.rapidez;
        self.en_suelo = env.en_suelo;
        self.sonidos.extend(env.sonidos);
        // `Camera_FromAnim`: las metas en su articulación de cámara.
        if let Some(f) = crate::enemigo::foto_de(&modelo.actor, &self.anim)
            && let Some(j) = f.junta(modelo.junta)
        {
            self.meta_ojo = j.pos.map(|c| i32::from(c) << 16);
            if let Some(p) = f.punto(modelo.junta, modelo.puntos[0]) {
                self.meta_mira = p.map(|c| c << 16);
            }
        }
        // `Camera_StepOffsets`.
        for k in 0..3 {
            self.ojo[k] += (self.meta_ojo[k] - self.ojo[k]) >> DESPLAZAMIENTO;
            self.mira[k] += (self.meta_mira[k] - self.mira[k]) >> DESPLAZAMIENTO;
        }
        // `Camera_UpdateLookAt` y `Camera_Follow`: girados con la cámara, el ojo sin bajar de 0x55 sobre
        // el suelo.
        let mt = rot_yxz(self.rot.map(|r| r >> 16));
        let p = [self.pos.x.0 >> 16, self.pos.y.0 >> 16, self.pos.z.0 >> 16];
        let al_mundo = |v: [i32; 3]| {
            let w = girar(&mt, v.map(|c| (c >> 16) as i16));
            [p[0] + w[0], p[1] + w[1], p[2] + w[2]]
        };
        self.vista_ojo = al_mundo(self.ojo);
        if (self.suelo_y >> 16) - self.vista_ojo[1] < OJO_MIN {
            self.vista_ojo[1] = (self.suelo_y >> 16) - OJO_MIN;
        }
        self.vista_mira = al_mundo(self.mira);
        self.mover(esc, modelo);
    }

    /// `Obj_Move` de la cámara: su giro y el de la pose, la velocidad en sus ejes, el avance de la
    /// pose, las paredes y el suelo; al aterrizar se para (`Obj_StopOnHit`).
    fn mover(&mut self, esc: &Escenario, modelo: &ModeloCamara) {
        let antes_en_suelo = self.en_suelo;
        if let Some(f) = crate::enemigo::foto_de(&modelo.actor, &self.anim) {
            for k in 0..3 {
                self.rot[k] = self.rot[k].wrapping_add(i32::from(f.giro[k]) << 16) & 0xFFF_0000;
            }
        }
        self.vel[2] = self.rapidez;
        if !self.en_suelo {
            self.vel[1] = (self.vel[1] + GRAVEDAD).min(CAIDA_MAX);
        }
        let m = rot_yxz(self.rot.map(|r| r >> 16));
        let mv = girar(&m, self.vel.map(|x| (x >> 12) as i16));
        self.pos.x = Fx(self
            .pos
            .x
            .0
            .wrapping_add(mv[0] << 12)
            .wrapping_add(self.mov[0]));
        self.pos.y = Fx(self
            .pos
            .y
            .0
            .wrapping_add(mv[1] << 12)
            .wrapping_add(self.mov[1]));
        self.pos.z = Fx(self
            .pos
            .z
            .0
            .wrapping_add(mv[2] << 12)
            .wrapping_add(self.mov[2]));
        let mv = mv.map(|x| x >> 4);
        let dv = [
            (self.pos.x.0 >> 16) - (self.segura.x.0 >> 16),
            (self.pos.y.0 >> 16) - (self.segura.y.0 >> 16),
            (self.pos.z.0 >> 16) - (self.segura.z.0 >> 16),
        ]
        .map(|x| i32::from(x as i16));
        let r = deslizar(
            esc,
            &mut self.pos,
            self.segura,
            dv,
            crate::jugador::RADIO,
            crate::jugador::ALTURA,
        );
        if r.planos > 0 {
            if dv[1] > 0x800 && mv[1] < 0 && self.vel[1] > 0 {
                self.vel[1] = 0;
                self.pos.y = self.segura.y;
            }
            self.vel[0] = 0;
            self.vel[2] = 0;
        }
        match suelo(esc, self.pos) {
            None => {
                self.pos = self.segura;
                if !antes_en_suelo {
                    self.pos.y = Fx(self.suelo_y);
                }
                self.en_suelo = true;
            }
            Some(s) => {
                let h = s.altura;
                let d = (self.pos.y.0 >> 16) - h;
                self.suelo_y = h << 16;
                if self.en_suelo {
                    if d >= -0x20 {
                        self.pos.y = Fx::ent(h);
                    } else {
                        self.en_suelo = false;
                    }
                } else if !(d < 0 && d.abs() > mv[1].min(0x30) + 0x10) {
                    self.pos.y = Fx::ent(h);
                    self.vel[1] = 0;
                    self.en_suelo = true;
                    self.rapidez = 0;
                    self.anim.estado |= ST_TOPA;
                }
            }
        }
        self.mov = [0; 3];
        self.segura = self.pos;
    }
}
