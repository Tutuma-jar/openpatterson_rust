//! Los soldados y los perros (`enemy.c`, `enemy_attach.c`, `ai_sight.c`; `Ai_Step` y compañía de
//! `anim.c`; las órdenes de IA de `anim_cmd.c`; `docs/motor/ia.md` y `enemigos.md` del decomp).
//!
//! El cerebro de un soldado no está en C: está en los programas de animación de su modelo, que deciden
//! cuándo cubrirse, avanzar, disparar o caer. Aquí está lo que esos programas piden al motor: las
//! variables de sistema, la percepción (orden 46, [`puede_ver`]), las cinco conductas de movimiento
//! (orden 47 y [`Enemigo::paso_ia`]), los puntos de la escena y las rutas, el control de fuego
//! (`Enemy_Fire`), el daño (`Enemy_OnDamage`) y el movimiento del cuerpo (`Obj_Move` con el avance de la
//! pose, `Obj_ApplyAnimMotion`).
//!
//! Los objetos que el programa guarda en sus variables (el blanco, el más cercano de un tipo) van como
//! [`referencia`] de su entidad; los puntos (el destino del guion, el de la alerta), como [`META`] y
//! [`ALERTA`].

use serde::{Deserialize, Serialize};

use crate::acople::{self, Acople, att, orden};
use crate::anim::{self, Animador, Entorno, sys};
use crate::entidad::Handle;
use crate::escenario::{ArmaEnemigo, ClaseActor, Escenario, Foto, ModeloActor};
use crate::fijo::{Fx, Vec3Fx};
use crate::gte::{Matriz, aplicar_giro, girar, lanzamiento, rot_yxz};
use crate::paredes::{Choque, Sonda, deslizar_ia};
use crate::proyectil::{self, Clase, Proyectil, Tirador};
use crate::rand::Rand;
use crate::rayo;
use crate::suelo::suelo;
use crate::trig::ratan2;

/// Tipos de objeto (`TYPE_*`).
pub mod tipo {
    pub const JUGADOR: i32 = 1;
    pub const EXPLOSION: i32 = 0x31;
    pub const COHETE: i32 = 0x13F1;
    pub const GRANADA: i32 = 0x13F3;
    pub const BALA_ENEMIGA: i32 = 0x13F4;
    pub const BALA: i32 = 0x13F6;
    pub const PERDIGON: i32 = 0x13F7;
    pub const SOLDADO: i32 = 0x1402;
    pub const PERRO: i32 = 0x1405;
}

/// Bits de `Obj.flags` (`OBJ_*`).
pub mod obj {
    pub const ACTOR: u32 = 0x4;
    pub const CHOCA: u32 = 0x8;
    pub const ENEMIGO: u32 = 0x10;
    pub const GRAVEDAD: u32 = 0x20;
    pub const PERRO: u32 = 0x40;
    pub const MOVIMIENTO_POSE: u32 = 0x1000;
    pub const BORRAR_FUERA: u32 = 0x8000;
    pub const BORRADO: u32 = 0x8_0000;
    pub const ROTO: u32 = 0x10_0000;
    pub const NO_DIBUJAR_FUERA: u32 = 0x100_0000;
    pub const NO_POSAR_FUERA: u32 = 0x200_0000;
    pub const ACIERTO_CONTADO: u32 = 0x1000_0000;
    pub const MUERTO: u32 = 0x2000_0000;
}

/// Bits de `Obj.flags2` (`OBJ2_*`).
pub mod obj2 {
    pub const EN_PUNTO: u32 = 0x80;
    pub const SEMITRANSPARENTE: u32 = 0x400;
    pub const AGACHADO: u32 = 0x800;
    pub const CUENTA_BAJA: u32 = 0x8000;
    pub const DESARMA: u32 = 0x2_0000;
    pub const CEDE_HUECO: u32 = 0x4_0000;
    pub const PARA_EN_BORDE: u32 = 0x20_0000;
}

/// Bits de `Obj.state` de los personajes (`ST_*`), además de los de [`anim::st`].
pub mod st {
    pub const DEJA_SUELO: u32 = 0x1;
    pub const TOPA: u32 = 0x2;
    pub const SIN_BLANCO: u32 = 0x10;
    pub const GOLPE_DETRAS: u32 = 0x20;
    pub const GOLPE_DELANTE: u32 = 0x40;
    pub const MURIO: u32 = 0x4000;
    pub const PARED: u32 = 0x8000;
    pub const EN_PUNTO: u32 = 0x40_0000;
    pub const RUTA_INICIO: u32 = 0x80_0000;
    pub const RUTA_FIN: u32 = 0x100_0000;
    pub const BORDE: u32 = 0x8000_0000;
}

/// Bits de `Obj.request` de los personajes (`REQ_*`).
pub mod req {
    pub const FIN_RAFAGA: u32 = 0x1;
    pub const PARED: u32 = 0x2;
    /// Es el más cercano de tres o más a una granada que rueda (`REQ_GRENADE_DIVE`).
    pub const GRANADA_TIRARSE: u32 = 0x20;
    /// Hay una granada cerca (`REQ_GRENADE_NEAR`).
    pub const GRANADA_CERCA: u32 = 0x40;
    /// La tiene a mano (`REQ_GRENADE_GRAB`).
    pub const GRANADA_COGER: u32 = 0x80;
    pub const ALARMA: u32 = 0x100;
    pub const META: u32 = 0x8000;
    pub const ALERTADO: u32 = 0x1_0000;
}

/// Conductas de la IA (`AI_*`).
pub mod ai {
    pub const PERSEGUIR: i32 = 0x1;
    pub const RUTA: i32 = 0x2;
    pub const PAREDES: i32 = 0x4;
    pub const SIN_USO: i32 = 0x400;
    pub const PUNTO_ESCENA: i32 = 0x800;
    pub const PUNTO: i32 = 0x1000;
    pub const HUIR: i32 = 0x4000;
    /// Las que mueven (`AI_MOVES`): se excluyen entre sí.
    pub const MUEVEN: i32 = 0x5C03;
}

/// Bits de `AiBlock.status` (`AIS_*`).
pub mod ais {
    pub const GIRA_MAS: i32 = 0x1;
    pub const GIRA_MENOS: i32 = 0x2;
    pub const PARED_DELANTE: i32 = 0x4;
    pub const PARED_LADO1: i32 = 0x8;
    pub const PARED_LADO2: i32 = 0x10;
    pub const GIRO_OBJETO: i32 = 0x20;
}

/// Consultas de la orden 46 y la 31 (`QRY_*`).
mod qry {
    pub const VIDA: i32 = 1;
    pub const ALTURA: i32 = 3;
    pub const FUERA: i32 = 4;
    pub const SIN_TOQUES: i32 = 5;
    pub const INVULNERABLE: i32 = 6;
    pub const OBJETO: i32 = 8;
    pub const DIST: i32 = 9;
    pub const DIST_ARG: i32 = 10;
    pub const VE_CERCA: i32 = 11;
    pub const ANGULO: i32 = 12;
    pub const YO: i32 = 13;
    pub const ANIM: i32 = 14;
    pub const EN_LA_MIRA: i32 = 15;
    pub const VE: i32 = 16;
    pub const OYE: i32 = 17;
    pub const VE_SIN_OBJETOS: i32 = 18;
    pub const RADIO_LIMITES: i32 = 19;
    pub const RADIO: i32 = 20;
}

/// Datos de un punto de la escena (órdenes 52 y 53, `POINT_*`).
mod punto {
    pub const VAR: i32 = 1;
    pub const ID: i32 = 2;
    pub const PARAM: i32 = 3;
    pub const CLASE: i32 = 4;
    pub const LADO: i32 = 5;
    pub const USUARIO: i32 = 6;
    pub const COBERTURA: i32 = 7;
}

/// Variables con uso fijo en los soldados (`VAR_*`, `EVAR_*`).
pub mod evar {
    pub const ALCANCE_LEJOS: i32 = 5;
    pub const ALCANCE_MEDIO: i32 = 6;
    pub const ALCANCE_CERCA: i32 = 7;
    pub const PUNTERIA: i32 = 8;
    pub const PIEZA: i32 = 0xC;
    pub const VIDA: i32 = 0xD;
    pub const ARMA: i32 = 0xF;
    pub const GUINADA: i32 = 0x13;
    pub const FUEGO: i32 = 0x16;
    pub const HERIDO_POR: i32 = 0x18;
    pub const ACOPLE: i32 = 0x1A;
    pub const ACOPLE_ARG: i32 = 0x1B;
    pub const EFECTO: i32 = 0x1C;
}

/// El rumbo del perro mientras corre su programa (`DVAR_YAW`).
pub const DVAR_GUINADA: i32 = 0xE;
/// El efecto de un impacto en el perro (`DVAR_HIT_FX`).
pub const DVAR_EFECTO: i32 = 0x13;

/// Modos de fuego (`EFIRE_*`).
pub mod efire {
    pub const NADA: i32 = 0;
    pub const RAFAGAS: i32 = 1;
    pub const UNA: i32 = 2;
    pub const DELANTE: i32 = 3;
    pub const CUALQUIER_ANGULO: i32 = 4;
}

/// Modos de ruta (`PATH_*`).
mod ruta {
    pub const ADELANTE: i32 = 0;
    pub const ATRAS: i32 = 1;
    pub const IDA_Y_VUELTA: i32 = 2;
}

/// Disparadores por canal de un soldado (`Obj_Create(…, 0x28, …)`) y de un perro (0x14).
pub const DISPARADORES: usize = 0x28;
pub const DISPARADORES_PERRO: usize = 0x14;
/// Articulación del ojo (`AiBlock.eyeJoint`).
pub const ARTICULACION_OJO: u16 = 0xD;
/// El punto de destino del propio objeto (`SYS_GOAL`, `&obj->goal`) y el de la última alerta
/// (`SYS_ALERT_POS`, `&g_AlertQueue.pos`) como valor de variable.
pub const META: i32 = 0x7F00_0001;
pub const ALERTA: i32 = 0x7F00_0002;
/// Cascos: un tiro en la cabeza los hace saltar y el soldado sobrevive (`MODEL_HELMET`).
pub const CASCOS: [u32; 2] = [0x8A52_2920, 0xAA17_14FE];
/// La articulación del ojo, el punto que da su cara (`Ai_CanSee`) y la mano del arma y la de la granada
/// (`Enemy_Create`).
const OJO: i32 = 0xD;
const DELANTE_DEL_OJO: [i16; 3] = [-100, 0, 15];
const MANO: i32 = 0x15;
pub(crate) const MANO_GRANADA: i32 = 0x11;
/// Los recogibles que un soldado suelta a sus pies y no donde cae su arma (`Pickup_Drop`): botiquines,
/// cantimplora y mensajes.
const A_LOS_PIES: [u32; 6] = [
    0x37C8_2DE4,
    0x08E3_4FAC,
    0x25C5_0BD4,
    0x933_987E0,
    0x6C8F_8AA8,
    0x9659_3A51,
];

/// Los acoples de un soldado (`Enemy_InitAttachments` y lo que sigue en `Enemy_Create`): el arma en la
/// mano (con el modelo de la entidad aunque no esté en `g_EnemyWeapons`), desplazada según su ranura; lo
/// de la cabeza, si lleva; y la granada, oculta hasta que la saque.
fn acoples(d: &crate::escenario::DefSoldado) -> Vec<Acople> {
    let mut a = Acople::new(d.modelo_arma);
    a.flags = att::VISTO | att::SUELTA;
    a.junta = MANO;
    a.offset = match d.arma {
        0 => [0xF, 0, 0xF],
        2 => [0, 0, 0x32],
        1 | 3 => [5, 0, 0x19],
        _ => [0; 3],
    };
    let mut c = Acople::new(d.cabeza.unwrap_or(0));
    c.junta = OJO;
    c.offset = [-7, 1, 0x24];
    c.flags = if d.cabeza.is_some() {
        att::VISTO
    } else {
        att::USADO
    };
    let mut g = Acople::new(if d.granada { acople::MODELO_GRANADA } else { 0 });
    g.junta = MANO_GRANADA;
    vec![a, c, g]
}
/// Con la ayuda al apuntar (`g_LevelParams.autoAim`, la opción `p1AutoAim`, puesta de serie: cd.c:740,
/// enemy.c:505-507, dog.c:122-125), los soldados y los perros se crean con las piezas de choque al doble de
/// radio (`RENDER_WIDE_PARTS`: `radius` y `baseRadius` × 2; [`Enemigo::ancho`]). El original dobla también `radiusSq`, que solo vale así hasta la
/// primera animación del canal 0, que lo rehace con el radio (`Obj_SetPartKinds`); aquí esa animación
/// arranca al crearlo, así que las balas los ven siempre con el radio doble.
const PIEZAS_ANCHAS: i32 = 2;

/// Gravedad y caída máxima (`Obj_Move`).
const GRAVEDAD: i32 = 0x2_0000;
const CAIDA_MAX: i32 = 0x4B_0000;
/// Salud por debajo de la cual el soldado muere (`Enemy_OnDamage`), en %.
const VIDA_MINIMA: i32 = 10;
/// Vida de una bala de soldado (`Bullet_Create`: 0xF) y del cohete (`Rocket_Create` · 2).
const VIDA_BALA: u16 = 0xF;
const VIDA_COHETE: u16 = 0x1E * 2;
const DANO_COHETE: i32 = 0x1E_0000;

/// Un objeto como valor de variable: su entidad (negativo, para no confundirse con un número).
pub fn referencia(h: Handle) -> i32 {
    (0x8000_0000 | (u32::from(h.generacion & 0x7FFF) << 16) | u32::from(h.indice)) as i32
}

/// La entidad de un valor de variable hecho con [`referencia`].
pub fn de_referencia(v: i32) -> Option<Handle> {
    if v >= 0 || v == -1 {
        return None;
    }
    let v = v as u32;
    Some(Handle {
        indice: (v & 0xFFFF) as u16,
        generacion: ((v >> 16) & 0x7FFF) as u16,
    })
}

/// La longitud aproximada de un vector de 16 bits (`Vec_ApproxLen`, `inl_Dist`): la mayor componente
/// más un cuarto de las otras dos.
pub fn aprox(v: [i32; 3]) -> i32 {
    let mut c = v.map(|x| i32::from(x as i16).abs());
    c.sort_unstable();
    c[2] + ((c[0] + c[1]) >> 2)
}

/// La diferencia de dos posiciones (16.16) en unidades, restando antes de desplazar (`(a − b) >> 16`).
fn resta_pos(a: Vec3Fx, b: Vec3Fx) -> [i32; 3] {
    [
        a.x.0.wrapping_sub(b.x.0) >> 16,
        a.y.0.wrapping_sub(b.y.0) >> 16,
        a.z.0.wrapping_sub(b.z.0) >> 16,
    ]
}

/// `Obj_DistXZ` entre dos posiciones (16.16): |dx| + |dz| − la menor / 2, en unidades.
pub fn distancia_xz(a: Vec3Fx, b: Vec3Fx) -> i32 {
    let dx = b.x.0.wrapping_sub(a.x.0).wrapping_abs();
    let dz = b.z.0.wrapping_sub(a.z.0).wrapping_abs();
    (dx >> 16) + (dz >> 16) - (dx.min(dz) >> 17)
}

/// Un ángulo de 16 bits a ±media vuelta (`Angle_Wrap`).
pub fn envolver(a: i32) -> i32 {
    let mut a = i32::from(a as i16);
    while a < -0x800 {
        a += 0x1000;
    }
    while a > 0x800 {
        a -= 0x1000;
    }
    a
}

fn unidades(p: Vec3Fx) -> [i32; 3] {
    [p.x.0 >> 16, p.y.0 >> 16, p.z.0 >> 16]
}

/// La velocidad del paso con que `Obj_Collide` mueve a un personaje contra la caja de un objeto (`animStep` más la
/// suya; el avance dos veces, `speed + vel.z`), girada con su matriz (`gte_SetRotMatrix(&obj->m)`,
/// obj_collide.c:466-467); parado, lo que se ha movido.
fn velocidad_del_paso(c: &Cuerpo) -> [i16; 3] {
    let vel = [
        c.paso_pose[0] + (c.vel[0] >> 16),
        c.paso_pose[1] + (c.vel[1] >> 16),
        c.paso_pose[2] + (c.rapidez.wrapping_add(c.vel[2]) >> 16),
    ]
    .map(|v| v as i16);
    if vel == [0; 3] {
        let (p, q) = (unidades(c.pos), unidades(c.previa));
        std::array::from_fn(|k| (p[k] - q[k]) as i16)
    } else {
        let m = rot_yxz(angulos(c.rot_matriz));
        girar(&m, vel).map(|v| v.clamp(-0x8000, 0x7FFF) as i16)
    }
}

/// El rumbo con que `Enemy_OnTouch` (`AI_WALLS`) pone a un personaje paralelo a la cara `normal` de la caja de un
/// objeto en `caja`: hacia el lado del objeto respecto a donde mira (`gte_op12` del eje z de su matriz, `obj->m`,
/// con el vector al objeto, enemy_attach.c:752-758), o al revés si tiene pared por ese lado. Si solo se posó, el
/// original lee una normal sin escribir; aquí, la nula.
fn rumbo_junto_a(c: &Cuerpo, caja: [i16; 3], normal: [i16; 3]) -> i32 {
    let m = rot_yxz(angulos(c.rot_matriz));
    let a = [m[0][2], m[2][2]];
    let p = unidades(c.pos);
    let b = [i32::from(caja[0]) - p[0], i32::from(caja[2]) - p[2]];
    let lado = (a[1] * b[0] - a[0] * b[1]) >> 12;
    let n = normal.map(i32::from);
    let ang = ratan2(n[0], n[2]);
    if lado < 0 {
        if c.ia.estado & ais::PARED_LADO2 != 0 {
            ang + 0x400
        } else {
            ang - 0x400
        }
    } else if c.ia.estado & ais::PARED_LADO1 != 0 {
        ang - 0x400
    } else {
        ang + 0x400
    }
}

/// Dónde está en el mundo el centro de la pieza de golpe `k` con la pose de ahora (`ObjPart.pos`).
fn centro_pieza(
    esc: &Escenario,
    modelo: u32,
    pose: &crate::anim::Pose,
    c: &Cuerpo,
    k: i32,
) -> Option<[i32; 3]> {
    let centro = *esc
        .golpe(modelo)?
        .centros
        .get(usize::try_from(pose.anim).ok()?)?
        .get(usize::try_from(pose.fotograma).ok()?)?
        .get(usize::try_from(k).ok()?)?;
    let w = girar(&rot_yxz(c.rot.map(|r| r >> 16)), centro);
    let p = unidades(c.pos);
    Some(std::array::from_fn(|i| p[i] + w[i]))
}

fn resta(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}

/// `rot` (16.16) a `>> 16` por eje.
fn angulos(rot: [i32; 3]) -> [i32; 3] {
    rot.map(|r| r >> 16)
}

/// El producto vectorial en y de dos vectores en planta (`gte_op12`, MAC2 con el desplazamiento de
/// 12): `(a.z·b.x − a.x·b.z) >> 12`.
fn cruz_y(a: [i32; 3], b: [i32; 3]) -> i32 {
    ((i64::from(a[2] as i16) * i64::from(b[0] as i16)
        - i64::from(a[0] as i16) * i64::from(b[2] as i16))
        >> 12) as i32
}

/// El producto escalar sin desplazar (`inl_DotRow`: MAC1 de `rtir` con `sf` 0, en 32 bits).
pub fn punto(a: [i32; 3], b: [i32; 3]) -> i32 {
    (0..3)
        .map(|k| i64::from(a[k] as i16) * i64::from(b[k] as i16))
        .sum::<i64>() as i32
}

/// El producto escalar con una dirección unitaria en 4.12 (`inl_DotSV`): [`punto`] `>> 12`.
pub fn punto_sv(a: [i32; 3], b: [i32; 3]) -> i32 {
    punto(a, b) >> 12
}

/// El bloque de IA (`AiBlock`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Ia {
    /// Conductas en marcha (`AI_*`) y estado del paso (`AIS_*`).
    pub modos: i32,
    pub estado: i32,
    /// El objeto perseguido (una [`referencia`]), el giro por paso y la distancia de frenado.
    pub objetivo: i32,
    pub giro: i32,
    pub lenta: i32,
    /// Variables donde dejar la distancia que falta (`chaseVar`, `pointDistVar`, `goalDistVar`).
    pub var_persecucion: i32,
    pub var_punto: i32,
    pub var_meta: i32,
    /// El punto de `AI_POINT` ([`META`] o [`ALERTA`]) y la distancia de llegada.
    pub punto_meta: i32,
    pub llegada: i32,
    /// El punto de la escena de `AI_SCENE_POINT` y el que ocupa (−1, ninguno).
    pub punto: i32,
    pub ocupado: i32,
    pub aproximacion: bool,
    pub aprox: [i32; 2],
    pub destino: [i32; 3],
    /// La ruta, su modo, el sentido y el punto por el que va.
    pub camino: i32,
    pub modo_camino: i32,
    pub paso_camino: i32,
    pub waypoint: i32,
    pub rapidez: i32,
    pub crucero: i32,
    /// Los radios de crucero del objeto (los que devuelve `Ai_ResetSize`).
    pub radio: i32,
    pub radio_limites: i32,
    pub radio_pared: i32,
    pub lado_pared: i32,
    pub reves_pared: i32,
    pub sonda: [i32; 2],
    pub sonda_base: [i32; 2],
    /// Las paredes que vio la sonda (`ai->walls`): delante y a cada lado.
    pub paredes: [crate::paredes::ParedIa; 3],
    pub alcance_vista: i32,
    pub alcance_oido: i32,
    /// La mitad del campo de visión (`fov · 11`) y la dispersión del tiro.
    pub fov: i32,
    pub dispersion: i32,
    pub pos_guardada: Vec3Fx,
}

/// El control de fuego (`EnemyCtl`): en el original, bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Fuego {
    pub estado: i32,
    pub espera: i32,
    pub rafaga: i32,
    pub pausa: i32,
}

/// Todo lo de un personaje salvo su programa de animación.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cuerpo {
    pub pos: Vec3Fx,
    /// `Obj.rot` en 16.16 de 4096 por vuelta.
    pub rot: [i32; 3],
    /// El giro de su matriz (`Obj.m`), que `Obj_UpdateMatrix` rehace al acabar su paso: durante el
    /// paso siguiente, el programa y la IA miran su frente en ella, sin los giros de ese paso.
    pub rot_matriz: [i32; 3],
    /// Donde estaba al empezar el paso (`prevPos`) y la última posición segura (`safePos`).
    pub previa: Vec3Fx,
    pub segura: Vec3Fx,
    pub vel: [i32; 3],
    pub rapidez: i32,
    pub acel: i32,
    pub rapidez_max: i32,
    pub giro: [i32; 3],
    /// Desplazamiento forzado de este paso (`Obj.move`): el avance de la pose.
    pub mov: [i32; 3],
    /// El avance de la pose del último fotograma, en sus ejes y escalado (`animStepX/Y/Z`): con su
    /// velocidad, lo que `Obj_Collide` toma por su movimiento del paso.
    pub paso_pose: [i32; 3],
    /// Dónde queda su articulación 0 en el fotograma en curso, en el espacio del objeto: el centro de
    /// la esfera de límites del soldado (`boundJoint`).
    pub junta0: Option<[i16; 3]>,
    pub en_suelo: bool,
    /// Va encima de un objeto (`RIDE_ON`): lo pone el choque con su caja y vale hasta acabar su
    /// paso siguiente, en el que no busca suelo.
    pub sobre: bool,
    pub suelo_y: i32,
    /// `velScale` (16.16).
    pub escala_vel: i32,
    pub radio: i32,
    pub radio_limites: i32,
    pub radio_pared: i32,
    /// `Obj.height`, 16.16.
    pub alto: i32,
    /// Salud, 16.16.
    pub vida: i32,
    pub vida_max: i32,
    /// El destino que le da el guion (`Obj.goal`, `goalRot`).
    pub meta: [i32; 3],
    pub meta_rot: i32,
    pub ia: Ia,
    pub fuego: Fuego,
    /// Clase, radio y daño en curso de cada pieza de golpe (`ObjPart.kind`, `radius`, `damage`).
    pub piezas: Vec<[i32; 3]>,
    /// Arma, cabeza y granada (`EnemyCtl.parts`); el perro no lleva.
    pub acoples: Vec<Acople>,
    /// Pasos que le quedan de voz: lo que sigue sonando el último sonido con posición de su programa
    /// (`soundVoice`, `SYS_TALKING`), como mucho 0x78.
    pub voz: u32,
    /// Ha disparado en este paso (`Flash_Trigger`).
    pub fogonazo: bool,
    /// Las nubes de polvo de los impactos (`EnemyCtl.dust`).
    pub polvo: [Nube; 5],
}

/// Una nube de polvo de un impacto en un personaje (`DustPuff`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Nube {
    /// Pasos que le quedan (0: libre).
    pub vida: u8,
    /// Giro en la pantalla y lo que gana por paso, 4096 por vuelta.
    pub angulo: i32,
    pub giro: i32,
    /// Posición en unidades del mundo; sube una por paso.
    pub pos: [i32; 3],
    /// Gris, que pierde un octavo por paso.
    pub gris: u8,
}

/// Pasos que dura una nube de polvo, y su gris al salir.
const VIDA_NUBE: u8 = 60;
const GRIS_NUBE: u8 = 60;

impl Cuerpo {
    /// `Ai_ResetSize`: los tres radios vuelven a los guardados en la IA, la escala de velocidad a 1, sin
    /// distancia de frenado y con el bordeo de paredes desde el principio.
    pub fn tamano(&mut self) {
        self.radio = self.ia.radio;
        self.radio_limites = self.ia.radio_limites;
        self.radio_pared = self.ia.radio_pared;
        self.ia.lado_pared = 0;
        self.ia.lenta = 0;
        self.escala_vel = 0x1_0000;
        self.ia.reves_pared = 0;
        self.ia.sonda[0] = self.ia.sonda_base[0];
    }

    /// Una nube de polvo en `pos` en el primer hueco libre (`DustPuff_Add`); sin hueco, nada. El giro
    /// y su ritmo, que el original saca de `rand()`, salen aquí de la posición: son solo para verla y
    /// no gastan el generador de la partida.
    pub fn nube(&mut self, pos: [i32; 3]) {
        if let Some(n) = self.polvo.iter_mut().find(|n| n.vida == 0) {
            let mezcla =
                (pos[0] ^ pos[1].rotate_left(11) ^ pos[2].rotate_left(22)).wrapping_mul(0x9E37);
            let angulo = (mezcla >> 4) & 0xFFF;
            let giro = (mezcla >> 16).rem_euclid(25) + 8;
            *n = Nube {
                vida: VIDA_NUBE,
                angulo,
                giro,
                pos,
                gris: GRIS_NUBE,
            };
        }
    }

    /// Avanza las nubes (`DustPuffs_Update`).
    pub fn paso_polvo(&mut self) {
        for n in &mut self.polvo {
            if n.vida == 0 {
                continue;
            }
            n.vida -= 1;
            if n.vida == 0 {
                *n = Nube::default();
            } else {
                n.pos[1] -= 1;
                n.angulo += n.giro;
                n.gris -= n.gris >> 3;
            }
        }
    }
}

/// Un soldado o un perro.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Enemigo {
    /// Su entidad (posición y modelo para dibujarlo y apuntarle).
    pub entidad: Handle,
    /// Su índice en [`Escenario::soldados`].
    pub def: u16,
    pub modelo: u32,
    pub clase: ClaseActor,
    /// `Obj.instance` (`g_NextEnemyId`).
    pub instancia: i32,
    /// Las veces que el radio de sus piezas es el de su modelo: [`PIEZAS_ANCHAS`] con la ayuda al apuntar
    /// (`RENDER_WIDE_PARTS`), 1 sin ella.
    pub ancho: i32,
    pub anim: Animador,
    pub c: Cuerpo,
}

/// Lo que un personaje ve de otro objeto: una foto de todos al empezar el paso de los personajes.
#[derive(Debug, Clone)]
pub struct Otro {
    pub h: Handle,
    pub tipo: i32,
    pub instancia: i32,
    pub pos: Vec3Fx,
    /// El centro de su esfera de límites (`bound`).
    pub centro: [i16; 3],
    pub rot_y: i32,
    pub alto: i32,
    pub vida: i32,
    pub vivo: bool,
    /// Roto (`OBJ_BROKEN`): al jugador muerto se lo pone el programa 6 de su arma.
    pub roto: bool,
    /// Pasos sin que cuenten los toques (`touchMuteFrames`) ni los golpes (`invulnFrames`).
    pub sin_toques: i32,
    pub invulnerable: i32,
    /// El jugador agachado (`PL_CROUCHED`).
    pub agachado: bool,
    /// `Obj.flags2`: con `OBJ2_CROUCHED` mide la mitad para quien lo mira (`Ai_CanSee`). Al jugador
    /// solo se la cambiaría el programa de su arma, y ninguno lo hace: ni ese bit ni `OBJ2_SEMITRANS`.
    pub flags2: u32,
    /// El banco de sonidos del modelo del jugador, que es el de su arma (`SYS_PLAYER_BANK`).
    pub banco: i32,
    /// El jugador: su número, su cabeceo, su arma (el número en `g_Weapons`) y el programa de su arma.
    pub jugador: Option<usize>,
    pub cabeceo: i32,
    pub arma: i32,
    pub anim_arma: i32,
    /// `varBits` (el bit 9 dice si oye la voz de alerta).
    pub bits: u32,
}

/// La foto del mundo que leen los personajes en un paso.
#[derive(Debug, Clone, Default)]
pub struct Vista {
    pub otros: Vec<Otro>,
    /// Los botones del mando 0 en este paso y en el anterior, que miran sus disparadores.
    pub mando: Option<[u32; 2]>,
    /// Los sonidos que se pueden oír.
    pub oidos: Vec<crate::sonido::Oido>,
    /// El punto de la alarma en marcha (−1, ninguna) y dónde se dio la última voz de alerta.
    pub alarma: i32,
    pub alerta: [i32; 3],
    /// El alcance cercano común (`g_EnemyNearRange`): un tercio del del primer soldado.
    pub cerca: Option<i32>,
    /// Las entidades muertas (`ENT_DEAD`).
    pub muertas: Vec<u16>,
}

impl Vista {
    fn otro(&self, h: Handle) -> Option<&Otro> {
        self.otros.iter().find(|o| o.h == h)
    }
}

/// El eje z en planta del jugador `blanco` (`g_pPlayerObj->m.m[0][2]`, `m[2][2]`): hacia donde salen
/// los acoples que hace saltar. Su matriz es `RotMatrixYXZ` de su giro y su cabeceo (`Obj_UpdateMatrix`),
/// así que la columna z lleva el coseno del cabeceo; el giro en z no la toca.
pub fn frente(vista: &Vista, blanco: Option<usize>) -> [i32; 2] {
    let d = blanco
        .and_then(|b| vista.otros.get(b))
        .map_or(proyectil::direccion(0, 0), |o| {
            proyectil::direccion(o.rot_y >> 16, o.cabeceo >> 16)
        });
    [d[0], d[2]]
}

/// Un golpe a un personaje ([`Enemigo::danar`]): la pieza, el daño (16.16), el tipo del causante,
/// de dónde viene (un disparo, de donde estaba al empezar su paso; una pieza, de su centro), el centro
/// de la pieza golpeada y el frente de quien hace saltar los acoples ([`frente`]).
#[derive(Debug, Clone, Copy)]
pub struct Herida {
    pub pieza: usize,
    pub dano: i32,
    pub tipo: i32,
    pub desde: Vec3Fx,
    pub centro: [i32; 3],
    pub frente: [i32; 2],
    /// Viene de un proyectil de un soldado o un perro: solo quita salud.
    pub de_actor: bool,
    /// Golpea una pieza que golpea (una explosión, una granada): la altura de su causante (16.16),
    /// que lo marca como golpe por arriba o por abajo.
    pub con_pieza: Option<i32>,
}

/// Lo que un personaje hace a los demás en su paso: se aplica después.
#[derive(Debug, Clone, Default)]
pub struct Salida {
    /// Lo que cambia de los puntos de la escena: la variable de su guion y quién lo ocupa. Va de un
    /// personaje al siguiente en el mismo paso, y [`Mundo::puntos`](crate::Mundo) lo guarda entre
    /// pasos.
    pub puntos: Vec<PuntoVivo>,
    /// Bits de `request` (`false`) o `state` (`true`) a otra entidad.
    pub bits: Vec<(Handle, u32, bool)>,
    pub proyectiles: Vec<Proyectil>,
    /// Alarma pedida (orden 73) y quién la da.
    pub alarma: Option<(crate::alarma::PideAlarma, Handle)>,
    /// El alcance cercano común, si lo fijó este.
    pub cerca: Option<i32>,
    /// Lo que suelta al quedarse su arma en el suelo (`Pickup_Drop`).
    pub sueltas: Vec<Soltado>,
    pub sonidos: Vec<crate::sonido::Sonido>,
    /// Los mensajes a los guiones de sus programas, en su orden.
    pub mensajes: Vec<Mensaje>,
}

/// Un recogible que suelta un soldado (`Pickup_Drop`): su tipo, su cantidad, dónde, con qué giro
/// (16.16) y con qué modelo, si no es el de su clase.
#[derive(Debug, Clone, Copy)]
pub struct Soltado {
    pub tipo: u32,
    pub cantidad: u8,
    pub pos: Vec3Fx,
    pub rot: [i32; 3],
    pub modelo: Option<u32>,
}

/// Un mensaje del programa de un personaje a los guiones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mensaje {
    /// `Msg_Send` con él como emisor (orden 67, `AnimCmd_SendMsgSelf`).
    Mandar { msg: i32, de: Handle },
    /// `Msg_SendMessageDirectly` al guion del objeto `a` (orden 72, `AnimCmd_SendMsg`).
    Directo { msg: i32, a: Handle },
}

/// Lo que cambia de un punto de la escena (`ScenePoint`): la variable de su guion (`scriptVar`) y
/// quién lo ocupa (`hUser`, una [`referencia`]; 0, nadie). Los pone la orden 53 de los programas.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PuntoVivo {
    pub var: i32,
    pub usuario: i32,
}

/// Lo que mira un personaje de sí mismo para ver: el ojo en el mundo y el ángulo hacia el que mira. Público para
/// las pruebas del oráculo.
pub struct Ojo {
    pub pos: [i32; 3],
    pub frente: i32,
}

/// El ojo de un personaje en el mundo (articulación 0xD y un punto delante en sus ejes).
fn ojo(c: &Cuerpo, f: Option<&Foto>) -> Ojo {
    let m = rot_yxz(angulos(c.rot));
    let p = unidades(c.pos);
    let (o, d) = f
        .and_then(|f| Some((f.punto(OJO, [0; 3])?, f.punto(OJO, DELANTE_DEL_OJO)?)))
        .unwrap_or(([0, -160, 0], [0, -160, 100]));
    let a = girar(&m, o.map(|x| x as i16));
    let b = girar(&m, d.map(|x| x as i16));
    Ojo {
        pos: std::array::from_fn(|k| p[k] + a[k]),
        frente: ratan2(b[0] - a[0], b[2] - a[2]),
    }
}

/// El más cercano a `p` de `candidatos` (índice y posición, en el orden en que se crearon) como lo buscan
/// `Obj_FindNearestOfType` y `Obj_FindNearest` (ai_sight.c:387-452): la distancia aproximada en 16 bits sin signo,
/// sin los que están a 1000 o más de altura, y en un empate el primero de `g_pObjectList`, que es el más nuevo (los
/// objetos entran detrás de la cámara, `ObjList_InsertAfterCamera`): se recorren desde el final.
pub fn el_mas_cercano(
    p: Vec3Fx,
    candidatos: impl DoubleEndedIterator<Item = (usize, Vec3Fx)>,
) -> Option<usize> {
    let mut mejor = None;
    let mut bd = 0x7FFFu16;
    for (i, q) in candidatos.rev() {
        let d = [
            p.x.0.wrapping_sub(q.x.0) >> 16,
            p.y.0.wrapping_sub(q.y.0) >> 16,
            p.z.0.wrapping_sub(q.z.0) >> 16,
        ];
        let dist = aprox(d) as u16;
        if dist < bd && i32::from(d[1] as i16).abs() < 1000 {
            mejor = Some(i);
            bd = dist;
        }
    }
    mejor
}

/// Una posición en unidades.
pub fn aprox_pos(p: Vec3Fx) -> [i32; 3] {
    unidades(p)
}

/// La foto del fotograma de pose en curso de un personaje.
pub fn foto_de<'a>(actor: &'a ModeloActor, a: &Animador) -> Option<&'a Foto> {
    foto(actor, a)
}

/// El centro de la esfera de límites de un cuerpo en el mundo (`Obj_UpdateBounds` con
/// `RenderObj_JointToWorld`): su articulación 0 o, sin ella, `alto` sobre los pies. Pública para las pruebas del
/// oráculo.
pub fn centro_de(c: &Cuerpo, alto: i16) -> [i16; 3] {
    let p = crate::objetos::unidades(c.pos);
    match c.junta0 {
        Some(j) => {
            let w = girar(&rot_yxz(angulos(c.rot)), j);
            std::array::from_fn(|k| p[k].wrapping_add(w[k] as i16))
        }
        None => [p[0], p[1].wrapping_add(alto), p[2]],
    }
}

/// La articulación `junta` de la foto `f` de un cuerpo en el mundo (`Obj_JointPos`); sin ella, 0xA0
/// sobre los pies.
fn punto_en(c: &Cuerpo, f: Option<&Foto>, junta: i32) -> Vec3Fx {
    let m = rot_yxz(angulos(c.rot));
    let mano = f
        .and_then(|f| f.punto(junta, [0; 3]))
        .unwrap_or([0, -0xA0, 0]);
    let w = girar(&m, mano.map(|x| x as i16));
    let p = unidades(c.pos);
    Vec3Fx::new(
        Fx((p[0] + w[0]) << 16),
        Fx((p[1] + w[1]) << 16),
        Fx((p[2] + w[2]) << 16),
    )
}

/// La foto del fotograma de pose en curso.
fn foto<'a>(actor: &'a ModeloActor, a: &Animador) -> Option<&'a Foto> {
    let p = a.pose;
    actor
        .fotos
        .get(usize::try_from(p.anim).ok()?)?
        .get(usize::try_from(p.fotograma).ok()?)
}

/// El punto de la escena más cercano a `pos` (a menos de `maxd`) de alguna clase de `mascara`, más cerca de él que
/// del jugador (en `jugador`), a menos de 10000 de este y de cara a él (`Ai_FindScenePoint`); `ocupado` dice si un
/// punto tiene usuario. Pública para las pruebas del oráculo.
pub fn buscar_punto(
    puntos: &[crate::escenario::PuntoEscena],
    pos: Vec3Fx,
    jugador: Vec3Fx,
    maxd: i32,
    salta: i32,
    mascara: i32,
    ocupado: impl Fn(i32) -> bool,
) -> i32 {
    let p = unidades(pos);
    let q = unidades(jugador);
    let mut mejor = -1;
    let mut max = maxd.abs();
    for (i, pt) in puntos.iter().enumerate() {
        let i = i as i32;
        // Salta `salta` y los ocupados, salvo con `salta` −1.
        if i == salta || (salta != -1 && ocupado(i)) {
            continue;
        }
        let pos = pt.pos.map(i32::from);
        let dist = aprox(resta(p, pos));
        if max >= dist && (pt.clase & mascara != 0 || mascara == -1) {
            let mut d = resta(q, pos);
            let pj = aprox(d);
            if (dist < pj || mascara == 8) && pj < 10000 {
                d[1] = 0;
                let dir = [i32::from(pt.dir[0]), 0, i32::from(pt.dir[2])];
                if punto_sv(d, dir) > 100 || mascara == 8 {
                    mejor = i;
                    max = dist;
                }
            }
        }
    }
    mejor
}

/// Un vértice `v` de un acople en el mundo (`Attachment_VertWorldPos`): puesto, con su matriz; si no, con su giro;
/// los dos desde su posición. Pública para las pruebas del oráculo.
pub fn vertice_en_el_mundo(a: &Acople, v: [i16; 3]) -> [i32; 3] {
    let m = if a.junta != 0 && a.flags & att::VISTO != 0 {
        a.m
    } else {
        rot_yxz(a.rot.map(|r| r >> 16))
    };
    let base = a.pos.map(|c| c >> 16);
    let r = girar(&m, v);
    std::array::from_fn(|k| base[k] + r[k])
}

/// Si el personaje ve el punto de un blanco (`Ai_CanSee`): a menos de `alcance`, dentro de la mitad del
/// campo de visión desde el ojo y sin escenario en medio (trazado desde el blanco). Los objetos que tapan
/// la vista (`OBJ2_BLOCKS_SIGHT`) no se miran.
pub fn puede_ver(
    esc: &Escenario,
    c: &Cuerpo,
    f: Option<&Foto>,
    blanco: Vec3Fx,
    alto: i32,
    agachado: bool,
    alcance: i32,
) -> bool {
    desde_el_ojo(esc, &ojo(c, f), c.ia.fov, blanco, alto, agachado, alcance)
}

/// `Enemy_AlertOthers`: los compañeros a los que apunta la voz de alerta de `yo`, hasta 5 soldados o perros con el
/// bit 9 de sus variables, en el orden de `g_pObjectList`. Los personajes entran en la lista detrás de la cámara
/// (`ObjList_InsertAfterCamera`), así que van del más nuevo al más viejo; en `otros` (la [`Vista`]) van al revés, en
/// el orden en que se crearon, y por eso se recorren desde el final.
pub fn cola_de_alerta(yo: Handle, otros: &[Otro]) -> Vec<Handle> {
    otros
        .iter()
        .rev()
        .filter(|o| {
            (o.tipo == tipo::SOLDADO || o.tipo == tipo::PERRO)
                && o.h != yo
                && o.bits & (1 << 9) != 0
        })
        .take(5)
        .map(|o| o.h)
        .collect()
}

/// `Enemy_AlertStep`: el compañero `b` (con su foto, para el ojo) oye la voz si ve al que la da, `a`
/// (`Ai_CanSee(b, a, 0, a->ai->sightRange, 1, 0)`): a la altura de su cabeza, la mitad si `a` va agachado
/// (`OBJ2_CROUCHED` en sus `flags2`, `a_flags2`).
pub fn oye_la_voz(
    esc: &Escenario,
    b: &Cuerpo,
    f: Option<&Foto>,
    a: &Cuerpo,
    a_flags2: u32,
) -> bool {
    oye_la_voz_desde(esc, b, &ojo(b, f), a, a_flags2)
}

/// [`oye_la_voz`] desde el ojo `o` de `b`.
pub fn oye_la_voz_desde(esc: &Escenario, b: &Cuerpo, o: &Ojo, a: &Cuerpo, a_flags2: u32) -> bool {
    let agachado = a_flags2 & obj2::AGACHADO != 0;
    desde_el_ojo(
        esc,
        o,
        b.ia.fov,
        a.pos,
        a.alto,
        agachado,
        a.ia.alcance_vista,
    )
}

/// Lo de [`puede_ver`] desde un ojo dado (`fov`, la mitad del campo de visión). Pública para las pruebas del
/// oráculo.
pub fn desde_el_ojo(
    esc: &Escenario,
    o: &Ojo,
    fov: i32,
    blanco: Vec3Fx,
    alto: i32,
    agachado: bool,
    alcance: i32,
) -> bool {
    let alto = if agachado { alto >> 1 } else { alto };
    let b = [
        blanco.x.0 >> 16,
        (blanco.y.0 - alto) >> 16,
        blanco.z.0 >> 16,
    ];
    let dir = resta(b, o.pos).map(|x| i32::from(x as i16));
    let d = envolver(ratan2(dir[0], dir[2]) - o.frente).abs();
    let dist = aprox(dir);
    if dist >= i32::from(alcance as i16) || d >= fov {
        return false;
    }
    let hasta = Vec3Fx::new(blanco.x, Fx(blanco.y.0 - alto), blanco.z);
    let desde = Vec3Fx::new(Fx(o.pos[0] << 16), Fx(o.pos[1] << 16), Fx(o.pos[2] << 16));
    rayo::mundo(esc, hasta, desde).is_none()
}

/// El ángulo de `desde` (con guiñada `rot_y`, 16.16) hacia `hacia`, a ±media vuelta (`Obj_AngleTo`). Como el
/// original, la diferencia se pasa a unidades después de restar (en 16.16) y se guarda en 16 bits (`SVECTOR`).
pub fn angulo_a(desde: Vec3Fx, rot_y: i32, hacia: Vec3Fx) -> i32 {
    let d = |a: Fx, b: Fx| i32::from((a.0.wrapping_sub(b.0) >> 16) as i16);
    envolver(ratan2(d(hacia.x, desde.x), d(hacia.z, desde.z)) - (rot_y >> 16))
}

/// El jugador que atiende un personaje en `pos`: el vivo más cercano de `vista` (divergencia: el
/// original solo tiene uno) o, si no queda ninguno vivo, el más cercano: con uno solo, el original
/// sigue mirando y disparando a `g_pPlayerObj` muerto.
pub fn blanco(vista: &Vista, pos: Vec3Fx) -> Option<usize> {
    let cercano = |vivos: bool| {
        vista
            .otros
            .iter()
            .enumerate()
            .filter(|(_, o)| o.jugador.is_some() && (o.vivo || !vivos))
            .min_by_key(|(_, o)| {
                // Como en release: la resta da la vuelta en 32 bits.
                aprox([
                    o.pos.x.0.wrapping_sub(pos.x.0) >> 16,
                    o.pos.y.0.wrapping_sub(pos.y.0) >> 16,
                    o.pos.z.0.wrapping_sub(pos.z.0) >> 16,
                ])
            })
            .map(|(i, _)| i)
    };
    cercano(true).or_else(|| cercano(false))
}

/// El cuadrante en que queda un punto respecto a la cara del objeto y el ángulo (`Obj_QuadrantOf`): 0
/// delante o detrás (el fallo del original: el intervalo de «detrás» casi no se alcanza), 3 de lado-
/// detrás, 1 o 2 a un lado o al otro. El ángulo sale de su giro (`obj->rot.y`) y el lado, de su matriz
/// (`obj->m`, la del final de su paso anterior) con el vector al punto en 16 bits (`SVECTOR`); el `IR2`
/// del producto se satura, que no cambia su signo.
pub fn cuadrante(c: &Cuerpo, v: [i32; 3]) -> (i32, i32) {
    let m = rot_yxz(angulos(c.rot_matriz));
    let b = [m[0][2], 0, m[2][2]];
    let p = unidades(c.pos);
    let a = [
        i32::from((v[0] - p[0]) as i16),
        0,
        i32::from((v[2] - p[2]) as i16),
    ];
    let ang = ratan2(a[0], a[2]);
    let mut r = c.rot[1];
    while r < -0x800_0000 {
        r += 0x1000_0000;
    }
    while r > 0x800_0000 {
        r -= 0x1000_0000;
    }
    let d = (r >> 16) - ang;
    let m = d.min(0x1000 - d);
    let guinada = m << 16;
    let d = m.abs();
    let o = cruz_y(b, a);
    let q = if (0x641..0x641 + 0x2BB).contains(&d) {
        3
    } else if !(0x259..0x259 + 0x383).contains(&d) {
        0
    } else if o < 0 {
        1
    } else {
        2
    };
    (q, guinada)
}

/// Cómo deja la creación al objeto cuando `Entity_SpawnPosed` (objects.c:2002-2020) rehace su matriz
/// (`Obj_UpdateMatrix`) y le da el primer paso de su programa, antes de que `SpawnEntityDef` lo coloque
/// (`Obj_PlaceAtEntity`, spawn.c:75).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlNacer {
    /// La posición y el giro (16.16) con que el programa da ese primer paso.
    pub pos: Vec3Fx,
    pub rot: [i32; 3],
    /// El giro de su matriz (`obj->m`) hasta el final de su primer paso en `Obj_UpdateAll`.
    pub rot_matriz: [i32; 3],
}

/// [`AlNacer`] de un personaje de la clase `clase` cuya entidad está en `pos` con el giro `rot`.
/// - El soldado: `Enemy_Create` (enemy.c:484-600) no lo coloca, así que lo ve en el origen y sin giro, con la
///   matriz identidad.
/// - El perro: `Dog_Create` hace `Obj_PlaceAtEntity` y `Obj_UpdateMatrix` (dog.c:131-132), así que ya está en su
///   sitio y su matriz lleva el giro de la entidad.
pub fn al_nacer(clase: ClaseActor, pos: Vec3Fx, rot: [i32; 3]) -> AlNacer {
    match clase {
        ClaseActor::Soldado => AlNacer {
            pos: Vec3Fx::default(),
            rot: [0; 3],
            rot_matriz: [0; 3],
        },
        ClaseActor::Perro => AlNacer {
            pos,
            rot,
            rot_matriz: rot,
        },
    }
}

/// Quién es el personaje que corre una orden con [`orden_del_personaje`].
#[derive(Debug, Clone, Copy)]
pub struct Quien {
    pub yo: Handle,
    /// Su número en [`Escenario::soldados`], su modelo, su clase y su instancia.
    pub def: u16,
    pub modelo: u32,
    pub clase: ClaseActor,
    pub instancia: i32,
}

/// Una orden del programa de un personaje con el entorno de su paso (el `Ctx` con que la corre el juego), con su
/// cuerpo `c`, lo que ve `vista` (con su blanco) y lo que deja en `sal`. Sin el modelo de `quien.modelo`, nada.
/// Lo usan las pruebas frente al nativo de las órdenes que leen o cambian el mundo.
#[allow(clippy::too_many_arguments)]
pub fn orden_del_personaje(
    esc: &Escenario,
    quien: Quien,
    c: &mut Cuerpo,
    vista: &Vista,
    blanco: Option<usize>,
    sal: &mut Salida,
    a: &mut Animador,
    j: usize,
    palabras: &[u32],
    rand: &mut Rand,
) -> Option<(anim::Sig, bool)> {
    let actor = esc.actor(quien.modelo)?;
    let mut cx = Ctx {
        esc,
        actor,
        c,
        vista,
        sal,
        yo: quien.yo,
        def: quien.def,
        modelo: quien.modelo,
        clase: quien.clase,
        instancia: quien.instancia,
        // Las pruebas frente al nativo, que lleva la ayuda al apuntar de serie.
        ancho: PIEZAS_ANCHAS,
        blanco,
    };
    Some(a.orden(&actor.anim, j, palabras, &mut cx, rand))
}

/// El entorno con que el juego corre las funciones de un personaje en su paso (el `Ctx` de [`orden_del_personaje`]):
/// lo usan las pruebas frente al nativo de las que no son órdenes de su programa.
pub struct EntornoDelPersonaje<'a>(Ctx<'a>);

impl<'a> EntornoDelPersonaje<'a> {
    /// El de `quien`, con su cuerpo `c`, lo que ve `vista` (con su blanco) y lo que deja en `sal`. Sin el modelo de
    /// `quien.modelo`, nada.
    pub fn new(
        esc: &'a Escenario,
        quien: Quien,
        c: &'a mut Cuerpo,
        vista: &'a Vista,
        blanco: Option<usize>,
        sal: &'a mut Salida,
    ) -> Option<Self> {
        let actor = esc.actor(quien.modelo)?;
        Some(Self(Ctx {
            esc,
            actor,
            c,
            vista,
            sal,
            yo: quien.yo,
            def: quien.def,
            modelo: quien.modelo,
            clase: quien.clase,
            instancia: quien.instancia,
            // Las pruebas frente al nativo, que lleva la ayuda al apuntar de serie.
            ancho: PIEZAS_ANCHAS,
            blanco,
        }))
    }

    /// `Enemy_SetRangeVars`.
    pub fn alcances(&mut self, a: &mut Animador) {
        self.0.alcances(a);
    }

    /// `Ai_SetScenePoint` (`probar` falso) o lo que daría (`probar` cierto): si hay aproximación, su punto y el
    /// destino.
    pub fn fijar_punto(&mut self, idx: i32, probar: bool) -> Option<(bool, [i32; 2], [i32; 3])> {
        self.0.fijar_punto(idx, probar)
    }

    /// `Obj_ProbeMove`.
    pub fn probar(&self, a: &Animador, dirs: i32, dist: i32) -> i32 {
        self.0.probar(a, dirs, dist)
    }

    /// `Enemy_Fire` con el arma `arma` y la pose `f`.
    pub fn disparar(&mut self, a: &mut Animador, arma: i32, f: Option<Foto>, rand: &mut Rand) {
        self.0.disparar(a, arma, f, rand);
    }

    /// `Enemy_UpdateAttachments`.
    pub fn paso_acoples(&mut self, a: &Animador, rand: &mut Rand) {
        self.0.paso_acoples(a, rand);
    }

    /// `Enemy_SetAttachments` con la orden `orden` y su argumento.
    pub fn ordenar_acoples(
        &mut self,
        orden: i32,
        arg: i32,
        f: Option<&Foto>,
        pose: Option<&crate::anim::Pose>,
        rand: &mut Rand,
    ) {
        self.0.ordenar_acoples(orden, arg, f, pose, rand);
    }

    /// Lo que deja para los demás.
    pub fn salida(&self) -> &Salida {
        self.0.sal
    }
}

impl Enemigo {
    /// Un soldado o un perro del nivel (`Enemy_Create`, `Dog_Create`) en su entidad, con la ayuda al apuntar o
    /// sin ella (`ayuda`).
    pub fn new(
        esc: &Escenario,
        def: u16,
        entidad: Handle,
        instancia: i32,
        ayuda: bool,
    ) -> Option<Self> {
        let ancho = if ayuda { PIEZAS_ANCHAS } else { 1 };
        let d = esc.soldados.get(usize::from(def))?;
        let actor = esc.actor(d.modelo)?;
        let perro = d.clase == ClaseActor::Perro;
        let mut a = Animador::new(
            &actor.anim,
            if perro {
                DISPARADORES_PERRO
            } else {
                DISPARADORES
            },
        );
        a.flags = obj::ACTOR
            | obj::CHOCA
            | obj::ENEMIGO
            | obj::GRAVEDAD
            | obj::MOVIMIENTO_POSE
            | obj::BORRAR_FUERA
            | obj::NO_DIBUJAR_FUERA
            | obj::NO_POSAR_FUERA
            | obj::ACIERTO_CONTADO;
        a.flags2 = obj2::CUENTA_BAJA | obj2::CEDE_HUECO | obj2::DESARMA;
        if perro {
            a.flags = (a.flags & !obj::ENEMIGO) | obj::PERRO;
        }
        let rot = d.rot.map(|r| i32::from(r) << 16);
        let vida = d.vida << 16;
        let alcance = if d.alcance_vista < 10 {
            0xAF0
        } else {
            d.alcance_vista
        };
        let arma = i32::from(d.arma);
        let mut set = |n: i32, v: i32| a.poner_var(n, v);
        if perro {
            // `Dog_Create`.
            set(evar::VIDA, 100);
            set(0x1C, d.x6e);
            set(0x1D, d.x5e);
            set(evar::ALCANCE_LEJOS, alcance);
            set(evar::ALCANCE_MEDIO, (alcance & 0xFFFF) >> 1);
            set(evar::ALCANCE_CERCA, alcance / 3);
            set(0x1F, d.var5);
        } else {
            set(0x100 + 1, i32::from(d.granada));
            set(evar::ARMA, arma);
            set(evar::VIDA, 100);
            set(0x22, d.x6e);
            set(0x23, 0);
            set(0x10, d.x5e);
            set(
                0x24,
                match d.x5c {
                    0 => 0xA,
                    1 => 0x14,
                    2 => 0x3E8,
                    _ => 0x64,
                },
            );
            set(
                evar::PUNTERIA,
                match d.punteria {
                    0 => 0x21,
                    2 => 0x64,
                    _ => 0x43,
                },
            );
            set(evar::ALCANCE_LEJOS, alcance);
            set(evar::ALCANCE_MEDIO, alcance >> 1);
            set(evar::ALCANCE_CERCA, alcance / 3);
            set(0x26, d.x65);
            set(0xB, if d.x66 == 0x1E { 1 } else { d.x66 });
        }
        let pos = Vec3Fx::de_unidades(d.pos);
        let piezas = esc
            .golpe(d.modelo)
            .map(|g| {
                g.partes
                    .iter()
                    .map(|p| [p.clase, p.radio * ancho, p.dano])
                    .collect()
            })
            .unwrap_or_default();
        let (radio, radio_limites, radio_pared) = if perro {
            (0x50, 125, 0x50)
        } else {
            (0x3C, 0x96, 0x3C)
        };
        Some(Self {
            entidad,
            def,
            modelo: d.modelo,
            clase: d.clase,
            instancia,
            ancho,
            anim: a,
            c: Cuerpo {
                pos,
                rot,
                rot_matriz: al_nacer(d.clase, pos, rot).rot_matriz,
                previa: pos,
                segura: pos,
                vel: [0; 3],
                rapidez: 0,
                acel: 0,
                rapidez_max: 0,
                giro: [0; 3],
                mov: [0; 3],
                paso_pose: [0; 3],
                junta0: None,
                en_suelo: true,
                sobre: false,
                suelo_y: pos.y.0,
                escala_vel: 0x1_0000,
                radio,
                radio_limites,
                radio_pared,
                alto: actor.alto << 16,
                vida,
                vida_max: vida.max(1),
                meta: d.pos.map(i32::from),
                meta_rot: i32::from(d.rot[1]),
                ia: Ia {
                    ocupado: -1,
                    punto: -1,
                    paso_camino: if perro { 0 } else { 1 },
                    modo_camino: if perro { 0 } else { ruta::IDA_Y_VUELTA },
                    crucero: 0x1_0000,
                    rapidez: 0x1_0000,
                    radio,
                    radio_limites,
                    radio_pared,
                    sonda: [100; 2],
                    sonda_base: [100; 2],
                    alcance_vista: alcance,
                    alcance_oido: d.alcance_oido,
                    fov: d.fov * 0xB,
                    dispersion: d.dispersion,
                    giro: 0x100,
                    ..Default::default()
                },
                fuego: Fuego::default(),
                piezas,
                acoples: if perro { Vec::new() } else { acoples(d) },
                voz: 0,
                fogonazo: false,
                polvo: Default::default(),
            },
        })
    }

    /// La altura del centro de su esfera de límites sobre los pies (`boundLocal.vy`).
    pub fn centro_limites(&self) -> i16 {
        match self.clase {
            ClaseActor::Soldado => -0x78,
            ClaseActor::Perro => -0x32,
        }
    }

    /// Muerto (`OBJ_DEAD`).
    pub fn muerto(&self) -> bool {
        self.anim.flags & obj::MUERTO != 0
    }

    /// El tipo de objeto.
    pub fn tipo(&self) -> i32 {
        match self.clase {
            ClaseActor::Soldado => tipo::SOLDADO,
            ClaseActor::Perro => tipo::PERRO,
        }
    }

    /// Un paso de `onUpdate` (`Enemy_Update`): alcances, fuego, alerta, disparadores y programa de
    /// animación. `blanco` es el jugador al que atiende (el índice en `vista.otros`).
    pub fn actualizar(
        &mut self,
        esc: &Escenario,
        vista: &Vista,
        blanco: Option<usize>,
        sal: &mut Salida,
        rand: &mut Rand,
    ) {
        let Some(actor) = esc.actor(self.modelo) else {
            return;
        };
        // Muerto, la salud a 0 (`Enemy_Update`; `Dog_Update` no lo hace).
        if self.clase == ClaseActor::Soldado && self.c.vida >> 16 <= 0 {
            self.c.vida = 0;
        }
        let Enemigo {
            entidad,
            def,
            modelo,
            clase,
            instancia,
            ancho,
            anim,
            c,
        } = self;
        let mut cx = Ctx {
            esc,
            actor,
            c,
            vista,
            sal,
            yo: *entidad,
            def: *def,
            modelo: *modelo,
            clase: *clase,
            instancia: *instancia,
            ancho: *ancho,
            blanco,
        };
        // El perro (`Dog_Update`) ni mira los alcances ni dispara.
        if cx.clase == ClaseActor::Soldado {
            cx.alcances(anim);
            cx.c.fuego.estado = anim.var(evar::FUEGO, &cx) & 0xFF;
            let arma = anim.var(evar::ARMA, &cx);
            let f = foto(actor, anim).copied();
            cx.disparar(anim, arma, f, rand);
            let estado = cx.c.fuego.estado;
            anim.poner_var_en(evar::FUEGO, estado, &mut cx);
        }
        if cx.clase == ClaseActor::Soldado {
            let f = foto(actor, anim);
            cx.colocar_acoples(anim, f);
            cx.paso_acoples(anim, rand);
            let orden = anim.var(evar::ACOPLE, &cx);
            if orden != 0 {
                let arg = anim.var(evar::ACOPLE_ARG, &cx);
                let pose = anim.pose;
                cx.ordenar_acoples(orden, arg, f, Some(&pose), rand);
            }
        }
        anim.disparadores(&actor.anim, &mut cx, rand);
        // El rumbo pasa por una variable para que el programa lo cambie (`DVAR_YAW` en el perro).
        let var = if cx.clase == ClaseActor::Perro {
            DVAR_GUINADA
        } else {
            evar::GUINADA
        };
        let rot = cx.c.rot[1];
        anim.poner_var_en(var, rot, &mut cx);
        anim.avanzar(&actor.anim, &mut cx, rand);
        cx.c.rot[1] = anim.var(var, &cx);
        // El efecto del impacto que pide el programa (`Enemy_SpawnHitFx`) en la pieza golpeada. El disco
        // pone la violencia a 0 (`Level_ReadOptions`), que vuelve polvo las gotas (1), el polvo (2) y
        // los chorros (4 y 8) y deja la variable a 0; con otro valor no hace nada.
        let var_efecto = if cx.clase == ClaseActor::Perro {
            DVAR_EFECTO
        } else {
            evar::EFECTO
        };
        if matches!(anim.var(var_efecto, &cx), 1 | 2 | 4 | 8) {
            let pieza = anim.var(evar::PIEZA, &cx);
            let pos = centro_pieza(esc, *modelo, &anim.pose, cx.c, pieza)
                .unwrap_or_else(|| unidades(cx.c.pos));
            cx.c.nube(pos);
            anim.poner_var_en(var_efecto, 0, &mut cx);
        }
        cx.c.paso_polvo();
    }

    /// Lo que hace `Entity_SpawnPosed` tras crearlo: su primera animación (`firstAnim`), forzada, y un
    /// paso de animación.
    pub fn arrancar(
        &mut self,
        esc: &Escenario,
        vista: &Vista,
        blanco: Option<usize>,
        sal: &mut Salida,
        rand: &mut Rand,
    ) {
        let Some(actor) = esc.actor(self.modelo) else {
            return;
        };
        let Enemigo {
            entidad,
            def,
            modelo,
            clase,
            instancia,
            ancho,
            anim,
            c,
        } = self;
        if !anim.poner(&actor.anim, i32::from(actor.anim.primera), true, 0) {
            return;
        }
        let mut cx = Ctx {
            esc,
            actor,
            c,
            vista,
            sal,
            yo: *entidad,
            def: *def,
            modelo: *modelo,
            clase: *clase,
            instancia: *instancia,
            ancho: *ancho,
            blanco,
        };
        // `Entity_SpawnPosed` da ese paso antes de que `SpawnEntityDef` lo ponga en su sitio (`Obj_PlaceAtEntity`,
        // spawn.c:62-74): el soldado lo da en el origen y sin giro; el perro, ya colocado ([`al_nacer`]).
        let (pos, rot) = (cx.c.pos, cx.c.rot);
        let n = al_nacer(cx.clase, pos, rot);
        cx.c.pos = n.pos;
        cx.c.rot = n.rot;
        anim.avanzar(&actor.anim, &mut cx, rand);
        cx.c.rot = rot;
        cx.c.pos = pos;
        cx.c.previa = pos;
    }

    /// Lo que sigue al `onUpdate` en `Obj_UpdateAll`: se borran `state`, `request` y los bits del guion,
    /// se mueve (`Obj_Move`) y da su paso de IA (`Ai_Step`).
    pub fn mover_y_pensar(&mut self, esc: &Escenario, vista: &Vista) {
        self.anim.estado = 0;
        self.anim.peticion = 0;
        self.anim.guion = 0;
        self.c.voz = self.c.voz.saturating_sub(1);
        self.c.fogonazo = false;
        // `Obj_SavePrevPos`, al empezar `Obj_Move`: tras su programa.
        self.c.previa = self.c.pos;
        if let Some(actor) = esc.actor(self.modelo) {
            self.mover(esc, actor);
        }
        self.paso_ia(esc, vista);
        // `Obj_UpdateMatrix`.
        self.c.rot_matriz = self.c.rot;
        // `Obj_UpdateAll`: lo de ir encima vale hasta aquí; el choque lo vuelve a poner.
        self.c.sobre = false;
        // `Obj_UpdateBounds`: el soldado centra su esfera en la articulación 0 de la pose.
        if self.clase == ClaseActor::Soldado
            && let Some(actor) = esc.actor(self.modelo)
            && let Some(p) = foto(actor, &self.anim).and_then(|f| f.punto(0, [0; 3]))
        {
            self.c.junta0 = Some(p.map(|x| x as i16));
        }
    }

    /// Su articulación `junta` en el mundo con la pose en curso (`RenderObj_JointToWorld`): donde va
    /// lo que lleva pegado, como la granada que coge (la 0x11).
    pub fn punto_junta(&self, esc: &Escenario, junta: i32) -> Vec3Fx {
        let f = esc.actor(self.modelo).and_then(|a| foto(a, &self.anim));
        punto_en(&self.c, f, junta)
    }

    /// El centro de su esfera de límites en el mundo (`bound`): la articulación 0 del soldado o, sin
    /// pose, el punto [`centro_limites`](Self::centro_limites) sobre los pies.
    pub fn centro(&self) -> [i16; 3] {
        centro_de(&self.c, self.centro_limites())
    }

    /// `Enemy_OnTouch` con la caja de un objeto (`Obj_Collide` sin forzar): se posa encima o se le saca
    /// de los lados; si se posa, se para y queda tocado (`ST_BUMPED`); si da contra un lado, se lo pide
    /// a su programa (`REQ_HIT_WALL`). Con `AI_WALLS` se pone paralelo al lado, hacia donde está el
    /// objeto (o al revés, si tiene pared por ese lado).
    pub fn tocar_caja(&mut self, caja: &crate::objetos::Caja) {
        use crate::objetos::{Movil, chocar_movil, choque};
        let c = &self.c;
        let vel = velocidad_del_paso(c);
        let mut m = Movil {
            pos: c.pos,
            centro: self.centro(),
            radio_limites: c.radio_limites,
            radio_pared: c.radio_pared,
            altura: c.alto >> 16,
            vel,
            vel_y: c.vel[1],
            en_suelo: c.en_suelo,
            sobre: c.sobre,
        };
        let t = chocar_movil(caja, &mut m);
        let c = &mut self.c;
        c.pos = m.pos;
        c.vel[1] = m.vel_y;
        c.en_suelo = m.en_suelo;
        c.sobre = m.sobre;
        c.mov[1] = c.mov[1].wrapping_add(t.subida);
        if t.bits & choque::PARED != 0 {
            self.anim.estado |= st::PARED;
            c.rapidez = 0;
            c.vel[0] = 0;
            c.vel[2] = 0;
        }
        if t.bits == 0 {
            return;
        }
        if t.bits & choque::SUELO != 0 {
            c.rapidez = 0;
            self.anim.estado |= st::TOPA;
        } else {
            self.anim.peticion |= req::PARED;
        }
        if c.ia.modos & ai::PAREDES != 0 {
            c.rot[1] = rumbo_junto_a(c, caja.pos, t.normal) << 16;
            // `Obj_UpdateMatrix`: su matriz ya lleva el giro nuevo en el paso siguiente.
            c.rot_matriz = c.rot;
            c.ia.estado |= ais::GIRO_OBJETO;
        }
    }

    /// `Obj_Move` de un personaje: giro propio y de la pose, velocidad girada al mundo con el avance
    /// de la pose, paredes y suelo.
    fn mover(&mut self, esc: &Escenario, actor: &ModeloActor) {
        let c = &mut self.c;
        let antes_en_suelo = c.en_suelo;
        for k in 0..3 {
            c.rot[k] = c.rot[k].wrapping_add(c.giro[k]);
        }
        if let Some(f) = foto(actor, &self.anim) {
            for k in 0..3 {
                c.rot[k] = c.rot[k].wrapping_add(i32::from(f.giro[k]) << 16) & 0xFFF_0000;
            }
        }
        if c.acel != 0 {
            c.rapidez = (c.rapidez + c.acel).min(c.rapidez_max);
        }
        c.vel[2] = c.rapidez;
        if !c.en_suelo && self.anim.flags & obj::GRAVEDAD != 0 {
            c.vel[1] = (c.vel[1] + GRAVEDAD).min(CAIDA_MAX);
        }
        let v = if c.escala_vel == 0x1_0000 {
            c.vel.map(|x| (x >> 12) as i16)
        } else {
            c.vel.map(|x| (((x >> 16) * c.escala_vel) >> 12) as i16)
        };
        let m = rot_yxz(angulos(c.rot));
        let mv = girar(&m, v);
        c.pos.x = Fx(c.pos.x.0.wrapping_add(mv[0] << 12).wrapping_add(c.mov[0]));
        c.pos.y = Fx(c.pos.y.0.wrapping_add(mv[1] << 12).wrapping_add(c.mov[1]));
        c.pos.z = Fx(c.pos.z.0.wrapping_add(mv[2] << 12).wrapping_add(c.mov[2]));
        let mv = mv.map(|x| x >> 4);
        // Paredes desde la posición segura (sin la parte de bordear de la IA).
        let dv = [
            (c.pos.x.0 >> 16) - (c.segura.x.0 >> 16),
            (c.pos.y.0 >> 16) - (c.segura.y.0 >> 16),
            (c.pos.z.0 >> 16) - (c.segura.z.0 >> 16),
        ]
        .map(|x| i32::from(x as i16));
        // `Obj_SlideOnWalls` borra las paredes vistas; con `AI_WALLS` mira con la sonda de su lado.
        c.ia.estado &= !(ais::PARED_DELANTE | ais::PARED_LADO1 | ais::PARED_LADO2);
        let mut sonda = (c.ia.modos & ai::PAREDES != 0).then(|| {
            let l = (c.ia.lado_pared & 1) as usize;
            let radio = c.ia.sonda[l];
            c.ia.sonda[l] = c.ia.sonda_base[l];
            let m = rot_yxz(angulos(c.rot));
            let s = if c.ia.reves_pared != 0 { -1 } else { 1 };
            Sonda {
                radio,
                frente: [s * m[0][2], 0, s * m[2][2]],
                paredes: [None; 3],
            }
        });
        let r = deslizar_ia(
            esc,
            &mut c.pos,
            c.segura,
            dv,
            c.radio,
            c.alto >> 16,
            sonda.as_mut(),
        );
        if let Some(s) = sonda {
            let bits = [ais::PARED_DELANTE, ais::PARED_LADO1, ais::PARED_LADO2];
            for (k, p) in s.paredes.iter().enumerate() {
                if let Some(p) = p {
                    c.ia.paredes[k] = *p;
                    c.ia.estado |= bits[k];
                }
            }
        }
        // Lo que devuelve `Obj_Move` para `onCollide`: aterrizó o chocó (pared, vacío o borde).
        let (mut aterriza, mut choca) = (false, false);
        if r.choque == Choque::Fuera {
            self.anim.estado |= st::PARED;
            choca = true;
        }
        if r.planos > 0 {
            choca = true;
            if dv[1] > 0x800 && mv[1] < 0 && c.vel[1] > 0 {
                c.vel[1] = 0;
                c.pos.y = c.segura.y;
            }
            c.vel[0] = 0;
            c.vel[2] = 0;
            self.anim.estado |= st::PARED;
        }
        // Suelo: sin suelo debajo vuelve atrás (un borde). Encima de un objeto no lo busca.
        match (!c.sobre).then(|| suelo(esc, c.pos)) {
            None => {}
            Some(None) => {
                c.pos = c.segura;
                if !antes_en_suelo {
                    c.pos.y = Fx(c.suelo_y);
                }
                c.en_suelo = true;
                self.anim.estado |= st::PARED | st::BORDE;
                choca = true;
            }
            Some(Some(s)) => {
                let h = s.altura;
                let d = (c.pos.y.0 >> 16) - h;
                c.suelo_y = h << 16;
                if c.en_suelo {
                    if (-0x20..=0x100).contains(&d) || d >= 0 {
                        c.pos.y = Fx::ent(h);
                    } else if self.anim.flags2 & obj2::PARA_EN_BORDE != 0 && d < -0x39 {
                        c.vel = [0; 3];
                        c.rapidez = 0;
                        c.pos = c.segura;
                        c.en_suelo = antes_en_suelo;
                        self.anim.estado |= st::BORDE;
                        choca = true;
                    } else {
                        c.en_suelo = false;
                        self.anim.estado |= st::DEJA_SUELO;
                    }
                } else if self.anim.flags & obj::GRAVEDAD != 0
                    && !(d < 0 && d.abs() > mv[1].min(0x30) + 0x10)
                {
                    c.pos.y = Fx::ent(h);
                    c.vel[1] = 0;
                    c.en_suelo = true;
                    self.anim.estado &= !st::DEJA_SUELO;
                    aterriza = true;
                }
            }
        }
        c.mov = [0; 3];
        c.segura = c.pos;
        // `Enemy_OnCollide`: al aterrizar se para; contra una pared, se lo pide a su programa.
        if aterriza {
            c.rapidez = 0;
            self.anim.estado |= st::TOPA;
        } else if choca {
            self.anim.peticion |= req::PARED;
        }
    }

    /// El paso de IA (`Ai_Step`): las conductas en marcha.
    pub fn paso_ia(&mut self, esc: &Escenario, vista: &Vista) {
        let modos = self.c.ia.modos;
        self.c.ia.estado &= !(ais::GIRA_MAS | ais::GIRA_MENOS);
        if modos & ai::PAREDES == 0 {
            self.c.ia.estado &= !(ais::PARED_DELANTE | ais::PARED_LADO1 | ais::PARED_LADO2);
        }
        if modos & ai::PERSEGUIR != 0 {
            self.perseguir(vista, false);
        }
        if modos & ai::HUIR != 0 {
            self.perseguir(vista, true);
        }
        if modos & ai::PUNTO != 0 {
            let p = match self.c.ia.punto_meta {
                ALERTA => vista.alerta,
                _ => self.c.meta,
            };
            self.ir_a_punto(p);
        }
        if modos & ai::PUNTO_ESCENA != 0 {
            self.ir_a_punto_escena(esc);
        }
        if modos & ai::PAREDES != 0 && modos & ai::MUEVEN == 0 {
            self.evitar_paredes();
        }
        if modos & ai::RUTA != 0 {
            self.seguir_ruta(esc);
        }
        self.c.ia.estado &= !ais::GIRO_OBJETO;
    }

    /// La cara del objeto en planta (`m[0][2]`, `m[2][2]`), con la matriz del paso anterior.
    fn frente(&self) -> [i32; 3] {
        let m = rot_yxz(angulos(self.c.rot_matriz));
        [m[0][2], 0, m[2][2]]
    }

    /// `Ai_Chase`: gira hacia el perseguido o, con `atras`, le da la espalda.
    fn perseguir(&mut self, vista: &Vista, atras: bool) {
        // Un blanco borrado o roto (`OBJ_DELETED | OBJ_BROKEN`; el jugador muerto) se da por perdido.
        let Some(o) = de_referencia(self.c.ia.objetivo)
            .and_then(|h| vista.otro(h))
            .filter(|o| !o.roto)
        else {
            self.anim.estado |= st::SIN_BLANCO;
            return;
        };
        let f = self.frente();
        let dir = if atras { f.map(|x| -x) } else { f };
        let p = unidades(self.c.pos);
        let q = unidades(o.pos);
        let to = [q[0] - p[0], 0, q[2] - p[2]];
        let giro = self.c.ia.giro as u16 as i32;
        self.girar_hacia(dir, to, giro, aprox(to));
    }

    /// `Ai_GoToPoint`: hacia un punto, con la llegada a menos de `llegada`.
    fn ir_a_punto(&mut self, t: [i32; 3]) {
        let p = unidades(self.c.pos);
        let d = [t[0] - p[0], 0, t[2] - p[2]];
        let k = aprox(d);
        let var = self.c.ia.var_meta;
        self.anim.poner_var(var, k);
        if k < i32::from(self.c.ia.llegada as i16) {
            self.anim.poner_var(var, 0);
            self.anim.estado |= st::EN_PUNTO;
        }
        let f = self.frente();
        self.girar_hacia(f, d, 0x100, k);
    }

    /// `Ai_GoToScenePoint`: al punto de la escena, pasando antes por su aproximación.
    fn ir_a_punto_escena(&mut self, esc: &Escenario) {
        let Some(pt) = usize::try_from(self.c.ia.punto)
            .ok()
            .and_then(|i| esc.puntos.get(i))
        else {
            return;
        };
        let ia = &self.c.ia;
        let a = if ia.aproximacion {
            [ia.aprox[0], i32::from(pt.pos[1]), ia.aprox[1]]
        } else {
            ia.destino
        };
        let p = unidades(self.c.pos);
        let d = [a[0] - p[0], 0, a[2] - p[2]];
        let dist = aprox(d);
        let var = ia.var_punto;
        let llegada = i32::from(ia.llegada as i16);
        self.anim.poner_var(var, dist);
        let pd = [i32::from(pt.dir[0]), 0, i32::from(pt.dir[2])];
        if self.c.ia.aproximacion {
            let n = d.map(|x| -x);
            if dist < llegada || punto(pd, n) < 0 {
                self.c.ia.aproximacion = false;
            }
        } else if dist < llegada {
            self.anim.poner_var(var, 0);
            self.anim.estado |= st::EN_PUNTO;
        }
        let f = self.frente();
        self.girar_hacia(f, d, 0x100, dist);
    }

    /// `Ai_FollowPath`: sigue los puntos de su ruta.
    fn seguir_ruta(&mut self, esc: &Escenario) {
        let Some(camino) = usize::try_from(self.c.ia.camino)
            .ok()
            .and_then(|i| esc.caminos.get(i))
        else {
            return;
        };
        let pts = &camino.puntos;
        let n = pts.len() as i32;
        if n == 0 {
            return;
        }
        let p = unidades(self.c.pos);
        let q = unidades(self.c.previa);
        let movido = aprox([p[0] - q[0], 0, p[2] - q[2]]);
        let mut d;
        let mut dist;
        let mut vueltas = 0;
        loop {
            let w = self.c.ia.waypoint.clamp(0, n - 1);
            self.c.ia.waypoint = w;
            let pt = pts[w as usize].map(i32::from);
            d = [pt[0] - p[0], 0, pt[2] - p[2]];
            dist = aprox(d);
            let mut prev = w - self.c.ia.paso_camino;
            if prev < 0 {
                prev = 1;
            } else if prev >= n {
                prev = n - 2;
            }
            let from = pts[prev.clamp(0, n - 1) as usize].map(i32::from);
            let seg = [pt[0] - from[0], 0, pt[2] - from[2]];
            let dot = punto(d, seg);
            vueltas += 1;
            if (movido < dist && dist >= 0x4C && dot > 0) || vueltas > n + 2 {
                break;
            }
            let ia = &mut self.c.ia;
            match ia.modo_camino {
                ruta::ADELANTE => {
                    if ia.waypoint >= n - 1 {
                        self.anim.estado |= st::RUTA_FIN;
                        ia.waypoint = 0;
                    } else {
                        self.anim.estado |= st::EN_PUNTO;
                        ia.waypoint += 1;
                    }
                }
                ruta::ATRAS => {
                    if ia.waypoint <= 0 {
                        self.anim.estado |= st::RUTA_INICIO;
                        ia.waypoint = n - 1;
                    } else {
                        self.anim.estado |= st::EN_PUNTO;
                        ia.waypoint -= 1;
                    }
                }
                _ => {
                    if ia.waypoint <= 0 {
                        self.anim.estado |= st::RUTA_INICIO;
                        ia.waypoint = 1;
                        ia.paso_camino = 1;
                    } else if ia.waypoint >= n - 1 {
                        self.anim.estado |= st::RUTA_FIN;
                        ia.waypoint = n - 2;
                        ia.paso_camino = -1;
                    } else {
                        self.anim.estado |= st::EN_PUNTO;
                        ia.waypoint += ia.paso_camino;
                    }
                }
            }
        }
        let f = self.frente();
        self.girar_hacia(f, d, 0xC0, dist);
    }

    /// `Ai_TurnToward`: gira hacia `to` (la cara es `dir`) como mucho `giro` por paso, y frena y encoge
    /// sus radios dentro de la distancia de frenado.
    fn girar_hacia(&mut self, dir: [i32; 3], to: [i32; 3], giro: i32, dist: i32) {
        let c = &mut self.c;
        let n = c.ia.lenta;
        if n != 0 {
            if dist <= n {
                let m = (dist << 16) / n;
                c.ia.rapidez = m;
                c.escala_vel = m;
                c.radio = (c.ia.radio * m) >> 16;
                c.radio_pared = (c.ia.radio_pared * m) >> 16;
                let l = (c.ia.lado_pared & 1) as usize;
                c.ia.sonda[l] = (c.ia.sonda_base[l] * m) >> 16;
            } else {
                c.escala_vel = 0x1_0000;
                c.ia.rapidez = c.ia.crucero;
                c.radio = c.ia.radio;
                c.radio_limites = c.ia.radio_limites;
                let l = (c.ia.lado_pared & 1) as usize;
                c.ia.sonda[l] = c.ia.sonda_base[l];
            }
        }
        let mut cy = cruz_y(dir, to);
        cy >>= if dist > 2000 { 2 } else { 1 };
        let mut turn = i32::from(giro as i16);
        if cy < -32 {
            c.ia.estado |= ais::GIRA_MENOS;
            turn = if cy + turn < 0 { -turn } else { cy };
        } else if cy > 32 {
            c.ia.estado |= ais::GIRA_MAS;
            if cy - turn <= 0 {
                turn = cy;
            }
        } else if punto(to, dir) < 0 {
            if cy < 0 {
                turn = -turn;
                c.ia.estado |= ais::GIRA_MENOS;
            } else {
                c.ia.estado |= ais::GIRA_MAS;
            }
        } else {
            turn = 0;
        }
        if c.ia.modos & ai::PAREDES != 0 {
            self.evitar_paredes();
        }
        let c = &mut self.c;
        if c.ia.estado & (ais::GIRA_MAS | ais::GIRA_MENOS) != 0 {
            let mut r = c.rot[1].wrapping_add(i32::from(turn as i16) << 16);
            while r < -0x800_0000 {
                r += 0x1000_0000;
            }
            while r > 0x800_0000 {
                r -= 0x1000_0000;
            }
            c.rot[1] = r;
        }
    }

    /// `Ai_AvoidWalls`: con una pared delante se pone paralelo a ella (un cuarto de vuelta desde su
    /// normal), hacia el lado contrario a la pared lateral o, sin ella, según de qué lado la cortó; solo
    /// con una lateral, paralelo a esa. No gira hacia un lado si ya giraba hacia el otro. Con paredes a
    /// los dos lados cuenta la más cercana.
    fn evitar_paredes(&mut self) {
        let c = &mut self.c;
        let ia = &mut c.ia;
        let mut estado = ia.estado;
        let w = ia.paredes;
        let ang = |k: usize| ratan2(i32::from(w[k].n[0]), i32::from(w[k].n[2]));
        if estado & (ais::PARED_LADO1 | ais::PARED_LADO2) == ais::PARED_LADO1 | ais::PARED_LADO2 {
            estado &= if w[1].dist <= w[2].dist {
                !ais::PARED_LADO2
            } else {
                !ais::PARED_LADO1
            };
        }
        if estado & ais::PARED_DELANTE != 0 {
            c.giro[1] = 0;
            if estado & ais::PARED_LADO2 != 0 {
                if estado & ais::GIRA_MENOS == 0 {
                    c.rot[1] = (ang(0) + 0x400) << 16;
                }
                ia.estado &= !ais::GIRA_MAS;
            } else if estado & ais::PARED_LADO1 != 0 {
                if estado & ais::GIRA_MAS == 0 {
                    c.rot[1] = (ang(0) - 0x400) << 16;
                }
                ia.estado &= !ais::GIRA_MENOS;
            } else if w[0].cruce > 0 {
                c.rot[1] = (ang(0) - 0x400) << 16;
                ia.estado &= !ais::GIRA_MENOS;
            } else {
                c.rot[1] = (ang(0) + 0x400) << 16;
                ia.estado &= !ais::GIRA_MAS;
            }
        } else if estado & ais::PARED_LADO1 != 0 {
            if estado & ais::GIRA_MAS == 0 {
                c.rot[1] = (ang(1) - 0x400) << 16;
            }
            ia.estado &= !ais::GIRA_MENOS;
        } else if estado & ais::PARED_LADO2 != 0 {
            if estado & ais::GIRA_MENOS == 0 {
                c.rot[1] = (ang(2) + 0x400) << 16;
            }
            ia.estado &= !ais::GIRA_MAS;
        }
    }

    /// `Enemy_OnDamage` con `Obj_DefaultOnDamage` y `Obj_Hurt`: el golpe de frente o por la espalda, el
    /// daño, el tiro en la cabeza (la mitad de las veces salta lo que lleva en ella: con casco sobrevive)
    /// y la salud en % para el programa, que por debajo del 10 % mata. `tipo` es el del causante y
    /// `desde` dónde estaba al empezar su paso. Devuelve si murió con este golpe.
    /// En `sonidos`, el del casco que salta o el del tiro en la cabeza.
    pub fn danar(
        &mut self,
        g: &Herida,
        esc: &Escenario,
        rand: &mut Rand,
        sonidos: &mut Vec<crate::sonido::Sonido>,
    ) -> bool {
        let Herida {
            pieza,
            dano,
            tipo,
            desde,
            centro,
            frente,
            de_actor,
            con_pieza,
        } = *g;
        let estaba = self.muerto();
        let antes = self.c.vida;
        let clase = self.c.piezas.get(pieza).map_or(1, |p| p[0]);
        // `Obj_DefaultOnDamage`: una pieza contra una pieza gastada no hace nada.
        if con_pieza.is_none() || clase != proyectil::parte::GASTADA {
            let dano = proyectil::escalar(dano, clase);
            // `Obj_FacesAlong` con su matriz (`obj->m`, obj_collide.c:594-596).
            let m = rot_yxz(angulos(self.c.rot_matriz));
            let z = [m[0][2], m[1][2], m[2][2]];
            let v = resta(unidades(desde), centro);
            self.anim.estado |= if punto(z, v) > 0 {
                st::GOLPE_DELANTE
            } else {
                st::GOLPE_DETRAS
            };
            if let Some(y) = con_pieza {
                let dy = self.c.pos.y.0.wrapping_sub(y) >> 16;
                if dy > 0 {
                    self.anim.estado |= anim::st::GOLPE_ARRIBA;
                } else if dy < 0 {
                    self.anim.estado |= anim::st::GOLPE_ABAJO;
                }
            }
            // Un disparo hiere siempre; una pieza, solo si hace daño.
            if con_pieza.is_none() || dano != 0 {
                self.herir(dano);
            }
        }
        let set = |a: &mut Animador, n, v| a.poner_var(n, v);
        set(&mut self.anim, evar::HERIDO_POR, tipo);
        set(&mut self.anim, evar::PIEZA, pieza as i32);
        if self.clase == ClaseActor::Perro {
            // `Dog_OnDamage`: solo la salud en %.
            if self.anim.var(evar::VIDA, &anim::Sistema::default()) != -1 {
                let pct = (i64::from(self.c.vida) * 100 / i64::from(self.c.vida_max)) as i32;
                set(&mut self.anim, evar::VIDA, pct);
            }
            return !estaba && self.muerto();
        }
        // De otro soldado o perro: el daño sin más; si muere, la salud a 0.
        if de_actor {
            if self.muerto() || self.c.vida < 0 {
                if self.anim.var(evar::VIDA, &anim::Sistema::default()) != -1 {
                    set(&mut self.anim, evar::VIDA, 0);
                }
                self.c.vida = 0;
            }
            return !estaba && self.muerto();
        }
        if self.c.vida != antes && pieza == 0 {
            let fuera = att::CAYENDO | att::CAMBIO | att::EN_SUELO | att::POSADO;
            let salta = self
                .c
                .acoples
                .get(1)
                .is_some_and(|a| a.flags & att::VISTO != 0 && a.flags & fuera == 0);
            if salta && rand.hasta(100) < 50 {
                let suelo = self.c.pos.y.0;
                let a = &mut self.c.acoples[1];
                let d = esc.sueltas.get(1).copied().unwrap_or_default();
                if d.modelo != 0 {
                    a.modelo = d.modelo;
                }
                a.lanzar(&d, frente, 0x4000_0000, rand);
                a.junta = 0;
                a.flags |= att::CAYENDO;
                a.caer(esc, suelo);
                let casco = CASCOS.contains(&a.modelo);
                if !casco {
                    let v = self.c.vida;
                    self.herir(v);
                }
                if tipo != tipo::EXPLOSION {
                    use crate::sonido::{Sonido, snd0};
                    let n = if casco { snd0::CASCO } else { snd0::CABEZA };
                    let s = Sonido::new(0, n, Some(self.entidad), self.c.pos, 0x2_0000);
                    sonidos.push(s.tono(0x1_0000, 0x1800));
                }
            } else {
                let v = self.c.vida;
                self.herir(v);
            }
        }
        if self.anim.var(evar::VIDA, &anim::Sistema::default()) != -1 {
            if self.muerto() || self.c.vida <= 0 {
                set(&mut self.anim, evar::VIDA, 0);
                self.c.vida = 0;
                self.anim.flags |= obj::MUERTO;
            } else {
                let pct = (i64::from(self.c.vida) * 100 / i64::from(self.c.vida_max)) as i32;
                set(&mut self.anim, evar::VIDA, pct);
                if pct < VIDA_MINIMA {
                    let v = self.c.vida;
                    self.herir(v);
                }
            }
        }
        !estaba && self.muerto()
    }

    /// `Obj_Hurt`: resta salud; a cero, muerto.
    fn herir(&mut self, dano: i32) {
        if crate::objetos::herir(&mut self.c.vida, self.anim.invulnerable, dano) == Some(true)
            && self.anim.flags & obj::MUERTO == 0
        {
            self.anim.estado |= st::MURIO;
            self.anim.flags |= obj::MUERTO;
        }
    }
}

/// `Obj_SetPartKinds` en las piezas `piezas` (clase, radio y daño) de un soldado o un perro con las
/// partes `partes` de su modelo: en las de las zonas `zonas`, la clase, el radio y el daño (16.16) dados;
/// 0, sin cambiar; negativos, los de partida (el radio, el del modelo por `ancho`, que es el `baseRadius` del
/// original: [`PIEZAS_ANCHAS`] con `RENDER_WIDE_PARTS`, 1 sin él).
pub fn poner_piezas(
    piezas: &mut [[i32; 3]],
    partes: &[crate::escenario::Parte],
    ancho: i32,
    zonas: i32,
    kind: i32,
    radio: i32,
    dano: i32,
) {
    for (p, base) in piezas.iter_mut().zip(partes) {
        if base.zonas & zonas == 0 {
            continue;
        }
        if kind > 0 {
            p[0] = kind;
        } else if kind < 0 {
            p[0] = base.clase;
        }
        if radio > 0 {
            p[1] = radio;
        } else if radio < 0 {
            p[1] = base.radio * ancho;
        }
        if dano > 0 {
            p[2] = dano;
        } else if dano < 0 {
            p[2] = base.dano_base;
        }
    }
}

/// Las veces que el radio de las piezas de los soldados y los perros es el de su modelo con la ayuda al
/// apuntar.
pub const ANCHO_PIEZAS: i32 = PIEZAS_ANCHAS;

/// El entorno del programa de un personaje en su paso.
struct Ctx<'a> {
    esc: &'a Escenario,
    actor: &'a ModeloActor,
    c: &'a mut Cuerpo,
    vista: &'a Vista,
    sal: &'a mut Salida,
    yo: Handle,
    def: u16,
    modelo: u32,
    clase: ClaseActor,
    instancia: i32,
    /// [`Enemigo::ancho`].
    ancho: i32,
    blanco: Option<usize>,
}

/// El objeto del que habla una orden.
#[derive(Clone, Copy)]
enum Sujeto {
    Nada,
    Yo,
    Otro(usize),
}

impl Ctx<'_> {
    fn jugador(&self) -> Option<&Otro> {
        self.blanco.and_then(|i| self.vista.otros.get(i))
    }

    fn tipo(&self) -> i32 {
        match self.clase {
            ClaseActor::Soldado => tipo::SOLDADO,
            ClaseActor::Perro => tipo::PERRO,
        }
    }

    /// `Enemy_SetRangeVars`: los alcances lejos, medio y cerca; con el jugador agachado, menores.
    fn alcances(&mut self, a: &mut Animador) {
        let cerca = match self.vista.cerca.or(self.sal.cerca) {
            Some(c) => c,
            None => {
                let c = self.c.ia.alcance_vista / 3;
                self.sal.cerca = Some(c);
                c
            }
        };
        let s = i32::from(self.c.ia.alcance_vista as i16);
        let (x, y, z) = if self.jugador().is_some_and(|j| j.agachado) {
            (s - (s >> 2), (s >> 1) - (s >> 3), s >> 2)
        } else {
            (s, s >> 1, cerca)
        };
        a.poner_var(evar::ALCANCE_LEJOS, i32::from(x as i16));
        a.poner_var(evar::ALCANCE_MEDIO, i32::from(y as i16));
        a.poner_var(evar::ALCANCE_CERCA, i32::from(z as i16));
    }

    /// El objeto de un valor de variable.
    fn objeto(&self, v: i32) -> Sujeto {
        let Some(h) = de_referencia(v) else {
            return Sujeto::Nada;
        };
        if h == self.yo {
            return Sujeto::Yo;
        }
        // El C usa el puntero tal cual, sin mirar `OBJ_DEAD` (`AnimCmd_Query`, anim_cmd.c:1012;
        // `AnimCmd_SetOnObj`, :669; `AnimCmd_GetQuadrant`, :1526; `AnimCmd_RequestTo` y `AnimCmd_FaceObj`):
        // el jugador o el soldado muertos siguen ahí. Solo las búsquedas por tipo los saltan (`por_tipo`,
        // `mas_cercano`). Los borrados ya no están en la vista.
        let i = self.vista.otros.iter().position(|o| o.h == h);
        // Divergencia: con varios jugadores, «el jugador» que guarda el programa (la variable 0x1F
        // de su primera animación) es el que atiende ahora.
        if i.is_some_and(|i| self.vista.otros[i].jugador.is_some())
            && let Some(b) = self.blanco
        {
            return Sujeto::Otro(b);
        }
        i.map_or(Sujeto::Nada, Sujeto::Otro)
    }

    /// `Obj_FindByType`: el de ese tipo e instancia (de los jugadores, el que atiende).
    fn por_tipo(&self, t: i32, n: i32) -> Sujeto {
        // `Obj_FindByType` (objects.c:1931) salta los objetos con `OBJ_DEAD`: el jugador muerto lo lleva
        // (obj_collide.c:136, :203), así que no lo encuentra.
        if t == tipo::JUGADOR {
            return self
                .blanco
                .filter(|&b| self.vista.otros.get(b).is_some_and(|o| o.vivo))
                .map_or(Sujeto::Nada, Sujeto::Otro);
        }
        if t == self.tipo() && n == self.instancia {
            return Sujeto::Yo;
        }
        self.vista
            .otros
            .iter()
            .position(|o| o.tipo == t && o.instancia == n && o.vivo && o.h != self.yo)
            .map_or(Sujeto::Nada, Sujeto::Otro)
    }

    /// `Obj_FindNearestOfType`: el vivo más cercano de un tipo, sin los que están a 1000 o más en
    /// altura (de los jugadores, solo el que atiende).
    fn mas_cercano(&self, t: i32) -> Sujeto {
        let candidatos = self.vista.otros.iter().enumerate().filter(|&(i, o)| {
            let otro_jugador = t == tipo::JUGADOR && Some(i) != self.blanco;
            o.tipo == t && o.h != self.yo && o.vivo && !otro_jugador
        });
        el_mas_cercano(self.c.pos, candidatos.map(|(i, o)| (i, o.pos)))
            .map_or(Sujeto::Nada, Sujeto::Otro)
    }

    /// Posición, altura y si mide la mitad (`OBJ2_CROUCHED`) de un sujeto.
    fn datos(&self, s: Sujeto) -> Option<(Vec3Fx, i32, bool)> {
        match s {
            Sujeto::Nada => None,
            Sujeto::Yo => Some((self.c.pos, self.c.alto, false)),
            Sujeto::Otro(i) => {
                let o = &self.vista.otros[i];
                Some((o.pos, o.alto, o.flags2 & obj2::AGACHADO != 0))
            }
        }
    }

    fn ref_de(&self, s: Sujeto) -> i32 {
        match s {
            Sujeto::Nada => 0,
            Sujeto::Yo => referencia(self.yo),
            Sujeto::Otro(i) => referencia(self.vista.otros[i].h),
        }
    }

    fn ve(&self, a: &Animador, s: Sujeto, alcance: i32) -> bool {
        let Some((pos, alto, agachado)) = self.datos(s) else {
            return false;
        };
        puede_ver(
            self.esc,
            self.c,
            foto(self.actor, a),
            pos,
            alto,
            agachado,
            alcance,
        )
    }

    /// `Ai_InSightsOf` con el jugador: la recta de su arma (desde su vista), trazada por el centro de
    /// su esfera de límites, pasa a menos del radio de límites del centro del objeto.
    fn en_la_mira(&self) -> bool {
        let Some(j) = self.jugador() else {
            return false;
        };
        let dir = proyectil::direccion(j.rot_y >> 16, j.cabeceo >> 16);
        let a = j.centro.map(i32::from);
        let alto = match self.clase {
            ClaseActor::Soldado => -0x78,
            ClaseActor::Perro => -0x32,
        };
        let b = centro_de(self.c, alto).map(i32::from);
        let t = resta(b, a).map(|x| i64::from(x as i16));
        let d = dir.map(i64::from);
        let cr = [
            (t[1] * d[2] - t[2] * d[1]) >> 12,
            (t[2] * d[0] - t[0] * d[2]) >> 12,
            (t[0] * d[1] - t[1] * d[0]) >> 12,
        ];
        let r = i64::from(self.c.radio_limites);
        r * r >= cr.iter().map(|x| x * x).sum::<i64>()
    }

    /// `Ai_SetScenePoint`: destino y aproximación de un punto de la escena según el lado por el que se
    /// entra. Devuelve si hay aproximación y no toca la IA del objeto con `probar`.
    fn fijar_punto(&mut self, idx: i32, probar: bool) -> Option<(bool, [i32; 2], [i32; 3])> {
        let pt = *self.esc.puntos.get(usize::try_from(idx).ok()?)?;
        let (dx, dz) = (i32::from(pt.dir[0]), i32::from(pt.dir[2]));
        let pos = pt.pos.map(i32::from);
        let p = unidades(self.c.pos);
        let d2 = resta(pos, p);
        let (mut ax, mut az, mut ox, mut oz) = (0, 0, 0, 0);
        let mut aproximacion = true;
        let lado = pt.lado;
        if lado == 4 {
            aproximacion = false;
        } else if dx.abs() > dz.abs() {
            let s = dx.signum();
            match (s, lado) {
                (-1, 1) | (1, 2) => {
                    az = 100;
                    oz = -40;
                }
                (-1, 2) | (1, 1) => {
                    az = -100;
                    oz = 40;
                }
                _ => aproximacion = false,
            }
        } else {
            let s = dz.signum();
            match (s, lado) {
                (-1, 1) | (1, 2) => {
                    ax = -100;
                    ox = 40;
                }
                (-1, 2) | (1, 1) => {
                    ax = 100;
                    ox = -40;
                }
                _ => aproximacion = false,
            }
        }
        if aprox(d2) < 0xFA {
            aproximacion = false;
        }
        let destino = if pt.clase != 8 {
            ax += pos[0] + ox - ((dx * 25) >> 12);
            az += pos[2] + oz - ((dz * 25) >> 12);
            [
                pos[0] + ox - ((dx * 5) >> 10),
                pos[1],
                pos[2] + oz - ((dz * 5) >> 10),
            ]
        } else {
            pos
        };
        if !probar {
            let ia = &mut self.c.ia;
            ia.aproximacion = aproximacion;
            ia.aprox = [ax, az];
            ia.destino = destino;
            ia.ocupado = idx;
        }
        Some((aproximacion, [ax, az], destino))
    }

    /// `Obj_SetPartKinds`: en las piezas de las zonas `zonas`, la clase, el radio y el daño (16.16)
    /// dados; 0, sin cambiar; negativos, los de partida (el radio, el de su modelo por
    /// [`Enemigo::ancho`]).
    fn poner_piezas(&mut self, zonas: i32, kind: i32, radio: i32, dano: i32) {
        let Some(g) = self.esc.golpe(self.modelo) else {
            return;
        };
        poner_piezas(
            &mut self.c.piezas,
            &g.partes,
            self.ancho,
            zonas,
            kind,
            radio,
            dano,
        );
    }

    /// `Ai_ReleaseScenePoint`: si el punto que tiene (`heldPoint`, que no se olvida) lo ocupa él, lo
    /// deja libre y deja de estar en él.
    fn soltar_punto(&mut self, a: &mut Animador) {
        let k = self.c.ia.ocupado;
        if k >= 0 && self.usuario(k) == Some(self.yo) {
            self.puntos_vivos()[k as usize].usuario = 0;
            a.flags2 &= !obj2::EN_PUNTO;
        }
    }

    /// Los puntos de la escena con lo que les cambia la orden 53 (al empezar, los del nivel).
    fn puntos_vivos(&mut self) -> &mut [PuntoVivo] {
        let n = self.esc.puntos.len();
        if self.sal.puntos.len() != n {
            self.sal.puntos = self
                .esc
                .puntos
                .iter()
                .map(|p| PuntoVivo {
                    var: p.var,
                    usuario: 0,
                })
                .collect();
        }
        &mut self.sal.puntos
    }

    /// La variable del guion del punto `k`.
    fn var_punto(&self, k: usize) -> i32 {
        match self.sal.puntos.get(k) {
            Some(p) => p.var,
            None => self.esc.puntos.get(k).map_or(0, |p| p.var),
        }
    }

    /// Quién ocupa el punto `k`, si sigue existiendo (`Handle_IsStale`, `inl_ObjFromHandle`).
    fn usuario(&self, k: i32) -> Option<Handle> {
        let u = self.sal.puntos.get(usize::try_from(k).ok()?)?.usuario;
        let h = de_referencia(u)?;
        (h == self.yo || self.vista.otros.iter().any(|o| o.h == h)).then_some(h)
    }

    /// `Ai_ResetSize`.
    fn tamano(&mut self) {
        self.c.tamano();
    }

    /// `Ai_FindScenePoint`: el punto más cercano a menos de `maxd` de las clases de `mascara`, más cerca
    /// del objeto que del jugador y de cara a él (con la clase 8, sin esas dos).
    fn buscar_punto(&self, maxd: i32, salta: i32, mascara: i32) -> i32 {
        let Some(j) = self.jugador() else {
            return -1;
        };
        buscar_punto(
            &self.esc.puntos,
            self.c.pos,
            j.pos,
            maxd,
            salta,
            mascara,
            |i| self.usuario(i).is_some(),
        )
    }

    /// `Obj_ProbeMove`: paso libre a `dist` en una de cuatro direcciones de sus ejes.
    fn probar(&self, a: &Animador, dirs: i32, dist: i32) -> i32 {
        let sv = match dirs & 0xF {
            1 => [-dist, 0, 0],
            2 => [dist, 0, 0],
            4 => [0, 0, dist],
            8 => [0, 0, -dist],
            _ => return 0,
        };
        // Con su matriz (`obj->m`), la del final de su paso anterior.
        let m: Matriz = rot_yxz(angulos(self.c.rot_matriz));
        let w = girar(&m, sv.map(|x| x as i16));
        let p = unidades(self.c.pos);
        let h = if dirs & 0x10 != 0 {
            self.c.alto
        } else {
            self.c.alto >> 1
        };
        let ay = self.c.pos.y.0 - h;
        let desde = Vec3Fx::new(self.c.pos.x, Fx(ay), self.c.pos.z);
        let hasta = Vec3Fx::new(Fx((p[0] + w[0]) << 16), Fx(ay), Fx((p[2] + w[2]) << 16));
        if rayo::mundo(self.esc, desde, hasta).is_some() {
            return 0;
        }
        if a.flags2 & obj2::PARA_EN_BORDE != 0 {
            let y = crate::suelo::suelo_coll(self.esc, hasta, true);
            if (self.c.pos.y.0 >> 16) - y < -400 {
                return 0;
            }
        }
        dist + 1
    }

    /// El sonido del arma al disparar, de su banco o del del modelo, con la curva de distancia `alcance`.
    fn sonido_arma(&mut self, w: &ArmaEnemigo, alcance: u8) {
        let Ok(muestra) = i16::try_from(w.sonido) else {
            return;
        };
        let banco = crate::sonido::banco(w.banco, self.actor.banco);
        let s = crate::sonido::Sonido::new(banco, muestra, Some(self.yo), self.c.pos, 0x1_0000)
            .tono(0x1_0000, 0x1800)
            .alcance(alcance);
        self.sal.sonidos.push(s);
    }

    /// `Enemy_Fire`: ráfagas con pausas o un tiro apuntado al jugador.
    fn disparar(&mut self, a: &mut Animador, arma: i32, f: Option<Foto>, rand: &mut Rand) {
        let w = usize::try_from(arma)
            .ok()
            .and_then(|i| self.esc.armas_enemigo.get(i))
            .copied()
            .unwrap_or_default();
        let j = self.jugador().cloned();
        let estado = self.c.fuego.estado;
        let Some(j) = j.filter(|_| estado != efire::NADA) else {
            let fu = &mut self.c.fuego;
            fu.espera = (fu.espera - 1).max(0);
            if fu.rafaga == 0 && fu.pausa != 0 {
                fu.pausa -= 1;
            }
            return;
        };
        let spread = self.c.ia.dispersion as u16 as i16 as i32;
        let blanco = [
            j.pos.x.0 >> 16,
            (j.pos.y.0 - (j.alto >> 1)) >> 16,
            j.pos.z.0 >> 16,
        ];
        let dano = self
            .esc
            .soldados
            .get(usize::from(self.def))
            .map_or(0, |d| d.dano)
            << 16;
        if estado == efire::UNA {
            if w.cohete {
                let mut t = self.tiro(f, &w, Some(blanco), Clase::Cohete, 0x82, DANO_COHETE);
                t.temblar(false, spread, rand);
                self.sal.proyectiles.push(t.p);
                self.sonido_arma(&w, 3);
            } else {
                let rap = (rand.rand() % 70) as i32 + 0x258;
                let mut t = self.tiro(f, &w, Some(blanco), Clase::Bala, rap, dano);
                self.retroceder(&mut t);
                t.temblar(j.agachado, spread, rand);
                self.sal.proyectiles.push(t.p);
            }
            self.c.fuego.estado = efire::NADA;
            self.c.fogonazo = true;
            return;
        }
        if !matches!(
            estado,
            efire::RAFAGAS | efire::DELANTE | efire::CUALQUIER_ANGULO
        ) {
            return;
        }
        let fu = self.c.fuego;
        if fu.pausa == 0 {
            let fu = &mut self.c.fuego;
            fu.pausa = (w.pausa + rand_o0(rand, w.pausa_azar)) & 0xFF;
            fu.rafaga = (w.rafaga + rand_o0(rand, w.rafaga_azar)) & 0xFF;
            fu.espera = 0;
            return;
        }
        if fu.espera != 0 {
            self.c.fuego.espera -= 1;
            return;
        }
        if fu.rafaga == 0 {
            self.c.fuego.pausa -= 1;
            return;
        }
        self.c.fuego.espera = (w.espera + rand_o0(rand, w.espera_azar)) & 0xFF;
        let ang = angulo_a(self.c.pos, self.c.rot[1], j.pos).abs();
        if ang >= 0x15E && estado != efire::CUALQUIER_ANGULO && estado != efire::DELANTE {
            return;
        }
        let hacia = (estado != efire::DELANTE).then_some(blanco);
        if w.cohete {
            let mut t = self.tiro(f, &w, hacia, Clase::Cohete, 0x96, DANO_COHETE);
            if hacia.is_some() {
                t.temblar(false, spread, rand);
            }
            self.sal.proyectiles.push(t.p);
        } else {
            let rap = (rand.rand() % 70) as i32 + 0x258;
            let mut t = self.tiro(f, &w, hacia, Clase::Bala, rap, dano);
            self.retroceder(&mut t);
            if hacia.is_some() {
                if j.agachado {
                    let c = rand_o0(rand, 40) - 20;
                    let g = rand_o0(rand, 180) - 90;
                    t.desviar(c, g);
                } else {
                    t.temblar(false, spread, rand);
                }
            }
            self.sal.proyectiles.push(t.p);
        }
        self.sonido_arma(&w, if w.cohete { 3 } else { 0 });
        self.c.fogonazo = true;
        let fu = &mut self.c.fuego;
        fu.rafaga -= 1;
        if fu.rafaga == 0 {
            a.peticion |= req::FIN_RAFAGA;
        }
    }

    /// Los puntos de atrás y de la boca del cañón en el mundo (`Weapon_GetBarrelPoints`): de la bala,
    /// los vértices del arma que lleva en la mano (el acople 0) con su matriz; del cohete, dos
    /// articulaciones suyas. Sin ellos, la mano de la pose y su giro.
    fn cana(&self, f: Option<&Foto>, w: &ArmaEnemigo) -> Option<[[i32; 3]; 2]> {
        let p = unidades(self.c.pos);
        if w.cohete {
            let f = f?;
            let m = rot_yxz(angulos(self.c.rot));
            let mundo = |j: i32| -> Option<[i32; 3]> {
                let v = girar(&m, f.punto(j, [0; 3])?.map(|x| x as i16));
                Some(std::array::from_fn(|k| p[k] + v[k]))
            };
            return Some([mundo(w.atras)?, mundo(w.boca)?]);
        }
        let [atras, boca] = w.cana?;
        let a = self.c.acoples.first().filter(|a| a.modelo != 0)?;
        Some([vertice_en_el_mundo(a, atras), vertice_en_el_mundo(a, boca)])
    }

    /// Un proyectil desde la boca del arma hacia `hacia` o, sin él, en la dirección del cañón
    /// (`Projectile_Aim` con `Vec_AnglesTo`).
    fn tiro(
        &self,
        f: Option<Foto>,
        w: &ArmaEnemigo,
        hacia: Option<[i32; 3]>,
        clase: Clase,
        rapidez: i32,
        dano: i32,
    ) -> Tiro {
        // `Projectile_AimAngles` (`Vec_AnglesTo` con `SquareRoot0` de la suma en 32 bits).
        let angulos_a = crate::arma_fija::angulos;
        let (boca, (g, c)) = match self.cana(f.as_ref(), w) {
            Some([atras, boca]) => (
                boca,
                hacia.map_or_else(|| angulos_a(atras, boca), |t| angulos_a(boca, t)),
            ),
            None => {
                let m = rot_yxz(angulos(self.c.rot));
                let off = self.c.acoples.first().map_or([0; 3], |a| a.offset);
                let mano = f
                    .and_then(|f| f.punto(MANO, off))
                    .unwrap_or([0, -0xA0, 0x30]);
                let v = girar(&m, mano.map(|x| x as i16));
                let p = unidades(self.c.pos);
                let boca: [i32; 3] = std::array::from_fn(|k| p[k] + v[k]);
                let a = hacia.map_or((self.c.rot[1] >> 16, self.c.rot[0] >> 16), |t| {
                    angulos_a(boca, t)
                });
                (boca, a)
            }
        };
        let pos = Vec3Fx::new(Fx(boca[0] << 16), Fx(boca[1] << 16), Fx(boca[2] << 16));
        Tiro {
            p: Proyectil {
                clase,
                tirador: Tirador::Enemigo(self.yo),
                arma: 0,
                pos,
                previo: pos,
                vel: proyectil::velocidad(proyectil::direccion(g, c), rapidez),
                vida: if clase == Clase::Cohete {
                    VIDA_COHETE
                } else {
                    VIDA_BALA
                },
                dano,
                sin_choque: 0,
                espoleta: 0,
                gravedad: 0,
                rodando: false,
                choco: false,
                humo: None,
                salida: None,
                contado: false,
                rebota: false,
                granada: Default::default(),
                quieto: false,
            },
            guinada: g,
            cabeceo: c,
            rapidez,
        }
    }

    /// `Bullet_PullBack`: la bala retrocede tres cuartos de su distancia en planta al tirador; su
    /// trazadora saldrá de la boca (`PROJ_FROM_START`).
    fn retroceder(&self, t: &mut Tiro) {
        let p = &mut t.p;
        p.salida = Some((p.pos, false));
        p.pos = retroceso(p.pos, t.guinada, t.cabeceo, self.c.pos);
        p.previo = p.pos;
    }
}

/// `Bullet_PullBack`: dónde queda la bala en `pos` con el rumbo (`guinada`, `cabeceo`) de su matriz al
/// retroceder tres cuartos de su distancia en planta (`inl_Dist`) al tirador en `tirador`.
pub fn retroceso(pos: Vec3Fx, guinada: i32, cabeceo: i32, tirador: Vec3Fx) -> Vec3Fx {
    let dir = proyectil::direccion(guinada, cabeceo);
    let b = unidades(pos);
    let s = unidades(tirador);
    let mut dist = aprox([b[0] - s[0], 0, b[2] - s[2]]);
    dist -= dist >> 2;
    Vec3Fx::new(
        Fx(pos.x.0 + (((-dir[0] * dist) >> 12) << 16)),
        Fx(pos.y.0 + (((-dir[1] * dist) >> 12) << 16)),
        Fx(pos.z.0 + (((-dir[2] * dist) >> 12) << 16)),
    )
}

/// Un tiro recién creado con sus ángulos, que la dispersión cambia.
struct Tiro {
    p: Proyectil,
    guinada: i32,
    cabeceo: i32,
    rapidez: i32,
}

impl Tiro {
    /// La dispersión de `Enemy_Fire` a los ángulos de su matriz (`o->rot.x`, `o->rot.y`, en 16.16 en el C):
    /// `inl_Jitter` en los dos ([`con_temblor`]) o, con `medio`, `inl_JitterHalf` en el cabeceo
    /// ([`con_medio_temblor`]), en ese orden; y rehace la velocidad.
    fn temblar(&mut self, medio: bool, s: i32, rand: &mut Rand) {
        let c = if medio {
            con_medio_temblor(self.cabeceo << 16, s, rand)
        } else {
            con_temblor(self.cabeceo << 16, s, rand)
        };
        let g = con_temblor(self.guinada << 16, s, rand);
        self.desviar((c >> 16) - self.cabeceo, (g >> 16) - self.guinada);
    }

    /// Suma la dispersión a los ángulos y rehace la velocidad.
    fn desviar(&mut self, cabeceo: i32, guinada: i32) {
        self.cabeceo += cabeceo;
        self.guinada += guinada;
        self.p.vel = proyectil::velocidad(
            proyectil::direccion(self.guinada, self.cabeceo),
            self.rapidez,
        );
    }
}

/// `Obj_DefaultOnDamage` (obj_collide.c:655-668): el daño de un golpe, el del causante (`dano`) o, si golpea con una
/// pieza (`pieza`, su clase y su daño), el de la pieza si es de las que golpean (`IS_HIT_PART`) y 0 si no.
pub fn dano_del_causante(dano: i32, pieza: Option<(i32, i32)>) -> i32 {
    match pieza {
        None => dano,
        Some((clase, d)) if proyectil::es_golpe(clase) => d,
        Some(_) => 0,
    }
}

/// `inl_Jitter` (enemy_attach.c:340-342): el ángulo `x` (16.16) más `RAND_SIGNED(s)` unidades, con `s` en 16 bits.
pub fn con_temblor(x: i32, s: i32, rand: &mut Rand) -> i32 {
    x.wrapping_add(rand.con_signo(i32::from(s as i16)) << 16)
}

/// `inl_JitterHalf` (enemy_attach.c:345-347): el ángulo `x` (16.16) más un número de [−s/2, s/2) unidades, con `s` en
/// 16 bits (con `s` 0, nada y sin gastar).
pub fn con_medio_temblor(x: i32, s: i32, rand: &mut Rand) -> i32 {
    x.wrapping_add(media(rand, i32::from(s as i16)) << 16)
}

/// `RAND_OR0(n)`.
fn rand_o0(r: &mut Rand, n: i32) -> i32 {
    if n != 0 { r.hasta(n) } else { 0 }
}

/// `inl_JitterHalf`: [−s/2, s/2).
fn media(r: &mut Rand, s: i32) -> i32 {
    if s == 0 { 0 } else { (-s >> 1) + r.hasta(s) }
}

/// Los acoples (`Enemy_Draw`, `Enemy_UpdateAttachments`, `Enemy_SetAttachments`).
impl Ctx<'_> {
    /// Coloca en su articulación los que lleva puestos mientras vive (`Enemy_Draw`).
    fn colocar_acoples(&mut self, a: &Animador, f: Option<&Foto>) {
        if a.var(evar::VIDA, self) == -1 {
            return;
        }
        let (rot, pos) = (self.c.rot, self.c.pos);
        for x in &mut self.c.acoples {
            if x.puesto() {
                x.colocar(rot, pos, f);
            }
        }
    }

    /// `Enemy_UpdateAttachments`: los que caen (y suenan al botar), los que se quedan donde estaban al
    /// morir y los que giran en el suelo hasta su reposo; el arma, al pararse, suelta el recogible del
    /// soldado.
    fn paso_acoples(&mut self, a: &Animador, rand: &mut Rand) {
        let muerto = a.var(evar::VIDA, self) == -1;
        // El modelo del arma que lleva según su programa (`g_EnemyWeapons[EVAR_WEAPON & 0xFF]`).
        let arma = (a.var(evar::ARMA, self) & 0xFF) as usize;
        let modelo_arma = self
            .esc
            .armas_enemigo
            .get(arma)
            .map(|w| w.modelo)
            .filter(|&m| m != 0);
        let (suelta, cantidad) = self
            .esc
            .soldados
            .get(usize::from(self.def))
            .map_or((0, 0), |d| (d.suelta, d.cantidad));
        let pies = self.c.pos;
        let suelo = self.c.pos.y.0;
        for (i, x) in self.c.acoples.iter_mut().enumerate() {
            let d = self.esc.sueltas.get(i).copied().unwrap_or_default();
            if x.flags & att::CAYENDO != 0 {
                // Al botar, su sonido (con su parte al azar) del banco del soldado o del suyo, a menos
                // volumen en cada bote.
                if x.caer(self.esc, suelo) && d.sonido >= 0 {
                    let mut muestra = d.sonido;
                    if d.sonido_azar != 0 {
                        muestra += (rand.rand() as i32 * d.sonido_azar) >> 15;
                    }
                    let banco = crate::sonido::banco(d.banco, self.actor.banco);
                    let volumen = 0x1_0000 >> (x.botes - 1).max(0);
                    let s = crate::sonido::Sonido::new(
                        banco,
                        muestra as i16,
                        Some(self.yo),
                        pies,
                        volumen,
                    );
                    self.sal.sonidos.push(s.tono(0x1_0000, 0x1800));
                }
            } else if x.flags & att::VISTO != 0 && muerto {
                if d.modelo != 0 {
                    x.modelo = d.modelo;
                }
                x.flags |= att::CAMBIO;
            }
            if x.flags & att::EN_SUELO != 0 && x.reposar(&d) {
                x.flags &= !att::EN_SUELO;
                if x.flags & att::SUELTA != 0 && suelta != 0 {
                    x.flags = (x.flags & !att::VISTO) | att::USADO;
                    // Botiquines, cantimplora y mensajes caen a sus pies con el modelo de su clase;
                    // las armas, donde quedó la suya y con su modelo.
                    let (pos, rot, modelo) = if A_LOS_PIES.contains(&suelta) {
                        (pies, [0; 3], None)
                    } else {
                        let p = Vec3Fx::new(Fx(x.pos[0]), Fx(x.pos[1]), Fx(x.pos[2]));
                        (p, x.rot, modelo_arma)
                    };
                    self.sal.sueltas.push(Soltado {
                        tipo: suelta,
                        cantidad,
                        pos,
                        rot,
                        modelo,
                    });
                }
            }
        }
    }

    /// `Obj_DistXZ` hasta un punto.
    fn distancia_xz(&self, p: Vec3Fx) -> i32 {
        distancia_xz(self.c.pos, p)
    }

    /// Una granada de la mano `junta` (`Grenade_Create` con el giro del soldado): `rapidez` en su
    /// cabeceo, y luego la velocidad vertical si se da.
    fn granada(
        &mut self,
        f: Option<&Foto>,
        junta: i32,
        guinada: i32,
        rapidez: i32,
        vel_y: Option<i32>,
        rand: &mut Rand,
    ) {
        let pos = punto_en(self.c, f, junta);
        // `RotMatrixX` del cabeceo y `rtv0` de (0, 0, rapidez) (projectile.c:1201).
        let (vy, h) = lanzamiento(self.c.rot[0] >> 16, rapidez);
        let y = vel_y.unwrap_or(vy << 16);
        self.sal.proyectiles.push(proyectil::granada(
            Tirador::Enemigo(self.yo),
            pos,
            guinada,
            h,
            y,
            rand,
        ));
    }

    /// `Enemy_SetAttachments`: la orden `orden` a los acoples que eligen sus bits bajos. `pose` es la del personaje,
    /// para la pieza de golpe de la que sale un acople sin articulación.
    fn ordenar_acoples(
        &mut self,
        orden: i32,
        arg: i32,
        f: Option<&Foto>,
        pose: Option<&crate::anim::Pose>,
        rand: &mut Rand,
    ) {
        let objetivo = self.jugador().map(|o| (o.pos, o.alto));
        let frente = frente(self.vista, self.blanco);
        for i in 0..self.c.acoples.len() {
            let x = self.c.acoples[i];
            if (orden >> i) & 1 == 0 || x.flags & (att::CAYENDO | att::POSADO) != 0 {
                continue;
            }
            let granada = x.flags & att::VISTO != 0 && x.modelo == acople::MODELO_GRANADA;
            if orden & orden::JUNTA != 0 {
                self.c.acoples[i].junta = arg;
            } else if orden & orden::OCULTAR != 0 {
                self.c.acoples[i].flags = (x.flags & !att::VISTO) | att::USADO;
            } else if orden & orden::MOSTRAR != 0 {
                self.c.acoples[i].flags = (x.flags | att::VISTO) & !att::USADO;
            } else if orden & orden::SOLTAR_GRANADA != 0 && i == 2 {
                if x.flags & att::VISTO != 0 {
                    let g = self.c.rot[1] >> 16;
                    self.granada(f, x.junta, g, 0, Some(-0x1_0000), rand);
                    self.c.acoples[i].flags = (x.flags | att::USADO) & !att::VISTO;
                }
            } else if orden & orden::LANZAR != 0 {
                if granada {
                    // Más fuerte cuanto más lejos pasados 700 (de 30 a 100, +5 más allá de 1300) y, lejos,
                    // más alta. El blanco solo da la distancia: sale con el giro del soldado.
                    let (pos, _alto) = objetivo.unwrap_or((self.c.pos, 0));
                    let d = (self.distancia_xz(pos) - 700).max(0);
                    let mut rapidez = ((d >> 4) + 30).min(100);
                    if d > 1300 {
                        rapidez += 5;
                    }
                    let y = if d > 2000 { -0x23_0000 } else { -0x1E_0000 };
                    let g = self.c.rot[1] >> 16;
                    self.granada(f, x.junta, g, rapidez, Some(y), rand);
                    self.c.acoples[i].flags = (x.flags | att::USADO) & !att::VISTO;
                }
            } else if orden & orden::LANZAR_RECTO != 0 {
                if granada {
                    let (pos, _) = objetivo.unwrap_or((self.c.pos, 0));
                    let (p, q) = (unidades(pos), unidades(self.c.pos));
                    // El rumbo al jugador por el suelo, del vector en 16 bits hecho unitario
                    // (`VectorNormalSS`, enemy_attach.c:681-685): `ratan2` cambia con la escala.
                    let v = [(p[0] - q[0]) as i16, 0, (p[2] - q[2]) as i16].map(i32::from);
                    let v = crate::trig::vector_normal(v).0.map(|c| i32::from(c as i16));
                    let g = ratan2(v[0], v[2]);
                    let d = (self.distancia_xz(pos) - 700).max(0);
                    let rapidez = ((d >> 4) + 50).min(150);
                    self.granada(f, x.junta, g, rapidez, None, rand);
                    self.c.acoples[i].flags = (x.flags | att::USADO) & !att::VISTO;
                }
            } else if x.flags & att::USADO == 0 {
                // La suelta: pasa al mundo con el giro de su matriz, cambia de modelo si toca y sale.
                let d = self.esc.sueltas.get(i).copied().unwrap_or_default();
                let pieza = pose.and_then(|p| centro_pieza(self.esc, self.modelo, p, self.c, arg));
                let y = &mut self.c.acoples[i];
                if y.junta == 0 {
                    // Sale del centro de la pieza de golpe `arg` del objeto (`inl_ObjPart(obj, joint)->pos`,
                    // enemy_attach.c:706-709), con el mismo cálculo que el efecto del impacto; sin pose ni
                    // piezas, de sus pies.
                    let p = pieza.unwrap_or_else(|| unidades(self.c.pos));
                    y.pos = p.map(|v| v << 16);
                } else {
                    y.rot = y.angulos_de_la_matriz();
                    y.junta = 0;
                }
                if d.modelo != 0 {
                    y.modelo = d.modelo;
                }
                y.lanzar(&d, frente, orden, rand);
                y.flags |= att::VISTO | att::CAYENDO;
            }
        }
    }
}

impl Entorno for Ctx<'_> {
    fn botones(&self) -> Option<[u32; 2]> {
        self.vista.mando
    }

    fn arrancada(&mut self, canal: usize) {
        self.c.acel = 0;
        if canal == 0 {
            self.poner_piezas(-1, -1, -1, -1);
        }
    }

    fn sistema(&self, n: i32) -> i32 {
        let j = self.jugador();
        match n {
            sys::OBJETIVO => META,
            sys::JUGADOR_DETRAS => j.map_or(0, |j| {
                let d = [
                    (j.pos.x.0 >> 16) - (self.c.pos.x.0 >> 16),
                    0,
                    (j.pos.z.0 >> 16) - (self.c.pos.z.0 >> 16),
                ];
                let m = rot_yxz(angulos(self.c.rot_matriz));
                (punto(d, [m[0][2], 0, m[2][2]]) as u32 >> 31) as i32
            }),
            // Sin vista de cámara en la simulación: se da por dibujado.
            sys::DIBUJADO => 1,
            sys::HABLANDO => i32::from(self.c.voz > 0),
            sys::ARMA_JUGADOR => j.map_or(0, |j| j.arma),
            sys::ANIM_JUGADOR => j.map_or(-1, |j| j.anim_arma),
            sys::PUNTO_ALARMA => self.vista.alarma,
            sys::BANCO_JUGADOR => j.map_or(0, |j| j.banco),
            sys::JUGADOR_DESVANECIDO => j.map_or(0, |j| (j.flags2 & obj2::SEMITRANSPARENTE) as i32),
            sys::JUGADOR_BAJO => j.map_or(0, |j| (j.flags2 & obj2::AGACHADO) as i32),
            sys::JUGADOR_AGACHADO => j.map_or(0, |j| i32::from(j.agachado)),
            sys::SOLDADOS_CERCA => {
                let p = self.c.pos;
                self.vista
                    .otros
                    .iter()
                    .filter(|o| o.tipo == tipo::SOLDADO && o.h != self.yo && o.vivo)
                    .filter(|o| {
                        let d = [
                            p.x.0.wrapping_sub(o.pos.x.0) >> 16,
                            p.y.0.wrapping_sub(o.pos.y.0) >> 16,
                            p.z.0.wrapping_sub(o.pos.z.0) >> 16,
                        ];
                        (aprox(d) as u16) < 0xBB8 && i32::from(d[1] as i16).abs() < 0x3E8
                    })
                    .count() as i32
            }
            sys::POS_ALERTA => ALERTA,
            sys::DY_JUGADOR => j.map_or(0, |j| (self.c.pos.y.0 >> 16) - (j.pos.y.0 >> 16)),
            sys::ID_MODELO => self.modelo as i32,
            sys::JUGADOR_VE => j.map_or(0, |j| {
                if angulo_a(j.pos, j.rot_y, self.c.pos).abs() >= 0x258 {
                    return 0;
                }
                let a = Vec3Fx::new(j.pos.x, Fx(j.pos.y.0 - j.alto), j.pos.z);
                let b = Vec3Fx::new(self.c.pos.x, Fx(self.c.pos.y.0 - self.c.alto), self.c.pos.z);
                i32::from(rayo::mundo(self.esc, b, a).is_none())
            }),
            sys::MISION => self.esc.mision,
            sys::NIVEL => self.esc.nivel,
            sys::DIST_OBJETIVO => j.map_or(0, |j| aprox(resta(unidades(j.pos), self.c.meta))),
            _ => 0,
        }
    }

    fn poner_sistema(&mut self, n: i32, v: i32) {
        if n == sys::POS_GUARDADA {
            if v == 0 {
                self.c.ia.pos_guardada = self.c.pos;
            } else {
                self.c.pos = self.c.ia.pos_guardada;
            }
        }
    }

    fn fotograma(&mut self, a: &Animador) {
        if a.flags & obj::MOVIMIENTO_POSE == 0 || a.pose.fotograma < 0 {
            return;
        }
        let Some(f) = foto(self.actor, a) else {
            return;
        };
        let mut v = f.avance.map(i32::from);
        if v[1] < 0 {
            self.c.en_suelo = false;
        }
        let s = self.c.escala_vel;
        if s != 0x1_0000 {
            v = v.map(|x| (x * s) >> 16);
        }
        self.c.paso_pose = v;
        // `gte_SetRotMatrix(&obj->m)`: la matriz del paso anterior (`Obj_UpdateMatrix` va al final del paso).
        let m = rot_yxz(angulos(self.c.rot_matriz));
        // `ApplyRotMatrix(&sv, &v)`.
        let w = aplicar_giro(&m, v.map(|x| x as i16));
        for k in 0..3 {
            self.c.mov[k] = self.c.mov[k].wrapping_add(w[k] << 16);
        }
    }

    fn orden(&mut self, a: &mut Animador, o: &[u32], _rand: &mut Rand) -> Option<u32> {
        let w = |i: usize| o.get(i).copied().unwrap_or(0);
        let h = w(0);
        let op = (h >> 24) as usize;
        let mk = (h >> 16) & 0xFF;
        let ha = (h & 0xFF) as i32;
        let hb = ((h >> 8) & 0xFF) as i32;
        let hw = (h & 0xFFFF) as i32;
        let arg = |i: usize| w(i + 1) as i32;
        let ev = |a: &Animador, s: &Self, bit: u32, v: i32| a.arg(bit, mk, v, s);
        match op {
            // `AnimCmd_PlaySound`: del banco dado o, con −1, del del modelo; con `b & 3`, del 0 (el original
            // le pone luego un volumen fijo, que el siguiente cálculo por distancia deshace).
            2 => {
                let p = crate::anim::PideSonido::de(a, o, self);
                if p.muestra >= 0 {
                    let s = p.sonido(self.actor.banco, Some(self.yo), self.c.pos);
                    // Los del banco 0 a volumen fijo no se apuntan como su voz.
                    if p.b & 3 == 0 {
                        self.c.voz = if s.bucle {
                            0
                        } else {
                            let d = self.esc.duracion(s.banco, s.muestra, s.tono);
                            d.min(crate::sonido::PASOS_VOZ)
                        };
                    }
                    self.sal.sonidos.push(s);
                }
                Some(5)
            }
            3 => {
                self.c.acel = ev(a, self, 1, arg(0));
                Some(1)
            }
            4 => {
                if h & 0x4 == 0 {
                    self.c.rapidez = ev(a, self, 1, arg(0));
                }
                if h & 0x8 == 0 {
                    self.c.vel[1] = ev(a, self, 2, arg(1));
                }
                if h & 0x2 != 0 {
                    Some(2)
                } else {
                    if h & 0x10 == 0 {
                        self.c.vel[0] = ev(a, self, 3, arg(2));
                    }
                    Some(3)
                }
            }
            5 => {
                if h & 0x2 != 0 {
                    self.c.vel[1] = self.c.vel[1].wrapping_add(ev(a, self, 2, arg(1)));
                    let mut v = self.c.rapidez.wrapping_add(ev(a, self, 1, arg(0)));
                    if self.c.rapidez_max != 0 {
                        v = v.min(self.c.rapidez_max);
                    }
                    self.c.rapidez = v;
                    Some(2)
                } else {
                    Some(3)
                }
            }
            6 => {
                if h & 0x2 != 0 {
                    // Sin lado (`Obj.side`) en los personajes: siempre hacia +X.
                    self.c.pos.x = Fx(self.c.pos.x.0.wrapping_add(ev(a, self, 1, arg(0))));
                    self.c.pos.y = Fx(self.c.pos.y.0.wrapping_add(ev(a, self, 2, arg(1))));
                    Some(2)
                } else {
                    Some(3)
                }
            }
            0xA => {
                self.c.rot[1] = self.c.rot[1].wrapping_add(0x0800_0000);
                Some(0)
            }
            0xC => {
                let kind = if h & 0x2 != 0 {
                    -1
                } else if h & 0x1 != 0 {
                    ev(a, self, 2, arg(1))
                } else {
                    0
                };
                let radio = if h & 0x8 != 0 {
                    -1
                } else if h & 0x4 != 0 {
                    ev(a, self, 3, arg(2))
                } else {
                    0
                };
                let dano = if h & 0x20 != 0 {
                    -1
                } else if h & 0x10 != 0 {
                    ev(a, self, 4, arg(3))
                } else {
                    0
                };
                let dano = dano.wrapping_shl(16);
                let zonas = ev(a, self, 1, arg(0));
                self.poner_piezas(zonas, kind, radio, dano);
                Some(4)
            }
            0x12 => {
                self.c.en_suelo = false;
                Some(0)
            }
            0x1F => {
                let val = ev(a, self, 1, arg(0));
                let t = ev(a, self, 2, arg(1));
                let idx = ev(a, self, 3, hb) as i8 as i32;
                let mut s = self.objeto(ev(a, self, 4, arg(2)));
                if matches!(s, Sujeto::Nada) {
                    s = if t != -1 && idx != -1 {
                        self.por_tipo(t, idx)
                    } else {
                        Sujeto::Yo
                    };
                }
                if matches!(s, Sujeto::Yo) {
                    match ha {
                        qry::VIDA => self.c.vida = val,
                        qry::ALTURA => self.c.alto = val,
                        qry::SIN_TOQUES => a.sin_toques = val >> 16,
                        qry::INVULNERABLE => a.invulnerable = val >> 16,
                        qry::RADIO_LIMITES => self.c.radio_limites = val >> 16,
                        qry::RADIO => self.c.radio = val >> 16,
                        _ => {}
                    }
                }
                Some(3)
            }
            0x22..=0x25 => {
                let v = [
                    ev(a, self, 1, arg(0)),
                    ev(a, self, 2, arg(1)),
                    ev(a, self, 3, arg(2)),
                ];
                let dst = if op <= 0x23 {
                    &mut self.c.giro
                } else {
                    &mut self.c.rot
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
            0x2E => {
                self.consulta(a, o, mk, ha, hb);
                Some(3)
            }
            0x2F => {
                self.conducta(a, o, mk, hw);
                Some(3)
            }
            0x32 => {
                let var = ev(a, self, 1, arg(0));
                let t = ev(a, self, 2, arg(1));
                let s = self.mas_cercano(t);
                let r = self.ref_de(s);
                a.poner_var_en(var, r, self);
                Some(2)
            }
            0x33 => {
                let maxd = ev(a, self, 2, arg(1));
                let salta = ev(a, self, 3, arg(2));
                let mascara = ev(a, self, 4, arg(3));
                let r = self.buscar_punto(maxd, salta, mascara);
                let var = ev(a, self, 1, arg(0));
                a.poner_var_en(var, r, self);
                Some(5)
            }
            0x34 => {
                self.dato_punto(a, mk, ha, arg(0), arg(1));
                Some(2)
            }
            // `AnimCmd_SetScenePoint`: la variable del guion de un punto o quién lo ocupa.
            0x35 => {
                let i = ev(a, self, 1, arg(0));
                let v = ev(a, self, 2, arg(1));
                if let Ok(i) = usize::try_from(i)
                    && i < self.esc.puntos.len()
                {
                    match ha {
                        punto::VAR => self.puntos_vivos()[i].var = v,
                        punto::USUARIO => self.puntos_vivos()[i].usuario = v,
                        _ => {}
                    }
                }
                Some(2)
            }
            0x36 => {
                let idx = ev(a, self, 1, arg(0));
                let var = ev(a, self, 2, arg(1));
                let modo = ev(a, self, 3, arg(2));
                if let Some(pt) = usize::try_from(idx)
                    .ok()
                    .and_then(|i| self.esc.puntos.get(i))
                {
                    let pt = *pt;
                    if pt.id != 0 {
                        self.c.radio_limites = (self.c.ia.radio_limites & 0xFFFF) >> 1;
                        self.c.radio_pared = (self.c.ia.radio_pared & 0xFFFF) >> 1;
                    }
                    if modo == 0 || modo & 1 != 0 {
                        self.c.pos.x = Fx(self.c.ia.destino[0] << 16);
                        self.c.pos.z = Fx(self.c.ia.destino[2] << 16);
                    }
                    let g = if modo == 0 || modo & 2 != 0 {
                        Some(i32::from(pt.rot[1]) << 16)
                    } else if modo & 4 != 0 {
                        Some(ratan2(i32::from(pt.dir[0]), i32::from(pt.dir[2])) << 16)
                    } else {
                        None
                    };
                    if let Some(g) = g {
                        self.c.rot[1] = g;
                        a.poner_var_en(var, g, self);
                    }
                    a.flags2 |= obj2::EN_PUNTO;
                }
                Some(3)
            }
            0x37 => {
                let t = ev(a, self, 1, arg(0));
                let n = ev(a, self, 2, arg(1));
                let c = ev(a, self, 4, arg(3));
                let d = ev(a, self, 5, arg(4));
                let s = if t != -1 {
                    self.por_tipo(t, if n as i8 != -1 { n } else { 0 })
                } else {
                    self.objeto(ev(a, self, 3, arg(2)))
                };
                let (q, g) = match self.datos(s) {
                    Some((p, _, _)) => cuadrante(self.c, unidades(p)),
                    None => (0, 0),
                };
                a.poner_var_en(c, q, self);
                a.poner_var_en(d, g, self);
                Some(5)
            }
            0x3A => {
                let i = ev(a, self, 1, arg(0));
                let b = ev(a, self, 2, arg(1));
                let c = ev(a, self, 3, arg(2));
                let (q, g) = match self.fijar_punto(i, true) {
                    Some((true, ap, _)) => cuadrante(self.c, [ap[0], 0, ap[1]]),
                    Some((false, _, t)) => cuadrante(self.c, t),
                    None => (0, 0),
                };
                a.poner_var_en(b, q, self);
                a.poner_var_en(c, g, self);
                Some(3)
            }
            0x3E => {
                let va = ev(a, self, 1, ha);
                let dirs = ev(a, self, 2, hb) as i16 as i32;
                let dist = ev(a, self, 3, arg(0));
                let r = self.probar(a, dirs, dist);
                a.poner_var_en(va, r, self);
                Some(1)
            }
            0x3F | 0x40 => {
                let s = self.objeto(ev(a, self, 1, arg(0)));
                let bits = ev(a, self, 2, arg(1)) as u32;
                match s {
                    Sujeto::Yo => {
                        if op == 0x3F {
                            a.peticion |= bits;
                        } else {
                            a.estado |= bits;
                        }
                    }
                    Sujeto::Otro(i) => {
                        let h = self.vista.otros[i].h;
                        self.sal.bits.push((h, bits, op == 0x40));
                    }
                    Sujeto::Nada => {}
                }
                Some(2)
            }
            // `AnimCmd_SendMsgSelf`.
            0x43 => {
                let msg = ev(a, self, 1, hw);
                self.sal.mensajes.push(Mensaje::Mandar { msg, de: self.yo });
                Some(0)
            }
            0x44 => {
                let modo = hb;
                if modo == 0 || modo == 1 {
                    self.c.pos.x = Fx(self.c.meta[0] << 16);
                    self.c.pos.z = Fx(self.c.meta[2] << 16);
                }
                if modo == 0 || modo == 2 {
                    self.c.rot[1] = self.c.meta_rot << 16;
                    let var = ev(a, self, 1, ha);
                    let r = self.c.rot[1];
                    a.poner_var_en(var, r, self);
                }
                Some(0)
            }
            0x46 => {
                let dist = ev(a, self, 2, hw);
                let t = self.objeto(ev(a, self, 1, arg(0)));
                let x = arg(1) as u32;
                let lado = ev(a, self, 3, (x & 0xFFFF) as i32);
                let var = ev(a, self, 4, ((x >> 16) & 0xFFF) as i32);
                let modo = ev(a, self, 5, (x >> 28) as i32);
                let Some((tp, _, _)) = self.datos(t) else {
                    return Some(2);
                };
                let trot = match t {
                    Sujeto::Otro(i) => self.vista.otros[i].rot_y,
                    _ => self.c.rot[1],
                };
                let v;
                if modo == 0 {
                    let d = [
                        (tp.x.0 >> 16) - (self.c.pos.x.0 >> 16),
                        0,
                        (tp.z.0 >> 16) - (self.c.pos.z.0 >> 16),
                    ];
                    let l = proyectil::unitario(d).map(i32::from);
                    v = l;
                    let r = ratan2(l[0], l[2]) << 16;
                    a.poner_var_en(var, r, self);
                    self.c.rot[1] = r;
                } else if modo & 1 != 0 {
                    let m = rot_yxz([0, trot >> 16, 0]);
                    v = [m[0][2], 0, m[2][2]];
                    a.poner_var_en(var, trot, self);
                    self.c.rot[1] = trot;
                } else {
                    return Some(2);
                }
                let dist = dist as u32 as i64;
                let off = |c: i32| ((i64::from(-c) * dist) >> 12) as i32;
                if lado as i16 != 0 {
                    let m = rot_yxz([0, trot >> 16, 0]);
                    let w = girar(&m, [lado as i16, 0, 0]);
                    let q = unidades(tp);
                    self.c.pos.x = Fx((off(v[0]) + w[0] + q[0]) << 16);
                    self.c.pos.z = Fx((off(v[2]) + w[2] + q[2]) << 16);
                } else {
                    self.c.pos.x = Fx(tp.x.0.wrapping_add(off(v[0]) << 16));
                    self.c.pos.z = Fx(tp.z.0.wrapping_add(off(v[2]) << 16));
                }
                Some(2)
            }
            // `AnimCmd_SendMsg`: el original lo atiende ya; aquí, tras el paso de los personajes.
            0x48 => {
                let msg = ev(a, self, 1, hw);
                if let Some(h) = de_referencia(ev(a, self, 2, arg(0))) {
                    self.sal.mensajes.push(Mensaje::Directo { msg, a: h });
                }
                Some(1)
            }
            0x49 => {
                let banco = ev(a, self, 7, arg(6));
                let p = crate::alarma::PideAlarma {
                    punto: ev(a, self, 1, arg(0)),
                    muestra: ev(a, self, 2, arg(1)),
                    tono: [ev(a, self, 3, arg(2)), ev(a, self, 4, arg(3))],
                    volumen: [ev(a, self, 5, arg(4)), ev(a, self, 6, arg(5))],
                    banco: if banco == -1 { self.actor.banco } else { banco },
                };
                if self.vista.alarma < 0 && self.sal.alarma.is_none() {
                    self.sal.alarma = Some((p, self.yo));
                }
                Some(7)
            }
            _ => None,
        }
    }
}

impl Ctx<'_> {
    /// Orden 46 (`AnimCmd_Query`).
    fn consulta(&mut self, a: &mut Animador, o: &[u32], mk: u32, ha: i32, hb: i32) {
        let w = |i: usize| o.get(i).copied().unwrap_or(0) as i32;
        let dst = a.arg(1, mk, w(1), self);
        let t = a.arg(2, mk, w(2), self);
        let sub = a.arg(3, mk, hb, self);
        let mut s = self.objeto(a.arg(4, mk, w(3), self));
        if matches!(s, Sujeto::Nada) {
            if t != -1 {
                s = if sub as i8 != -1 {
                    self.por_tipo(t, sub)
                } else {
                    self.mas_cercano(t)
                };
            } else if sub as i8 as i32 == t {
                s = Sujeto::Yo;
            }
        }
        let agachado = self.jugador().is_some_and(|j| j.agachado);
        let v = match ha {
            qry::VIDA => match s {
                Sujeto::Yo => Some(self.c.vida),
                Sujeto::Otro(i) => Some(self.vista.otros[i].vida),
                Sujeto::Nada => None,
            },
            qry::ALTURA => self.datos(s).map(|d| d.1),
            qry::FUERA => Some(0),
            qry::SIN_TOQUES => match s {
                Sujeto::Yo => Some(a.sin_toques),
                Sujeto::Otro(i) => Some(self.vista.otros[i].sin_toques),
                Sujeto::Nada => Some(0),
            },
            qry::INVULNERABLE => match s {
                Sujeto::Yo => Some(a.invulnerable),
                Sujeto::Otro(i) => Some(self.vista.otros[i].invulnerable),
                Sujeto::Nada => Some(0),
            },
            qry::OBJETO => Some(self.ref_de(s)),
            qry::DIST => self
                .datos(s)
                .map(|(p, _, _)| aprox(resta_pos(self.c.pos, p))),
            qry::DIST_ARG => self
                .datos(self.objeto(t))
                .map(|(p, _, _)| aprox(resta_pos(self.c.pos, p))),
            qry::VE_CERCA | qry::VE | qry::VE_SIN_OBJETOS => {
                let base = if ha == qry::VE_CERCA {
                    self.c.ia.alcance_oido
                } else {
                    self.c.ia.alcance_vista
                };
                let r = if agachado && ha != qry::VE_SIN_OBJETOS {
                    base - (base >> 2)
                } else {
                    base
                };
                Some(i32::from(self.ve(a, s, r)))
            }
            qry::ANGULO => self
                .datos(s)
                .map(|(p, _, _)| angulo_a(self.c.pos, self.c.rot[1], p).abs()),
            qry::YO => Some(referencia(self.yo)),
            qry::ANIM => Some(i32::from(a.pose.anim)),
            qry::EN_LA_MIRA => Some(i32::from(self.en_la_mira())),
            // Un sonido con posición de los últimos 60 pasos que no es suyo, dentro de su alcance de
            // detección.
            qry::OYE => {
                let yo = unidades(self.c.pos);
                let r = i32::from(self.c.ia.alcance_oido as i16);
                Some(i32::from(self.vista.oidos.iter().any(|o| {
                    o.emisor != Some(self.yo) && aprox(resta(yo, o.pos)) & 0xFFFF < r
                })))
            }
            _ => None,
        };
        if let Some(v) = v {
            a.poner_var_en(dst, v, self);
        }
    }

    /// Orden 47 (`AnimCmd_SetBehaviour`).
    fn conducta(&mut self, a: &mut Animador, o: &[u32], mk: u32, hw: i32) {
        let w = |i: usize| o.get(i).copied().unwrap_or(0);
        let arg = i32::from(w(3) as u16 as i16);
        let p4 = i32::from((w(3) >> 16) as u16 as i16);
        let r = a.arg(1, mk, w(1) as i32, self);
        let a2 = a.arg(2, mk, w(2) as i32, self);
        let a3 = a.arg(3, mk, arg, self);
        let a4 = a.arg(4, mk, p4, self);
        let a5 = a.arg(5, mk, hw, self);
        let mueve = |cx: &mut Self, a: &mut Animador| {
            cx.c.ia.modos &= !ai::MUEVEN;
            cx.soltar_punto(a);
            cx.tamano();
        };
        match r {
            ai::PERSEGUIR => {
                mueve(self, a);
                let ia = &mut self.c.ia;
                ia.modos |= ai::PERSEGUIR;
                ia.objetivo = a2;
                ia.lenta = a3;
                ia.giro = if a4 <= 0 { 0x100 } else { a4 };
            }
            ai::HUIR => {
                mueve(self, a);
                let ia = &mut self.c.ia;
                ia.modos |= ai::HUIR;
                ia.objetivo = a2;
                ia.var_persecucion = a3;
            }
            ai::PAREDES => {
                self.c.ia.modos |= ai::PAREDES;
                if self.c.ia.modos == r {
                    self.tamano();
                }
                let ia = &mut self.c.ia;
                ia.crucero = a2;
                ia.rapidez = a2;
                ia.lado_pared = a3;
                ia.reves_pared = i32::from(a4 as i16);
            }
            ai::RUTA => {
                mueve(self, a);
                self.c.ia.modos |= ai::RUTA;
                let camino = self
                    .esc
                    .caminos
                    .iter()
                    .position(|c| c.clave as i16 == a2 as i16)
                    .map_or(-1, |i| i as i32);
                let ia = &mut self.c.ia;
                ia.camino = camino;
                ia.modo_camino = a3;
                let p = unidades(self.c.pos);
                ia.waypoint = usize::try_from(camino)
                    .ok()
                    .and_then(|i| self.esc.caminos.get(i))
                    .and_then(|c| {
                        let mut bd = 0x7FFFu16;
                        let mut mejor = None;
                        for (k, q) in c.puntos.iter().enumerate() {
                            let d = aprox(resta(p, q.map(i32::from))) as u16;
                            if d < bd {
                                bd = d;
                                mejor = Some(k as i32);
                            }
                        }
                        mejor
                    })
                    .unwrap_or(-1);
                match ia.modo_camino {
                    ruta::ADELANTE | ruta::IDA_Y_VUELTA => ia.paso_camino = 1,
                    ruta::ATRAS => ia.paso_camino = -1,
                    -1 => ia.modo_camino = ruta::IDA_Y_VUELTA,
                    _ => {}
                }
            }
            ai::PUNTO_ESCENA => {
                mueve(self, a);
                let ia = &mut self.c.ia;
                ia.modos |= ai::PUNTO_ESCENA;
                ia.punto = a2;
                ia.var_punto = a3;
                ia.llegada = a4;
                self.fijar_punto(a2, false);
                self.c.ia.lenta = a5;
            }
            ai::PUNTO => {
                mueve(self, a);
                let ia = &mut self.c.ia;
                ia.modos |= ai::PUNTO;
                ia.punto_meta = a2;
                ia.var_meta = a3;
                ia.llegada = a4;
                ia.lenta = a5;
            }
            0x2000 => self.c.ia.modos &= !ai::RUTA,
            -0x2000 => self.c.ia.modos |= ai::RUTA,
            0x8000 => {
                self.c.ia.modos = 0;
                self.soltar_punto(a);
                self.tamano();
            }
            x if x == -ai::PUNTO => {
                self.tamano();
                self.c.ia.modos &= !ai::PUNTO;
            }
            x if x == -ai::PERSEGUIR => {
                self.tamano();
                self.c.ia.modos &= !ai::PERSEGUIR;
            }
            x if x == -ai::HUIR => {
                self.tamano();
                self.c.ia.modos &= !ai::HUIR;
            }
            x if x == -ai::RUTA => {
                self.tamano();
                self.c.ia.modos &= !ai::RUTA;
            }
            x if x == -ai::PAREDES => self.c.ia.modos &= !ai::PAREDES,
            x if x == -ai::SIN_USO => self.c.ia.modos &= !ai::SIN_USO,
            x if x == -ai::PUNTO_ESCENA => {
                self.tamano();
                self.soltar_punto(a);
                self.c.ia.modos &= !ai::PUNTO_ESCENA;
            }
            _ => {}
        }
    }

    /// Orden 52 (`AnimCmd_GetScenePoint`).
    fn dato_punto(&mut self, a: &mut Animador, mk: u32, ha: i32, i: i32, d: i32) {
        let idx = a.arg(1, mk, i, self);
        let dst = a.arg(2, mk, d, self);
        let Some(pt) = usize::try_from(idx)
            .ok()
            .and_then(|i| self.esc.puntos.get(i))
            .copied()
        else {
            a.poner_var_en(dst, -1, self);
            return;
        };
        let v = match ha {
            punto::VAR => self.var_punto(idx as usize),
            punto::ID => pt.id,
            punto::PARAM => pt.param,
            punto::CLASE => pt.clase,
            punto::LADO => pt.lado,
            punto::USUARIO => self.usuario(idx).map_or(0, referencia),
            punto::COBERTURA => self.cobertura(idx, &pt),
            _ => return,
        };
        a.poner_var_en(dst, v, self);
    }

    /// Si un punto sirve de cobertura contra el jugador (`POINT_COVER`).
    fn cobertura(&self, idx: i32, pt: &crate::escenario::PuntoEscena) -> i32 {
        // Con su entidad muerta, ya no cubre.
        if pt.id != 0 && u16::try_from(pt.entidad).is_ok_and(|e| self.vista.muertas.contains(&e)) {
            return 0x7FFF;
        }
        let pos = if self.c.ia.ocupado == idx {
            self.c.ia.destino
        } else {
            pt.pos.map(i32::from)
        };
        let p = unidades(self.c.pos);
        let d = resta(p, pos);
        let dir = pt.dir.map(i32::from);
        if pt.id >= 0x1F4 && (i32::from(d[1] as i16).abs() >= 0xC9 || punto_sv(d, dir) >= 0x65) {
            return 0x7FFE;
        }
        let dist = aprox(d);
        let Some(j) = self.jugador() else {
            return 0x7FFD;
        };
        let dj = resta(unidades(j.pos), pos);
        let d2 = aprox(dj);
        if d2 < 0x258 {
            return 0x7FFE;
        }
        let a = ratan2(dir[0], dir[2]);
        let r = envolver(ratan2(dj[0], dj[2]) - a).abs();
        let lim = if pt.clase == 0x10 { 0x1B58 } else { 0xDAC };
        if d2 < lim && dist < d2 && (r as i16) < 0x400 {
            r
        } else {
            0x7FFD
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Un soldado que acaba de nacer por `SpawnEntityDef` (spawn.c:62-77): `Obj_PlaceAtEntity` le pone el giro de la
    /// entidad, media vuelta, pero su matriz sigue sin giro hasta el `Obj_UpdateMatrix` del final del paso.
    fn recien_colocado() -> Cuerpo {
        Cuerpo {
            rot: [0, 0x800 << 16, 0],
            rot_matriz: [0; 3],
            ..Cuerpo::default()
        }
    }

    /// `Obj_Collide` gira la velocidad del paso con `obj->m` (obj_collide.c:466-467), no con `rot`.
    #[test]
    fn la_velocidad_contra_una_caja_va_con_la_matriz() {
        let mut c = recien_colocado();
        c.rapidez = 10 << 16;
        assert_eq!(velocidad_del_paso(&c), [0, 0, 10]);
    }

    /// `Obj_FindNearestOfType` y `Obj_FindNearest` se quedan con el primero de la lista en un empate (`<`), el más
    /// nuevo: de dos a la misma distancia, el último creado.
    #[test]
    fn en_un_empate_gana_el_mas_nuevo() {
        let en = |x: i32| Vec3Fx::new(Fx(x << 16), Fx(0), Fx(0));
        let c = [(0, en(100)), (1, en(-100)), (2, en(300))];
        assert_eq!(el_mas_cercano(en(0), c.into_iter()), Some(1));
        let c = [(0, en(100)), (1, en(-100)), (2, en(50)), (3, en(70))];
        // El de más cerca gana aunque sea más viejo que otro.
        assert_eq!(el_mas_cercano(en(0), c.into_iter()), Some(2));
    }

    /// `Ai_CanSee` mira al que da la voz a la altura de su cabeza, la mitad si va agachado (anim_cmd.c:899-901):
    /// con el alcance de la distancia a su cabeza de pie, solo lo ve agachado.
    #[test]
    fn la_voz_de_uno_agachado_se_oye_a_su_altura() {
        let esc = Escenario::default();
        let mut b = Cuerpo::default();
        b.ia.fov = 0x400;
        let mut a = Cuerpo {
            pos: Vec3Fx::new(Fx(0), Fx(0), Fx(1000 << 16)),
            alto: 800 << 16,
            ..Default::default()
        };
        // Sin foto, el ojo va 160 por encima de los pies (`ojo`).
        let lejos = aprox([0, -800 + 160, 1000]);
        let cerca = aprox([0, -400 + 160, 1000]);
        assert!(cerca < lejos);
        a.ia.alcance_vista = lejos;
        assert!(!oye_la_voz(&esc, &b, None, &a, 0));
        assert!(oye_la_voz(&esc, &b, None, &a, obj2::AGACHADO));
    }

    /// `Enemy_OnTouch` decide el lado con el eje z de `obj->m` (enemy_attach.c:752): con la matriz sin giro, la caja
    /// a su derecha (+x) queda del lado positivo y se pone a +0x400 de la normal; con el giro de la entidad quedaría
    /// del otro lado.
    #[test]
    fn el_lado_de_la_caja_va_con_la_matriz() {
        let c = recien_colocado();
        let normal = [0x1000, 0, 0];
        assert_eq!(
            rumbo_junto_a(&c, [100, 0, 0], normal),
            ratan2(0x1000, 0) + 0x400
        );
    }
}
