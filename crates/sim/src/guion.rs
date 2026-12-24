//! Los guiones del nivel (`script.c`, `trigger.c`, `event.c`; `docs/motor/guiones.md` del decomp).
//!
//! Un mensaje es un número. Las entidades de la escena y los objetos que nacen de ellas se registran
//! para mensajes con un filtro y un manejador; enviar un mensaje mete un evento en una cola por cada
//! registro que acepta al emisor, y la cola se vacía al final del paso (el original, mientras espera
//! al VSync). Cada manejador es código de una máquina de pila (`Script_Run`) que llama a 22
//! instrucciones: registrar mensajes, mandarlos, crear el objeto de una entidad, borrarlo, objetivos,
//! estado del nivel (fin de nivel)… Los volúmenes de las entidades mandan sus listas de mensajes
//! cuando el jugador, un soldado o un perro entra o sale, o cuando el jugador pulsa la acción dentro.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::entidad::Handle;
use crate::escenario::Escenario;
use crate::fijo::Vec3Fx;
use crate::gte::{girar, rot_yxz};
use crate::mundo::Mundo;

/// Mensajes con número fijo (`MSG_*`).
pub mod msg {
    pub const INIT: i32 = 0;
    pub const HURT: i32 = 1;
    pub const REMOVED: i32 = 0x1A;
    pub const ALARM: i32 = 0x2B;
    pub const TICK: i32 = 0x59;
    /// Los de los recogibles de mensaje, clases 15 a 19 (`MsgPickup_OnTouch`).
    pub const RECOGIBLES: [i32; 5] = [0x2F, 0x30, 0x31, 0x69, 0x6A];
}

/// Pasos entre dos `MSG_TICK` (cada 20 VSync).
const PASOS_TIC: u32 = 10;
/// Tamaño de la cola de eventos (`g_EventQueue`): llena, se pierde lo que llega.
const COLA: usize = 127;
/// Registros como mucho (`g_HandlerRegPool`).
const REGISTROS: usize = 1024;
/// Pasos que se ve un texto de guion (`Text_Add(…, 100, …)`).
const PASOS_TEXTO: u16 = 100;
/// Formas de los volúmenes (`SHAPE_*`).
const ESFERA: i16 = 0;
const CILINDRO: i16 = 1;
const CAJA: i16 = 2;
/// Tipos de entidad sin guion que hacen algo al entrar el jugador (`Entity_OnPlayerEnter`).
pub const FIN_DE_NIVEL: u32 = 0xD1BA_7D1E;
/// `ObjDef.type` del cohete V2 (decomp: TYPE_V2), que va a su meta en picado.
const TYPE_V2: i32 = 0x1774;
/// Celda fuera de la rejilla.
const SIN_CELDA: u16 = 0xFFFF;

/// Tipos de valor de la pila (`T_*`).
mod t {
    pub const INT: u8 = 0xA;
    pub const UINT: u8 = 0xB;
    pub const FLOAT: u8 = 0xE;
    pub const STRING: u8 = 0xF;
    pub const PTR: u8 = 0x10;
}

/// Lo que crea `Spawn` para una entidad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Crea {
    #[default]
    Nada,
    /// El soldado o perro de [`Escenario::soldados`].
    Soldado(u16),
    /// Un recogible de la clase de [`Escenario::recogibles`] con su cantidad y, en la partida, los
    /// pasos que tarda en reaparecer tras cogerse (si su entidad vuelve a salir: bit 3 y variable 18).
    Recogible {
        clase: u8,
        cantidad: u8,
        reaparece: Option<u16>,
    },
    /// El objeto del escenario (clases 2 y 6) de [`Escenario::objetos`].
    Objeto(u16),
}

/// Una entidad de la escena tal como la ven los guiones (`EntityDef`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DefEntidad {
    pub tipo: u32,
    pub clase: i32,
    pub pos: [i16; 3],
    pub rot: [i16; 3],
    /// Variable 0: la forma del volumen.
    pub forma: i16,
    pub tam: [i16; 3],
    pub var4: i16,
    pub var5: i16,
    pub var18: i16,
    /// Los bits de +0x30 (variables 14–17).
    pub bits: u8,
    pub banderas: [u8; 8],
    pub al_entrar_jugador: Vec<u32>,
    pub al_salir_jugador: Vec<u32>,
    pub al_entrar_otro: Vec<u32>,
    pub al_salir_otro: Vec<u32>,
    pub al_actuar: Vec<u32>,
    /// Ordenadas, con el grupo en los 16 bits altos.
    pub etiquetas: Vec<u32>,
    /// El guion de la entidad como disparador y el de su objeto (−1, ninguno).
    pub guion: i32,
    pub guion_objeto: i32,
    /// Las variables de su clase (19 en adelante): número, valor y si es sin signo.
    pub vars: Vec<(u8, i32, bool)>,
    pub crea: Crea,
}

/// Un guion de la tabla de mensajes: sus manejadores (mensaje y posición) y sus bytes desde el
/// principio (número de manejadores, registros, banderas y código).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DefGuion {
    pub manejadores: Vec<(u16, u16)>,
    pub bytes: Vec<u8>,
}

impl DefGuion {
    /// Donde empiezan sus banderas (`SCRIPT_FLAGS`).
    fn banderas(&self) -> usize {
        4 + 4 * self.manejadores.len()
    }
}

/// Lo fijo de los guiones del nivel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Datos {
    /// `MsgTable.count`: tope de los números de mensaje.
    pub mensajes: i32,
    pub guiones: Vec<Option<DefGuion>>,
    pub entidades: Vec<DefEntidad>,
    /// Por celda de la rejilla, los volúmenes que la tocan, ordenados (`g_PropertySets`).
    pub celdas: Vec<Vec<i16>>,
}

/// Quien atiende o envía: un objeto o una entidad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Quien {
    Objeto(Handle),
    Entidad(u16),
}

/// Un registro (`HandlerReg`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Registro {
    pub obj: Option<Handle>,
    pub ent: Option<u16>,
    pub filtro: i32,
    pub filtro_obj: Option<Handle>,
    pub filtro_ent: Option<u16>,
    pub filtro_arg: i32,
    pub guion: u16,
    pub manejador: u16,
}

/// Un evento de la cola (`MsgEvent`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Evento {
    pub guion: u16,
    pub manejador: u16,
    pub obj: Option<Handle>,
    pub ent: Option<u16>,
    pub envia_obj: Option<Handle>,
    pub envia_ent: Option<u16>,
    pub otro: Option<Handle>,
    pub msg: i32,
}

/// Quién es un objeto o una entidad en la [`Guiones::bitacora`]: un jugador, la entidad de la que nació (o la
/// propia), o un objeto sin entidad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ident {
    Jugador(usize),
    Entidad(u16),
    Objeto(Handle),
}

/// Un evento que corrió un guion (`Script_Run`), en la [`Guiones::bitacora`]: el paso, si fue directo
/// (`Msg_SendMessageDirectly`) o de la cola, el mensaje, quién lo atiende (objeto y entidad, `hObj` y `pTrig`),
/// quién lo manda (objeto y entidad) y el otro objeto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Corrido {
    pub paso: u32,
    pub directo: bool,
    pub msg: i32,
    pub obj: Option<Ident>,
    pub ent: Option<u16>,
    pub envia_obj: Option<Ident>,
    pub envia_ent: Option<u16>,
    pub otro: Option<Ident>,
}

thread_local! {
    /// Si los guiones que se crean en este hilo llevan [`Guiones::bitacora`] ([`con_bitacora`]).
    static BITACORA: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Para las pruebas del oráculo: con `true`, los guiones que se creen después en este hilo apuntan en
/// [`Guiones::bitacora`] cada evento que corren, desde los `MSG_INIT` del principio del nivel.
pub fn con_bitacora(si: bool) {
    BITACORA.with(|b| b.set(si));
}

/// Un objetivo de la misión.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Objetivo {
    pub id: i32,
    /// Índice en los textos de los guiones.
    pub texto: i32,
    pub hecho: bool,
}

/// Un texto de los guiones en pantalla (`Text_Add` de `ShowScriptText`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TextoGuion {
    /// Índice en los textos de los guiones (`g_ScriptTexts`).
    pub indice: i32,
    /// Altura en la pantalla de 512 × 240; la x es siempre [`TEXTO_X`].
    pub y: i16,
    /// Pasos que le quedan.
    pub pasos: u16,
}

/// Columna de los textos de los guiones.
pub const TEXTO_X: i16 = 0x14;
/// Primera altura de los textos de los guiones (`ScriptSys_Init`), a la que vuelven al pasar de 0x9D.
const TEXTO_Y: i16 = 0x78;
/// Textos en pantalla como mucho (`g_Texts`).
const TEXTOS_MAX: usize = 50;

/// Los volúmenes en los que está un objeto (`Obj.cell`, `triggerMask` y los del paso anterior).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Dentro {
    pub h: Handle,
    pub celda: u16,
    pub mascara: u32,
}

/// El estado de los guiones.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Guiones {
    /// Por mensaje, sus registros (el último registrado, primero).
    pub registros: Vec<Vec<Registro>>,
    pub cola: VecDeque<Evento>,
    /// Por entidad: si ya creó su objeto, sus banderas y su objeto.
    pub creadas: Vec<bool>,
    pub banderas: Vec<[u8; 8]>,
    pub objetos: Vec<Option<Handle>>,
    /// Banderas de cada objeto (`Obj.scriptBytes`).
    pub banderas_obj: Vec<(Handle, [u8; 8])>,
    /// Banderas de cada guion (`SCRIPT_FLAGS`), que comparten todos los que lo usan.
    pub banderas_guion: Vec<Vec<u8>>,
    pub objetivos: Vec<Objetivo>,
    /// Los textos en pantalla (`ShowScriptText`), del más viejo al más nuevo.
    pub textos: Vec<TextoGuion>,
    /// El último texto mostrado y la altura del siguiente (`g_ScriptTextLast`, `g_ScriptTextY`; 0, la
    /// de partida).
    pub texto_ultimo: i32,
    pub texto_y: i16,
    /// Estado del nivel (`Level_SetState`): ganado, objetivos principales cumplidos, niebla y música.
    pub ganado: bool,
    pub primarios: i32,
    pub niebla: Option<i32>,
    pub musica: bool,
    pub dentro: Vec<Dentro>,
    /// El fotograma y el sentido de cada textura animada ([`Escenario::texturas`], en su orden;
    /// vacío hasta que un guion mueve una: todas en el 0 hacia delante).
    pub texturas: Vec<[i32; 2]>,
    /// Para las pruebas del oráculo (`tools/oraculo`): con `Some`, cada evento que corre un guion se apunta aquí.
    /// No cambia nada del juego y no se guarda.
    #[serde(skip)]
    pub bitacora: Option<Vec<Corrido>>,
}

/// Un valor de la pila (`ScriptVal`): tipo y contenido.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Valor {
    tipo: u8,
    v: Crudo,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Crudo {
    Int(i32),
    Real(f32),
    Obj(Option<Handle>),
    Ent(Option<u16>),
    /// Una dirección del propio guion.
    Codigo(u32),
}

impl Default for Valor {
    fn default() -> Self {
        Self {
            tipo: t::INT,
            v: Crudo::Int(0),
        }
    }
}

impl Valor {
    fn int(tipo: u8, v: i32) -> Self {
        Self {
            tipo,
            v: Crudo::Int(v),
        }
    }

    /// `v.i`: los punteros valen lo que su dirección (0 si no hay).
    fn i(&self) -> i32 {
        match self.v {
            Crudo::Int(x) => x,
            Crudo::Real(f) => f.to_bits() as i32,
            Crudo::Obj(Some(h)) => 0x1000_0000 | i32::from(h.indice),
            Crudo::Ent(Some(e)) => 0x2000_0000 | i32::from(e),
            Crudo::Codigo(p) => 0x3000_0000 | p as i32,
            Crudo::Obj(None) | Crudo::Ent(None) => 0,
        }
    }

    fn f(&self) -> f32 {
        match self.v {
            Crudo::Real(f) => f,
            _ => f32::from_bits(self.i() as u32),
        }
    }

    fn obj(&self) -> Option<Handle> {
        match self.v {
            Crudo::Obj(h) => h,
            _ => None,
        }
    }

    fn ent(&self) -> Option<u16> {
        match self.v {
            Crudo::Ent(e) => e,
            _ => None,
        }
    }
}

/// La pila del intérprete (`g_ScriptStack`, `g_ScriptSP`).
struct Pila {
    v: Vec<Valor>,
    sp: isize,
}

impl Pila {
    fn new() -> Self {
        Self {
            v: vec![Valor::default(); 64],
            sp: -1,
        }
    }
    fn hueco(&mut self, n: isize) -> &mut Valor {
        let k = (self.sp - n).clamp(0, 63) as usize;
        &mut self.v[k]
    }
    fn mira(&self, n: isize) -> Valor {
        let k = (self.sp - n).clamp(0, 63) as usize;
        self.v[k]
    }
    fn saca(&mut self) -> Valor {
        let v = self.mira(0);
        self.sp -= 1;
        v
    }
    /// Mete un valor (`v.i`) sin cambiar el tipo del hueco, como las instrucciones que devuelven algo.
    fn devuelve(&mut self, r: i32) {
        self.sp += 1;
        self.hueco(0).v = Crudo::Int(r);
    }
}

fn leer_u16(b: &[u8], p: usize) -> u16 {
    let p = p.next_multiple_of(2);
    u16::from_le_bytes([
        b.get(p).copied().unwrap_or(0),
        b.get(p + 1).copied().unwrap_or(0),
    ])
}

fn leer_u32(b: &[u8], p: usize) -> u32 {
    u32::from_le_bytes(std::array::from_fn(|k| b.get(p + k).copied().unwrap_or(0)))
}

/// Si la lista de etiquetas tiene una entrada con ese byte bajo (`Entity_HasTag`).
fn tiene_etiqueta(e: &DefEntidad, arg: i32) -> bool {
    e.etiquetas.iter().any(|&t| i32::from(t as u8) == arg)
}

/// Si dos listas comparten una entrada del grupo `arg` (`Entity_ShareTag`).
pub fn comparten_etiqueta(a: &DefEntidad, b: &DefEntidad, arg: i32) -> bool {
    let g = arg as u32;
    let mut x = a.etiquetas.iter().skip_while(|&&t| t >> 16 < g).peekable();
    let mut y = b.etiquetas.iter().skip_while(|&&t| t >> 16 < g).peekable();
    while let (Some(&&p), Some(&&q)) = (x.peek(), y.peek()) {
        if p >> 16 != g || q >> 16 != g {
            break;
        }
        match p.cmp(&q) {
            std::cmp::Ordering::Less => {
                x.next();
            }
            std::cmp::Ordering::Greater => {
                y.next();
            }
            std::cmp::Ordering::Equal => return true,
        }
    }
    false
}

/// `Trigger_Contains`: si el punto `p` (unidades, que se pasa en 16 bits) está en el volumen de la
/// entidad. Las diferencias van en 32 bits; la esfera las carga en los registros de 16 de la GTE y
/// suma los cuadrados en 32 bits, y la caja girada las guarda en un `SVECTOR`.
pub fn contiene(e: &DefEntidad, p: [i32; 3]) -> bool {
    let c = e.pos.map(i32::from);
    let d: [i32; 3] = std::array::from_fn(|k| i32::from(p[k] as i16) - c[k]);
    let [sx, sy, sz] = e.tam.map(i32::from);
    match e.forma {
        ESFERA => {
            let r = sx.wrapping_mul(sx);
            let q = d
                .map(|x| i32::from(x as i16).wrapping_mul(i32::from(x as i16)))
                .into_iter()
                .fold(0, i32::wrapping_add);
            r.wrapping_sub(q) > 0
        }
        CILINDRO => {
            let (mut lo, mut hi) = (-sy, -sz);
            if hi < lo {
                std::mem::swap(&mut lo, &mut hi);
            }
            if d[1] < lo || hi < d[1] {
                return false;
            }
            if sx < d[0].abs() || sx < d[2].abs() {
                return false;
            }
            sx * sx - (d[0] * d[0] + d[2] * d[2]) > 0
        }
        CAJA => {
            let h = [sx.abs() >> 1, sy.abs() >> 1, sz.abs() >> 1];
            if (0..3).any(|k| h[k] < d[k].abs()) {
                return false;
            }
            let r = e.rot.map(|a| -i32::from(a));
            if r != [0; 3] {
                let m = rot_yxz(r);
                let v = girar(&m, d.map(|x| (-x) as i16));
                if (0..3).any(|k| h[k] < v[k].abs()) {
                    return false;
                }
            }
            true
        }
        _ => false,
    }
}

impl Guiones {
    /// `ShowScriptText`: el texto `k` en pantalla; si cambia de texto, una línea más abajo.
    pub fn mostrar_texto(&mut self, k: i32) {
        if self.textos.len() >= TEXTOS_MAX {
            return;
        }
        if self.texto_y == 0 {
            self.texto_y = TEXTO_Y;
        }
        if k != self.texto_ultimo {
            self.texto_ultimo = k;
            self.texto_y += 12;
            if self.texto_y >= 0x9D {
                self.texto_y = TEXTO_Y;
            }
        }
        self.textos.push(TextoGuion {
            indice: k,
            y: self.texto_y,
            pasos: PASOS_TEXTO,
        });
    }

    /// La parte de `Text_Update` de los textos de los guiones: cada uno se quita al acabar su tiempo.
    pub fn descontar_textos(&mut self) {
        for t in &mut self.textos {
            t.pasos = t.pasos.saturating_sub(1);
        }
        self.textos.retain(|t| t.pasos > 0);
    }

    /// El estado inicial de los guiones del escenario `d`.
    pub fn new(d: &Datos) -> Self {
        let n = d.entidades.len();
        Self {
            registros: vec![Vec::new(); d.mensajes.max(0) as usize],
            creadas: vec![false; n],
            banderas: d.entidades.iter().map(|e| e.banderas).collect(),
            objetos: vec![None; n],
            banderas_guion: d
                .guiones
                .iter()
                .map(|g| {
                    g.as_ref().map_or_else(Vec::new, |g| {
                        let i = g.banderas();
                        let fin = g
                            .manejadores
                            .iter()
                            .map(|&(_, p)| usize::from(p))
                            .min()
                            .unwrap_or(i)
                            .max(i);
                        g.bytes.get(i..fin).map_or_else(Vec::new, <[u8]>::to_vec)
                    })
                })
                .collect(),
            bitacora: BITACORA.with(std::cell::Cell::get).then(Vec::new),
            ..Self::default()
        }
    }

    fn valido(&self, m: i32) -> bool {
        m >= 0 && (m as usize) < self.registros.len()
    }

    /// `RegisterMessage`.
    fn registrar(&mut self, m: i32, r: Registro) {
        if !self.valido(m) {
            return;
        }
        if r.filtro == 0 {
            self.quitar(m, r.obj, r.ent, 0, None, None, 0);
        } else {
            let lista = &mut self.registros[m as usize];
            for x in lista.iter_mut() {
                let mismo =
                    (r.obj.is_some() && x.obj == r.obj) || (r.ent.is_some() && x.ent == r.ent);
                if !mismo {
                    continue;
                }
                if x.filtro == 0 {
                    *x = r;
                    return;
                }
                if x.filtro == r.filtro
                    && casa(x, r.filtro, r.filtro_obj, r.filtro_ent, r.filtro_arg)
                {
                    return;
                }
            }
        }
        if self.registros.iter().map(Vec::len).sum::<usize>() >= REGISTROS {
            return;
        }
        self.registros[m as usize].insert(0, r);
    }

    /// `UnregisterMessage`.
    #[allow(clippy::too_many_arguments)]
    fn quitar(
        &mut self,
        m: i32,
        obj: Option<Handle>,
        ent: Option<u16>,
        filtro: i32,
        filtro_obj: Option<Handle>,
        filtro_ent: Option<u16>,
        filtro_arg: i32,
    ) {
        if !self.valido(m) {
            return;
        }
        let lista = &mut self.registros[m as usize];
        let mut k = 0;
        while k < lista.len() {
            let x = &lista[k];
            let mismo = (obj.is_some() && x.obj == obj) || (ent.is_some() && x.ent == ent);
            let quita = mismo
                && (filtro == 0
                    || (x.filtro == filtro && casa(x, filtro, filtro_obj, filtro_ent, filtro_arg)));
            if quita {
                lista.remove(k);
                if filtro_obj.is_some() || filtro_ent.is_some() {
                    return;
                }
            } else {
                k += 1;
            }
        }
    }

    /// `UnregisterObjectMessages` sin el aviso: quita los registros que nombran al objeto o a la entidad.
    fn olvidar(&mut self, obj: Option<Handle>, ent: Option<u16>) {
        for lista in &mut self.registros {
            lista.retain(|x| {
                !((obj.is_some() && (x.obj == obj || x.filtro_obj == obj))
                    || (ent.is_some() && (x.ent == ent || x.filtro_ent == ent)))
            });
        }
    }

    fn banderas_de(&mut self, obj: Option<Handle>, ent: Option<u16>) -> Option<&mut [u8; 8]> {
        if let Some(e) = ent {
            return self.banderas.get_mut(usize::from(e));
        }
        let h = obj?;
        let k = match self.banderas_obj.iter().position(|(x, _)| *x == h) {
            Some(k) => k,
            None => {
                self.banderas_obj.push((h, [0; 8]));
                self.banderas_obj.len() - 1
            }
        };
        Some(&mut self.banderas_obj[k].1)
    }

    /// `Objective_Add`.
    pub fn objetivo(&mut self, id: i32, texto: i32) {
        if let Some(o) = self.objetivos.iter_mut().find(|o| o.id == id) {
            o.hecho = false;
            o.texto = texto;
            return;
        }
        self.objetivos.push(Objetivo {
            id,
            texto,
            hecho: false,
        });
    }

    /// `Objective_Remove`: pasa el último a su hueco; si no está, se pierde el último.
    fn quitar_objetivo(&mut self, id: i32) {
        let Some(ultimo) = self.objetivos.pop() else {
            return;
        };
        if let Some(o) = self.objetivos.iter_mut().find(|o| o.id == id) {
            *o = ultimo;
        }
    }
}

/// Si el filtro de un registro casa con el que se da (`RegisterMessage`, `UnregisterMessage`).
/// `EntityDef.type` del punto de inicio de un jugador (`ETYPE_START`).
const TIPO_INICIO: u32 = 0x8877_B646;

/// La entidad del jugador `k` (`obj->entity`): la de inicio con `var5` igual a su número
/// (`FindPlayerStart`), o la del jugador 0 si la suya no existe (como el sitio donde aparece).
fn inicio_de(esc: &Escenario, k: usize) -> Option<u16> {
    let d = &esc.guion.entidades;
    let busca = |n: usize| {
        d.iter()
            .position(|e| e.tipo == TIPO_INICIO && usize::try_from(e.var5).ok() == Some(n))
    };
    busca(k)
        .or_else(|| busca(0))
        .and_then(|i| u16::try_from(i).ok())
}

fn casa(
    x: &Registro,
    filtro: i32,
    filtro_obj: Option<Handle>,
    filtro_ent: Option<u16>,
    filtro_arg: i32,
) -> bool {
    match filtro {
        1 | 2 => x.filtro_arg == filtro_arg,
        3 | 4 => {
            (filtro_obj.is_some() && x.filtro_obj == filtro_obj)
                || (filtro_ent.is_some() && x.filtro_ent == filtro_ent)
        }
        5 => {
            x.filtro_arg == filtro_arg
                && ((filtro_obj.is_some() && x.filtro_obj == filtro_obj)
                    || (filtro_ent.is_some() && x.filtro_ent == filtro_ent))
        }
        _ => false,
    }
}

impl Mundo {
    /// La entidad de la que nació un objeto (`Obj.entity`): la de un soldado o perro.
    pub fn entidad_de(&self, esc: &Escenario, h: Handle) -> Option<u16> {
        if let Some(k) = self.jugadores.iter().position(|j| j.entidad == h) {
            return inicio_de(esc, k);
        }
        if let Some(en) = self.enemigos.iter().find(|e| e.entidad == h) {
            return Some(esc.soldados.get(usize::from(en.def))?.entidad);
        }
        let o = self.objetos.iter().find(|o| o.entidad == h)?;
        Some(esc.objetos.get(usize::from(o.def))?.entidad)
    }

    /// `Script_FindIndex`.
    fn guion_de(&self, esc: &Escenario, obj: Option<Handle>, ent: Option<u16>) -> Option<u16> {
        let d = &esc.guion;
        let g = if let Some(e) = ent {
            d.entidades.get(usize::from(e))?.guion
        } else {
            let e = self.entidad_de(esc, obj?)?;
            d.entidades.get(usize::from(e))?.guion_objeto
        };
        u16::try_from(g).ok()
    }

    /// La entidad de un objeto o la propia (para filtros y etiquetas).
    fn def_de<'a>(
        &self,
        esc: &'a Escenario,
        obj: Option<Handle>,
        ent: Option<u16>,
    ) -> Option<&'a DefEntidad> {
        // Un emisor borrado en este paso sigue siendo de su entidad (`Obj_Delete` solo lo marca).
        let borrado = |h: Handle| self.borrados.iter().find(|b| b.0 == h).and_then(|b| b.3);
        let e = match obj {
            Some(h) => self.entidad_de(esc, h).or_else(|| borrado(h)).or(ent)?,
            None => ent?,
        };
        esc.guion.entidades.get(usize::from(e))
    }

    /// `SendMessage`: un evento por cada registro del mensaje cuyo filtro acepta al emisor (`a`, solo
    /// los de esa entidad).
    pub fn mandar(
        &mut self,
        esc: &Escenario,
        m: i32,
        obj: Option<Handle>,
        ent: Option<u16>,
        otro: Option<Handle>,
        a: Option<u16>,
    ) {
        if !self.guiones.valido(m) {
            return;
        }
        let regs = self.guiones.registros[m as usize].clone();
        for r in regs {
            let acepta = match r.filtro {
                0 => true,
                2 => self
                    .def_de(esc, obj, ent)
                    .is_some_and(|e| tiene_etiqueta(e, r.filtro_arg)),
                3 => {
                    (obj.is_some() && r.filtro_obj == obj) || (ent.is_some() && r.filtro_ent == ent)
                }
                1 | 4 => {
                    let e = ent.or_else(|| obj.and_then(|h| self.entidad_de(esc, h)));
                    e.and_then(|e| esc.guion.entidades.get(usize::from(e)))
                        .is_some_and(|e| i32::from(e.var5) == r.filtro_arg)
                }
                5 => match (
                    self.def_de(esc, obj, ent),
                    self.def_de(esc, r.filtro_obj, r.filtro_ent),
                ) {
                    (Some(x), Some(y)) => comparten_etiqueta(x, y, r.filtro_arg),
                    _ => false,
                },
                _ => return,
            };
            if !acepta || a.is_some_and(|a| r.ent != Some(a)) {
                continue;
            }
            if self.guiones.cola.len() >= COLA {
                continue;
            }
            // Al que se borra no se le encola; el emisor y el otro que se borran pasan como ninguno.
            if r.obj.is_some_and(|h| !self.vive(h)) {
                continue;
            }
            let vivo = |h: Option<Handle>| h.filter(|&h| self.vive(h));
            let ev = Evento {
                guion: r.guion,
                manejador: r.manejador,
                obj: r.obj,
                ent: r.ent,
                envia_obj: vivo(obj),
                envia_ent: ent,
                otro: vivo(otro),
                msg: m,
            };
            self.guiones.cola.push_back(ev);
        }
    }

    /// Si un objeto existe (un jugador o un personaje).
    fn vive(&self, h: Handle) -> bool {
        self.entidades.get(h).is_some()
    }

    /// `Msg_SendMessageDirectly`: el manejador del mensaje en el guion del destinatario, ya.
    pub fn mensaje_directo(
        &mut self,
        esc: &Escenario,
        obj: Option<Handle>,
        ent: Option<u16>,
        m: i32,
    ) {
        let Some(g) = self.guion_de(esc, obj, ent) else {
            return;
        };
        let Some(Some(d)) = esc.guion.guiones.get(usize::from(g)) else {
            return;
        };
        let Some(&(_, pos)) = d.manejadores.iter().find(|h| i32::from(h.0) == m) else {
            return;
        };
        let ev = Evento {
            guion: g,
            manejador: pos,
            obj,
            ent,
            envia_obj: None,
            envia_ent: None,
            otro: None,
            msg: m,
        };
        self.apuntar(esc, &ev, true);
        self.correr(esc, ev);
    }

    /// Los guiones al empezar el nivel (`nivel_nuevo`) o una vida nueva: `MsgSys_Init` y el mensaje 0
    /// a los jugadores y a cada entidad con guion (`Scene_InitEntityScripts`), en el orden del
    /// original.
    ///
    /// El jugador es un objeto de su entidad de inicio (`SpawnEntity(1, FindPlayerStart(n))`), así
    /// que corre el guion de esa entidad. Al empezar el nivel, `SpawnEntity` le manda el primero
    /// (`CreateCameraAndPlayer`) y la vida nueva que sigue a `InitLevel` vacía los registros y se lo
    /// vuelve a mandar. En LEVEL los jugadores van antes que las entidades (`InitNewLife`); en
    /// LEVEL2P, después, dos veces cada uno (`Player_NewLife` y luego `Msg_Initialize`). Sus
    /// banderas del guion (`obj->scriptBytes`) siguen, como su objeto, aunque se vacíen los registros.
    pub fn arrancar_guiones(&mut self, esc: &Escenario, nivel_nuevo: bool) {
        let jugadores: Vec<Handle> = self.jugadores.iter().map(|j| j.entidad).collect();
        let a_jugadores = |m: &mut Self| {
            for &h in &jugadores {
                m.mensaje_directo(esc, Some(h), None, msg::INIT);
            }
        };
        let mut suyas = std::mem::take(&mut self.guiones.banderas_obj);
        suyas.retain(|(h, _)| jugadores.contains(h));
        let mut bitacora = self.guiones.bitacora.take();
        if nivel_nuevo {
            self.guiones = Guiones::new(&esc.guion);
            self.guiones.banderas_obj = suyas;
            self.guiones.bitacora = bitacora.or(self.guiones.bitacora.take());
            a_jugadores(self);
            suyas = std::mem::take(&mut self.guiones.banderas_obj);
            suyas.retain(|(h, _)| jugadores.contains(h));
            bitacora = self.guiones.bitacora.take();
        }
        self.guiones = Guiones::new(&esc.guion);
        self.guiones.banderas_obj = suyas;
        self.guiones.bitacora = bitacora.or(self.guiones.bitacora.take());
        let dos = esc.partida.activa;
        if !dos {
            a_jugadores(self);
        }
        for k in 0..esc.guion.entidades.len() {
            if esc.guion.entidades[k].clase != 0 {
                self.mensaje_directo(esc, None, Some(k as u16), msg::INIT);
            }
        }
        if dos {
            a_jugadores(self);
            a_jugadores(self);
        }
    }

    /// `MsgEvent_HasReceiver`: el destinatario sigue y sigue registrado para el mensaje.
    fn atiende(&self, ev: &Evento) -> bool {
        let obj = ev.obj.filter(|&h| self.vive(h));
        let ent = if obj.is_some() { None } else { ev.ent };
        if obj.is_none() && ent.is_none() {
            return false;
        }
        if ev.msg == 0 {
            return true;
        }
        let Some(lista) = self.guiones.registros.get(ev.msg as usize) else {
            return false;
        };
        match obj {
            Some(h) => lista.iter().any(|r| r.obj == Some(h)),
            None => lista.iter().any(|r| r.ent == ent),
        }
    }

    /// Vacía la cola de eventos (`MsgSys_ProcessPendingMessages`, los que había al empezar), el
    /// `MSG_TICK` y los textos.
    pub(crate) fn paso_guiones(&mut self, esc: &Escenario) {
        // `Text_Update` (tras los choques del paso): cada texto se quita al acabar su tiempo. Va antes que los
        // guiones, que el original corre en la espera al VSync (`Frame_IdleStep`): el texto que muestran no se
        // descuenta en su paso y se ve los 100.
        self.guiones.descontar_textos();
        if self.paso % PASOS_TIC == 0 {
            self.mandar(esc, msg::TICK, None, None, None, None);
        }
        let n = self.guiones.cola.len();
        for _ in 0..n {
            let Some(ev) = self.guiones.cola.pop_front() else {
                break;
            };
            if self.atiende(&ev) {
                self.apuntar(esc, &ev, false);
                self.correr(esc, ev);
            }
        }
    }

    /// `Entity_SpawnOnce` → `Entity_Spawn`: crea el objeto de una entidad que aún no existe. Pública para las pruebas del
    /// oráculo.
    pub fn crear_entidad(&mut self, esc: &Escenario, e: u16) {
        let k = usize::from(e);
        if self.guiones.creadas.get(k).copied().unwrap_or(true) {
            return;
        }
        self.guiones.creadas[k] = true;
        let Some(d) = esc.guion.entidades.get(k) else {
            return;
        };
        match d.crea {
            Crea::Soldado(s) => {
                if let Some(h) = self.add_enemigo(esc, s) {
                    self.guiones.objetos[k] = Some(h);
                    self.mensaje_directo(esc, Some(h), None, msg::INIT);
                    self.colocar_en_entidad(esc, h);
                }
            }
            Crea::Recogible {
                clase,
                cantidad,
                reaparece,
            } => {
                let rot = d
                    .rot
                    .map(|r| crate::fijo::Angulo::de_unidades(i32::from(r)));
                let n = if esc.partida.activa {
                    // `SpawnEntityPickup` de LEVEL2P: `Pickup_Create` y `Obj_PlaceAtEntity`, que le da la
                    // posición y los ángulos de la entidad.
                    self.poner_recogible_entidad(esc, clase, d.pos, rot, reaparece)
                } else {
                    let n = self.recogibles.len();
                    self.poner_recogible(esc, clase, Vec3Fx::de_unidades(d.pos), rot, cantidad);
                    (n < self.recogibles.len()).then_some(n)
                };
                if let Some(r) = n.and_then(|n| self.recogibles.get_mut(n)) {
                    r.entidad = Some(e);
                }
            }
            Crea::Objeto(o) => {
                if let Some(h) = self.add_objeto(esc, o) {
                    self.guiones.objetos[k] = Some(h);
                    self.mensaje_directo(esc, Some(h), None, msg::INIT);
                    self.colocar_en_entidad(esc, h);
                }
            }
            Crea::Nada => {}
        }
    }

    /// `Obj_PlaceAtEntity` tras el `MSG_INIT` (`SpawnEntityDef`): el soldado, el perro o el objeto
    /// `h` vuelve a la posición y los ángulos de su entidad, aunque su primer paso o su `INIT` los
    /// hayan cambiado.
    fn colocar_en_entidad(&mut self, esc: &Escenario, h: Handle) {
        let sitio = if let Some(en) = self.enemigos.iter_mut().find(|e| e.entidad == h) {
            let Some(d) = esc.soldados.get(usize::from(en.def)) else {
                return;
            };
            let pos = Vec3Fx::de_unidades(d.pos);
            en.c.pos = pos;
            en.c.previa = pos;
            en.c.segura = pos;
            en.c.rot = d.rot.map(|r| i32::from(r) << 16);
            (pos, d.rot)
        } else if let Some(o) = self.objetos.iter().find(|o| o.entidad == h) {
            let Some(d) = esc.objetos.get(usize::from(o.def)) else {
                return;
            };
            (Vec3Fx::de_unidades(d.pos), d.rot)
        } else {
            return;
        };
        if let Some(e) = self.entidades.get_mut(h) {
            e.pos = sitio.0;
            e.rot = sitio
                .1
                .map(|r| crate::fijo::Angulo::de_unidades(i32::from(r)));
        }
    }

    /// `Obj_Delete` de un personaje o un objeto (desde el guion o desde su programa): `MSG_REMOVED` a
    /// su guion, fuera sus registros y fuera él. Su entidad queda sin objeto (`ENT_SPAWNED` se
    /// quita), así que otro `Spawn` la vuelve a crear.
    pub(crate) fn borrar_objeto(&mut self, esc: &Escenario, h: Handle) {
        if self.jugadores.iter().any(|j| j.entidad == h) {
            return;
        }
        // Antes que el `MSG_REMOVED` (que manda `onDelete`), como en `Obj_Delete`.
        for (k, o) in self.guiones.objetos.iter_mut().enumerate() {
            if *o == Some(h) {
                *o = None;
                if let Some(c) = self.guiones.creadas.get_mut(k) {
                    *c = false;
                }
            }
        }
        if self.entidad_de(esc, h).is_some() {
            self.mensaje_directo(esc, Some(h), None, msg::REMOVED);
        }
        self.guiones.olvidar(Some(h), None);
        self.guiones.banderas_obj.retain(|(x, _)| *x != h);
        self.guiones.dentro.retain(|d| d.h != h);
        self.marcar_muerta(esc, h);
        let ent = self.entidad_de(esc, h);
        self.enemigos.retain(|e| e.entidad != h);
        self.objetos.retain(|o| o.entidad != h);
        if let Some(e) = self.entidades.get(h) {
            let (pos, guinada) = (e.pos, e.rot[1].unidades());
            self.borrados.push((h, pos, guinada, ent));
        }
        self.entidades.borrar(h);
    }

    /// `Level_SetState`.
    fn estado_nivel(&mut self, esc: &Escenario, que: i32, v: i32) {
        match que {
            0 => self.guiones.niebla = Some(v),
            1 => self.guiones.musica = true,
            2 => self.guiones.primarios = v,
            3 => self.guiones.ganado = true,
            // `Alarm_Start`: la enciende en el punto `v` o, si ya suena, la acaba.
            4 => self.alarma_de_guion(esc, v),
            _ => {}
        }
    }

    /// `SpawnEffect` (event.c:102-175): en el objeto o en el punto de la entidad, explosiones (que
    /// dañan como las de los proyectiles, con su radio y su daño), restos, fuentes de humo y sonidos.
    pub(crate) fn efecto(
        &mut self,
        esc: &Escenario,
        obj: Option<Handle>,
        ent: Option<u16>,
        clase: i32,
    ) {
        // Dónde y su giro, que da la normal de la explosión (`inl_SetHitNormal(rot.y + 0x800)`).
        // Un objeto que el guion acaba de borrar sigue en su sitio hasta el final del paso.
        let borrado = obj.and_then(|h| self.borrados.iter().find(|b| b.0 == h));
        let (pos, guinada) = match obj.and_then(|h| self.entidades.get(h)) {
            Some(e) => (e.pos, e.rot[1].unidades()),
            None if borrado.is_some() => borrado.map(|b| (b.1, b.2)).unwrap(),
            None => match ent.and_then(|e| esc.guion.entidades.get(usize::from(e))) {
                Some(d) => (Vec3Fx::de_unidades(d.pos), i32::from(d.rot[1])),
                None => return,
            },
        };
        use crate::proyectil::Restos;
        match clase {
            0 | 5 => self
                .restos
                .push((pos, Restos::Explosion { escala: 0x1_7FFF })),
            1 | 6 | 7 | 8 => self.restos.push((pos, Restos::Esquirlas)),
            3 => self.restos.push((pos, Restos::Trozos)),
            // `SmokeSource_Create` en el sitio, sin sonido (event.c:147-151).
            2 => {
                self.fuentes_humo.push(crate::proyectil::FuenteHumo {
                    pos,
                    humo: crate::proyectil::Humo::fuente(),
                    nacio: self.paso,
                });
                return;
            }
            _ => {}
        }
        // Suenan la 0, la 4 y la 7 (sin objeto, sin posición), y la 1 la mitad de las veces con un
        // rebote.
        let plano = obj.is_none();
        if matches!(clase, 0 | 4 | 7) {
            self.sonar_explosion(esc, pos, None, plano);
        }
        if clase == 1 && self.rand.hasta(100) < 0x32 {
            let n = crate::sonido::snd0::REBOTE + (self.rand.rand() & 3) as i16;
            let mut s = crate::sonido::Sonido::new(0, n, obj, pos, 0xCCCC).tono(0x8000, 0x2000);
            if plano {
                s = s.banderas(crate::sonido::voz::PLANO);
            }
            self.sonar(esc, s);
            return;
        }
        // `Explosion_Create(obj, fuego, humo, spread, escala, var0, damage, radiusMul, def)`: la 0 y la 5
        // con (4, 4, 0x3C, 0x10000, 0x1000, 0x40000, 7) (event.c:124); la 4 con (0x12, 0x1E, 0x320,
        // 0x40000, 0x5000, 0x140000, 3) y sin `OBJ_PLAYER` en su máscara (event.c:157-160); la 7 y la
        // 8 con (6, 0xA, 0xF, 0x3000, 0x200, 0x20000, 5) (event.c:166).
        let (dispersion, dano, multiplicador, a_jugadores) = match clase {
            0 | 5 => (0x3C, 0x4_0000, 7, true),
            4 => (0x320, 0x14_0000, 3, false),
            7 | 8 => (0xF, 0x2_0000, 5, true),
            _ => return,
        };
        self.estallidos.push(crate::proyectil::Estallido {
            pos,
            dispersion,
            normal: crate::proyectil::normal_hacia(guinada + 0x800),
        });
        self.crear_explosion(esc, pos, dispersion, multiplicador, dano, a_jugadores);
    }

    /// `Obj_SetGoal`: el destino del soldado que atiende, el punto y el giro de una entidad (o, con
    /// un objeto, la mitad de su giro: el fallo del original).
    fn destino(
        &mut self,
        esc: &Escenario,
        a: Option<Handle>,
        ent: Option<u16>,
        obj: Option<Handle>,
    ) {
        let otro = obj
            .and_then(|h| self.entidades.get(h))
            .map(|e| e.rot.map(|r| r.0));
        // El V2 (`Obj_OnGoalSet`): con la meta de una entidad, el picado.
        if let (None, Some(h), Some(d)) = (
            otro,
            a,
            ent.and_then(|e| esc.guion.entidades.get(usize::from(e))),
        ) && self.objetos.iter().any(|o| {
            o.entidad == h
                && esc
                    .objetos
                    .get(usize::from(o.def))
                    .is_some_and(|x| x.tipo == TYPE_V2)
        }) {
            self.picado_v2(h, d.pos);
            return;
        }
        let Some(en) = a.and_then(|h| self.enemigos.iter_mut().find(|e| e.entidad == h)) else {
            return;
        };
        if let Some(r) = otro {
            en.c.meta = r.map(|x| i32::from((((x as u32).wrapping_add(1)) >> 1) as i16));
        } else if let Some(d) = ent.and_then(|e| esc.guion.entidades.get(usize::from(e))) {
            en.c.meta = d.pos.map(i32::from);
            en.c.meta_rot = i32::from(d.rot[1]);
            // `Obj_OnGoalSet`: solo el soldado lo pide a su programa (`Enemy_OnGoalSet`).
            if en.clase == crate::escenario::ClaseActor::Soldado {
                en.anim.peticion |= crate::enemigo::req::META;
            }
        }
    }

    /// Quién es el objeto `h` para la [`Guiones::bitacora`].
    fn ident(&self, esc: &Escenario, h: Handle) -> Ident {
        if let Some(k) = self.jugadores.iter().position(|j| j.entidad == h) {
            return Ident::Jugador(k);
        }
        match self.entidad_de(esc, h) {
            Some(e) => Ident::Entidad(e),
            None => Ident::Objeto(h),
        }
    }

    /// Apunta `ev` en la [`Guiones::bitacora`], si la hay.
    fn apuntar(&mut self, esc: &Escenario, ev: &Evento, directo: bool) {
        if self.guiones.bitacora.is_none() {
            return;
        }
        let c = Corrido {
            paso: self.paso,
            directo,
            msg: ev.msg,
            obj: ev.obj.map(|h| self.ident(esc, h)),
            ent: ev.ent,
            envia_obj: ev.envia_obj.map(|h| self.ident(esc, h)),
            envia_ent: ev.envia_ent,
            otro: ev.otro.map(|h| self.ident(esc, h)),
        };
        if let Some(b) = self.guiones.bitacora.as_mut() {
            b.push(c);
        }
    }

    /// `Script_Run`: el manejador de un evento hasta su fin.
    fn correr(&mut self, esc: &Escenario, ev: Evento) {
        let Some(Some(g)) = esc.guion.guiones.get(usize::from(ev.guion)) else {
            return;
        };
        let code = &g.bytes;
        let mut pila = Pila::new();
        let mut pc = usize::from(ev.manejador);
        // Un guion roto no cuelga el paso.
        for _ in 0..100_000 {
            let Some(&op) = code.get(pc) else {
                return;
            };
            pc += 1;
            match op {
                0 => {}
                1 => {
                    if pila.sp >= 0 {
                        pila.sp -= 1;
                    }
                }
                4 => {
                    let (a, b) = (pila.mira(0), pila.mira(1));
                    let r = match (a.tipo, b.tipo) {
                        (t::INT | t::UINT, t::INT | t::UINT) => a.i() == b.i(),
                        (t::INT | t::UINT, t::FLOAT) => a.i() as f32 == b.f(),
                        (t::FLOAT, t::INT | t::UINT) => a.f() == b.i() as f32,
                        (t::FLOAT, t::FLOAT) => a.f() == b.f(),
                        (t::PTR, t::PTR) | (t::STRING, t::STRING) => a.v == b.v || a.i() == b.i(),
                        _ => false,
                    };
                    pila.sp -= 1;
                    *pila.hueco(0) = Valor::int(t::UINT, i32::from(r));
                }
                5 | 6 => {
                    pila.sp -= 1;
                    let (a, b) = (pila.mira(0).i() != 0, pila.mira(-1).i() != 0);
                    let r = if op == 5 { a && b } else { a || b };
                    *pila.hueco(0) = Valor::int(t::UINT, i32::from(r));
                }
                7 => {
                    let r = pila.mira(0).i() == 0;
                    *pila.hueco(0) = Valor::int(t::UINT, i32::from(r));
                }
                8..=11 => {
                    // La cima contra el de debajo.
                    let (a, b) = (pila.mira(0), pila.mira(1));
                    let c = |x: f64, y: f64| match op {
                        8 => x < y,
                        9 => x > y,
                        10 => x <= y,
                        _ => x >= y,
                    };
                    let ci = |x: i64, y: i64| match op {
                        8 => x < y,
                        9 => x > y,
                        10 => x <= y,
                        _ => x >= y,
                    };
                    let r = match (a.tipo, b.tipo) {
                        (t::UINT, t::UINT) => ci(i64::from(a.i() as u32), i64::from(b.i() as u32)),
                        (t::INT | t::UINT, t::INT | t::UINT) => {
                            ci(i64::from(a.i()), i64::from(b.i()))
                        }
                        (t::INT, t::FLOAT) => c(f64::from(a.i()), f64::from(b.f())),
                        (t::UINT, t::FLOAT) => c(f64::from(a.i() as u32), f64::from(b.f())),
                        (t::FLOAT, t::INT) => c(f64::from(a.f()), f64::from(b.i())),
                        (t::FLOAT, t::UINT) => c(f64::from(a.f()), f64::from(b.i() as u32)),
                        (t::FLOAT, t::FLOAT) => c(f64::from(a.f()), f64::from(b.f())),
                        _ => false,
                    };
                    pila.sp -= 1;
                    *pila.hueco(0) = Valor::int(t::UINT, i32::from(r));
                }
                12..=15 => {
                    let (a, b) = (pila.mira(0), pila.mira(1));
                    let ar = |x: i32, y: i32| match op {
                        12 => x.wrapping_add(y),
                        13 => x.wrapping_sub(y),
                        14 => x.wrapping_mul(y),
                        _ => x.checked_div(y).unwrap_or(0),
                    };
                    let fr = |x: f32, y: f32| match op {
                        12 => x + y,
                        13 => x - y,
                        14 => x * y,
                        _ => x / y,
                    };
                    let r = match (a.tipo, b.tipo) {
                        (t::UINT, t::UINT) => {
                            let (x, y) = (a.i() as u32, b.i() as u32);
                            let v = match op {
                                12 => x.wrapping_add(y),
                                13 => x.wrapping_sub(y),
                                14 => x.wrapping_mul(y),
                                _ => x.checked_div(y).unwrap_or(0),
                            };
                            Valor::int(t::UINT, v as i32)
                        }
                        (t::INT | t::UINT, t::INT | t::UINT) => {
                            Valor::int(t::INT, ar(a.i(), b.i()))
                        }
                        (t::INT, t::FLOAT) => real(fr(a.i() as f32, b.f())),
                        (t::UINT, t::FLOAT) => real(fr(a.i() as u32 as f32, b.f())),
                        (t::FLOAT, t::INT) => real(fr(a.f(), b.i() as f32)),
                        (t::FLOAT, t::UINT) => real(fr(a.f(), b.i() as u32 as f32)),
                        (t::FLOAT, t::FLOAT) => real(fr(a.f(), b.f())),
                        _ => Valor::default(),
                    };
                    pila.sp -= 1;
                    *pila.hueco(0) = r;
                }
                2 => {
                    pila.sp += 1;
                    let Some(&arg) = code.get(pc) else {
                        return;
                    };
                    pc += 1;
                    if (0xF4..=0xFF).contains(&arg) {
                        let ambito = arg;
                        let arg2 = code.get(pc).copied().unwrap_or(0);
                        pc += 1;
                        let ancho = (0xF7..0xFA).contains(&arg2) || (0xFD..=0xFF).contains(&arg2);
                        let idx = if ancho {
                            pc = pc.next_multiple_of(2);
                            let v = leer_u16(code, pc);
                            pc += 2;
                            v
                        } else {
                            let v = code.get(pc).copied().unwrap_or(0);
                            pc += 1;
                            u16::from(v)
                        };
                        let es_obj = (0xFA..=0xFF).contains(&ambito);
                        let base = if es_obj { 0xFA } else { 0xF4 };
                        let n = (ambito - base) % 3;
                        let obj = match n {
                            0 => ev.obj,
                            1 => ev.envia_obj,
                            _ => ev.otro,
                        }
                        .filter(|&h| self.vive(h));
                        let ent = match n {
                            0 => ev.ent,
                            1 => ev.envia_ent,
                            _ => None,
                        };
                        *pila.hueco(0) = if arg2 == t::PTR {
                            if es_obj {
                                Valor {
                                    tipo: t::PTR,
                                    v: Crudo::Obj(obj),
                                }
                            } else {
                                Valor {
                                    tipo: t::PTR,
                                    v: Crudo::Ent(ent),
                                }
                            }
                        } else {
                            match self.variable(esc, obj, ent, idx) {
                                Some(v) => v,
                                None => pila.mira(0),
                            }
                        };
                    } else if (0xF0..0xF4).contains(&arg) {
                        let bit = code.get(pc).copied().unwrap_or(0);
                        pc += 1;
                        let idx = if arg == 0xF1 || arg == 0xF3 {
                            pc = pc.next_multiple_of(2);
                            let v = leer_u16(code, pc);
                            pc += 2;
                            usize::from(v)
                        } else {
                            let v = code.get(pc).copied().unwrap_or(0);
                            pc += 1;
                            usize::from(v)
                        };
                        let b = self.bandera(ev, arg < 0xF2, idx).unwrap_or(0);
                        match bit {
                            9 => *pila.hueco(0) = Valor::int(t::UINT, i32::from(b)),
                            1..=8 => {
                                *pila.hueco(0) =
                                    Valor::int(t::UINT, i32::from((b >> (bit - 1)) & 1));
                            }
                            _ => {}
                        }
                    } else {
                        match arg {
                            9 => {
                                let v = code.get(pc).copied().unwrap_or(0);
                                pc += 1;
                                *pila.hueco(0) = Valor::int(t::UINT, i32::from(v));
                            }
                            0xA..=0xD => {
                                pc = pc.next_multiple_of(4);
                                let v = leer_u32(code, pc) as i32;
                                pc += 4;
                                *pila.hueco(0) = Valor::int(arg, v);
                            }
                            0xE => {
                                pc = pc.next_multiple_of(4);
                                let v = f32::from_bits(leer_u32(code, pc));
                                pc += 4;
                                *pila.hueco(0) = real(v);
                            }
                            0x10 => {
                                pc = pc.next_multiple_of(4);
                                *pila.hueco(0) = Valor {
                                    tipo: t::PTR,
                                    v: Crudo::Codigo(pc as u32),
                                };
                                pc += 4;
                            }
                            0xF => {
                                let n = usize::from(code.get(pc).copied().unwrap_or(0));
                                *pila.hueco(0) = Valor {
                                    tipo: t::STRING,
                                    v: Crudo::Codigo((pc + 1) as u32),
                                };
                                pc += n + 2;
                            }
                            _ => return,
                        }
                    }
                }
                3 => {
                    let ambito = code.get(pc).copied().unwrap_or(0);
                    pc += 1;
                    if (0xF0..0xF4).contains(&ambito) {
                        let bit = code.get(pc).copied().unwrap_or(0);
                        pc += 1;
                        let idx = if ambito == 0xF1 || ambito == 0xF3 {
                            pc = pc.next_multiple_of(2);
                            let v = leer_u16(code, pc);
                            pc += 2;
                            usize::from(v)
                        } else {
                            let v = code.get(pc).copied().unwrap_or(0);
                            pc += 1;
                            usize::from(v)
                        };
                        let v = pila.mira(0);
                        let antes = self.bandera(ev, ambito < 0xF2, idx).unwrap_or(0);
                        let nuevo = match bit {
                            9 => match v.tipo {
                                t::INT | t::UINT => Some(v.i() as u8),
                                t::FLOAT => Some(v.f() as i32 as u8),
                                _ => None,
                            },
                            1..=8 if v.i() != 0 => Some(antes | (1 << (bit - 1))),
                            1..=8 => Some(antes & !(1 << (bit - 1))),
                            _ => None,
                        };
                        if let Some(n) = nuevo {
                            self.poner_bandera(ev, ambito < 0xF2, idx, n);
                        }
                    }
                    pila.sp -= 1;
                }
                23 => {
                    let arg = code.get(pc).copied().unwrap_or(0);
                    pc += 1;
                    match arg {
                        9 => pc += 1,
                        0xA | 0xB => pc = pc.next_multiple_of(4) + 4,
                        _ => return,
                    }
                }
                18 | 19 => {
                    let f = if op == 18 {
                        let v = code.get(pc).copied().unwrap_or(0);
                        pc += 1;
                        u16::from(v)
                    } else {
                        pc = pc.next_multiple_of(2);
                        let v = leer_u16(code, pc);
                        pc += 2;
                        v
                    };
                    self.instruccion(esc, &ev, g, f, &mut pila);
                }
                16 => {
                    pc = pc.next_multiple_of(2);
                    let destino = usize::from(leer_u16(code, pc));
                    let v = pila.saca();
                    pc = if v.i() == 0 { destino } else { pc + 2 };
                }
                17 => pc = usize::from(leer_u16(code, pc.next_multiple_of(2))),
                20 => return,
                21 => {
                    pila.sp += 1;
                    let b = self
                        .guiones
                        .banderas_guion
                        .get(usize::from(ev.guion))
                        .and_then(|b| b.first().copied())
                        .unwrap_or(0);
                    *pila.hueco(0) = Valor::int(t::UINT, i32::from(b == 0));
                }
                22 => {
                    if let Some(b) = self
                        .guiones
                        .banderas_guion
                        .get_mut(usize::from(ev.guion))
                        .and_then(|b| b.first_mut())
                    {
                        *b = 1;
                    }
                }
                _ => return,
            }
        }
    }

    /// Una bandera del que atiende (`objeto: true`: las del objeto o la entidad) o del guion.
    fn bandera(&mut self, ev: Evento, objeto: bool, idx: usize) -> Option<u8> {
        if objeto {
            let obj = ev.obj.filter(|&h| self.vive(h));
            self.guiones.banderas_de(obj, ev.ent)?.get(idx).copied()
        } else {
            self.guiones
                .banderas_guion
                .get(usize::from(ev.guion))?
                .get(idx)
                .copied()
        }
    }

    fn poner_bandera(&mut self, ev: Evento, objeto: bool, idx: usize, v: u8) {
        let b = if objeto {
            let obj = ev.obj.filter(|&h| self.vive(h));
            self.guiones
                .banderas_de(obj, ev.ent)
                .and_then(|b| b.get_mut(idx))
        } else {
            self.guiones
                .banderas_guion
                .get_mut(usize::from(ev.guion))
                .and_then(|b| b.get_mut(idx))
        };
        if let Some(b) = b {
            *b = v;
        }
    }

    /// `Script_PushVar`: la variable `idx` de la definición de la entidad (o la del objeto). `None` si
    /// no hay o la clase no la tiene: el hueco queda como estaba.
    fn variable(
        &self,
        esc: &Escenario,
        obj: Option<Handle>,
        ent: Option<u16>,
        idx: u16,
    ) -> Option<Valor> {
        let e = match ent {
            Some(e) => e,
            None => self.entidad_de(esc, obj?)?,
        };
        let d = esc.guion.entidades.get(usize::from(e))?;
        if d.clase == 0 {
            return None;
        }
        let i = |v: i32| Some(Valor::int(t::INT, v));
        match idx {
            0 => i(i32::from(d.forma)),
            1..=3 => i(i32::from(d.tam[usize::from(idx) - 1])),
            4 => i(i32::from(d.var4)),
            5 => i(i32::from(d.var5)),
            13 => Some(Valor::int(t::UINT, d.guion)),
            14..=17 => i(i32::from((d.bits >> (idx - 14)) & 1)),
            18 => i(i32::from(d.var18)),
            _ => d
                .vars
                .iter()
                .find(|v| u16::from(v.0) == idx)
                .map(|&(_, v, u)| Valor::int(if u { t::UINT } else { t::INT }, v)),
        }
    }

    /// Una instrucción de `g_ScriptFuncs`.
    fn instruccion(&mut self, esc: &Escenario, ev: &Evento, g: &DefGuion, f: u16, p: &mut Pila) {
        let yo = ev.obj.filter(|&h| self.vive(h));
        match f {
            0 | 1 => {
                let manejador = p.saca().i();
                let filtro = p.saca().i();
                let (mut fo, mut fe, mut fa) = (None, None, -1);
                match filtro {
                    0 => {}
                    1 | 2 => fa = p.saca().i(),
                    3 | 4 => {
                        fe = p.saca().ent();
                        fo = p.saca().obj();
                    }
                    5 => {
                        fe = p.saca().ent();
                        fo = p.saca().obj();
                        fa = p.saca().i();
                    }
                    _ => return,
                }
                let Some(&(m, pos)) = usize::try_from(manejador)
                    .ok()
                    .and_then(|k| g.manejadores.get(k))
                else {
                    return;
                };
                if f == 0 {
                    self.guiones.registrar(
                        i32::from(m),
                        Registro {
                            obj: yo,
                            ent: ev.ent,
                            filtro,
                            filtro_obj: fo,
                            filtro_ent: fe,
                            filtro_arg: fa,
                            guion: ev.guion,
                            manejador: pos,
                        },
                    );
                } else {
                    self.guiones
                        .quitar(i32::from(m), yo, ev.ent, filtro, fo, fe, fa);
                }
            }
            2 => {
                let m = p.saca().i();
                // El emisor aunque se acabe de borrar: su entidad sigue en `borrados` para los filtros
                // (el guion 32 de 2_3 se borra y luego manda el 32 a la puerta con su etiqueta).
                self.mandar(esc, m, ev.obj, ev.ent, None, None);
            }
            3 => {
                let bits = p.saca().i() as u32;
                // `Obj_SetScriptFlags` sobre quien corre el guion, también el jugador: los disparadores
                // del programa de su arma le ponen y quitan `OBJ2_CROUCHED` (bits 4 y 8: no puede
                // levantarse, como en los pasajes bajos de 2_1, 2_3 o 4_1) y `OBJ2_SEMITRANS` (bits 1 y 2).
                if let Some(j) = yo.and_then(|h| self.jugadores.iter_mut().find(|j| j.entidad == h))
                {
                    j.armas.anim.guion |= bits;
                } else if let Some(en) =
                    yo.and_then(|h| self.enemigos.iter_mut().find(|e| e.entidad == h))
                {
                    en.anim.guion |= bits;
                } else if let Some(a) = yo
                    .and_then(|h| self.objetos.iter_mut().find(|o| o.entidad == h))
                    .and_then(|o| o.anim.as_mut())
                {
                    a.guion |= bits;
                }
            }
            4 => {
                let e = p.saca().ent();
                let _ = p.saca();
                if let Some(e) = e {
                    self.crear_entidad(esc, e);
                }
            }
            5 => {
                if let Some(h) = p.saca().obj().filter(|&h| self.vive(h)) {
                    self.borrar_objeto(esc, h);
                }
            }
            6 => {
                let k = p.saca().i();
                // Con el objeto aunque el guion lo acabe de borrar: `efecto` lo busca en `borrados`.
                self.efecto(esc, ev.obj, ev.ent, k);
            }
            7 => {
                let q = p.saca().i();
                let _arg = p.saca();
                let o = p.saca().obj();
                let r = match (q, o) {
                    (0, Some(h)) => i32::from(self.jugadores.iter().any(|j| j.entidad == h)),
                    (1, Some(h)) => i32::from(
                        self.enemigos.iter().any(|e| e.entidad == h && e.muerto())
                            || self.objetos.iter().any(|o| o.entidad == h && o.muerto)
                            || self
                                .jugadores
                                .iter()
                                .any(|j| j.entidad == h && j.muerte > 0),
                    ),
                    _ => 0,
                };
                p.devuelve(r);
            }
            8 => {
                let k = p.saca().i();
                self.guiones.mostrar_texto(k);
            }
            9 => {
                let a = p.saca().i();
                let e = p.saca().ent();
                let o = p.saca().obj();
                let r = self.def_de(esc, o, e).is_some_and(|d| tiene_etiqueta(d, a));
                p.devuelve(i32::from(r));
            }
            10 => {
                let a = p.saca().i();
                let e = p.saca().ent();
                let o = p.saca().obj();
                let e2 = p.saca().ent();
                let o2 = p.saca().obj();
                let r = match (self.def_de(esc, o, e), self.def_de(esc, o2, e2)) {
                    (Some(x), Some(y)) => comparten_etiqueta(x, y, a),
                    _ => false,
                };
                p.devuelve(i32::from(r));
            }
            11 => {
                let e = p.saca().ent();
                let o = p.saca().obj();
                self.destino(esc, yo, e, o);
            }
            12 => {
                let m = p.saca().i();
                let _ = p.saca();
                let o = p.saca().obj();
                // Sin objeto o con uno sin entidad (un jugador), a todos.
                let a = o.and_then(|h| self.entidad_de(esc, h));
                self.mandar(esc, m, yo, ev.ent, None, a);
            }
            13 => {
                let v = p.saca().i();
                let que = p.saca().i();
                self.estado_nivel(esc, que, v);
            }
            14 => {
                let id = p.saca().i();
                let texto = p.saca().i();
                self.guiones.objetivo(id, texto);
            }
            15 => {
                let id = p.saca().i();
                self.guiones.quitar_objetivo(id);
            }
            16 => {
                let id = p.saca().i();
                if let Some(o) = self.guiones.objetivos.iter_mut().find(|o| o.id == id) {
                    o.hecho = true;
                }
            }
            17 => {
                let id = p.saca().i();
                let r = self
                    .guiones
                    .objetivos
                    .iter()
                    .find(|o| o.id == id)
                    .is_none_or(|o| o.hecho);
                p.devuelve(i32::from(r));
            }
            18 => {
                let id = p.saca().i();
                self.paso_textura(esc, id as u32, None);
            }
            19 => {
                let modo = p.saca().i();
                let banco = p.saca().i();
                let muestra = p.saca().i();
                let tono = p.saca().i();
                let tono_azar = p.saca().i();
                let volumen = p.saca().i();
                let volumen_azar = p.saca().i();
                let r = self.sonido_guion(
                    esc,
                    yo,
                    modo,
                    banco,
                    muestra,
                    [tono, tono_azar],
                    [volumen, volumen_azar],
                );
                if modo == 3 {
                    p.devuelve(r);
                }
            }
            20 => {
                let v = p.saca().i();
                self.bucles.retain(|&b| b != v);
            }
            21 => {
                let fotograma = p.saca().i();
                let id = p.saca().i();
                self.paso_textura(esc, id as u32, Some(fotograma));
            }
            _ => {}
        }
    }

    /// `TexAnim_Step` (`fotograma` `None`) o `TexAnim_SetFrame` de las texturas animadas con ese
    /// id. El original solo las de los compartimentos cargados, y al recargar uno recupera el
    /// fotograma de las de id menor que 99; aquí están todos cargados.
    fn paso_textura(&mut self, esc: &Escenario, id: u32, fotograma: Option<i32>) {
        let t = &mut self.guiones.texturas;
        if t.len() != esc.texturas.len() {
            t.resize(esc.texturas.len(), [0, 1]);
        }
        for (d, [f, dir]) in esc.texturas.iter().zip(t.iter_mut()) {
            if d.id != id {
                continue;
            }
            let n = i32::from(d.fotogramas);
            if let Some(v) = fotograma {
                *f = v;
                continue;
            }
            match d.modo {
                0 => {
                    *f += *dir;
                    if *f >= n {
                        *f = n - 1;
                        *dir = 0;
                    }
                }
                1 if n > 0 => *f = (*f + 0x17) % n,
                2 => {
                    *f += 1;
                    if *f >= n {
                        *f = 0;
                    }
                }
                3 => {
                    *f += *dir;
                    if *f < 0 {
                        *f = 1;
                        *dir = 1;
                    } else if *f >= n {
                        *f = n - 2;
                        *dir = -1;
                    }
                }
                _ => {}
            }
        }
    }

    /// `ScriptSound_Play`: un sonido de guion en el objeto `obj` (sin él, sin posición). El banco del
    /// guion cuenta desde 1 (el 0 también es el 0); con modo 3 suena en bucle y devuelve su voz, que
    /// calla la instrucción 20 (−1 si no suena).
    #[allow(clippy::too_many_arguments)]
    fn sonido_guion(
        &mut self,
        esc: &Escenario,
        obj: Option<Handle>,
        modo: i32,
        banco: i32,
        muestra: i32,
        [tono, tono_azar]: [i32; 2],
        [volumen, volumen_azar]: [i32; 2],
    ) -> i32 {
        use crate::sonido::{Sonido, voz};
        let banco = if banco != 0 { banco - 1 } else { banco };
        let (Ok(banco), Ok(muestra)) = (i16::try_from(banco), i16::try_from(muestra)) else {
            return -1;
        };
        if esc.duracion(banco, muestra, tono) == 0 {
            return -1;
        }
        let pos = obj.and_then(|h| self.entidades.get(h)).map(|e| e.pos);
        let mut s = Sonido::new(banco, muestra, obj, pos.unwrap_or(Vec3Fx::CERO), volumen)
            .tono(tono, tono_azar);
        s.volumen_azar = volumen_azar;
        if pos.is_none() {
            s = s.banderas(voz::PLANO);
        }
        let mut r = 0;
        if modo == 3 {
            r = self.siguiente_bucle;
            self.siguiente_bucle = self.siguiente_bucle.checked_add(1).unwrap_or(1);
            self.bucles.push(r);
            s.bucle = true;
            s.bucle_guion = r;
        }
        self.sonar(esc, s);
        r
    }

    /// `Obj_FindTriggers` y `Obj_UpdateTriggers` de un jugador (`jugador`) o un personaje en `pos`:
    /// los volúmenes de su celda en los que está, y las entradas y salidas respecto al paso anterior.
    pub(crate) fn disparadores(&mut self, esc: &Escenario, h: Handle, pos: Vec3Fx, jugador: bool) {
        let d = &esc.guion;
        let celda = crate::suelo::celda(esc, pos);
        let p = [pos.x.0 >> 16, pos.y.0 >> 16, pos.z.0 >> 16];
        let lista = |c: u16| d.celdas.get(usize::from(c)).map_or(&[][..], Vec::as_slice);
        let mut m = 0u32;
        if celda != SIN_CELDA {
            for (bit, &e) in lista(celda).iter().enumerate().take(32) {
                let Some(x) = d.entidades.get(e as usize) else {
                    continue;
                };
                let cuenta = if jugador {
                    x.clase == 0
                        || !x.al_entrar_jugador.is_empty()
                        || !x.al_salir_jugador.is_empty()
                        || !x.al_actuar.is_empty()
                } else {
                    x.clase != 0 && (!x.al_entrar_otro.is_empty() || !x.al_salir_otro.is_empty())
                };
                if cuenta && contiene(x, p) {
                    m |= 1 << bit;
                }
            }
        }
        let (antes, previa) = match self.guiones.dentro.iter().find(|x| x.h == h) {
            Some(x) => (x.celda, x.mascara),
            None => (SIN_CELDA, 0),
        };
        let mut sucesos: Vec<(i16, bool)> = Vec::new();
        let bits = |mut m: u32, l: &[i16], entra: bool, s: &mut Vec<(i16, bool)>| {
            for &e in l {
                if m == 0 {
                    break;
                }
                if m & 1 != 0 {
                    s.push((e, entra));
                }
                m >>= 1;
            }
        };
        if celda == SIN_CELDA {
            if antes != celda {
                bits(previa, lista(antes), false, &mut sucesos);
            }
        } else if antes == SIN_CELDA {
            bits(m, lista(celda), true, &mut sucesos);
        } else if celda == antes {
            let cambia = m ^ previa;
            bits(previa & cambia, lista(celda), false, &mut sucesos);
            bits(m & cambia, lista(celda), true, &mut sucesos);
        } else {
            // Las dos listas a la vez; los que solo están en una no avisan salvo los del final.
            let (a, b) = (lista(celda), lista(antes));
            let (mut i, mut k) = (0, 0);
            while i < a.len() && k < b.len() {
                let (e, pe) = (a[i], b[k]);
                if e == pe {
                    let dentro = m & (1 << i.min(31)) != 0;
                    let estaba = previa & (1 << k.min(31)) != 0;
                    if dentro != estaba {
                        sucesos.push((e, dentro));
                    }
                }
                if (pe as u32) >= (e as u32) {
                    i += 1;
                }
                if (e as u32) >= (pe as u32) {
                    k += 1;
                }
            }
            for (n, &e) in b.iter().enumerate().skip(k) {
                if n < 32 && previa & (1 << n) != 0 {
                    sucesos.push((e, false));
                }
            }
            for (n, &e) in a.iter().enumerate().skip(i) {
                if n < 32 && m & (1 << n) != 0 {
                    sucesos.push((e, true));
                }
            }
        }
        match self.guiones.dentro.iter_mut().find(|x| x.h == h) {
            Some(x) => {
                x.celda = celda;
                x.mascara = m;
            }
            None => self.guiones.dentro.push(Dentro {
                h,
                celda,
                mascara: m,
            }),
        }
        for (e, entra) in sucesos {
            self.volumen(esc, h, e as u16, entra, jugador);
        }
    }

    /// `Trigger_OnEnter` y `Trigger_OnLeave`.
    fn volumen(&mut self, esc: &Escenario, h: Handle, e: u16, entra: bool, jugador: bool) {
        let Some(d) = esc.guion.entidades.get(usize::from(e)) else {
            return;
        };
        if d.clase == 0 {
            // `Entity_OnPlayerEnter`: el fin de nivel lo gana; zonas y escaleras van por otro lado.
            if entra && jugador && d.tipo == FIN_DE_NIVEL {
                self.guiones.ganado = true;
            }
            return;
        }
        let lista = match (jugador, entra) {
            (true, true) => &d.al_entrar_jugador,
            (true, false) => &d.al_salir_jugador,
            (false, true) => &d.al_entrar_otro,
            (false, false) => &d.al_salir_otro,
        };
        for &m in lista {
            self.mandar(esc, m as i32, None, Some(e), Some(h), None);
        }
    }

    /// `Obj_NotifyTriggers`: la acción del jugador en los volúmenes en los que está.
    pub(crate) fn actuar(&mut self, esc: &Escenario, h: Handle) {
        let Some(x) = self.guiones.dentro.iter().find(|x| x.h == h).copied() else {
            return;
        };
        let l = esc
            .guion
            .celdas
            .get(usize::from(x.celda))
            .cloned()
            .unwrap_or_default();
        for (n, &e) in l.iter().enumerate().take(32) {
            if x.mascara & (1 << n) == 0 {
                continue;
            }
            let Some(d) = esc.guion.entidades.get(e as usize) else {
                continue;
            };
            if d.clase == 0 {
                continue;
            }
            for &m in &d.al_actuar {
                self.mandar(esc, m as i32, None, Some(e as u16), Some(h), None);
            }
        }
    }
}

fn real(f: f32) -> Valor {
    Valor {
        tipo: t::FLOAT,
        v: Crudo::Real(f),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_explosiones_de_guion_sacuden_la_camara() {
        use crate::fijo::{Angulo, Fx};
        let esc = Escenario {
            guion: Datos {
                entidades: vec![ent(0, [10, 10, 10])],
                ..Default::default()
            },
            ..Default::default()
        };
        let mut m = crate::mundo::Mundo::new(1);
        m.add_jugador(crate::jugador::Inicio {
            pos: Vec3Fx::new(Fx::ent(1100), Fx::ent(0), Fx::ent(100)),
            guinada: Angulo(0),
            cabeceo: Angulo(0),
        });
        // A 1000 en planta: (3000 − 1000) >> 4 durante 10 pasos, en la primera actualización de la
        // explosión, la del paso siguiente.
        m.efecto(&esc, None, Some(0), 0);
        assert_eq!(m.jugadores[0].sacudida_pasos, 0);
        m.paso = m.paso.wrapping_add(1);
        m.paso_proyectiles(&esc);
        assert_eq!(
            (m.jugadores[0].sacudida, m.jugadores[0].sacudida_pasos),
            (125, 10)
        );
    }

    /// Un objeto que el guion acaba de borrar (`Obj_Delete` solo lo marca) sigue en su sitio para el
    /// efecto que pide después en el mismo paso, como el guion 133 de las cajas de 2_2.
    #[test]
    fn el_efecto_de_un_objeto_borrado_sale_en_su_sitio() {
        use crate::entidad::Entidad;
        use crate::fijo::{Angulo, Fx};
        let esc = Escenario::default();
        let mut m = crate::mundo::Mundo::new(1);
        let pos = Vec3Fx::new(Fx::ent(500), Fx::ent(20), Fx::ent(-300));
        let h = m.entidades.crear(Entidad {
            pos,
            rot: [Angulo(0); 3],
            modelo: None,
            anim: None,
            blanco: None,
        });
        m.borrar_objeto(&esc, h);
        assert!(m.entidades.get(h).is_none());
        m.efecto(&esc, Some(h), None, 8);
        assert_eq!(m.explosiones.len(), 1);
        assert_eq!(m.explosiones[0].pos, pos);
        // En el paso siguiente ya no está.
        m.paso(&esc, &[]);
        m.explosiones.clear();
        m.efecto(&esc, Some(h), None, 8);
        assert!(m.explosiones.is_empty());
    }

    #[test]
    fn las_texturas_animadas_avanzan_segun_su_modo() {
        use crate::escenario::AnimTextura;
        let t = |id, modo| AnimTextura {
            zona: 0,
            id,
            modo,
            fotogramas: 3,
        };
        let esc = Escenario {
            texturas: vec![t(1, 0), t(1, 2), t(1, 3), t(1, 1), t(2, 2)],
            ..Default::default()
        };
        let mut m = crate::mundo::Mundo::new(1);
        let mut vistos = Vec::new();
        for _ in 0..4 {
            m.paso_textura(&esc, 1, None);
            vistos.push(m.guiones.texturas.iter().map(|t| t[0]).collect::<Vec<_>>());
        }
        // Una vez: se queda en el último; en bucle: vuelve al 0; de ida y vuelta: 1, 2, 1, 0;
        // salteada: de 23 en 23. La de otro id no se mueve.
        assert_eq!(
            vistos,
            [
                [1, 1, 1, 2, 0],
                [2, 2, 2, 1, 0],
                [2, 0, 1, 0, 0],
                [2, 1, 0, 2, 0]
            ]
        );
        m.paso_textura(&esc, 2, Some(7));
        assert_eq!(m.guiones.texturas[4][0], 7);
    }

    fn ent(forma: i16, tam: [i16; 3]) -> DefEntidad {
        DefEntidad {
            clase: 1,
            forma,
            tam,
            pos: [100, 0, 100],
            ..DefEntidad::default()
        }
    }

    #[test]
    fn volumenes() {
        let s = ent(ESFERA, [50, 0, 0]);
        assert!(contiene(&s, [120, 0, 100]));
        assert!(!contiene(&s, [151, 0, 100]));
        let c = ent(CILINDRO, [50, 100, 0]);
        assert!(contiene(&c, [100, -50, 100]));
        assert!(!contiene(&c, [100, 10, 100]));
        let b = ent(CAJA, [100, 100, 100]);
        assert!(contiene(&b, [140, 40, 60]));
        assert!(!contiene(&b, [160, 0, 100]));
    }

    #[test]
    fn etiquetas_compartidas() {
        let a = DefEntidad {
            etiquetas: vec![0x1_0003, 0x2_0001, 0x2_0005],
            ..DefEntidad::default()
        };
        let b = DefEntidad {
            etiquetas: vec![0x2_0002, 0x2_0005],
            ..DefEntidad::default()
        };
        assert!(comparten_etiqueta(&a, &b, 2));
        assert!(!comparten_etiqueta(&a, &b, 1));
        assert!(tiene_etiqueta(&a, 5));
    }

    fn guion(codigo: &[u8]) -> Datos {
        let mut bytes = vec![1, 0, 0, 0, 0, 0, 8, 0];
        bytes.extend_from_slice(codigo);
        Datos {
            mensajes: 10,
            guiones: vec![Some(DefGuion {
                manejadores: vec![(0, 8)],
                bytes,
            })],
            entidades: vec![DefEntidad {
                clase: 1,
                guion: 0,
                ..DefEntidad::default()
            }],
            celdas: Vec::new(),
        }
    }

    #[test]
    fn el_mensaje_0_acaba_el_nivel() {
        // mete byte 3; mete byte 0; llama 13 (SetLevelState(3, 0)); fin
        let esc = Escenario {
            guion: guion(&[2, 9, 3, 2, 9, 0, 18, 13, 20]),
            ..Escenario::default()
        };
        let mut m = Mundo::new(1);
        m.arrancar_guiones(&esc, true);
        assert!(m.guiones.ganado);
    }

    #[test]
    fn registra_y_atiende_un_mensaje() {
        // Manejador 0 (mensaje 0): registra el manejador 1 (mensaje 5) sin filtro. Manejador 1:
        // objetivo 7 con el texto 2.
        let mut bytes = vec![2, 0, 0, 0, 0, 0, 12, 0, 5, 0, 20, 0];
        // 12: mete 0 (filtro); mete 1 (manejador); llama 0; fin
        bytes.extend_from_slice(&[2, 9, 0, 2, 9, 1, 18, 0, 20]);
        // 21: mete 2 (texto); mete 7 (id); llama 14; fin
        bytes.extend_from_slice(&[2, 9, 2, 2, 9, 7, 18, 14, 20]);
        bytes[10] = 21;
        let esc = Escenario {
            guion: Datos {
                mensajes: 10,
                guiones: vec![Some(DefGuion {
                    manejadores: vec![(0, 12), (5, 21)],
                    bytes,
                })],
                entidades: vec![DefEntidad {
                    clase: 1,
                    guion: 0,
                    ..DefEntidad::default()
                }],
                celdas: Vec::new(),
            },
            ..Escenario::default()
        };
        let mut m = Mundo::new(1);
        m.arrancar_guiones(&esc, true);
        assert_eq!(m.guiones.registros[5].len(), 1);
        m.mandar(&esc, 5, None, None, None, None);
        m.paso_guiones(&esc);
        assert_eq!(
            m.guiones.objetivos,
            vec![Objetivo {
                id: 7,
                texto: 2,
                hecho: false
            }]
        );
    }
}
