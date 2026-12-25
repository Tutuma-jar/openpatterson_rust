//! Recogibles (`pickup.c`): munición, salud y los de mensaje. Se cogen al tocarlos (su esfera de
//! límites contra la del jugador) y desaparecen; los enemigos sueltan el suyo al morir
//! (`Pickup_Drop`).
//!
//! En los mapas de partida son los de LEVEL2P (`level2p/pickup.c`, `level2p/powerup.c`): salud,
//! munición, lo que suelta el que muere y los potenciadores. Se posan a 6 del suelo (o lo buscan cada
//! 32 pasos si no lo tienen debajo), los que se sueltan caducan a los 900 pasos y los del mapa, al
//! cogerse, se esconden hasta que les toca reaparecer.

use serde::{Deserialize, Serialize};

use crate::armas::VIDA_MAX;
use crate::escenario::Escenario;
use crate::fijo::{Angulo, Fx, Vec3Fx};
use crate::gte::{girar, rot_yxz};
use crate::jugador::Jugador;
use crate::mundo::Mundo;
use crate::objetos::CENTRO_DE_PIE;
use crate::partida::{Anuncio, Poder};

/// Qué da una clase de recogible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Efecto {
    /// Salud, 16.16 (`HealthPickup_Init`).
    Salud(i32),
    /// Munición del arma de ese tipo ([`crate::armas::tipo`]); la cantidad es la del recogible.
    Municion(u8),
    /// Manda un mensaje a los guiones (`MsgPickup_OnTouch`): sin guiones, solo desaparece.
    Mensaje,
    /// Lo que suelta un jugador al morir (`PICKUP_DROP`): la munición que llevaba.
    Suelta,
    /// Un potenciador, con su parámetro (`PickupKind.param`).
    Potenciador(crate::partida::Poder, u8),
    /// La munición con la que empieza un arma de la partida (`Powerup_InitWeaponAmmo`): no se crea.
    MunicionInicial,
}

/// Una clase de recogible (`g_PickupKinds`), con la esfera de límites de su modelo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaseRecogible {
    /// Tipo de la entidad (hash), el de `EntityDefPickup.kind` y `dropKind`.
    pub tipo: u32,
    /// Id de su `ObjDef`, si tiene.
    pub modelo: Option<u32>,
    pub efecto: Efecto,
    /// Centro de la esfera de límites sobre su origen (`boundLocal`) y su radio (`boundRadius`).
    pub centro: [i16; 3],
    pub radio: i32,
    /// La munición que da en la partida (`PickupKind.ammo`); en la campaña, la de la entidad.
    pub cantidad: u16,
    /// La muestra del banco 0 que suena al cogerlo en la partida (`announceSnd`; −1, ninguna).
    pub anuncio: i16,
}

/// La salud de la cantimplora, el botiquín y el botiquín grande.
pub const SALUD: [i32; 3] = [0xD_0000, 0x20_0000, 0x40_0000];

/// `HealthPickup_Init` (pickup.c:79-93): la salud del recogible de la clase `clase` (0 cantimplora, 1 botiquín, 2
/// botiquín grande). Con otra clase, el C no toca la cantidad (`None`); el lector del disco solo da esas tres.
pub fn salud_de_la_clase(clase: u8) -> Option<i32> {
    SALUD.get(usize::from(clase)).copied()
}
/// A menos de esto del suelo, el recogible se posa en él (`Pickup_Create`).
const POSARSE: i32 = 55;
/// Pasos que se ve el aviso de lo cogido (`Text_AddFading(…, 0x28, …)`, en los que su color sube 11
/// pasos y se queda): `Text_Update` lo descuenta ya en el paso en que se coge y lo quita al llegar a
/// 0, así que se ve 39.
pub const PASOS_AVISO: u16 = 0x28 - 1;

/// Un recogible en el mundo.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Recogible {
    /// Índice de su clase en [`Escenario::recogibles`].
    pub clase: u8,
    pub pos: Vec3Fx,
    pub rot: [Angulo; 3],
    /// Munición que da (la de la entidad, `Pickup_InitAmount`).
    pub cantidad: u8,
    /// La entidad de la escena de la que nació, si nació de una (`Obj.entity`).
    pub entidad: Option<u16>,
    /// El modelo con el que se dibuja y del que sale su esfera, si no es el de su clase: el del arma
    /// que suelta un soldado (`Pickup_Drop`).
    #[serde(default)]
    pub modelo: Option<u32>,
    /// En la partida, el centro de su esfera de límites (`Obj.bound`): no se mueve (`OBJ_FROZEN`: sin `Obj_TrackBounds`),
    /// así que es el de la última vez que se calculó: al crearse, al posarse o al tocarlo alguien. En la campaña se
    /// calcula en cada paso (level/objects.c:1078).
    #[serde(default)]
    pub centro: Option<[i16; 3]>,
    /// Es de la partida (LEVEL2P): caduca, reaparece y se coge con sus reglas.
    #[serde(default)]
    pub partida: bool,
    /// Pasos que le quedan en el suelo hasta caducar (`PickupCtl.timer`; ninguno, no caduca) y los
    /// que vuelve a tener al reaparecer (`life`).
    #[serde(default)]
    pub cuenta: Option<u16>,
    #[serde(default)]
    pub vida: Option<u16>,
    /// Pasos que tarda en reaparecer tras cogerse (`respawn`; ninguno, se borra) y los que le quedan
    /// escondido (0, a la vista).
    #[serde(default)]
    pub reaparece: Option<u16>,
    #[serde(default)]
    pub oculto: u16,
    /// Sin suelo debajo: lo busca cada 32 pasos (`Powerup_UpdateFalling`).
    #[serde(default)]
    pub cayendo: bool,
    /// El jugador dueño de lo que se suelta (`hPlayer`): los potenciadores buenos son para él.
    #[serde(default)]
    pub dueno: Option<u8>,
    /// La munición de lo que suelta un jugador: ranura y cantidad, cuatro (`DropCtl`).
    #[serde(default)]
    pub suelta: Vec<(u8, i16)>,
}

impl Recogible {
    /// Si está antes que la explosión `ex` en la lista de objetos de LEVEL2P, donde lo último creado va delante: lo que
    /// soltó un muerto después de que ella naciera. En el mismo paso nace antes que la de una espoleta, que va detrás
    /// de los jugadores. Los de los guiones están desde el principio.
    pub(crate) fn mas_nuevo_que(&self, ex: &crate::proyectil::Explosion) -> bool {
        // La cuenta ya bajó en el paso en que se soltó.
        let edad = |c: u16| self.vida.unwrap_or(c).saturating_sub(c) <= u16::from(ex.edad);
        self.dueno.is_some() && self.cuenta.is_some_and(edad)
    }
}

/// Lo último que cogió un jugador, para el aviso del HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Aviso {
    /// Índice de la clase de recogible.
    pub clase: u8,
    /// Pasos desde que lo cogió.
    pub pasos: u16,
}

impl Escenario {
    /// El índice de la clase de recogible de tipo `tipo` (`Pickup_FindKind`).
    pub fn clase_recogible(&self, tipo: u32) -> Option<u8> {
        self.recogibles
            .iter()
            .position(|c| c.tipo == tipo)
            .map(|i| i as u8)
    }
}

/// El suelo que busca un recogible de partida que cae (`Powerup_UpdateFalling`): el del módulo de colisión
/// (`Coll_WorldFloorAt`, el más bajo de las zonas) y, si no lo hay, el de `Obj_FloorHeight`.
fn suelo_al_caer(esc: &Escenario, pos: Vec3Fx) -> Option<i32> {
    match crate::suelo::suelo_coll(esc, pos, true) {
        crate::suelo::NINGUNO => crate::suelo::suelo(esc, pos).map(|s| s.altura),
        h => Some(h),
    }
}

impl Mundo {
    /// Pone un recogible de la clase `clase` (`Pickup_Create`): a menos de 55 del suelo, se posa. Al cargar
    /// el nivel (paso 0) se queda a la altura de su entidad: los guiones corren antes que
    /// `Compartments_LoadInitial` (`InitNewLife`) y sin zonas `Obj_FloorHeight` da −0x7FFF. En una vida
    /// nueva las zonas siguen cargadas, y sí se posa.
    pub fn poner_recogible(
        &mut self,
        esc: &Escenario,
        clase: u8,
        mut pos: Vec3Fx,
        rot: [Angulo; 3],
        cantidad: u8,
    ) {
        if usize::from(clase) >= esc.recogibles.len() {
            return;
        }
        if self.paso > 0
            && let Some(s) = crate::suelo::suelo(esc, pos)
            && ((pos.y.0 >> 16) - s.altura).abs() < POSARSE
        {
            pos.y = Fx::ent(s.altura);
        }
        self.recogibles.push(Recogible {
            clase,
            pos,
            rot,
            cantidad,
            entidad: None,
            modelo: None,
            centro: None,
            partida: false,
            cuenta: None,
            vida: None,
            reaparece: None,
            oculto: 0,
            cayendo: false,
            dueno: None,
            suelta: Vec::new(),
        });
    }

    /// `Pickup_Create` de LEVEL2P: un recogible de partida de la clase `clase` en `pos` (en unidades),
    /// que reaparece a los `reaparece` pasos de cogerse si los tiene. Un poco más arriba (10), se
    /// posa a 6 del suelo; sin suelo debajo, lo buscará. Al cargar (paso 0) no encuentra suelo: las
    /// zonas de suelo están aún por hacer (`Obj_FloorHeight` da −0x7FFF, pickup.c:66-72) y cae hasta el
    /// primer paso múltiplo de 32. La munición de un arma que no está en la partida y la munición
    /// inicial no se crean. Devuelve su índice.
    pub fn poner_recogible_partida(
        &mut self,
        esc: &Escenario,
        clase: u8,
        pos: [i16; 3],
        rot: [Angulo; 3],
        reaparece: Option<u16>,
    ) -> Option<usize> {
        let c = esc.recogibles.get(usize::from(clase))?;
        let vida = match c.efecto {
            Efecto::MunicionInicial | Efecto::Mensaje => return None,
            Efecto::Municion(t) if !esc.armas.iter().any(|d| d.tipo == t) => return None,
            Efecto::Salud(_) | Efecto::Municion(_) => None,
            _ => Some(crate::partida::VIDA_RECOGIBLE),
        };
        let mut p = Vec3Fx::de_unidades([pos[0], pos[1].wrapping_sub(10), pos[2]]);
        let suelo = if self.paso == 0 {
            None
        } else {
            crate::suelo::suelo(esc, p)
        };
        if let Some(s) = suelo {
            p.y = Fx::ent(s.altura - 6);
        }
        self.recogibles.push(Recogible {
            clase,
            pos: p,
            rot,
            cantidad: u8::try_from(c.cantidad).unwrap_or(u8::MAX),
            entidad: None,
            modelo: None,
            centro: None,
            partida: true,
            cuenta: vida,
            vida,
            reaparece,
            oculto: 0,
            cayendo: suelo.is_none(),
            dueno: None,
            suelta: Vec::new(),
        });
        let k = self.recogibles.len() - 1;
        self.poner_centro(esc, k);
        Some(k)
    }

    /// `SpawnEntityPickup` de LEVEL2P: el recogible de partida de una entidad (`Pickup_Create`, con su
    /// posición `pos` y su reaparición) colocado en ella (`Obj_PlaceAtEntity`, spawn.c:26-27): con su
    /// posición, la altura también, y sus ángulos `rot`. Si busca suelo, lo sigue buscando desde ahí. Su esfera de
    /// límites se queda como al crearlo, sin girar, hasta que se posa o alguien lo toca.
    /// Devuelve su índice.
    pub fn poner_recogible_entidad(
        &mut self,
        esc: &Escenario,
        clase: u8,
        pos: [i16; 3],
        rot: [Angulo; 3],
        reaparece: Option<u16>,
    ) -> Option<usize> {
        let k = self.poner_recogible_partida(esc, clase, pos, [Angulo(0); 3], reaparece)?;
        let r = &mut self.recogibles[k];
        r.pos = Vec3Fx::de_unidades(pos);
        r.rot = rot;
        Some(k)
    }

    /// Lo que pasa a los recogibles de partida en cada paso antes de tocarlos: los escondidos cuentan
    /// hasta volver (`Powerup_UpdateHidden`), los que caen buscan suelo cada 32 pasos
    /// (`Powerup_UpdateFalling`) y los que caducan cuentan hasta irse (`Powerup_Update`). Pública
    /// para las pruebas del oráculo.
    pub fn paso_recogibles(&mut self, esc: &Escenario) {
        let mut k = 0;
        while k < self.recogibles.len() {
            let r = &mut self.recogibles[k];
            if !r.partida {
                k += 1;
                continue;
            }
            if r.oculto > 0 {
                r.oculto -= 1;
                if r.oculto == 0 {
                    r.cuenta = r.vida;
                }
                k += 1;
                continue;
            }
            let mut posado = false;
            if r.cayendo
                && self.paso % crate::partida::CADA_CAIDA == 0
                && let Some(h) = suelo_al_caer(esc, r.pos)
            {
                r.pos.y = Fx::ent(h - 6);
                r.cayendo = false;
                posado = true;
            }
            if let Some(c) = &mut r.cuenta {
                *c = c.saturating_sub(1);
                if *c == 0 && !self.tomar(k) {
                    continue;
                }
            }
            if posado {
                self.poner_centro(esc, k);
            }
            k += 1;
        }
    }

    /// `Powerup_Taken`: el recogible `k` de partida, cogido o caducado, se esconde hasta que le toca
    /// reaparecer o, si no reaparece, se borra. Devuelve si sigue en la lista. Pública para las
    /// pruebas del oráculo.
    pub fn tomar(&mut self, k: usize) -> bool {
        let r = &mut self.recogibles[k];
        match r.reaparece {
            Some(n) => {
                r.oculto = n.max(1);
                // Al volver sigue con `Powerup_Update`: ya no busca suelo (`Powerup_UpdateHidden`, powerup.c:51).
                r.cayendo = false;
                true
            }
            None => {
                let r = self.recogibles.remove(k);
                if let Some(c) = r
                    .entidad
                    .and_then(|e| self.guiones.creadas.get_mut(usize::from(e)))
                {
                    *c = false;
                }
                false
            }
        }
    }

    /// Lo que suelta un enemigo (`Pickup_Drop`) o un objeto (`Pickup_DropFromProp`), con el modelo
    /// `modelo` si no es el de su clase.
    pub(crate) fn soltar(
        &mut self,
        esc: &Escenario,
        tipo: u32,
        pos: Vec3Fx,
        rot: [Angulo; 3],
        cantidad: u8,
        modelo: Option<u32>,
    ) {
        if let Some(c) = esc.clase_recogible(tipo) {
            let n = self.recogibles.len();
            self.poner_recogible(esc, c, pos, rot, cantidad);
            if let Some(r) = self.recogibles.get_mut(n) {
                r.modelo = modelo;
            }
        }
    }

    /// `Obj_UpdateBounds` del recogible `k` de partida: su esfera de límites, donde está ahora.
    fn poner_centro(&mut self, esc: &Escenario, k: usize) {
        let r = &mut self.recogibles[k];
        r.centro = esfera(esc, r).map(|(c, _)| c.map(|c| c as i16));
    }

    /// El recogible `k` en `Obj_CollideAll` de LEVEL2P ([`Mundo::choques_partida`]), con el segundo jugador y luego con
    /// el primero. Escondido no toca (`collideMask` 0, `Powerup_Taken`). Al tocarse, las esferas de límites de los dos van
    /// a su sitio, lo coja o no, y también muerto, a quien `Powerup_CanTake` no se lo da. El que se borra al cogerlo aún lo
    /// coge el otro si también lo toca: la pasada solo mira `OBJ_DELETED` tras tocarse las piezas (objects.c:1363-1374),
    /// y un recogible no tiene.
    pub(crate) fn tocar_recogible(&mut self, esc: &Escenario, k: usize) {
        if !self.recogibles[k].partida {
            return;
        }
        let mut borrado = None;
        for i in (0..self.jugadores.len()).rev() {
            let r = borrado.as_ref().unwrap_or_else(|| &self.recogibles[k]);
            if r.oculto > 0 {
                return;
            }
            let Some((sitio, radio)) = esfera(esc, r) else {
                return;
            };
            let sitio = sitio.map(|c| c as i16);
            if !self.tocar_limites(i, r.centro.unwrap_or(sitio), radio) {
                continue;
            }
            // Cogido por el otro jugador en esta pasada, vuelve a la lista solo si este también lo coge.
            let vivo = self.jugadores[i].muerte == 0;
            if vivo && let Some(r) = borrado.take() {
                self.recogibles.insert(k, r);
            }
            let r = borrado.as_mut().unwrap_or_else(|| &mut self.recogibles[k]);
            r.centro = Some(sitio);
            if vivo {
                let r = r.clone();
                if !self.tocar_partida(esc, i, k) {
                    borrado = Some(r);
                }
            }
        }
    }

    /// Los recogibles que tocan los jugadores, en el orden de los jugadores. Muerto, solo los de
    /// mensaje, que no miran quién los toca (`MsgPickup_OnTouch`). Los de partida, en [`Mundo::tocar_recogible`].
    pub(crate) fn recoger(&mut self, esc: &Escenario) {
        for i in 0..self.jugadores.len() {
            let j = &self.jugadores[i];
            if j.vuelo {
                continue;
            }
            let muerto = j.muerte > 0;
            let radio_limites = j.armas.radio_limites;
            let Some(e) = self.entidades.get(j.entidad) else {
                continue;
            };
            let alto = if j.agachado { 0 } else { CENTRO_DE_PIE };
            let centro = [e.pos.x.0 >> 16, (e.pos.y.0 >> 16) + alto, e.pos.z.0 >> 16];
            let mut k = 0;
            while k < self.recogibles.len() {
                let r = &self.recogibles[k];
                let Some((c, (p, radio))) = esc
                    .recogibles
                    .get(usize::from(r.clase))
                    .filter(|c| !r.partida && puede_coger(muerto, c.efecto))
                    .zip(esfera(esc, r))
                else {
                    k += 1;
                    continue;
                };
                let d: i64 = (0..3).map(|q| i64::from(p[q] - centro[q]).pow(2)).sum();
                let s = i64::from(radio_limites + radio);
                if d < s * s && coger(&mut self.jugadores[i], esc, r.clase, c.efecto, r.cantidad) {
                    let r = self.recogibles.remove(k);
                    // Su entidad queda sin objeto (`Obj_Delete` quita `ENT_SPAWNED`): otro `Spawn`
                    // la vuelve a crear.
                    if let Some(c) = r
                        .entidad
                        .and_then(|e| self.guiones.creadas.get_mut(usize::from(e)))
                    {
                        *c = false;
                    }
                    // La cantimplora y los botiquines (`HealthPickup_OnTouch`) y la munición
                    // (`Pickup_OnTouch`) suenan desde el jugador.
                    let sonido = match c.efecto {
                        Efecto::Salud(v) if v == SALUD[0] => Some((0x1F, 0x2_0000)),
                        Efecto::Salud(_) => Some((0x1E, 0x2_0000)),
                        Efecto::Municion(_) => Some((crate::sonido::snd0::MUNICION, 0x1_0000)),
                        _ => None,
                    };
                    let h = self.jugadores[i].entidad;
                    let pos = self.entidades.get(h).map_or(r.pos, |e| e.pos);
                    if let Some((n, v)) = sonido {
                        let s = crate::sonido::Sonido::new(0, n, Some(h), pos, v);
                        self.sonar(esc, s.tono(0x1_0000, 0x3333));
                    }
                    // Y la recarga del arma que la usa (`Player_AddAmmo`), de su banco o del de su
                    // modelo.
                    if let Efecto::Municion(t) = c.efecto
                        && let Some(d) = esc.armas.iter().find(|d| d.tipo == t)
                        && d.sonido_recarga[0] >= 0
                    {
                        let [n, banco] = d.sonido_recarga;
                        let banco = crate::sonido::banco(i32::from(banco), d.banco);
                        let actual = self.jugadores[i].armas.arma(&esc.armas);
                        let banderas = actual.map_or(0, |a| ((a.banderas >> 3) & 2) as u8);
                        let s = crate::sonido::Sonido::new(banco, n, Some(h), pos, 0x1_0000);
                        self.sonar(esc, s.tono(0x7FFF, 0).banderas(banderas));
                    }
                    // `MsgPickup_OnTouch`: los de las clases 15 a 19 mandan su mensaje. Divergencia:
                    // el emisor es su entidad, no el objeto del recogible, que aquí no existe.
                    if c.efecto == Efecto::Mensaje
                        && let Some(&m) = usize::from(r.clase)
                            .checked_sub(15)
                            .and_then(|n| crate::guion::msg::RECOGIBLES.get(n))
                    {
                        self.mandar(esc, m, None, r.entidad, None, None);
                    }
                } else {
                    k += 1;
                }
            }
        }
    }
}

impl Mundo {
    /// `Player_AddAmmo`: suma `n` de munición a la ranura `ranura` del jugador `i` (sin el arma, se
    /// la da con esa cantidad) y suena la recarga del arma de esa ranura, de su banco o del de su
    /// modelo.
    pub(crate) fn dar_municion(&mut self, esc: &Escenario, i: usize, ranura: usize, n: i16) {
        let j = &mut self.jugadores[i];
        j.armas.sumar_municion(ranura, n);
        let Some(d) = esc.armas.get(ranura) else {
            return;
        };
        if d.sonido_recarga[0] < 0 {
            return;
        }
        let [m, banco] = d.sonido_recarga;
        let banco = crate::sonido::banco(i32::from(banco), d.banco);
        let banderas = j
            .armas
            .arma(&esc.armas)
            .map_or(0, |a| ((a.banderas >> 3) & 2) as u8);
        let h = j.entidad;
        let pos = self.pos_jugador(i);
        let s = crate::sonido::Sonido::new(banco, m, Some(h), pos, 0x1_0000);
        self.sonar(esc, s.tono(0x7FFF, 0).banderas(banderas));
    }

    /// `Powerup_Announce`: el nombre del recogible de la clase `clase` para el jugador `a` (con
    /// `en_lista`, una fila más abajo y a la derecha por cada potenciador que ya lleva) y su voz
    /// desde él: la de la salud, la munición y lo que se suelta, a tono normal; la de los
    /// potenciadores, a la mitad. Pública para las pruebas del oráculo.
    pub fn anunciar(&mut self, esc: &Escenario, a: usize, clase: u8, en_lista: bool) {
        let Some(c) = esc.recogibles.get(usize::from(clase)) else {
            return;
        };
        let j = &mut self.jugadores[a];
        let fila = if en_lista {
            (j.partida.potenciadores.len() as i16 - 1) * 0xA
        } else {
            0
        };
        j.partida.anuncio = Some(Anuncio {
            clase: Some(clase),
            x: 0x8C + fila,
            y: 0x12 + fila,
            pasos: 0,
            dura: crate::partida::PASOS_ANUNCIO,
        });
        if c.anuncio >= 0 {
            let tono = if matches!(c.efecto, Efecto::Potenciador(..)) {
                0x8000
            } else {
                0x1_0000
            };
            let h = j.entidad;
            let pos = self.pos_jugador(a);
            let s = crate::sonido::Sonido::new(0, c.anuncio, Some(h), pos, 0x2_0000);
            self.sonar(esc, s.tono(tono, 0x1999));
        }
    }

    /// `Powerup_ShowRefused`: el jugador `i` no se lo puede quedar.
    fn rechazar(&mut self, i: usize) {
        self.jugadores[i].partida.anuncio = Some(Anuncio {
            clase: None,
            x: 0x8C,
            y: 0x12,
            pasos: 0,
            dura: crate::partida::PASOS_RECHAZO,
        });
    }

    /// El jugador `i` toca el recogible de partida `k` (los `Powerup_OnTouch*`). Devuelve si sigue
    /// en la lista. Pública para las pruebas del oráculo.
    pub fn tocar_partida(&mut self, esc: &Escenario, i: usize, k: usize) -> bool {
        let r = &self.recogibles[k];
        let Some(c) = esc.recogibles.get(usize::from(r.clase)) else {
            return true;
        };
        let (clase, cantidad, dueno) = (r.clase, c.cantidad, r.dueno.map(usize::from));
        let suelta = r.suelta.clone();
        let truco = self.partida.trucos & crate::partida::truco::SOLTAR != 0;
        let muerto = |m: &Self, a: usize| m.jugadores.get(a).is_none_or(|j| j.muerte > 0);
        match c.efecto {
            // Hasta la salud llena (32, el tope de `Powerup_OnTouchHealth`); llena, no se coge.
            Efecto::Salud(s) => {
                let j = &mut self.jugadores[i];
                if j.vida == j.vida_max {
                    return true;
                }
                j.vida = j.vida.saturating_add(s).min(j.vida_max);
                self.anunciar(esc, i, clase, false);
            }
            // A la ranura de su arma, aunque esté llena.
            Efecto::Municion(t) => {
                if let Some(ranura) = esc.armas.iter().position(|d| d.tipo == t) {
                    self.dar_municion(esc, i, ranura, cantidad as i16);
                }
                self.anunciar(esc, i, clase, false);
            }
            // La munición va al que lo toca; con el truco de soltar se anuncia a su dueño, y si
            // está muerto, no se coge.
            Efecto::Suelta => {
                let a = if truco { dueno.unwrap_or(i) } else { i };
                if muerto(self, a) {
                    self.rechazar(i);
                    return true;
                }
                for (ranura, n) in suelta {
                    self.dar_municion(esc, i, usize::from(ranura), n);
                }
                self.anunciar(esc, a, clase, false);
            }
            Efecto::Potenciador(Poder::CambioMunicion, _) => {
                let a = if truco { dueno.unwrap_or(i) } else { i };
                if muerto(self, a) {
                    self.rechazar(i);
                    return true;
                }
                self.cambiar_municion(esc, a);
                self.anunciar(esc, a, clase, false);
            }
            Efecto::Potenciador(p, param) => match self.conceder(dueno.unwrap_or(i), p, param) {
                Some(a) => self.anunciar(esc, a, clase, true),
                None => {
                    self.rechazar(i);
                    return true;
                }
            },
            _ => return true,
        }
        self.tomar(k)
    }

    /// `Powerup_OnTouchSwapAmmo`: por cada ranura, el jugador `a` se queda con el cargador y la
    /// reserva mayores de los suyos y los de su rival, y el rival con los menores; quien se queda sin
    /// el arma de la mano la guarda.
    fn cambiar_municion(&mut self, esc: &Escenario, a: usize) {
        let Some(o) = self.rival(a) else {
            return;
        };
        let (mut x, mut y) = (
            self.jugadores[a].armas.clone(),
            self.jugadores[o].armas.clone(),
        );
        let n = x.municion.len().min(y.municion.len());
        for r in 0..n.min(x.cargador.len()).min(y.cargador.len()) {
            if x.cargador[r] < y.cargador[r] {
                std::mem::swap(&mut x.cargador[r], &mut y.cargador[r]);
            }
            if x.municion[r] < y.municion[r] {
                std::mem::swap(&mut x.municion[r], &mut y.municion[r]);
            }
        }
        for (k, mut w) in [(a, x), (o, y)] {
            if w.municion.get(usize::from(w.ranura)) == Some(&-1) {
                w.guardar(&esc.armas);
            }
            self.jugadores[k].armas = w;
            // La de guardarla suena en este paso (`Powerup_OnTouchSwapAmmo`, powerup.c:365-370).
            self.sonar_armas(esc, k);
        }
    }
}

/// Si un jugador, muerto o no, puede coger un recogible con el efecto `efecto`: muerto, solo los de
/// mensaje, que no miran quién los toca (`MsgPickup_OnTouch`); los de la partida, solo vivo
/// (`Powerup_CanTake`). Pública para las pruebas del oráculo.
pub fn puede_coger(muerto: bool, efecto: Efecto) -> bool {
    !muerto || efecto == Efecto::Mensaje
}

/// El jugador toca un recogible (`HealthPickup_OnTouch`, `Pickup_OnTouch`, `MsgPickup_OnTouch`):
/// devuelve si lo coge. Si lo coge, pone el aviso de lo cogido (`Text_RemoveById(2)` y `Text_AddFading`).
pub fn coger(j: &mut Jugador, esc: &Escenario, clase: u8, efecto: Efecto, cantidad: u8) -> bool {
    match efecto {
        Efecto::Salud(s) => {
            // Con la salud llena no se coge.
            if j.vida == VIDA_MAX {
                return false;
            }
            j.vida = j.vida.saturating_add(s).min(VIDA_MAX);
        }
        Efecto::Municion(t) => {
            // En la ranura de su arma, si no está llena; sin ranura para el arma, se queda.
            let Some(r) = esc.armas.iter().position(|d| d.tipo == t) else {
                return false;
            };
            let a = &mut j.armas;
            if a.municion
                .get(r)
                .zip(a.municion_max.get(r))
                .is_none_or(|(m, x)| m >= x)
            {
                return false;
            }
            a.sumar_municion(r, i16::from(cantidad));
        }
        Efecto::Mensaje => return true,
        _ => return false,
    }
    j.aviso = Some(Aviso { clase, pasos: 0 });
    true
}

/// La esfera de límites del recogible `r` donde está ahora: la del modelo con el que se creó, con el centro girado con él
/// (`Obj_UpdateBounds`, obj_collide.c:1230-1250, con la matriz de `Obj_UpdateMatrix`; estos modelos no llevan escala).
fn esfera(esc: &Escenario, r: &Recogible) -> Option<([i32; 3], i32)> {
    let c = esc.recogibles.get(usize::from(r.clase))?;
    let (cr, radio) = r
        .modelo
        .and_then(|m| esc.armas_enemigo.iter().find(|w| w.modelo == m))
        .and_then(|w| w.limites)
        .unwrap_or((c.centro, c.radio));
    let g = girar(&rot_yxz(r.rot.map(Angulo::unidades)), cr);
    let p = [
        (r.pos.x.0 >> 16) + g[0],
        (r.pos.y.0 >> 16) + g[1],
        (r.pos.z.0 >> 16) + g[2],
    ];
    Some((p, radio))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::armas::tipo;
    use crate::comando::Comando;
    use crate::jugador::Inicio;
    use crate::suelo::pruebas::{suelo_plano, zona};

    fn escenario() -> Escenario {
        let clase = |tipo, efecto| ClaseRecogible {
            tipo,
            modelo: None,
            efecto,
            centro: [0, -20, 0],
            radio: 30,
            cantidad: 0,
            anuncio: -1,
        };
        Escenario {
            zonas: vec![zona(
                [-5000, -5000, 5000, 5000],
                &suelo_plano(-5000, -5000, 5000, 5000, 0),
            )],
            armas: crate::armas::pruebas::ranuras(),
            recogibles: vec![
                clase(0x10, Efecto::Salud(SALUD[0])),
                clase(0x11, Efecto::Municion(tipo::GARAND)),
                clase(0x12, Efecto::Mensaje),
            ],
            ..Default::default()
        }
    }

    fn mundo(esc: &Escenario) -> Mundo {
        let mut m = Mundo::new(1);
        m.add_jugador(Inicio {
            pos: Vec3Fx::de_unidades([0, 0, 0]),
            guinada: Angulo(0),
            cabeceo: Angulo(0),
        });
        m.paso(esc, &[Comando::default()]);
        m
    }

    #[test]
    fn al_cargar_el_nivel_los_recogibles_no_se_posan() {
        let esc = escenario();
        let mut m = mundo(&esc);
        let alto = Vec3Fx::de_unidades([0, -30, 50]);
        m.poner_recogible(&esc, 0, alto, [Angulo(0); 3], 0);
        assert_eq!(m.recogibles[0].pos.y, Fx::CERO);
        m.paso = 0;
        m.poner_recogible(&esc, 0, alto, [Angulo(0); 3], 0);
        assert_eq!(m.recogibles[1].pos.y, Fx::ent(-30));
    }

    #[test]
    fn el_recogible_que_cae_se_posa_en_el_suelo_mas_bajo() {
        // Dos zonas una encima de otra: a -100 y a 0.
        let mut esc = escenario();
        use crate::suelo::pruebas::{suelo_plano, zona};
        esc.zonas = [-100, 0]
            .map(|y| zona([0, 0, 1000, 1000], &suelo_plano(0, 0, 1000, 1000, y)))
            .into();
        let pos = Vec3Fx::de_unidades([200, -200, 500]);
        assert_eq!(crate::suelo::suelo(&esc, pos).map(|s| s.altura), Some(-100));
        assert_eq!(suelo_al_caer(&esc, pos), Some(0));
    }

    #[test]
    fn la_salud_no_se_coge_llena() {
        let esc = escenario();
        let mut m = mundo(&esc);
        m.poner_recogible(
            &esc,
            0,
            Vec3Fx::de_unidades([0, -30, 50]),
            [Angulo(0); 3],
            0,
        );
        // Se posa en el suelo.
        assert_eq!(m.recogibles[0].pos.y, Fx::CERO);
        m.paso(&esc, &[Comando::default()]);
        assert_eq!(m.recogibles.len(), 1);
        m.jugadores[0].vida = VIDA_MAX - 0x8_0000;
        m.paso(&esc, &[Comando::default()]);
        assert!(m.recogibles.is_empty());
        assert_eq!(m.jugadores[0].vida, VIDA_MAX);
        assert_eq!(m.jugadores[0].aviso.map(|a| a.clase), Some(0));
    }

    /// `Powerup_OnTouchSwapAmmo` (level2p/powerup.c:352-373): el que coge, sin el arma que los dos llevan en la mano, se
    /// queda con la reserva del rival, y el rival, sin ella, la guarda: suena ya, una vez, con el banco de esa arma.
    #[test]
    fn el_cambio_de_municion_guarda_el_arma_en_su_paso() {
        let mut esc = escenario();
        esc.armas[0].banco = 1;
        esc.armas[0].sonido_guardar = [3, -1];
        esc.duraciones = vec![vec![40; 4]; 2];
        let mut m = mundo(&esc);
        m.add_jugador(Inicio {
            pos: Vec3Fx::de_unidades([400, 0, 0]),
            guinada: Angulo(0),
            cabeceo: Angulo(0),
        });
        m.paso(&esc, &[Comando::default(); 2]);
        for (j, reserva) in m.jugadores.iter_mut().zip([-1, 10]) {
            assert_eq!(j.armas.ranura, 0);
            j.armas.municion = vec![reserva, 5];
            j.armas.cargador = vec![8, 0];
        }
        m.sonidos.clear();
        m.cambiar_municion(&esc, 0);
        let reservas = [0, 1].map(|k: usize| m.jugadores[k].armas.municion[0]);
        assert_eq!(reservas, [10, -1]);
        assert_eq!(
            [0, 1].map(|k: usize| m.jugadores[k].armas.cambiando),
            [false, true]
        );
        let guarda = |m: &Mundo| -> Vec<_> {
            let v = m.sonidos.iter();
            v.map(|s| (s.banco, s.muestra, s.emisor)).collect()
        };
        assert_eq!(guarda(&m), [(1, 3, Some(m.jugadores[1].entidad))]);
        m.paso(&esc, &[Comando::default(); 2]);
        assert_eq!(guarda(&m), []);
    }

    /// La esfera gira con el recogible (`Obj_UpdateBounds`), en los niveles y en la partida: el centro de la BAR, a media
    /// vuelta (casi todas las entidades de los `12_n`), queda al otro lado de su origen.
    #[test]
    fn la_esfera_gira_con_el_recogible() {
        let mut esc = escenario();
        esc.recogibles[0].centro = [-20, 1, 9];
        esc.recogibles[0].radio = 89;
        let m = mundo(&esc);
        let u = |r: [i32; 3]| r.map(Angulo::de_unidades);
        let centro = |rot| {
            let mut m = m.clone();
            m.poner_recogible(&esc, 0, Vec3Fx::de_unidades([500, 0, -700]), rot, 0);
            esfera(&esc, &m.recogibles[0]).unwrap()
        };
        assert_eq!(centro(u([0; 3])), ([480, 1, -691], 89));
        assert_eq!(centro(u([0, 2048, 0])), ([520, 1, -709], 89));
        assert_eq!(centro(u([0, 1024, 0])), ([509, 1, -680], 89));
        // Lo que suelta un soldado gira en los tres ejes.
        assert_eq!(centro(u([1024, 0, 0])), ([480, -9, -699], 89));
        // El arma que suelta un soldado en el 4_1 del nativo (`nivel_4_1`, paso 297).
        let mut n = m.clone();
        let en = Vec3Fx::new(Fx(187_498_496), Fx(39_059_456), Fx(30_081_024));
        n.poner_recogible(&esc, 0, en, [Angulo(0), Angulo(-72_876_032), Angulo(0)], 0);
        n.recogibles[0].pos = en;
        let c = esfera(&esc, &n.recogibles[0]).unwrap().0;
        assert_eq!(c, [2854, 597, 437]);
        // En el borde, lo coge o no según hacia dónde quede.
        let x = 20 + m.jugadores[0].armas.radio_limites + 89 - 15;
        let coge = |guinada| {
            let mut m = m.clone();
            m.jugadores[0].vida = VIDA_MAX - 0x8_0000;
            let en = Vec3Fx::de_unidades([x as i16, crate::objetos::CENTRO_DE_PIE as i16, 0]);
            m.poner_recogible(&esc, 0, en, u([0, guinada, 0]), 0);
            m.recoger(&esc);
            m.recogibles.is_empty()
        };
        assert_eq!([0, 2048].map(coge), [true, false]);
    }

    #[test]
    fn la_municion_se_suma_hasta_el_tope() {
        let esc = escenario();
        let mut m = mundo(&esc);
        // Lejos, no se coge.
        m.poner_recogible(
            &esc,
            1,
            Vec3Fx::de_unidades([0, 0, 1000]),
            [Angulo(0); 3],
            8,
        );
        m.poner_recogible(&esc, 1, Vec3Fx::de_unidades([0, 0, 0]), [Angulo(0); 3], 8);
        let r = esc
            .armas
            .iter()
            .position(|d| d.tipo == tipo::GARAND)
            .unwrap();
        let antes = m.jugadores[0].armas.municion[r];
        m.paso(&esc, &[Comando::default()]);
        assert_eq!(m.recogibles.len(), 1);
        let ahora = m.jugadores[0].armas.municion[r] + m.jugadores[0].armas.cargador[r];
        assert_eq!(ahora, antes.max(0) + 8);
        // Llena (y con el cargador sin vaciar, para que no recargue), no se coge.
        m.jugadores[0].armas.municion[r] = m.jugadores[0].armas.municion_max[r];
        m.jugadores[0].armas.cargador[r] = 1;
        m.recogibles[0].pos = Vec3Fx::CERO;
        m.paso(&esc, &[Comando::default()]);
        assert_eq!(m.recogibles.len(), 1);
    }

    #[test]
    fn el_de_mensaje_desaparece() {
        let esc = escenario();
        let mut m = mundo(&esc);
        m.poner_recogible(&esc, 2, Vec3Fx::CERO, [Angulo(0); 3], 0);
        m.paso(&esc, &[Comando::default()]);
        assert!(m.recogibles.is_empty());
        assert_eq!(m.jugadores[0].aviso, None);
    }
}
