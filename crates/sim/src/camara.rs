//! La cámara de la muerte (`Player_Die`, `Camera_Update` en `CAM_ANIM`, `Player_UpdateDead`). Al morir,
//! el objeto cámara, con su propio modelo con esqueleto (`MODEL_CAMERA`), pasa al modo animado: su
//! programa, que hasta entonces espera mirando su variable 2, arranca la animación de muerte que le da
//! esa variable (agachado, por una explosión o una al azar), se mueve con ella y con la gravedad, y al
//! acabar vuelve a esperar con la variable a −1, que es cuando empieza el fundido a negro. El ojo, lo
//! que mira y el punto de al lado (que fija el alabeo de la vista) salen de su articulación de cámara
//! (`throwJoint`) y se acercan a ellos poco a poco (`Camera_StepOffsets` con `offShift` 3).

use serde::{Deserialize, Serialize};

use crate::anim::{Animador, Entorno, PideSonido};
use crate::entidad::Entidad;
use crate::escenario::{Escenario, ModeloCamara};
use crate::fijo::{Fx, Vec3Fx};
use crate::gte::{Matriz, aplicar_giro, girar, rot_yxz};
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

/// La matriz de la vista (`CamXform.m`): filas derecha, «arriba» (hacia abajo en la pantalla) × 5/8 y
/// adelante, al doble, en 4.12; y su traslación, el ojo girado y con el signo cambiado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vista {
    pub m: crate::gte::Matriz,
    pub t: [i32; 3],
}

impl Vista {
    /// Lo que encogen la derecha y la vertical respecto a la mirada: el largo de la fila de la derecha entre el de
    /// la de adelante (1 si el punto de al lado queda perpendicular a la mirada; la mirada sale de
    /// `VectorNormal`, a 4096 con su error). Es lo que se achica todo en la pantalla.
    pub fn escala(&self) -> f32 {
        let largo = |f: [i32; 3]| f.map(|c| c as f32 * c as f32).iter().sum::<f32>().sqrt();
        let d = largo(self.m[2]);
        if d == 0.0 { 0.0 } else { largo(self.m[0]) / d }
    }
}

/// `OuterProduct12` de libgte: `a × b >> 12` por la orden `OP` de la GTE (`a` en la diagonal de la
/// matriz de giro y `b` en IR, de 16 bits; el resultado de IR, saturado a 16 bits).
fn exterior12(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    let (d, ir) = (
        a.map(|c| i64::from(c as i16)),
        b.map(|c| i64::from(c as i16)),
    );
    [
        ir[2] * d[1] - ir[1] * d[2],
        ir[0] * d[2] - ir[2] * d[0],
        ir[1] * d[0] - ir[0] * d[1],
    ]
    .map(|x| (x >> 12).clamp(-0x8000, 0x7FFF) as i32)
}

/// `Camera_BuildMatrix` (camera.c:705): la matriz de la vista desde el ojo, el punto que mira y el de al
/// lado (en unidades). La mirada y la dirección al punto de al lado se normalizan (`VectorNormal`); la
/// vertical es su producto (`OuterProduct12`) y la derecha, el de la vertical y la mirada, y esas dos
/// **no** se normalizan: si el punto de al lado no queda perpendicular a la mirada, encogen. Las filas
/// van al doble y la vertical a 5/8 de eso (los píxeles de 512 × 240 son más altos que anchos), en los
/// 16 bits de `MATRIX`.
pub fn matriz_vista(ojo: [i32; 3], mira: [i32; 3], lado: [i32; 3]) -> Vista {
    let d: [i32; 3] = std::array::from_fn(|k| mira[k].wrapping_sub(ojo[k]));
    let e: [i32; 3] = std::array::from_fn(|k| lado[k].wrapping_sub(ojo[k]));
    let en = crate::trig::vector_normal(e).0;
    let dn = crate::trig::vector_normal(d).0;
    let up = exterior12(dn, en);
    let r = exterior12(up, dn);
    let s16 = |x: i32| i32::from(x as i16);
    let m = [
        r.map(|c| s16(c * 2)),
        up.map(|c| s16((c * 5 / 8) << 1)),
        dn.map(|c| s16(c * 2)),
    ];
    let t = crate::gte::aplicar_lv(&m, ojo.map(i32::wrapping_neg));
    Vista { m, t }
}

/// `Camera_FromAnim`: las metas del ojo, la mirada y el punto de al lado (16.16, en el espacio de la cámara) en la
/// articulación de cámara `j` de su modelo: el ojo en ella, y los dos puntos del modelo (`throwPoint`) en sus ejes.
pub fn metas(modelo: &ModeloCamara, j: &crate::escenario::Junta) -> [[i32; 3]; 3] {
    [
        j.pos.map(|c| i32::from(c) << 16),
        j.punto(modelo.puntos[0]).map(|c| c << 16),
        j.punto(modelo.puntos[1]).map(|c| c << 16),
    ]
}

/// La altura del ojo con que la deja `Camera_ResetOffsets` (`eyeHeight`); la de la mirada, 2 más abajo.
const OJO_INICIAL: i32 = -0xF0;

/// `Camera_ResetOffsets`: los desplazamientos (16.16) del ojo, a la altura de partida (−0xF0), de la mirada, 200
/// por delante a −0xEE, y del punto de al lado, 200 a la derecha a la altura del ojo.
pub fn desplazamientos_iniciales() -> [[i32; 3]; 3] {
    const MIRA: i32 = OJO_INICIAL + 2;
    [
        [0, OJO_INICIAL << 16, 0],
        [0, MIRA << 16, 0xC8 << 16],
        [0xC8 << 16, OJO_INICIAL << 16, 0],
    ]
}

/// Los desplazamientos que tiene la cámara en primera persona con el ojo a la altura `ojo` (`eyeHeight`), los de
/// `Camera_ResetOffsets` (al crearla, en cada vida nueva y al bajarse del arma fija) movidos por `Player_Update`
/// (player.c:685-701): en cada cambio de la altura del ojo, el ojo pasa a esa altura (`eyeOff.y = eyeHeight << 16`) y
/// la mirada sube o baja lo mismo (`lookOff.y += d << 16`); el punto de al lado no se mueve. `Player_Die` no los toca:
/// agachado, la cámara de la muerte empieza a la altura del ojo agachado.
pub fn desplazamientos_al_morir(ojo: i32) -> [[i32; 3]; 3] {
    let [mut o, mut m, l] = desplazamientos_iniciales();
    o[1] = ojo << 16;
    m[1] = m[1].wrapping_add(ojo.wrapping_sub(OJO_INICIAL) << 16);
    [o, m, l]
}

/// `Camera_StepOffsets`: el desplazamiento `off` (16.16) se acerca a su meta un octavo de lo que le falta
/// (`>> offShift`, 3 en la cámara de la muerte).
pub fn acercar(off: &mut [i32; 3], meta: [i32; 3]) {
    for k in 0..3 {
        off[k] = off[k].wrapping_add(meta[k].wrapping_sub(off[k]) >> DESPLAZAMIENTO);
    }
}

/// `Camera_UpdateLookAt` y `Camera_Follow` en `CAM_ANIM`: el ojo, la mirada y el punto de al lado (`offs`, 16.16
/// en el espacio de la cámara) en el mundo, en unidades (`animEye`, `look`, `side`): girados y trasladados con la
/// matriz del objeto cámara (`obj->m`: `m` y `t`, la del paso anterior); el ojo, sin bajar de 0x55 sobre su suelo
/// (`floorY`, 16.16).
pub fn vista_animada(m: &Matriz, t: [i32; 3], suelo_y: i32, offs: [[i32; 3]; 3]) -> [[i32; 3]; 3] {
    let al_mundo = |v: [i32; 3]| {
        let w = girar(m, v.map(|c| (c >> 16) as i16));
        [t[0] + w[0], t[1] + w[1], t[2] + w[2]]
    };
    let mut ojo = al_mundo(offs[0]);
    if (suelo_y >> 16) - ojo[1] < OJO_MIN {
        ojo[1] = (suelo_y >> 16) - OJO_MIN;
    }
    [ojo, al_mundo(offs[1]), al_mundo(offs[2])]
}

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
    /// Va encima de un objeto (`RIDE_ON`), hasta el paso siguiente.
    pub sobre: bool,
    pub suelo_y: i32,
    /// Dónde estaba antes de su último movimiento.
    pub previa: Vec3Fx,
    /// Su esfera de límites (la del jugador al morir: `bound`, `boundRadius`): lo que sube su centro
    /// sobre los pies y su radio; y su altura (`height`).
    pub centro_alto: i16,
    pub radio_limites: i32,
    pub altura: i32,
    /// Ojo, mirada y punto de al lado en los ejes de la cámara (`eyeOff`, `lookOff`, `sideOff`, 16.16)
    /// y sus metas.
    pub ojo: [i32; 3],
    pub mira: [i32; 3],
    pub lado: [i32; 3],
    pub meta_ojo: [i32; 3],
    pub meta_mira: [i32; 3],
    pub meta_lado: [i32; 3],
    /// El ojo, el punto que mira y el de al lado en el mundo (`animEye`, `look`, `side`), en unidades.
    pub vista_ojo: [i32; 3],
    pub vista_mira: [i32; 3],
    pub vista_lado: [i32; 3],
    /// Lo que ha pedido sonar su programa en este paso.
    pub sonidos: Vec<PideSonido>,
    /// Si ya ha dado su primer paso: el de `Player_Die` aún se dibuja con la vista en primera persona, que la cámara
    /// calculó antes que el jugador.
    pub animada: bool,
    /// La matriz del objeto cámara (`obj->m`) con que se pone la vista en su primer paso, la que le quedó antes de
    /// `Player_Die`: girada con la cámara de la muerte anterior (sin girar en la primera) y en el ojo en primera
    /// persona. Después, la de su giro y su sitio.
    pub matriz_previa: Option<(Matriz, [i32; 3])>,
    /// La última pose que posó al dibujarse (`Obj_PoseSkeleton` en `Camera_PoseModel`): animación y fotograma. Sin
    /// animación no posa y la pose sigue, también de una muerte a la siguiente (el objeto cámara sobrevive a la vida
    /// nueva); `None`, nunca se ha posado.
    #[serde(default)]
    pub posada: Option<(i16, i16)>,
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
        // `ApplyRotMatrix(&sv, &v)`.
        let w = aplicar_giro(&m, f.avance);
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
    /// `Camera_Create` al cargar el nivel: la animación de la cámara, con la primera de su modelo
    /// puesta y un paso dado (que puede gastar azar). Hasta la muerte no vuelve a moverse.
    pub fn preparar(modelo: &ModeloCamara, rand: &mut Rand) -> Animador {
        let m = &modelo.actor.anim;
        let mut anim = Animador::new(m, m.num_disparadores);
        let mut env = EntornoCamara {
            s: crate::anim::Sistema {
                id_modelo: modelo.actor.id,
                ..Default::default()
            },
            modelo,
            rot: [0; 3],
            mov: [0; 3],
            vel: [0; 3],
            rapidez: 0,
            en_suelo: false,
            sonidos: Vec::new(),
        };
        if m.primera >= 0 && anim.poner(m, i32::from(m.primera), true, 0) {
            anim.avanzar(m, &mut env, rand);
        }
        anim
    }

    /// `Player_Die` con la cámara con esqueleto: la cámara, con la animación `anim` que le dejó
    /// [`CamaraMuerte::preparar`], se pone donde el jugador, con su guiñada, su caja y su suelo, y
    /// recibe la animación de muerte: agachado, la 30; por una explosión (`cause` 0x31), la 20; si no,
    /// una de la 10 a la 12 o de la 0 a la 2, a partes iguales.
    pub fn new(mut anim: Animador, j: &Jugador, e: &Entidad, rand: &mut Rand) -> Self {
        // La guiñada del cuerpo (`cameraObj->rot = obj->rot`, con `rot.x` y `rot.z` a 0), no la de la vista.
        let (pos, guinada, en_suelo) = (e.pos, j.giro.rot[1], j.en_suelo);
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
        // Los desplazamientos de la primera persona, con el ojo a su altura: `Player_Die` no los toca.
        let [ojo, mira, lado] = desplazamientos_al_morir(j.ojo);
        let centro = crate::objetos::limites(j, e);
        Self {
            anim,
            pos,
            segura: pos,
            rot: [0, guinada, 0],
            vel: [0; 3],
            rapidez: 0,
            mov: [0; 3],
            en_suelo,
            sobre: false,
            suelo_y: pos.y.0,
            previa: pos,
            centro_alto: centro[1].wrapping_sub((pos.y.0 >> 16) as i16),
            radio_limites: j.armas.radio_limites,
            altura: j.altura,
            ojo,
            mira,
            lado,
            meta_ojo: ojo,
            meta_mira: mira,
            meta_lado: lado,
            vista_ojo: [p[0], p[1] + (ojo[1] >> 16), p[2]],
            vista_mira: [p[0], p[1] + (mira[1] >> 16), p[2] + 0xC8],
            vista_lado: [p[0] + 0xC8, p[1] - 0xF0, p[2]],
            sonidos: Vec::new(),
            animada: false,
            matriz_previa: Some((
                rot_yxz(j.rot_camara.map(|r| r >> 16)),
                [p[0], p[1] + j.ojo + i32::from(j.temblor), p[2]],
            )),
            posada: j.pose_camara,
        }
    }

    /// Si su animación de muerte ha acabado (vuelve a esperar con la variable 2 a −1).
    pub fn acabada(&self) -> bool {
        self.anim.vars.get(VAR_MUERTE) == Some(&-1)
    }

    /// Un paso (`Camera_Update` y `Obj_Move` de la cámara): su programa, el ojo y la mirada desde su
    /// articulación de cámara, la sacudida de amplitud `sacudida` (la que queda al empezar el paso: 0 si ya no
    /// quedan pasos) y su movimiento.
    pub fn paso(&mut self, esc: &Escenario, modelo: &ModeloCamara, sacudida: i16, rand: &mut Rand) {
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
        // `Camera_FromAnim`: las metas en su articulación de cámara, con la pose del último dibujo
        // (`Camera_PoseModel`), la de antes de avanzar.
        if let Some(j) = self.posada.and_then(|(a, f)| modelo.junta(a, f)) {
            [self.meta_ojo, self.meta_mira, self.meta_lado] = metas(modelo, j);
        }
        self.anim.disparadores(m, &mut env, rand);
        self.anim.avanzar(m, &mut env, rand);
        self.anim.estado = 0;
        self.anim.peticion = 0;
        // `Camera_PoseModel` al dibujarla: posa el fotograma en que queda, si tiene animación.
        if self.anim.pose.anim >= 0 {
            self.posada = Some((self.anim.pose.anim, self.anim.pose.fotograma));
        }
        self.mov = env.mov;
        self.vel = env.vel;
        self.rapidez = env.rapidez;
        self.en_suelo = env.en_suelo;
        self.sonidos.extend(env.sonidos);
        // `Camera_StepOffsets`.
        acercar(&mut self.ojo, self.meta_ojo);
        acercar(&mut self.mira, self.meta_mira);
        acercar(&mut self.lado, self.meta_lado);
        let (mt, t) = self.matriz_previa.take().unwrap_or_else(|| {
            let p = [self.pos.x.0, self.pos.y.0, self.pos.z.0];
            (rot_yxz(self.rot.map(|r| r >> 16)), p.map(|c| c >> 16))
        });
        [self.vista_ojo, self.vista_mira, self.vista_lado] =
            vista_animada(&mt, t, self.suelo_y, [self.ojo, self.mira, self.lado]);
        self.animada = true;
        // La sacudida, al acabar `Camera_Update`: antes de que `Obj_Move` mueva la cámara (y la pose en el suelo).
        self.temblar(sacudida);
        self.mover(esc, modelo);
    }

    /// La sacudida de la cámara en este paso (`Camera_Update` en `CAM_ANIM`): sube o baja la cámara
    /// (el objeto que cae, antes de moverse), lo que mira y el punto de al lado; el ojo no.
    fn temblar(&mut self, t: i16) {
        let t = i32::from(t);
        self.pos.y = Fx(self.pos.y.0.wrapping_add(t << 16));
        self.vista_mira[1] += t;
        self.vista_lado[1] += t;
    }

    /// `Obj_Touches` de la cámara con la caja de un objeto (`Obj_Collide` sin forzar): se posa encima
    /// o se le saca de los lados. Su resultado no la para.
    pub fn tocar_caja(&mut self, caja: &crate::objetos::Caja) {
        use crate::objetos::{Movil, chocar_movil, unidades};
        // La velocidad del paso (el avance dos veces, `speed + vel.z`), girada con la cámara; parada,
        // lo que se ha movido.
        let mut vel = [
            self.vel[0] >> 16,
            self.vel[1] >> 16,
            self.rapidez.wrapping_add(self.vel[2]) >> 16,
        ]
        .map(|v| v as i16);
        if vel == [0; 3] {
            let (p, q) = (unidades(self.pos), unidades(self.previa));
            vel = std::array::from_fn(|k| p[k].wrapping_sub(q[k]));
        } else {
            let m = rot_yxz(self.rot.map(|r| r >> 16));
            vel = girar(&m, vel).map(|v| v.clamp(-0x8000, 0x7FFF) as i16);
        }
        let mut c = unidades(self.pos);
        c[1] = c[1].wrapping_add(self.centro_alto);
        let mut m = Movil {
            pos: self.pos,
            centro: c,
            radio_limites: self.radio_limites,
            radio_pared: crate::objetos::RADIO_PARED,
            altura: self.altura,
            vel,
            vel_y: self.vel[1],
            en_suelo: self.en_suelo,
            sobre: self.sobre,
        };
        let t = chocar_movil(caja, &mut m);
        self.pos = m.pos;
        self.vel[1] = m.vel_y;
        self.en_suelo = m.en_suelo;
        self.sobre = m.sobre;
        self.mov[1] = self.mov[1].wrapping_add(t.subida);
    }

    /// `Obj_Move` de la cámara: su giro y el de la pose, la velocidad en sus ejes, el avance de la
    /// pose, las paredes y el suelo; al aterrizar se para (`Obj_StopOnHit`).
    fn mover(&mut self, esc: &Escenario, modelo: &ModeloCamara) {
        let antes_en_suelo = self.en_suelo;
        self.previa = self.pos;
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
        // Con el radio y la altura del jugador al morir (`Player_Die` copia `radius` y `height`): agachado, la baja.
        let r = deslizar(
            esc,
            &mut self.pos,
            self.segura,
            dv,
            crate::jugador::RADIO,
            self.altura,
        );
        if r.planos > 0 {
            if dv[1] > 0x800 && mv[1] < 0 && self.vel[1] > 0 {
                self.vel[1] = 0;
                self.pos.y = self.segura.y;
            }
            self.vel[0] = 0;
            self.vel[2] = 0;
        }
        // Encima de un objeto no mira el suelo (`RIDE_ON`).
        let bajo = (!self.sobre).then(|| suelo(esc, self.pos));
        match bajo {
            None => {}
            Some(None) => {
                self.pos = self.segura;
                if !antes_en_suelo {
                    self.pos.y = Fx(self.suelo_y);
                }
                self.en_suelo = true;
            }
            Some(Some(s)) => {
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
        // `Obj_UpdateAll`: lo de ir encima vale hasta aquí; el choque lo vuelve a poner.
        self.sobre = false;
    }
}
