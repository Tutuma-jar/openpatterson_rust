//! El escenario: lo que no cambia durante la partida y la simulación necesita para moverse por el
//! nivel (las zonas de colisión de los compartimentos, las escaleras y las cajas de los objetos fijos). No forma parte del estado: ni se guarda ni
//! entra en la huella; cada equipo lo construye igual desde el disco.

use crate::armas::DefArma;
use crate::jugador::Inicio;
pub use crate::objetos::Caja;

/// Eje por el que corta un nodo de la rejilla de una zona.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eje {
    X,
    Z,
}

/// Un nodo de la rejilla de una zona (`FloorNode`, `level.h`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Nodo {
    /// Hoja: sus triángulos son `Zona::indices[desde..desde + cuenta]`; `celda` es la que devuelve la
    /// búsqueda del suelo.
    Hoja { desde: u32, cuenta: u32, celda: u16 },
    /// Corta en `eje` a `corte` del borde de la celda en curso (que se acumula al bajar por `hi`): por
    /// debajo, el nodo `lo`; desde ahí, el `hi`.
    Corte {
        eje: Eje,
        corte: u16,
        lo: u32,
        hi: u32,
    },
}

/// Un triángulo de una zona (`ZoneTri`): su plano es `n · p + d · 32768 = 0` con la normal `n` en 1.15,
/// así que `d` va en unidades del mundo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tri {
    /// Índices en [`Zona::vertices`].
    pub v: [u16; 3],
    /// Índice en [`Zona::normales`].
    pub normal: u16,
    pub d: i16,
}

/// La zona de colisión de un compartimento (`Zone`, `collide.c`: Zone_Init): suelos, paredes y techos
/// en una rejilla binaria en X y Z.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Zona {
    /// El rectángulo que cubre, en x y z.
    pub x0: i16,
    pub z0: i16,
    pub x1: i16,
    pub z1: i16,
    /// La rejilla, raíz primero.
    pub nodos: Vec<Nodo>,
    /// Las listas de triángulos de las hojas: índices en `tris`.
    pub indices: Vec<u16>,
    pub vertices: Vec<[i16; 3]>,
    /// En 1.15: `y < 0` mira hacia arriba (suelo).
    pub normales: Vec<[i16; 3]>,
    pub tris: Vec<Tri>,
}

/// Un triángulo de una zona con sus vértices y su normal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TriZona {
    pub v: [[i16; 3]; 3],
    pub n: [i16; 3],
    pub d: i16,
}

impl Zona {
    /// El triángulo `i` con sus vértices y su normal; `None` si algún índice se sale (el original leería
    /// lo que hubiera en memoria).
    pub fn tri(&self, i: u16) -> Option<TriZona> {
        let t = self.tris.get(usize::from(i))?;
        let v = |k: usize| self.vertices.get(usize::from(t.v[k])).copied();
        Some(TriZona {
            v: [v(0)?, v(1)?, v(2)?],
            n: *self.normales.get(usize::from(t.normal))?,
            d: t.d,
        })
    }

    /// Los índices de triángulo de una hoja.
    pub fn lista(&self, desde: u32, cuenta: u32) -> &[u16] {
        let a = (desde as usize).min(self.indices.len());
        let b = (a + cuenta as usize).min(self.indices.len());
        &self.indices[a..b]
    }

    /// Si (x, z) cae dentro del rectángulo (`Floor_ZoneAt`, `Walls_ZoneAt`).
    pub fn contiene(&self, x: i32, z: i32) -> bool {
        (i32::from(self.x0)..=i32::from(self.x1)).contains(&x)
            && (i32::from(self.z0)..=i32::from(self.z1)).contains(&z)
    }
}

/// Una escalera de mano: una entidad `ETYPE_LADDER` (0x3011B913) con volumen de cilindro. Al entrar el
/// jugador en el cilindro se crea su objeto (`Entity_OnPlayerEnter`, `Ladder_Create`), que lo deja
/// subir mientras esté a menos de `radio` en planta y por debajo de su tope (`Ladder_Update`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Escalera {
    /// Posición de la entidad, en unidades.
    pub pos: [i16; 3],
    /// `sizeX`: radio del cilindro y de la escalera.
    pub radio: i16,
    /// `sizeY`: altura del tope sobre la entidad.
    pub alto: i16,
    /// `sizeZ`: el cilindro va de −`alto` a −`bajo` respecto a la entidad (+Y abajo).
    pub bajo: i16,
}

/// Un objeto del escenario (`EntityDefProp`, clases 2 y 6): lo crea su guion (`Func_Spawn`) con el
/// primer `ObjDef` de su lista y lo borra al romperse o al acabar su papel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DefObjeto {
    /// Su entidad en [`crate::guion::Datos::entidades`].
    pub entidad: u16,
    /// `ObjDef.type` del modelo: qué creadora lo hace (`SpawnByType`).
    pub tipo: i32,
    /// Id del `ObjDef`.
    pub modelo: u32,
    /// El banco de sonidos de su modelo (`ObjDef.soundBank`): el de los sonidos de su programa sin
    /// banco (−1).
    pub banco: i32,
    pub pos: [i16; 3],
    pub rot: [i16; 3],
    /// Vida de la entidad (`EntityDefProp.health`), en unidades enteras.
    pub vida: u8,
    /// Lo que suelta al romperse: tipo de recogible (`dropKind`, 0 nada) y cantidad.
    pub suelta: u32,
    pub cantidad: u8,
    /// Su caja de choque en [`Escenario::cajas`], si tiene.
    pub caja: Option<u16>,
    /// Recibe daño (`Prop_OnTouch`: `TYPE_PROP`, `TYPE_BOX`, `TYPE_BOX2`).
    pub danable: bool,
    /// Los programas de animación de su modelo, si tiene: arrancan al crearlo (`Entity_SpawnPosed`).
    pub programas: Option<crate::anim::Modelo>,
    /// Disparadores de su animación (`Obj_Create`) y si la avanza cada paso (`onUpdate` con
    /// `Obj_UpdateAnim`: `TYPE_ANIM_PROP`, `TYPE_SOLID_PROP`, `TYPE_V2`, `TYPE_FIXED_GUN`).
    pub disparadores: usize,
    pub anima: bool,
    /// `Obj_Move` lo mueve con su giro y su velocidad (no tiene `OBJ_FROZEN`: `TYPE_ANIM_PROP`,
    /// `TYPE_SOLID_PROP`).
    pub mueve: bool,
    /// Gira según sus variables 3 a 5 y se borra cuando la 6 baja de la 2 (`AnimSpinProp_Update`,
    /// tipo 0x1771).
    pub gira: bool,
    /// La ametralladora fija (`TYPE_FIXED_GUN`): su pieza y su cañón.
    pub arma_fija: Option<crate::arma_fija::DefArmaFija>,
    /// El V2 (`TYPE_V2`): su tobera.
    pub v2: Option<crate::v2::DefV2>,
}

/// `ObjDef.type` de la caja sin modelo que recibe daño (`TYPE_BOX`): los proyectiles la dañan y la
/// atraviesan (`Projectile_OnTouch`).
pub const TIPO_CAJA: i32 = 0x1777;

/// `ObjDef.type` del cohete V2 (`TYPE_V2`).
pub const TIPO_V2: i32 = 0x1774;

impl DefObjeto {
    /// Los proyectiles la atraviesan dañándola: es una `TYPE_BOX`.
    pub fn atraviesa(&self) -> bool {
        self.tipo == TIPO_CAJA
    }
}

/// Todo lo fijo del nivel que usa la simulación.
/// El modelo cuyo banco da cinco de los sonidos del truco de la alarma (`Alarm_Create`, prop.c:733).
pub const MODELO_ALARMA_TRUCO: u32 = 0xB853_4EAA;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Escenario {
    /// Una zona por compartimento, en el orden de los compartimentos (`g_Zones`).
    pub zonas: Vec<Zona>,
    /// Las escaleras de mano, en el orden de las entidades.
    pub escaleras: Vec<Escalera>,
    /// Las cajas de choque de los objetos fijos, en el orden de las entidades. Las de un objeto del
    /// escenario ([`Caja::objeto`]) solo chocan mientras su objeto existe.
    pub cajas: Vec<Caja>,
    /// Los objetos del escenario (entidades de las clases 2 y 6), que crean los guiones.
    pub objetos: Vec<DefObjeto>,
    /// La altura del ojo agachado: −80, o −150 en la misión 5, nivel 4 (`Player_Update`) y en los mapas de
    /// partida (LEVEL2P: `Player_Update`, `Player_SetCrouching`).
    pub ojo_agachado: i32,
    /// La altura de colisión agachado: 80 (`Player_Crouch`), o 150 en los mapas de partida (LEVEL2P:
    /// `Player_SetCrouching`, `Player_Update`).
    pub altura_agachado: i32,
    /// Dónde aparece cada jugador que entra en la partida ya empezada, por su número.
    pub inicios: Vec<Inicio>,
    /// Las ranuras de arma del nivel (`g_SlotWeapons`): los modelos de arma de la escena, en su orden.
    pub armas: Vec<DefArma>,
    /// Las piezas de golpe de los modelos de los blancos, por id de `ObjDef`.
    pub golpes: Vec<ModeloGolpe>,
    /// Las clases de recogible (`g_PickupKinds`).
    pub recogibles: Vec<crate::recogible::ClaseRecogible>,
    /// Los modelos de los personajes con programa (soldados y perros), por id de `ObjDef`.
    pub actores: Vec<ModeloActor>,
    /// Los soldados y perros que coloca el nivel, en el orden de las entidades.
    pub soldados: Vec<DefSoldado>,
    /// Las armas de los soldados (`g_EnemyWeapons`).
    pub armas_enemigo: Vec<ArmaEnemigo>,
    /// Arma, casco y granada de un soldado al soltarse (`g_AttachmentDefs`).
    pub sueltas: Vec<Suelta>,
    /// Los puntos de la escena (`SceneCtl.points`).
    pub puntos: Vec<PuntoEscena>,
    /// Las rutas de la IA (`g_Paths`).
    pub caminos: Vec<Camino>,
    /// Misión y nivel (`g_LevelParams`).
    pub mision: i32,
    pub nivel: i32,
    /// El banco de sonidos del modelo [`MODELO_ALARMA_TRUCO`] (`ObjDef_Find(0xB8534EAA)->soundBank`), del
    /// que salen cinco de los sonidos del truco de la alarma (`Alarm_Create`). Los 24 niveles de la
    /// campaña traen el modelo; sin él, 0.
    pub banco_alarma_truco: i32,
    /// Los guiones, las entidades y los volúmenes por celda.
    pub guion: crate::guion::Datos,
    /// Lo que suena cada muestra de cada banco con el tono normal, en pasos (0, no suena: las de
    /// menos de 13 bloques, `Sound_StartVoice`).
    pub duraciones: Vec<Vec<u16>>,
    /// Las texturas animadas de los compartimentos (`TexAnimDef`), por compartimento y en su orden.
    pub texturas: Vec<AnimTextura>,
    /// El modelo de la cámara de la muerte (`MODEL_CAMERA`), si el nivel lo trae.
    pub camara: Option<ModeloCamara>,
    /// Lo de la partida entre jugadores: si es un mapa de partida, sus límites y sus puntos de
    /// salida.
    pub partida: crate::partida::DefPartida,
}

/// El modelo de la cámara animada (`MODEL_CAMERA`): su programa y sus fotos, la articulación del ojo
/// (`throwJoint`) y, en sus ejes, el punto que mira y el de al lado (`throwPoint`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModeloCamara {
    pub actor: ModeloActor,
    pub junta: i32,
    pub puntos: [[i16; 3]; 2],
    /// La articulación del ojo en cada fotograma de cada animación.
    pub juntas: Vec<Vec<Junta>>,
}

impl ModeloCamara {
    /// La articulación del ojo en la pose del fotograma `fotograma` de la animación `anim`.
    pub fn junta(&self, anim: i16, fotograma: i16) -> Option<&Junta> {
        self.juntas
            .get(usize::try_from(anim).ok()?)?
            .get(usize::try_from(fotograma).ok()?)
    }

    /// La articulación del ojo en la pose del animador `a`.
    pub fn junta_en(&self, a: &crate::anim::Animador) -> Option<&Junta> {
        self.junta(a.pose.anim, a.pose.fotograma)
    }
}

/// Una textura animada de un compartimento (`TexAnimDef`): la mueven los guiones por su `id`
/// (`TexAnim_Step`, `TexAnim_SetFrame`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AnimTextura {
    /// El compartimento.
    pub zona: u16,
    pub id: u32,
    /// `TEXANIM_*`: 0, una vez; 1, salteada; 2, en bucle; 3, de ida y vuelta.
    pub modo: i32,
    pub fotogramas: u16,
}

/// Las articulaciones de un personaje que mira la simulación: la raíz (0, el centro de la esfera de
/// límites del soldado: `boundJoint`), la 2 y la 0xA (la boca y la cola del cañón de quien lleva
/// cohete: `g_EnemyWeapons`), el ojo (0xD, `AiBlock.eyeJoint`), las de los acoples (arma en
/// 0x15, casco en 0xD y granada en 0x11: `Enemy_Create`) y las que les dan sus programas (3, 8 y 9).
pub const JUNTAS: [u16; 9] = [0, 2, 3, 8, 9, 0xA, 0xD, 0x11, 0x15];

/// Una articulación en un fotograma: dónde queda y su giro (4.12, `inl_QuatToMatrix` de su cuaternión).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Junta {
    pub pos: [i16; 3],
    pub m: [[i16; 3]; 3],
}

impl Junta {
    /// El punto `v` en sus ejes (`rtv` con desplazamiento: su giro por `v` más su posición), en el
    /// espacio del objeto.
    pub fn punto(&self, v: [i16; 3]) -> [i32; 3] {
        std::array::from_fn(|k| {
            let s: i32 = (0..3)
                .map(|q| i32::from(self.m[k][q]) * i32::from(v[q]))
                .sum();
            i32::from((((i32::from(self.pos[k])) << 12).wrapping_add(s) >> 12) as i16)
        })
    }
}

/// Un fotograma de un personaje, en el espacio del objeto: lo que avanza (`PoseFrame.motion`) y gira
/// (`PoseFrame.rot`), y sus [`JUNTAS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Foto {
    pub avance: [i16; 3],
    pub giro: [i16; 3],
    pub juntas: [Junta; JUNTAS.len()],
}

impl Foto {
    /// La articulación `j`, si es una de las [`JUNTAS`].
    pub fn junta(&self, j: i32) -> Option<&Junta> {
        let k = JUNTAS.iter().position(|&x| i32::from(x) == j)?;
        Some(&self.juntas[k])
    }

    /// El punto `v` en los ejes de la articulación `j` (`rtv` con desplazamiento: su giro por `v` más
    /// su posición), en el espacio del objeto.
    pub fn punto(&self, j: i32, v: [i16; 3]) -> Option<[i32; 3]> {
        Some(self.junta(j)?.punto(v))
    }
}

/// Un personaje con programa de animación (soldado o perro).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModeloActor {
    pub id: u32,
    pub anim: crate::anim::Modelo,
    /// Su banco de sonidos (`ObjDef.soundBank`).
    pub banco: i32,
    /// Altura (`Obj.height`): la de su caja.
    pub alto: i32,
    /// `fotos[animación][fotograma]`.
    pub fotos: Vec<Vec<Foto>>,
}

/// Clase de personaje.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ClaseActor {
    Soldado,
    Perro,
}

/// Un soldado o un perro que coloca el nivel (`EntityDefEnemy`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefSoldado {
    pub clase: ClaseActor,
    /// Su número de entidad en la escena.
    pub entidad: u16,
    pub modelo: u32,
    pub pos: [i16; 3],
    /// Los ángulos de su entidad: el soldado los toma los tres (`Obj_PlaceAtEntity`).
    pub rot: [i16; 3],
    pub vida: i32,
    pub punteria: u8,
    pub x5c: u8,
    pub x5e: i32,
    pub x65: i32,
    pub x66: i32,
    pub x6e: i32,
    /// La variable 5 de la entidad (`EntityDef.var5`): la 0x1F de un perro.
    pub var5: i32,
    pub dispersion: i32,
    pub dano: i32,
    pub fov: i32,
    pub alcance_oido: i32,
    pub alcance_vista: i32,
    /// El arma (`g_EnemyWeapons`; 4 si su modelo no está en la tabla), el modelo de la mano (el del
    /// arma, esté o no en la tabla; 0, ninguno), el de la cabeza (casco o gorra) y si lleva granada.
    pub arma: u8,
    pub modelo_arma: u32,
    pub cabeza: Option<u32>,
    pub granada: bool,
    /// Lo que suelta al morir: tipo de recogible (0, nada) y cantidad.
    pub suelta: u32,
    pub cantidad: u8,
}

/// Un arma de soldado (`EnemyWeapon`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ArmaEnemigo {
    pub modelo: u32,
    pub cohete: bool,
    /// Los puntos de atrás y de la boca del cañón (`barrelRear`, `barrelTip`): del cohete, dos
    /// articulaciones del soldado; de la bala, dos vértices del modelo del arma, que van en `cana` (en
    /// su espacio) si el nivel lo tiene.
    pub atras: i32,
    pub boca: i32,
    pub cana: Option<[[i16; 3]; 2]>,
    pub espera: i32,
    pub espera_azar: i32,
    pub rafaga: i32,
    pub rafaga_azar: i32,
    pub pausa: i32,
    pub pausa_azar: i32,
    /// Sonido del disparo (muestra; negativa, ninguno) y banco (negativo, el del modelo).
    pub sonido: i32,
    pub banco: i32,
    /// La esfera de límites de su modelo cuando el soldado lo suelta como recogible (`Pickup_Create`):
    /// el centro sobre su origen y el radio.
    pub limites: Option<([i16; 3], i32)>,
}

/// Una pieza que se suelta (`AttachmentDef`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Suelta {
    pub vida: i32,
    pub botes: i32,
    /// Freno de la velocidad horizontal (`friction`).
    pub roce: i32,
    pub gravedad: i32,
    pub rapidez: i32,
    pub vel_y: i32,
    pub giro: i32,
    pub modelo: u32,
    pub sonido: i32,
    pub sonido_azar: i32,
    pub banco: i32,
    /// El ángulo en el que se queda al pararse (`restRot`: x y z).
    pub reposo: [i32; 3],
}

/// Un punto de la escena (`ScenePoint`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PuntoEscena {
    pub var: i32,
    pub id: i32,
    pub param: i32,
    pub clase: i32,
    pub lado: i32,
    pub pos: [i16; 3],
    pub rot: [i16; 3],
    pub dir: [i16; 3],
    pub entidad: i32,
}

/// Una ruta de la IA (`Path`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Camino {
    pub clave: u16,
    pub puntos: Vec<[i16; 3]>,
}

/// Una pieza de golpe de un modelo (`ObjPart`): su clase y su radio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Parte {
    /// `PART_*`.
    pub clase: i32,
    pub radio: i32,
    /// Las zonas del cuerpo a las que pertenece (`zoneMask`): las que cambia la orden 12.
    pub zonas: i32,
    /// El daño que hace si golpea (`PART_HIT*`), 16.16: el de partida y el que le devuelve la orden 12
    /// (`damage`, `baseDamage`).
    pub dano: i32,
    pub dano_base: i32,
}

/// Las piezas de golpe de un modelo con esqueleto y dónde quedan en cada fotograma: el centro de cada
/// una en el espacio del objeto (`Obj_CalcHitPoints` antes de la matriz del objeto), calculado al
/// cargar con las poses del disco.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModeloGolpe {
    pub id: u32,
    pub partes: Vec<Parte>,
    /// `centros[animación][fotograma][pieza]`.
    pub centros: Vec<Vec<Vec<[i16; 3]>>>,
}

impl Escenario {
    /// El personaje de modelo `id`.
    pub fn actor(&self, id: u32) -> Option<&ModeloActor> {
        self.actores.iter().find(|a| a.id == id)
    }

    /// Las piezas de golpe del modelo `id`.
    pub fn golpe(&self, id: u32) -> Option<&ModeloGolpe> {
        self.golpes.iter().find(|g| g.id == id)
    }

    /// Dónde aparece el jugador `j`: su inicio, el del 0 si no tiene, y el origen si no hay ninguno.
    pub fn inicio(&self, j: usize) -> Inicio {
        self.inicios
            .get(j)
            .or(self.inicios.first())
            .copied()
            .unwrap_or_default()
    }
}

impl Default for Escenario {
    fn default() -> Self {
        Self {
            zonas: Vec::new(),
            escaleras: Vec::new(),
            cajas: Vec::new(),
            objetos: Vec::new(),
            ojo_agachado: crate::jugador::OJO_AGACHADO,
            altura_agachado: crate::jugador::ALTURA_AGACHADO,
            inicios: Vec::new(),
            armas: Vec::new(),
            golpes: Vec::new(),
            recogibles: Vec::new(),
            actores: Vec::new(),
            soldados: Vec::new(),
            armas_enemigo: Vec::new(),
            sueltas: Vec::new(),
            puntos: Vec::new(),
            caminos: Vec::new(),
            mision: 0,
            banco_alarma_truco: 0,
            nivel: 0,
            guion: crate::guion::Datos::default(),
            duraciones: Vec::new(),
            texturas: Vec::new(),
            camara: None,
            partida: Default::default(),
        }
    }
}
