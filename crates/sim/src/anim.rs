//! Los programas de animación (`src/level/anim.c`, `anim_cmd.c`; `docs/motor/animacion.md` del decomp).
//!
//! Cada objeto animado corre un programa de órdenes de 32 bits que sale del `.BSD`: pone el fotograma de
//! pose, espera, salta, cambia variables y arranca otras animaciones, y deja disparadores que saltan
//! cuando el objeto cumple unas condiciones (bits de estado, peticiones, guion). Buena parte de lo que
//! hace el arma del jugador está ahí y no en C: cuándo sale el disparo (`PVAR_FIRE`), la recarga, el
//! cambio de arma (`PVAR_NEXT_WEAPON`).
//!
//! Aquí está el intérprete con su estado ([`Animador`], serializable) y los datos fijos del modelo
//! ([`Modelo`]). Lo que el programa consulta o cambia fuera de sí mismo (las variables de sistema, el
//! movimiento, la IA, el sonido, los mensajes, las piezas) lo atiende el objeto que se anima por su
//! [`Entorno`]; lo que nadie atiende se salta con su longitud.

use serde::{Deserialize, Serialize};

use crate::rand::Rand;

/// Palabras de cada orden con la cabecera, para copiarla dentro de un disparador (`k_AnimOpWords`,
/// LEVEL 0x80090EA0). No es el largo en el programa: eso lo decide cada orden (`ANIM_NEXT`).
pub const PALABRAS: [u8; 74] = [
    2, 2, 5, 2, 3, 3, 3, 1, 1, 1, 1, 1, 5, 7, 7, 1, 2, 2, 1, 2, 1, 2, 1, 1, 4, 4, 4, 1, 1, 1, 2, 4,
    1, 3, 3, 3, 3, 3, 1, 10, 3, 3, 3, 3, 3, 3, 4, 4, 3, 3, 3, 6, 3, 3, 4, 6, 1, 1, 4, 1, 1, 1, 2,
    3, 3, 1, 7, 1, 1, 3, 3, 1, 2, 2,
];

/// Condiciones de un disparador (`TRIG_*`).
pub mod trig {
    pub const BOTONES: u8 = 0x1;
    pub const FLANCO: u8 = 0x2;
    pub const ESTADO_TODOS: u8 = 0x4;
    pub const ESTADO_NINGUNO: u8 = 0x8;
    pub const PETICION_TODOS: u8 = 0x10;
    pub const PETICION_NINGUNO: u8 = 0x20;
    pub const GUION_TODOS: u8 = 0x40;
    pub const GUION_NINGUNO: u8 = 0x80;
}

/// Bits de `Obj.state` que usa el jugador (`ST_*`).
pub mod st {
    pub const CHOCO: u32 = 0x2;
    pub const GOLPE_DETRAS: u32 = 0x20;
    pub const GOLPE_DELANTE: u32 = 0x40;
    pub const GOLPE_ARRIBA: u32 = 0x80;
    pub const GOLPE_ABAJO: u32 = 0x100;
    pub const TOCADO_DETRAS: u32 = 0x200;
    pub const TOCADO_DELANTE: u32 = 0x400;
    pub const MURIO: u32 = 0x4000;
    pub const REINICIADO: u32 = 0x2_0000;
    pub const GOLPE_PIEZA9: u32 = 0x8_0000;
    pub const GOLPE_PIEZA6: u32 = 0x10_0000;
    /// Una de sus piezas ha golpeado (`ST_LANDED_HIT`).
    pub const GOLPE_DADO: u32 = 0x20_0000;
}

/// Bits de `Obj.request` del jugador (`REQ_*`).
pub mod req {
    pub const DISPARAR: u32 = 0x2;
    pub const EN_MARCHA: u32 = 0x40;
    pub const QUIETO: u32 = 0x80;
}

/// Variables (`Obj.vars`) con uso fijo en el jugador (`PVAR_*`).
pub mod pvar {
    /// La animación pide disparar o lanzar; la pieza, en el byte bajo.
    pub const DISPARO: u16 = 0x1;
    pub const EN_MARCHA: u16 = 0x2;
    pub const VACIO: u16 = 0x10;
    pub const SIGUIENTE_ARMA: u16 = 0x11;
}

/// Variables de sistema (`VAR_SYSTEM + SYS_*`) y de bits.
const VAR_SISTEMA: i32 = 0x60;
const VAR_FLAGS: i32 = 0x40;
const VAR_FLAGS2: i32 = 0x80;
const VAR_BITS: i32 = 0x100;
/// Variables del objeto (`Obj.vars[40]`).
pub const NUM_VARS: usize = 40;
/// Subrutinas abiertas como mucho (`AnimChan.calls[5]`).
const LLAMADAS: usize = 5;
/// Órdenes que se ejecutan como mucho en un paso en un canal: un programa sin `Frame` ni `Wait` se
/// quedaría ahí para siempre (las órdenes 9 y 11 lo hacen en el original).
const MAX_ORDENES: usize = 4096;

/// Un programa de animación (`AnimDef`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Programa {
    /// Clase por bits (la que miran las máscaras del canal).
    pub clases: i32,
    /// Umbral acumulado (0–100) para elegir la siguiente al azar.
    pub prob: u16,
    pub ordenes: Vec<u32>,
}

/// Lo fijo de un modelo animado: sus programas y cuántos fotogramas tiene cada animación de pose.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Modelo {
    pub programas: Vec<Programa>,
    /// La que arranca el objeto (`ObjDef.firstAnim`): la que rellena los disparadores del modelo.
    pub primera: i16,
    /// Fotogramas de cada animación de pose por su número (`ObjDef.anim`); 0, no la tiene.
    pub fotogramas: Vec<u16>,
    /// Disparadores del modelo (`ObjDef.numTriggers`).
    pub num_disparadores: usize,
}

/// Un disparador (`AnimTrigger`): sus condiciones y la orden que ejecuta.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Disparador {
    /// `TRIG_*`; 0, libre.
    pub flags: u8,
    /// El byte `b` de la orden que lo puso (`mode`).
    pub modo: u8,
    pub botones: u32,
    pub flanco: u32,
    pub estado_todos: u32,
    pub estado_ninguno: u32,
    pub peticion_todos: u32,
    pub peticion_ninguno: u32,
    pub guion_todos: u32,
    pub guion_ninguno: u32,
    /// La orden, con [`PALABRAS`] palabras.
    pub orden: Vec<u32>,
}

/// Una subrutina abierta (`AnimCall`): su programa y adónde se vuelve en el de debajo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Llamada {
    pub programa: u16,
    pub vuelta: u32,
}

/// Un canal (`AnimChan`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Canal {
    /// El programa en curso (`animIdx`); `None`, libre.
    pub programa: Option<u16>,
    /// La orden por la que va, en palabras desde el principio del programa de arriba de la pila.
    pub pos: u32,
    pub espera: i32,
    /// Fotograma de pose hasta el que avanzar antes de seguir (−1, ninguno).
    pub hasta: i32,
    pub llamadas: Vec<Llamada>,
    pub corta: i32,
    pub mezcla: i32,
    pub bloquea: i32,
    pub bloquea2: i32,
    pub disparadores: Vec<Disparador>,
}

/// Lo que se ve: la animación de pose y el fotograma (`RenderObj.sel[0]`) y la mezcla en curso.
///
/// La mezcla la dibuja quien pinta (`Obj_PoseSkeleton`): al arrancar una, guarda la pose que se veía
/// (`prevPose`, `prevRootPos`); mientras dura, en vez del fotograma dibuja esa pose (con 4 por
/// delante) o ¼, ½ o ¾ del camino de ella a la de [`Pose::fotograma_mezcla`] (con 3, 2 o 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Pose {
    /// −1, ninguna.
    pub anim: i16,
    pub fotograma: i16,
    /// Fotogramas que quedan de mezcla con la pose anterior (4 a 0; `RenderObj.blend`).
    pub mezcla: i8,
    /// El fotograma hacia el que se mezcla: el de la última orden 0, como poco el 3 (`sel.blendFrame`).
    pub fotograma_mezcla: i16,
    /// Cuántas mezclas han arrancado (da la vuelta): cuando cambia, quien dibuja guarda como pose
    /// anterior la última que dibujó.
    pub mezclas: u8,
}

impl Pose {
    /// Arranca una mezcla de 4 fotogramas desde la pose que se ve.
    fn mezclar(&mut self) {
        self.mezcla = 4;
        self.mezclas = self.mezclas.wrapping_add(1);
    }
}

/// Lo que el programa necesita del objeto que se anima y del mundo.
pub trait Entorno {
    /// La variable de sistema `n` (`Obj_GetVar` de `VAR_SYSTEM + n`).
    fn sistema(&self, n: i32) -> i32;
    /// Escribe la variable de sistema `n` (`Obj_SetVar`: solo `SYS_SAVED_POS` hace algo).
    fn poner_sistema(&mut self, _n: i32, _v: i32) {}
    /// Una orden que toca el mundo (`o` empieza en su cabecera). Devuelve cuántos argumentos salta
    /// (`ANIM_NEXT`) si la atiende; `None`, se salta con su largo sin efecto.
    fn orden(&mut self, _a: &mut Animador, _o: &[u32], _rand: &mut Rand) -> Option<u32> {
        None
    }
    /// Se pone o avanza un fotograma de pose: su movimiento (`Obj_ApplyAnimMotion`).
    fn fotograma(&mut self, _a: &Animador) {}
    /// Los botones del mando que miran sus disparadores (`g_PadButtons` y `g_PadPrevButtons`): los del
    /// jugador en su propio objeto, los del mando 0 en los demás. `None`, ninguno salta.
    fn botones(&self) -> Option<[u32; 2]> {
        None
    }
    /// Su programa ha arrancado otra animación en el canal `canal` (`Obj_SetAnim`): lo que se
    /// reinicia del objeto (`accel`; en el canal 0, sus piezas, `Obj_SetPartKinds(-1…)`).
    fn arrancada(&mut self, _canal: usize) {}
}

/// Lo que pide sonar la orden 2 (`AnimCmd_PlaySound`), con sus argumentos ya evaluados: muestra
/// (negativa, ninguna), tono y su azar, volumen y su azar, banco (−1, el del modelo) y el byte `b`
/// de la cabecera (`& 3`, del banco 0; `& 0x20`, en bucle).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PideSonido {
    pub muestra: i32,
    pub tono: i32,
    pub tono_azar: i32,
    pub volumen: i32,
    pub volumen_azar: i32,
    pub banco: i32,
    pub b: i32,
}

impl PideSonido {
    /// Los argumentos de la orden `o` (empieza en su cabecera).
    pub fn de<E: Entorno + ?Sized>(a: &Animador, o: &[u32], s: &E) -> Self {
        let w = |i: usize| o.get(i).copied().unwrap_or(0);
        let h = w(0);
        let mk = (h >> 16) & 0xFF;
        let ev = |bit, v: u32| a.arg(bit, mk, v as i32, s);
        Self {
            muestra: ev(1, h & 0xFF),
            tono: ev(2, w(1)),
            tono_azar: ev(3, w(2)),
            volumen: ev(4, w(3)),
            volumen_azar: ev(5, w(4)),
            banco: ev(6, w(5)),
            b: ((h >> 8) & 0xFF) as i32,
        }
    }

    /// El sonido, emitido por `emisor` en `pos`; `banco_modelo`, el de su modelo.
    pub fn sonido(
        &self,
        banco_modelo: i32,
        emisor: Option<crate::entidad::Handle>,
        pos: crate::fijo::Vec3Fx,
    ) -> crate::sonido::Sonido {
        let banco = if self.b & 3 != 0 {
            0
        } else if self.banco == -1 {
            banco_modelo
        } else {
            self.banco
        };
        // Del banco 0, empieza a volumen plano (`SpuSetVoiceVolume`) y el siguiente cálculo lo pasa
        // a 3D, porque la voz no lleva `VOICE_NOT_3D`.
        let banderas = if self.b & 3 != 0 {
            use crate::sonido::voz;
            voz::PLANO_AL_EMPEZAR
                | if self.b & 2 != 0 {
                    voz::PLANO_AL_AZAR
                } else {
                    0
                }
        } else {
            0
        };
        crate::sonido::Sonido {
            volumen_azar: self.volumen_azar,
            bucle: self.b & 0x20 != 0,
            banderas,
            ..crate::sonido::Sonido::new(
                banco.clamp(-1, 0x7FFF) as i16,
                self.muestra.clamp(-1, 0x7FFF) as i16,
                emisor,
                pos,
                self.volumen,
            )
            .tono(self.tono, self.tono_azar)
        }
    }
}

/// Un entorno de sistema que además recoge lo que la animación pide sonar.
#[derive(Debug, Clone, Default)]
pub struct ConSonidos {
    pub s: Sistema,
    pub sonidos: Vec<PideSonido>,
}

impl Entorno for ConSonidos {
    fn sistema(&self, n: i32) -> i32 {
        self.s.sistema(n)
    }

    fn botones(&self) -> Option<[u32; 2]> {
        self.s.mando
    }

    fn orden(&mut self, a: &mut Animador, o: &[u32], _rand: &mut Rand) -> Option<u32> {
        if o.first().is_some_and(|h| h >> 24 == 2) {
            let p = PideSonido::de(a, o, self);
            if p.muestra >= 0 {
                self.sonidos.push(p);
            }
            return Some(5);
        }
        None
    }
}

/// Las variables de sistema que lee el arma del jugador (`Obj_GetVar` de `VAR_SYSTEM`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sistema {
    pub arma_jugador: i32,
    pub anim_jugador: i32,
    pub fuego_mantenido: bool,
    pub jugador_agachado: bool,
    pub mision: i32,
    pub nivel: i32,
    pub id_modelo: u32,
    /// Los botones del mando que miran sus disparadores, este paso y el anterior.
    pub mando: Option<[u32; 2]>,
}

impl Entorno for Sistema {
    fn sistema(&self, n: i32) -> i32 {
        match n {
            sys::ARMA_JUGADOR => self.arma_jugador,
            sys::ANIM_JUGADOR => self.anim_jugador,
            sys::FUEGO_MANTENIDO => i32::from(self.fuego_mantenido),
            sys::JUGADOR_AGACHADO => i32::from(self.jugador_agachado),
            sys::ID_MODELO => self.id_modelo as i32,
            sys::MISION => self.mision,
            sys::NIVEL => self.nivel,
            _ => 0,
        }
    }

    fn botones(&self) -> Option<[u32; 2]> {
        self.mando
    }
}

/// Variables de sistema (`SYS_*`): `VAR_SYSTEM + n`.
pub mod sys {
    pub const BANCO_JUGADOR: i32 = 0;
    pub const JUGADOR_DESVANECIDO: i32 = 1;
    pub const OBJETIVO: i32 = 2;
    pub const JUGADOR_DETRAS: i32 = 3;
    pub const DIBUJADO: i32 = 4;
    pub const ARMA_JUGADOR: i32 = 5;
    pub const ANIM_JUGADOR: i32 = 6;
    pub const FUEGO_MANTENIDO: i32 = 7;
    pub const HABLANDO: i32 = 8;
    pub const PUNTO_ALARMA: i32 = 9;
    pub const POS_GUARDADA: i32 = 10;
    pub const JUGADOR_BAJO: i32 = 11;
    pub const JUGADOR_AGACHADO: i32 = 12;
    pub const SOLDADOS_CERCA: i32 = 13;
    pub const POS_ALERTA: i32 = 14;
    pub const DY_JUGADOR: i32 = 15;
    pub const ID_MODELO: i32 = 16;
    pub const JUGADOR_VE: i32 = 17;
    pub const MISION: i32 = 18;
    pub const NIVEL: i32 = 19;
    pub const DIST_OBJETIVO: i32 = 20;
}

/// El estado de animación de un objeto.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Animador {
    pub canales: [Canal; 2],
    pub pose: Pose,
    /// `Obj.vars`: siempre [`NUM_VARS`].
    pub vars: Vec<i32>,
    pub bits: u32,
    /// `Obj.flags` y `Obj.flags2`: el programa los lee y escribe como variables.
    pub flags: u32,
    pub flags2: u32,
    /// Lo que pasa en este paso (`Obj.state`, `request`, `scriptFlags`): se pone antes de mirar los
    /// disparadores y se borra después de cada paso.
    pub estado: u32,
    pub peticion: u32,
    pub guion: u32,
    /// Pasos sin que cuenten los golpes (`invulnFrames`) ni los toques (`touchMuteFrames`).
    pub invulnerable: i32,
    pub sin_toques: i32,
    /// Disparadores del objeto por canal (`Obj.numTriggers`).
    pub num_disparadores: usize,
    /// Los del modelo (`ObjDef.triggers`): los rellena su primera animación y se copian al canal 0
    /// al arrancar otra.
    pub disparadores_modelo: Vec<Disparador>,
    /// Probabilidad de cada programa (`AnimDef.chance`, que cambia la orden 20).
    pub prob: Vec<u16>,
    pub semitransparente: i32,
    /// `RenderObj.alpha` (orden 65): 0x80 es opaco.
    pub alfa: i32,
    /// Lo borró su programa (orden 23).
    pub borrado: bool,
}

/// Cómo sigue el programa tras una orden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sig {
    /// La orden siguiente, tras `n` argumentos (`ANIM_NEXT(op, n)`).
    Avanza(u32),
    /// A esa orden del programa de arriba de la pila.
    Ir(u32),
    /// Se queda en la misma (órdenes 9 y 11).
    Queda,
}

/// Una orden: sus palabras desde la cabecera (0 más allá del final).
struct Orden<'a>(&'a [u32]);

impl Orden<'_> {
    fn w(&self, i: usize) -> u32 {
        self.0.get(i).copied().unwrap_or(0)
    }
    fn arg(&self, i: usize) -> i32 {
        self.w(i + 1) as i32
    }
    fn op(&self) -> usize {
        (self.w(0) >> 24) as usize
    }
    fn mascara(&self) -> u32 {
        (self.w(0) >> 16) & 0xFF
    }
    /// `h.w`: los dos bytes bajos, sin signo.
    fn hw(&self) -> i32 {
        (self.w(0) & 0xFFFF) as i32
    }
    fn a(&self) -> i32 {
        (self.w(0) & 0xFF) as i32
    }
    fn b(&self) -> i32 {
        ((self.w(0) >> 8) & 0xFF) as i32
    }
}

impl Animador {
    /// Un animador con `num_disparadores` por canal, para el modelo `m`.
    pub fn new(m: &Modelo, num_disparadores: usize) -> Self {
        let mut a = Self {
            canales: [Canal::default(), Canal::default()],
            pose: Pose {
                anim: -1,
                fotograma: 0,
                mezcla: 0,
                fotograma_mezcla: 3,
                mezclas: 0,
            },
            vars: vec![0; NUM_VARS],
            bits: 0,
            flags: 0,
            flags2: 0,
            estado: 0,
            peticion: 0,
            guion: 0,
            invulnerable: 0,
            sin_toques: 0,
            num_disparadores,
            disparadores_modelo: Vec::new(),
            prob: Vec::new(),
            semitransparente: 0,
            alfa: 0x80,
            borrado: false,
        };
        for c in &mut a.canales {
            c.hasta = -1;
            c.disparadores = vec![Disparador::default(); num_disparadores];
        }
        a.cambiar_modelo(m);
        a
    }

    /// Pasa a otro modelo (`RenderObj_InitByType`): sus disparadores y probabilidades. Los canales siguen
    /// hasta que se arranque otra animación.
    pub fn cambiar_modelo(&mut self, m: &Modelo) {
        // `ObjDef_RelocAnims` apaga los disparadores iniciales de un modelo con programas.
        self.disparadores_modelo = vec![Disparador::default(); m.num_disparadores];
        self.prob = m.programas.iter().map(|p| p.prob).collect();
    }

    /// El programa en curso del canal `j`.
    pub fn programa(&self, j: usize) -> Option<u16> {
        self.canales[j].programa
    }

    /// Lee una variable (`Obj_GetVar`).
    pub fn var<E: Entorno + ?Sized>(&self, idx: i32, s: &E) -> i32 {
        if (idx.wrapping_sub(VAR_SISTEMA) as u32) < 0x20 {
            return s.sistema(idx - VAR_SISTEMA);
        }
        if idx & (VAR_FLAGS | VAR_FLAGS2 | VAR_BITS) != 0 {
            let (v, n) = if idx & VAR_BITS != 0 {
                let i = idx ^ VAR_BITS;
                (if i >> 5 == 0 { self.bits } else { 0 }, i & 0x1F)
            } else if idx & VAR_FLAGS != 0 {
                (self.flags, idx - VAR_FLAGS)
            } else {
                (self.flags2, idx - VAR_FLAGS2)
            };
            return i32::from(v & (1u32.wrapping_shl(n as u32)) != 0);
        }
        self.vars.get(idx as usize).copied().unwrap_or(0)
    }

    /// Escribe una variable (`Obj_SetVar`).
    pub fn poner_var(&mut self, idx: i32, val: i32) {
        if (idx.wrapping_sub(VAR_SISTEMA) as u32) < 0x20 {
            // Las de sistema las escribe el entorno ([`Animador::poner_var_en`]).
            return;
        }
        let bit = |f: &mut u32, n: i32| {
            let m = 1u32.wrapping_shl(n as u32);
            if val == 0 { *f &= !m } else { *f |= m }
        };
        if idx & (VAR_FLAGS | VAR_FLAGS2 | VAR_BITS) != 0 {
            if idx & VAR_BITS != 0 {
                let i = idx & !VAR_BITS;
                if i >> 5 == 0 {
                    bit(&mut self.bits, i & 0x1F);
                }
            } else if idx & VAR_FLAGS != 0 {
                bit(&mut self.flags, idx - VAR_FLAGS);
            } else {
                bit(&mut self.flags2, idx - VAR_FLAGS2);
            }
        } else if let Some(v) = self.vars.get_mut(idx as usize) {
            *v = val;
        }
    }

    /// Escribe una variable, también las de sistema (`Obj_SetVar`).
    pub fn poner_var_en<E: Entorno + ?Sized>(&mut self, idx: i32, val: i32, s: &mut E) {
        if (idx.wrapping_sub(VAR_SISTEMA) as u32) < 0x20 {
            s.poner_sistema(idx - VAR_SISTEMA, val);
        } else {
            self.poner_var(idx, val);
        }
    }

    /// Un argumento de una orden (`Anim_EvalArg`): con su bit en la máscara, el número de una variable.
    pub fn arg<E: Entorno + ?Sized>(&self, bit: u32, mascara: u32, v: i32, s: &E) -> i32 {
        if mascara & (1 << (bit - 1)) != 0 {
            self.var(v, s)
        } else {
            v
        }
    }

    /// Arranca el programa `n` en el canal `j` si las máscaras lo dejan o con `forzar` (`Obj_SetAnim`).
    pub fn poner(&mut self, m: &Modelo, n: i32, forzar: bool, j: usize) -> bool {
        let n = n as i16;
        if n < 0 {
            return false;
        }
        let Some(p) = m.programas.get(n as usize) else {
            return false;
        };
        let c = &mut self.canales[j];
        let ok = if !forzar && p.clases & c.mezcla != 0 {
            self.pose.mezclar();
            true
        } else if forzar
            || p.clases & c.corta != 0
            || (p.clases & c.bloquea == 0 && p.clases & c.bloquea2 == 0 && c.programa.is_none())
        {
            self.pose.mezcla = 0;
            true
        } else {
            false
        };
        if !ok {
            return false;
        }
        let c = &mut self.canales[j];
        c.programa = Some(n as u16);
        c.pos = 0;
        c.corta = 0;
        c.mezcla = -1;
        c.bloquea = 0;
        c.bloquea2 = 0;
        c.hasta = -1;
        c.espera = 0;
        c.llamadas.clear();
        let num = self.num_disparadores;
        let c = &mut self.canales[j];
        for (i, d) in c.disparadores.iter_mut().enumerate() {
            *d = if j == 0 && i < self.disparadores_modelo.len() && i < num {
                self.disparadores_modelo[i].clone()
            } else {
                Disparador::default()
            };
        }
        true
    }

    /// [`Animador::poner`] desde el propio programa, que avisa al entorno si arranca.
    fn poner_en<E: Entorno + ?Sized>(
        &mut self,
        m: &Modelo,
        n: i32,
        forzar: bool,
        j: usize,
        s: &mut E,
    ) -> bool {
        let ok = self.poner(m, n, forzar, j);
        if ok {
            s.arrancada(j);
        }
        ok
    }

    /// El programa de arriba de la pila del canal `j`: el de la subrutina o el de la animación.
    fn base<'m>(&self, m: &'m Modelo, j: usize) -> &'m [u32] {
        let c = &self.canales[j];
        let n = c.llamadas.last().map(|l| l.programa).or(c.programa);
        n.and_then(|n| m.programas.get(usize::from(n)))
            .map_or(&[], |p| &p.ordenes)
    }

    /// Los disparadores de los dos canales, antes de avanzar (`Obj_CheckAnimTriggers`): en cada canal, el
    /// primero que cumple sus condiciones ejecuta su orden.
    pub fn disparadores<E: Entorno + ?Sized>(
        &mut self,
        m: &Modelo,
        s: &mut E,
        rand: &mut Rand,
    ) -> bool {
        if self.sin_toques > 0 {
            self.estado &= !(st::TOCADO_DETRAS | st::TOCADO_DELANTE);
            self.sin_toques -= 1;
        }
        if self.invulnerable > 0 {
            self.estado &= !(st::GOLPE_DETRAS
                | st::GOLPE_DELANTE
                | st::GOLPE_ARRIBA
                | st::GOLPE_ABAJO
                | st::GOLPE_PIEZA9
                | st::GOLPE_PIEZA6);
            self.invulnerable -= 1;
        }
        let mut hecho = false;
        for j in 0..2 {
            if self.canales[j].programa.is_none() {
                continue;
            }
            for n in 0..self.num_disparadores {
                let Some(d) = self.canales[j].disparadores.get(n) else {
                    break;
                };
                if d.flags != 0 {
                    if !self.cumple(d, s.botones()) {
                        // Como el original: un disparador que no se cumple no mira `hecho`.
                        continue;
                    }
                    let orden = d.orden.clone();
                    let op = (orden.first().copied().unwrap_or(0) >> 24) as usize;
                    match op {
                        // Una llamada desde un disparador no hace nada.
                        0x38 => {}
                        // Un salto: el canal sigue en esa orden del programa (no de la subrutina).
                        0x26 => {
                            let c = &mut self.canales[j];
                            c.pos = orden[0] & 0xFFFF;
                            c.hasta = -1;
                            c.espera = 0;
                            c.llamadas.clear();
                        }
                        _ => {
                            self.orden(m, j, &orden, s, rand);
                        }
                    }
                    hecho = true;
                }
                if hecho {
                    break;
                }
            }
        }
        hecho
    }

    /// Si se cumplen las condiciones de un disparador, con los botones `mando` (los de este paso y los
    /// del anterior): todos los suyos pulsados (`PadButtonsPressed`; con flanco, no todos lo estaban) y,
    /// con flanco, los otros recién soltados.
    fn cumple(&self, d: &Disparador, mando: Option<[u32; 2]>) -> bool {
        let flanco = d.modo & 0xC0 != 0;
        if d.flags & trig::BOTONES != 0 {
            let Some([b, p]) = mando else {
                return false;
            };
            let m = d.botones;
            if b & m != m || (flanco && (p & m) ^ m == 0) {
                return false;
            }
        }
        if d.flags & trig::FLANCO != 0 && flanco {
            let Some([b, p]) = mando else {
                return false;
            };
            let m = d.flanco;
            if b & m != 0 || p & m == 0 {
                return false;
            }
        }
        let todos = |v: u32, x: u32| v & x == v;
        (d.flags & trig::ESTADO_TODOS == 0 || todos(d.estado_todos, self.estado))
            && (d.flags & trig::ESTADO_NINGUNO == 0 || d.estado_ninguno & self.estado == 0)
            && (d.flags & trig::PETICION_TODOS == 0 || todos(d.peticion_todos, self.peticion))
            && (d.flags & trig::PETICION_NINGUNO == 0 || d.peticion_ninguno & self.peticion == 0)
            && (d.flags & trig::GUION_TODOS == 0 || todos(d.guion_todos, self.guion))
            && (d.flags & trig::GUION_NINGUNO == 0 || d.guion_ninguno & self.guion == 0)
    }

    /// Avanza los dos canales un paso (`Obj_UpdateAnim`).
    pub fn avanzar<E: Entorno + ?Sized>(&mut self, m: &Modelo, s: &mut E, rand: &mut Rand) {
        for j in 0..2 {
            if self.canales[j].programa.is_none() {
                if j == 0 {
                    self.poner_en(m, 0, false, 0, s);
                }
                continue;
            }
            let c = &mut self.canales[j];
            if c.espera > 0 {
                c.espera -= 1;
                continue;
            }
            if c.hasta > i32::from(self.pose.fotograma) {
                self.pose.fotograma = self.pose.fotograma.wrapping_add(1);
                if self.pose.mezcla > 0 {
                    self.pose.mezcla -= 1;
                }
                c.espera = 0;
                s.fotograma(self);
                continue;
            }
            c.hasta = -1;
            for _ in 0..MAX_ORDENES {
                let base = self.base(m, j);
                let pos = self.canales[j].pos as usize;
                if pos >= base.len() {
                    // Fin del programa: el canal 1 se queda libre; el 0 elige otro al azar por su
                    // probabilidad acumulada, o el 0.
                    let c = &mut self.canales[j];
                    c.programa = None;
                    c.llamadas.clear();
                    self.pose.anim = -1;
                    self.pose.fotograma = 0;
                    if j != 0 {
                        break;
                    }
                    let r = (rand.rand() as i32 * 100) / 32767;
                    let n = self
                        .prob
                        .iter()
                        .position(|&p| r < i32::from(p))
                        .unwrap_or(0);
                    if !self.poner_en(m, n as i32, false, 0, s) {
                        break;
                    }
                    continue;
                }
                let orden = base[pos..].to_vec();
                if self.ejecutar(m, j, &orden, s, rand) {
                    break;
                }
            }
        }
    }

    /// Ejecuta la orden en curso del programa del canal `j` y lo deja en la siguiente. Devuelve si pide
    /// acabar las órdenes de este paso (`g_AnimYield`).
    fn ejecutar<E: Entorno + ?Sized>(
        &mut self,
        m: &Modelo,
        j: usize,
        palabras: &[u32],
        s: &mut E,
        rand: &mut Rand,
    ) -> bool {
        let (sig, parar) = self.orden(m, j, palabras, s, rand);
        let c = &mut self.canales[j];
        match sig {
            Sig::Avanza(n) => c.pos = c.pos.wrapping_add(1 + n),
            Sig::Ir(p) => c.pos = p,
            Sig::Queda => {}
        }
        parar
    }

    /// Una orden en el canal `j` (`Anim_Exec`): lo que hace y cómo sigue el programa, y si acaba las órdenes del
    /// paso (`g_AnimYield`). Las que mueven el canal fuera de su sitio (saltos, vuelta, otra animación) lo hacen
    /// aquí, como el original, para que valgan también desde un disparador. Pública para las pruebas del oráculo
    /// (`tools/oraculo`), que la llaman con el estado de los vectores del nativo.
    pub fn orden<E: Entorno + ?Sized>(
        &mut self,
        m: &Modelo,
        j: usize,
        palabras: &[u32],
        s: &mut E,
        rand: &mut Rand,
    ) -> (Sig, bool) {
        let o = Orden(palabras);
        let mk = o.mascara();
        let mut parar = false;
        let sig = match o.op() {
            // Frame: fotograma de pose, hasta cuál avanza y mezcla; acaba el paso.
            0 => {
                let hw = o.hw() as u16 as i16;
                let modo = hw >> 12;
                let anim = (hw & 0xFFF) as usize;
                let total = m.fotogramas.get(anim).copied().unwrap_or(0);
                self.pose.anim = anim as i16;
                self.pose.fotograma = o.arg(0) as i16;
                self.pose.fotograma_mezcla = self.pose.fotograma.max(3);
                let ultimo = o.arg(0) >> 16;
                let c = &mut self.canales[j];
                c.hasta = if ultimo as i16 == -1 {
                    i32::from(total) - 1
                } else if ultimo as i16 == self.pose.fotograma {
                    -1
                } else {
                    ultimo
                };
                match modo {
                    1 => self.pose.mezclar(),
                    2 => self.pose.mezcla = 0,
                    _ if self.pose.mezcla > 0 => self.pose.mezcla -= 1,
                    _ => {}
                }
                self.canales[j].espera = 0;
                s.fotograma(self);
                parar = true;
                Sig::Avanza(1)
            }
            1 => {
                let v = self.arg(1, mk, o.arg(0), s);
                let c = &mut self.canales[j];
                let campos = [&mut c.corta, &mut c.mezcla, &mut c.bloquea, &mut c.bloquea2];
                let a = o.a();
                for (i, f) in campos.into_iter().enumerate() {
                    if a >= 1 && i as i32 == a - 1 {
                        *f |= v;
                    } else if (0..=4).contains(&a) {
                        *f &= !v;
                    }
                }
                Sig::Avanza(1)
            }
            7 | 0x26 => {
                let p = o.hw() as u32;
                self.canales[j].pos = p;
                Sig::Ir(p)
            }
            8 | 0x1D => {
                let n = self.arg(1, mk, o.hw(), s);
                if self.poner_en(m, n, o.op() == 0x1D, j, s) {
                    Sig::Ir(0)
                } else {
                    Sig::Avanza(0)
                }
            }
            9 | 11 => Sig::Queda,
            0xD | 0xE | 0x42 => Sig::Avanza(self.poner_disparador(m, j, palabras) - 1),
            0x10 | 0x11 => {
                let v = self.arg(1, mk, o.arg(0), s) as u32;
                let f = if o.a() != 0 {
                    &mut self.flags2
                } else {
                    &mut self.flags
                };
                if o.op() == 0x10 {
                    *f |= v
                } else {
                    *f &= !v
                }
                Sig::Avanza(1)
            }
            0x13 => {
                let var = self.arg(1, mk, o.hw(), s);
                let v = self.arg(2, mk, o.arg(0), s);
                self.poner_var_en(var, v, s);
                Sig::Avanza(1)
            }
            0x14 => {
                let n = self.arg(1, mk, o.arg(0), s);
                let p = self.arg(2, mk, o.hw(), s);
                if let Some(x) = self.prob.get_mut(n as usize) {
                    *x = p as u16;
                }
                Sig::Avanza(1)
            }
            0x16 => {
                self.canales[j].espera = self.arg(1, mk, o.hw(), s) - 1;
                parar = true;
                Sig::Avanza(0)
            }
            0x17 => {
                self.borrado = true;
                parar = true;
                Sig::Avanza(0)
            }
            0x1C => {
                self.semitransparente = self.arg(1, mk, o.a(), s);
                Sig::Avanza(0)
            }
            0x1E => {
                let r = (rand.rand() % 100) as i32;
                let p = self.arg(4, mk, o.b(), s);
                let k = self.arg(1, mk, o.a(), s);
                if p < r && p != 0 {
                    self.poner_var(k, -1);
                } else {
                    let lo = self.arg(2, mk, i32::from(o.arg(0) as i16), s);
                    let hi = self.arg(3, mk, i32::from((o.arg(0) >> 16) as i16), s);
                    let d = hi - lo + 1;
                    let x = rand.rand() as i32;
                    self.poner_var(k, lo + if d != 0 { x % d } else { 0 });
                }
                Sig::Avanza(1)
            }
            0x21 => {
                let n = (self.arg(4, mk, o.b(), s) as u32).wrapping_mul(0x1E0);
                let x = rand.rand();
                let k = self.arg(1, mk, o.a(), s);
                if n != 0 && x % n < 0x10 {
                    let lo = self.arg(2, mk, o.arg(0), s);
                    let hi = self.arg(3, mk, o.arg(1), s);
                    let d = hi - lo + 1;
                    let y = rand.rand() as i32;
                    self.poner_var(k, lo + if d != 0 { y % d } else { 0 });
                } else {
                    self.poner_var(k, -1);
                }
                Sig::Avanza(2)
            }
            0x27 => {
                let lhs = self.arg(1, mk, o.arg(0), s);
                let rhs = self.arg(3, mk, o.arg(1), s);
                let si = (o.arg(2) as u32 & 0xFFFF) as u16 as i16;
                let no = ((o.arg(2) as u32) >> 16) as u16 as i16;
                let c = match o.hw() as i16 {
                    1 => lhs == rhs,
                    2 => lhs > rhs,
                    3 => lhs < rhs,
                    4 => lhs != rhs,
                    // Otra comparación deja el puntero como está (el original no lo mueve).
                    _ => return (Sig::Queda, parar),
                };
                Sig::Ir(if c { si } else { no } as u16 as u32)
            }
            0x28..=0x2A => {
                let var = self.arg(1, mk, o.arg(0), s);
                let v = self.arg(2, mk, o.arg(1), s);
                let x = self.var(var, s);
                // `Obj_XorVar` y demás: con `Obj_SetVar`, también las de sistema.
                self.poner_var_en(
                    var,
                    match o.op() {
                        0x28 => x ^ v,
                        0x29 => x | v,
                        _ => x & v,
                    },
                    s,
                );
                Sig::Avanza(2)
            }
            0x2C | 0x2D | 0x30 => {
                let var = self.arg(1, mk, o.arg(0), s);
                let v = self.arg(2, mk, o.arg(1), s);
                if let Some(x) = self.vars.get_mut(var as usize) {
                    *x = match o.op() {
                        0x2C => x.wrapping_add(v),
                        0x2D => x.wrapping_sub(v),
                        _ => x.wrapping_mul(v),
                    };
                }
                Sig::Avanza(2)
            }
            // Fin del programa (`AnimCmd_Null49` devuelve un puntero nulo).
            0x31 => Sig::Ir(u32::MAX),
            0x38 => {
                let c = &mut self.canales[j];
                if c.llamadas.len() < LLAMADAS {
                    let n = self.arg(1, mk, o.hw(), s) as u16;
                    let c = &mut self.canales[j];
                    let vuelta = c.pos + 1;
                    c.llamadas.push(Llamada {
                        programa: n,
                        vuelta,
                    });
                    c.pos = 0;
                    Sig::Ir(0)
                } else {
                    Sig::Avanza(0)
                }
            }
            0x39 => {
                let c = &mut self.canales[j];
                match c.llamadas.pop() {
                    Some(l) => {
                        c.pos = l.vuelta;
                        Sig::Ir(l.vuelta)
                    }
                    None => Sig::Avanza(0),
                }
            }
            0x3B => {
                let v = o.hw() as u16 as i16;
                if self.canales[1].programa.map(|p| p as i16) != Some(v) {
                    let n = self.arg(1, mk, i32::from(v), s);
                    self.poner_en(m, n, false, 1, s);
                }
                Sig::Avanza(0)
            }
            0x3C => {
                let c = &mut self.canales[1];
                c.programa = None;
                c.hasta = -1;
                Sig::Avanza(0)
            }
            0x3D => {
                let var = self.arg(1, mk, o.hw(), s);
                let v = self.canales[1].programa.map_or(-1, i32::from);
                self.poner_var_en(var, v, s);
                Sig::Avanza(0)
            }
            0x41 => {
                self.alfa = self.arg(1, mk, o.a(), s);
                Sig::Avanza(0)
            }
            0x45 => {
                let var = self.arg(1, mk, o.arg(0), s);
                let n = self.arg(2, mk, o.arg(1), s);
                let tiene = m.fotogramas.get(n as usize).is_some_and(|&f| f != 0);
                if let Some(x) = self.vars.get_mut(var as usize) {
                    *x = i32::from(tiene);
                }
                Sig::Avanza(2)
            }
            0x47 => {
                for d in &mut self.canales[j].disparadores {
                    d.flags = 0;
                }
                Sig::Avanza(0)
            }
            // El resto toca el mundo: lo atiende el entorno o se salta con su largo (`ANIM_NEXT` de
            // cada orden).
            op => match s.orden(self, palabras, rand) {
                Some(n) => Sig::Avanza(n),
                None => Sig::Avanza(largo(op, o.w(0))),
            },
        };
        (sig, parar)
    }

    /// La animación de pose en curso y su fotograma (`RenderObj.sel[0]`).
    pub fn pose(&self) -> Pose {
        self.pose
    }

    /// Rellena un disparador con las condiciones de la orden (`Anim_SetTrigger`): el que tenga las mismas
    /// o el primero libre. La tabla es la del modelo en su primera animación, la del canal 0 con la orden
    /// 0xE o la del canal. Devuelve las palabras que ocupa la orden con sus condiciones.
    fn poner_disparador(&mut self, m: &Modelo, j: usize, palabras: &[u32]) -> u32 {
        let o = Orden(palabras);
        let w0 = o.w(0);
        let conds = (w0 & 0xFF) as u8;
        let mut d = Disparador {
            flags: conds,
            modo: ((w0 >> 8) & 0xFF) as u8,
            ..Default::default()
        };
        let mut n = 1usize;
        for (bit, campo) in [
            (trig::BOTONES, &mut d.botones),
            (trig::FLANCO, &mut d.flanco),
            (trig::ESTADO_TODOS, &mut d.estado_todos),
            (trig::ESTADO_NINGUNO, &mut d.estado_ninguno),
            (trig::PETICION_TODOS, &mut d.peticion_todos),
            (trig::PETICION_NINGUNO, &mut d.peticion_ninguno),
            (trig::GUION_TODOS, &mut d.guion_todos),
            (trig::GUION_NINGUNO, &mut d.guion_ninguno),
        ] {
            if conds & bit != 0 {
                *campo = o.w(n);
                n += 1;
            }
        }
        let op = (o.w(n) >> 24) as usize;
        let largo = PALABRAS.get(op).copied().unwrap_or(1) as usize;
        d.orden = (0..largo).map(|k| o.w(n + k)).collect();
        if op == 0xF {
            d.flags = 0;
        }
        let primera = self.canales[j].programa.map(|p| p as i16) == Some(m.primera);
        let tabla = if primera {
            &mut self.disparadores_modelo
        } else if o.op() == 0xE {
            &mut self.canales[0].disparadores
        } else {
            &mut self.canales[j].disparadores
        };
        let igual = |t: &Disparador| {
            t.flags == conds
                && t.botones == d.botones
                && t.flanco == d.flanco
                && t.estado_todos == d.estado_todos
                && t.peticion_todos == d.peticion_todos
                && t.estado_ninguno == d.estado_ninguno
                && t.peticion_ninguno == d.peticion_ninguno
                && t.guion_ninguno == d.guion_ninguno
                && t.guion_todos == d.guion_todos
        };
        let mut hueco = None;
        for (i, t) in tabla.iter().enumerate() {
            if t.flags == 0 && hueco.is_none() {
                hueco = Some(i);
            } else if igual(t) {
                hueco = Some(i);
                break;
            }
        }
        if let Some(i) = hueco {
            tabla[i] = d;
        }
        (n + largo) as u32
    }
}

/// Argumentos que salta una orden que no atiende nadie (`ANIM_NEXT` de cada orden; `w0`, su cabecera).
pub fn largo(op: usize, w0: u32) -> u32 {
    match op {
        2 => 5,
        4..=6 => {
            if w0 & 0x2 != 0 {
                2
            } else {
                3
            }
        }
        3 | 0x15 | 0x3E | 0x48 => 1,
        0xC => 4,
        0x18..=0x1A | 0x1F | 0x22..=0x25 | 0x2E | 0x2F | 0x36 | 0x3A => 3,
        0x49 => 7,
        0x2B | 0x32 | 0x34 | 0x35 | 0x3F | 0x40 | 0x46 => 2,
        0x33 | 0x37 => 5,
        _ => 0,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Apunta lo que se escribe en las variables de sistema; la 9 vale 6.
    #[derive(Default)]
    struct Registro {
        escrito: Vec<(i32, i32)>,
    }

    impl Entorno for Registro {
        fn sistema(&self, n: i32) -> i32 {
            if n == 9 { 6 } else { 0 }
        }

        fn poner_sistema(&mut self, n: i32, v: i32) {
            self.escrito.push((n, v));
        }
    }

    #[test]
    fn xor_or_y_and_escriben_tambien_las_de_sistema() {
        let m = Modelo::default();
        let mut a = Animador::new(&m, 0);
        let mut e = Registro::default();
        let mut r = Rand::new(1);
        let _ = a.orden(
            &m,
            0,
            &[0x29 << 24, (VAR_SISTEMA + 9) as u32, 1],
            &mut e,
            &mut r,
        );
        assert_eq!(e.escrito, vec![(9, 7)]);
        let _ = a.orden(&m, 0, &[0x28 << 24, 3, 5], &mut e, &mut r);
        assert_eq!(a.vars[3], 5);
    }
}
