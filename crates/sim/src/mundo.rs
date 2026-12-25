//! El mundo: todo el estado de la simulación, que avanza un paso con un comando por jugador y se puede
//! guardar, restaurar y comparar por su huella.

use serde::{Deserialize, Serialize};

use crate::colores::ColoresAnimados;
use crate::comando::{Comando, accion};
use crate::enemigo::{self, Enemigo, Otro, Salida, Vista};
use crate::entidad::{Entidad, Handle, Tabla};
use crate::escenario::Escenario;
use crate::fijo::Angulo;
use crate::fijo::Vec3Fx;
use crate::jugador::{Inicio, Jugador};
use crate::objetos;
use crate::proyectil::{Explosion, Marcas, Proyectil};
use crate::rand::Rand;
use crate::recogible::Recogible;

/// Todo el estado de la simulación.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Mundo {
    /// Pasos de lógica dados (`g_TickCount`).
    pub paso: u32,
    pub rand: Rand,
    pub entidades: Tabla,
    pub jugadores: Vec<Jugador>,
    pub colores: Option<ColoresAnimados>,
    pub proyectiles: Vec<Proyectil>,
    pub explosiones: Vec<Explosion>,
    /// Las fuentes de humo que han creado los guiones (efecto 2), en el orden en que se crearon.
    #[serde(default)]
    pub fuentes_humo: Vec<crate::proyectil::FuenteHumo>,
    pub marcas: Marcas,
    pub recogibles: Vec<Recogible>,
    /// Los soldados y los perros, en el orden en que se crearon.
    pub enemigos: Vec<Enemigo>,
    /// Los objetos del escenario que han creado los guiones, en el orden en que se crearon.
    pub objetos: Vec<objetos::Objeto>,
    /// Las estadísticas del nivel.
    pub estadisticas: crate::estadisticas::Estadisticas,
    /// La voz de alerta en curso (`g_AlertQueue`), la alarma (`g_AlarmPoint`, −1 ninguna) y el
    /// alcance cercano común de los soldados (`g_EnemyNearRange`).
    pub alerta: Alerta,
    pub alarma: i32,
    pub cerca: Option<i32>,
    /// El número del siguiente soldado (`g_NextEnemyId`, un byte): los perros llevan todos el mismo
    /// (`g_DogInstances`, que nadie cambia: 0).
    pub siguiente_soldado: u8,
    /// La alarma que suena (`g_pAlarmObj`).
    pub sirena: Option<crate::alarma::Alarma>,
    /// Los guiones del nivel.
    pub guiones: crate::guion::Guiones,
    /// Los sonidos que empiezan en este paso, los que los soldados aún pueden oír y los casquillos que
    /// van a sonar (`DelayedSound`: pasos que faltan, dónde y su tono).
    pub sonidos: Vec<crate::sonido::Sonido>,
    pub oidos: Vec<crate::sonido::Oido>,
    pub casquillos: Vec<(u8, Vec3Fx, i32)>,
    /// Las voces en bucle que han empezado los guiones y siguen sonando (instrucción 19 con modo 3,
    /// hasta la 20), y el número de la siguiente.
    pub bucles: Vec<i32>,
    pub siguiente_bucle: i32,
    /// Lo que han cambiado los programas de los puntos de la escena (orden 53), en su orden; vacío
    /// hasta la primera vez.
    pub puntos: Vec<crate::enemigo::PuntoVivo>,
    /// Las entidades de los soldados, perros y objetos que se borraron muertos (`ENT_DEAD`): ya no
    /// vuelven en esta vida.
    pub muertas: Vec<u16>,
    /// La partida entre jugadores: límites, fin, potenciadores y locutor.
    #[serde(default)]
    pub partida: crate::partida::Partida,
    /// Dónde han dado las balas en el escenario en este paso, con la normal de lo tocado
    /// (`Projectile_Sparks`): solo para dibujar las chispas, fuera del estado guardado.
    #[serde(skip)]
    pub impactos: Vec<([i16; 3], [i16; 3])>,
    /// Los restos que salen en este paso (`Debris_Create`): solo para dibujarlos, fuera del estado
    /// guardado.
    #[serde(skip)]
    pub restos: Vec<(Vec3Fx, crate::proyectil::Restos)>,
    /// Las explosiones que empiezan en este paso, con la normal de su choque: solo para dibujarlas,
    /// fuera del estado guardado.
    #[serde(skip)]
    pub estallidos: Vec<crate::proyectil::Estallido>,
    /// Las voces que se apagan poco a poco desde este paso (`Sound_FadeOutObj`): solo para quien suena,
    /// fuera del estado guardado ([`crate::sonido::Fundido`]).
    #[serde(skip)]
    pub fundidos: Vec<crate::sonido::Fundido>,
    /// Los objetos borrados en este paso, con su sitio, su guiñada y su entidad. En el original
    /// `Obj_Delete` solo los marca (`OBJ_DELETED`) y siguen en la lista hasta el final del fotograma: lo
    /// que el guion hace después con ellos va igual, como el efecto del guion 133 de 2_2 en su sitio o
    /// el mensaje del guion 32 de 2_3 a quien comparte etiqueta con él.
    #[serde(skip)]
    pub borrados: Vec<(Handle, Vec3Fx, i32, Option<u16>)>,
    /// El sitio de las estrellas respecto al ojo (`g_StarPos`, `Stars_Init` al cargar; [`crate::cielo`]).
    pub estrellas: Vec<[i16; 3]>,
}

/// La voz de alerta (`g_AlertQueue`): quién la da, los compañeros que aún pueden oírla (en el orden de
/// `others`, del más nuevo al más viejo; se atiende el último) y dónde.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Alerta {
    pub quien: Option<Handle>,
    pub otros: Vec<Handle>,
    pub pos: [i32; 3],
}

/// Lo que suena al empezar a guardar el arma `d` (`guardada`, `Player_HolsterWeapon`) y al recargarla
/// (`recargada`, `Player_Reload`) del jugador del objeto `h`, en `pos`: de su banco o del de su modelo, el
/// de guardar como el de sacarla y el de recargar más fuerte y sin azar en el tono; calladas con las armas
/// silenciosas. Pública para las pruebas del oráculo.
pub fn sonidos_guardar_recargar(
    d: &crate::armas::DefArma,
    guardada: bool,
    recargada: bool,
    h: Handle,
    pos: Vec3Fx,
) -> Vec<crate::sonido::Sonido> {
    let mut sonidos = Vec::new();
    let banderas = ((d.banderas >> 3) & 2) as u8;
    if guardada && d.sonido_guardar[0] >= 0 {
        let [n, b] = d.sonido_guardar;
        let b = crate::sonido::banco(i32::from(b), d.banco);
        let s = crate::sonido::Sonido::new(b, n, Some(h), pos, 0x1_0000);
        sonidos.push(s.tono(0x8000, 0x3334).banderas(banderas));
    }
    if recargada && d.sonido_recarga[0] >= 0 {
        let [n, b] = d.sonido_recarga;
        let b = crate::sonido::banco(i32::from(b), d.banco);
        let s = crate::sonido::Sonido::new(b, n, Some(h), pos, 0x2_0000);
        sonidos.push(s.tono(0x7FFF, 0).banderas(banderas));
    }
    sonidos
}

/// Algo que un jugador pide a las voces en su paso: un sonido, o apagar las que ya tiene.
enum Voces {
    Suena(crate::sonido::Sonido),
    Apaga(Handle, u8),
}

/// Lo que suena al sacar el arma `d` (`Player_SelectWeapon`) del jugador del objeto `h`, en `pos`: de su banco
/// o del de su modelo; callada con las armas silenciosas; nada si no tiene. Pública para las pruebas del
/// oráculo.
pub fn sonido_sacar(
    d: &crate::armas::DefArma,
    h: Handle,
    pos: Vec3Fx,
) -> Option<crate::sonido::Sonido> {
    if d.sonido_sacar[0] < 0 {
        return None;
    }
    let [n, b] = d.sonido_sacar;
    let b = crate::sonido::banco(i32::from(b), d.banco);
    let banderas = ((d.banderas >> 3) & 2) as u8;
    let s = crate::sonido::Sonido::new(b, n, Some(h), pos, 0x1_0000);
    Some(s.tono(0x8000, 0x3334).banderas(banderas))
}

/// Saca de `a` lo que las armas del jugador del objeto `h`, en `pos`, han pedido a las voces ([`Armas::sonidos`]), en
/// su orden y cada cosa con el banco del arma que la pidió.
///
/// [`Armas::sonidos`]: crate::armas::Armas::sonidos
fn voces_del_arma(
    a: &mut crate::armas::Armas,
    esc: &Escenario,
    h: Handle,
    pos: Vec3Fx,
) -> Vec<Voces> {
    use crate::armas::PideArma;
    let voz = |(r, p): (u8, PideArma)| {
        let d = esc.armas.get(usize::from(r))?;
        match p {
            PideArma::Anim(p) => Some(p.sonido(d.banco, Some(h), pos)),
            PideArma::Guardar => sonidos_guardar_recargar(d, true, false, h, pos).pop(),
            PideArma::Recargar => sonidos_guardar_recargar(d, false, true, h, pos).pop(),
            PideArma::Sacar => sonido_sacar(d, h, pos),
            PideArma::Apagar => {
                return Some(Voces::Apaga(h, crate::sonido::PASOS_FUNDIDO_ARMA));
            }
        }
        .map(Voces::Suena)
    };
    a.sonidos.drain(..).filter_map(voz).collect()
}

/// `Enemy_AlertOthers`: mientras le dan (`ST_HIT_FRONT` o `ST_HIT_BACK`), el personaje `yo` rehace la voz de alerta
/// con su posición y los compañeros que pueden oírla ([`enemigo::cola_de_alerta`]); si no, no la toca (`None`).
pub fn voz_de_alerta(
    yo: Handle,
    estado: u32,
    pos: Vec3Fx,
    otros: &[enemigo::Otro],
) -> Option<Alerta> {
    (estado & (enemigo::st::GOLPE_DELANTE | enemigo::st::GOLPE_DETRAS) != 0).then(|| Alerta {
        quien: Some(yo),
        otros: enemigo::cola_de_alerta(yo, otros),
        pos: enemigo::aprox_pos(pos),
    })
}

/// `Enemy_AlertStep` (enemy_attach.c:818-841): saca de la cola el último apuntado, `others[count-1]`, y si ve al que da
/// la voz (`Ai_CanSee(b, a, 0, a->ai->sightRange, 1, 0)`, [`enemigo::oye_la_voz`], con el ojo de la foto de su pose) le
/// pone `REQ_ALERTED`. Si alguno de los dos ya no está entre los `enemigos` (`Handle_IsStale`), no mira nada. Devuelve
/// el atendido y si lo ve.
pub fn atender_alerta(
    esc: &Escenario,
    alerta: &mut Alerta,
    enemigos: &mut [enemigo::Enemigo],
) -> Option<(Handle, bool)> {
    atender_alerta_con(esc, alerta, enemigos, None)
}

/// [`atender_alerta`] con el ojo del atendido dado (`ojo`) en vez del de la foto de su pose: el C mira desde la última
/// pose dibujada (`RenderObj_JointToWorld`), y el juego desde la del fotograma (divergencia declarada «La simulación
/// coloca con la pose sin mezclar»). Con `None`, el del juego.
pub fn atender_alerta_con(
    esc: &Escenario,
    alerta: &mut Alerta,
    enemigos: &mut [enemigo::Enemigo],
    ojo: Option<&enemigo::Ojo>,
) -> Option<(Handle, bool)> {
    let b = alerta.otros.pop()?;
    let quien = alerta.quien?;
    let a = enemigos.iter().find(|e| e.entidad == quien)?;
    let k = enemigos.iter().position(|e| e.entidad == b)?;
    let o = &enemigos[k];
    let oye = match ojo {
        Some(ojo) => enemigo::oye_la_voz_desde(esc, &o.c, ojo, &a.c, a.anim.flags2),
        None => {
            let foto = esc
                .actor(o.modelo)
                .and_then(|ac| enemigo::foto_de(ac, &o.anim));
            enemigo::oye_la_voz(esc, &o.c, foto, &a.c, a.anim.flags2)
        }
    };
    if oye {
        enemigos[k].anim.peticion |= enemigo::req::ALERTADO;
    }
    Some((b, oye))
}

impl Mundo {
    /// Un mundo vacío con el generador sembrado con `semilla`.
    pub fn new(semilla: u32) -> Self {
        Self {
            paso: 0,
            rand: Rand::new(semilla),
            entidades: Tabla::default(),
            jugadores: Vec::new(),
            colores: None,
            proyectiles: Vec::new(),
            explosiones: Vec::new(),
            fuentes_humo: Vec::new(),
            marcas: Marcas::default(),
            recogibles: Vec::new(),
            enemigos: Vec::new(),
            objetos: Vec::new(),
            estadisticas: Default::default(),
            alerta: Alerta::default(),
            alarma: -1,
            cerca: None,
            siguiente_soldado: 0,
            sirena: None,
            guiones: crate::guion::Guiones::default(),
            sonidos: Vec::new(),
            oidos: Vec::new(),
            casquillos: Vec::new(),
            bucles: Vec::new(),
            siguiente_bucle: 1,
            puntos: Vec::new(),
            muertas: Vec::new(),
            partida: Default::default(),
            impactos: Vec::new(),
            borrados: Vec::new(),
            restos: Vec::new(),
            estallidos: Vec::new(),
            fundidos: Vec::new(),
            estrellas: Vec::new(),
        }
    }

    /// Añade un jugador en `inicio`; los jugadores se numeran en el orden en que se añaden.
    pub fn add_jugador(&mut self, inicio: Inicio) -> usize {
        let entidad = self.entidades.crear(Entidad {
            pos: inicio.pos,
            rot: [Angulo(0), inicio.guinada, Angulo(0)],
            modelo: None,
            anim: None,
            blanco: None,
        });
        self.jugadores.push(Jugador::new(entidad, inicio));
        if self.partida.activa {
            if let Some(j) = self.jugadores.last_mut() {
                j.reglas_partida();
            }
        }
        // Con dos jugadores, la mira de LEVEL2P: su margen, su centro y su escala.
        if self.jugadores.len() > 1 {
            for j in &mut self.jugadores {
                j.rango_mira = crate::jugador::RANGO_MIRA_2P;
                if !j.mira_2p {
                    j.mira_2p = true;
                    j.cruz[1] -= crate::jugador::SUBIDA_MIRA_2P;
                }
            }
        }
        self.jugadores.len() - 1
    }

    /// La entidad del jugador `i`.
    pub fn entidad_jugador(&self, i: usize) -> Option<&Entidad> {
        self.entidades.get(self.jugadores.get(i)?.entidad)
    }

    /// Un paso de lógica en el escenario `esc` con el comando de cada jugador, en el orden de los
    /// jugadores; a los que no tienen les toca el comando vacío. Si hay más comandos que jugadores,
    /// los que faltan entran antes del paso, cada uno en su inicio del escenario: así un jugador que
    /// se une a la partida ya empezada queda en la grabación sin nada más que su comando.
    pub fn paso(&mut self, esc: &Escenario, comandos: &[Comando]) {
        let ya_estaban = self.jugadores.len();
        while self.jugadores.len() < comandos.len() {
            let j = self.jugadores.len();
            self.add_jugador(esc.inicio(j));
        }
        // El locutor (`SoundQueue_Update`) va lo primero del paso: sus voces son de este paso y no se las lleva la
        // limpieza de `paso_sonidos`.
        let previos = self.sonidos.len();
        self.crear_cuerpos(esc);
        self.partida_antes(esc);
        let locutor: Vec<_> = self.sonidos.drain(previos..).collect();
        self.paso = self.paso.wrapping_add(1);
        if esc.partida.activa {
            self.empezar_limites();
        }
        self.impactos.clear();
        self.restos.clear();
        self.estallidos.clear();
        self.fundidos.clear();
        self.borrados.clear();
        self.paso_sonidos(esc);
        self.sonidos.splice(0..0, locutor);
        let mut siguiente = false;
        let mut disparos = Vec::new();
        let mut actua = Vec::new();
        // Lo que piden a las voces los jugadores, en su orden.
        let mut voces = Vec::new();
        let mut usar = Vec::with_capacity(self.jugadores.len());
        let varios = self.jugadores.len() > 1;
        let mut sucesos = Vec::new();
        let mut vivos = Vec::new();
        // Los soldados y los perros, que en el original se mueven antes que el jugador, lo ven como
        // estaba al empezar el paso.
        let jugadores_antes = self.otros_jugadores(esc);
        // Y la mira de cada jugador ve a los de número menor como estaban (`Mundo::candidatos_mira`).
        let esferas_antes = self.esferas_jugadores();
        // Y la vista de cada jugador al empezar el paso, con la que la cámara traza la mira.
        let mut vistas_antes: Vec<_> = self
            .jugadores
            .iter()
            .map(|j| {
                let e = self.entidades.get(j.entidad)?;
                // `Player_Control` no corre muerto ni subido a la ametralladora fija.
                (j.muerte == 0 && j.montado.is_none())
                    .then(|| crate::proyectil::VistaJugador::new(j, e))
            })
            .collect();
        for i in 0..self.jugadores.len() {
            let original = comandos.get(i).copied().unwrap_or_default();
            // Los mandos cambiados por un potenciador; la burla lee la cruceta sin cambiar.
            let c = self.partida_mandos(i, original);
            let burla = self.puede_burlarse(i);
            let otros = self.pos_de_otros(i);
            let j = &mut self.jugadores[i];
            let pulsadas = c.acciones & !j.previo.acciones;
            // Lo que la partida atiende tras el paso: la muerte, la vuelta y la acción.
            let muerte_antes = j.muerte;
            // Corre `Player_Update` (vivo o en el paso en que empieza a morir), que al acabar olvida el
            // golpe fuerte y deja en la mitad la salud perdida acumulada.
            vivos.push(muerte_antes <= 1);
            let accion = pulsadas & accion::USAR != 0 && j.muerte == 0 && !j.vuelo;
            // La burla, con el cargador lleno o sin reserva para llenarlo (`Player_Update`).
            let burla = burla
                && j.armas.arma(&esc.armas).is_some_and(|d| {
                    let r = usize::from(j.armas.ranura);
                    let (cargador, reserva) = (
                        j.armas.cargador.get(r).copied().unwrap_or(0),
                        j.armas.municion.get(r).copied().unwrap_or(0),
                    );
                    cargador == d.cargador || reserva < d.cargador
                });
            let cfg = j.mando.config();
            j.armas.mando = [c.botones(&cfg), j.previo.botones(&cfg)];
            j.previo = original;
            j.desmontado = false;
            j.vibracion = None;
            // El que entra ahora no viene de ningún sitio.
            j.aparece = i >= ya_estaban;
            // Los trucos se quedan puestos con su combinación mantenida (`PlayerApplyOptions`). En la partida no
            // los hay: su `PlayerApplyOptions` solo suelta un recogible con la combinación del salto
            // (level2p/player.c:808-828), y solo al cambiar el tipo de mando.
            if !self.partida.activa {
                j.truco_salto |= c.acciones & accion::TRUCO_SALTO != 0;
                j.truco_dano |= c.acciones & accion::TRUCO_DANO != 0;
            }
            usar.push(pulsadas & accion::USAR != 0);
            siguiente |= pulsadas & accion::SIGUIENTE_ANIMACION != 0;
            // Al morir (`Player_Die`) o volver al inicio se baja de la ametralladora fija.
            if j.montado.is_some() && (j.muerte > 0 || pulsadas & accion::REINICIAR != 0) {
                j.montado = None;
                j.gravedad = true;
            }
            let arma = j
                .montado
                .and_then(|m| m.arma)
                .and_then(|h| Some((h, self.entidades.get(h)?)))
                .map(|(h, g)| (h, g.pos, g.rot));
            let Some(e) = self.entidades.get_mut(j.entidad) else {
                continue;
            };
            let desde = e.pos;
            if muerte_antes == 1 {
                sucesos.push(crate::partida::SucesoJugador::Muere(i, e.pos));
            }
            let accion = accion && j.montado.is_none();
            // Con el potenciador del transporte, la acción lo lleva a un punto de salida.
            let transporte =
                accion && esc.partida.activa && j.partida.tiene(crate::partida::Poder::Transporte);
            let otros = transporte.then_some(otros.as_slice());
            // Subido a una ametralladora fija (`Player_UpdateMounted`): ni se mueve ni usa sus armas,
            // pero las flechas de los golpes y el aviso se apagan y su arma sigue animándose.
            let montado = j.montado.is_some() && !j.vuelo;
            if montado {
                let pide =
                    crate::arma_fija::paso_montado(j, e, arma.map(|(_, p, r)| (p, r)), pulsadas);
                if let Some((h, ..)) = arma
                    && let Some(a) = self
                        .objetos
                        .iter_mut()
                        .find(|o| o.entidad == h)
                        .and_then(|o| o.anim.as_mut())
                {
                    a.peticion |= pide;
                }
                // Lo coloca su `onUpdate` (`Player_UpdateMounted`), antes de `Obj_Move`.
                j.pos_previa = e.pos;
                j.descontar_avisos();
                let s = j.armas.sistema(&esc.armas, false, j.agachado);
                j.armas.animar(&esc.armas, &s, &mut self.rand);
            } else if pulsadas & accion::REINICIAR != 0 {
                vistas_antes[i] = None;
                j.paso(esc, e, &c, pulsadas, None, &mut self.rand);
            } else if let Some(d) = j.paso(esc, e, &c, pulsadas, otros, &mut self.rand) {
                disparos.push((i, d));
            }
            if accion {
                sucesos.push(crate::partida::SucesoJugador::Accion {
                    jugador: i,
                    burla,
                    transporte: (transporte && j.aparece).then_some(desde),
                });
            }
            // Con varios jugadores, el muerto puede volver antes con un botón (LEVEL2P): los del mando
            // (`g_PadButtons`), sin los mandos cambiados.
            if varios && j.reaparece_antes(&original) {
                j.reaparecer(e);
            }
            if muerte_antes > 0 && j.muerte == 0 {
                sucesos.push(crate::partida::SucesoJugador::Vuelve(i, desde));
            }
            self.estadisticas.golpes += std::mem::take(&mut j.armas.golpes);
            // Lo que sonó el cuerpo de la partida, del banco 0.
            for c in j.partida.sonidos_cuerpo.drain(..) {
                voces.push(Voces::Suena(crate::partida::sonido_cuerpo(
                    c, j.entidad, e.pos,
                )));
            }
            // Lo que pidió sonar la cámara de la muerte, con el banco de su modelo.
            if let (Some(c), Some(m)) = (&mut j.camara, &esc.camara) {
                for p in c.sonidos.drain(..) {
                    voces.push(Voces::Suena(p.sonido(
                        m.actor.banco,
                        Some(j.entidad),
                        e.pos,
                    )));
                }
            }
            // Lo que pidió el arma, en el orden del C: su programa, guardarla, apagar las voces y sacar la nueva
            // (`Player_SelectWeapon`), y recargarla (`Player_Reload`), que va después y suena entera. Cada cosa, con
            // el banco del arma que la pidió.
            voces.extend(voces_del_arma(&mut j.armas, esc, j.entidad, e.pos));
            // Apoyado solo hasta la pasada de choques siguiente, que lo vuelve a poner si sigue encima.
            j.sobre = false;
            // El muerto queda `OBJ_FROZEN`: ni mira volúmenes ni actúa en ellos.
            if !j.vuelo && !montado && j.muerte == 0 {
                actua.push((j.entidad, e.pos, pulsadas & accion::USAR != 0));
            }
        }
        self.a_las_voces(esc, voces);
        self.partida_jugadores(esc, &sucesos);
        // `prevPos` de cada jugador, para `Obj_TrackBounds` y la pasada de choques.
        let antes: Vec<Vec3Fx> = self.jugadores.iter().map(|j| j.pos_previa).collect();
        self.arrastrar_limites(&antes);
        // El final de `Player_UpdateMounted`/`Player_Update` de LEVEL2P (player.c:1342-1345).
        if esc.partida.activa {
            for (j, &v) in self.jugadores.iter_mut().zip(&vivos) {
                if v {
                    j.partida.acabar_paso_vivo();
                }
            }
        }
        // La acción en los volúmenes donde estaba cada jugador (`Obj_NotifyTriggers`, en
        // `Player_Update` antes de `Obj_Move`: con la máscara del paso anterior) y luego los
        // volúmenes en los que entra o sale (`Obj_UpdateTriggers`).
        for (h, pos, usar) in actua {
            if usar {
                self.actuar(esc, h);
            }
            self.disparadores(esc, h, pos, true);
        }
        self.paso_alarma(esc);
        self.paso_enemigos(esc, &jugadores_antes);
        self.paso_objetos(esc);
        // El jugador es el último de la lista de `Obj_UpdateAll`: su mira ve a los soldados, los perros y los objetos
        // ya movidos.
        self.apuntar_jugadores(esc, &esferas_antes, &vistas_antes);
        self.animar_cuerpos(esc);
        if esc.partida.activa {
            self.montar(esc, &usar);
            self.disparos(esc, disparos, &esferas_antes);
            self.mover_proyectiles(esc);
            self.paso_recogibles(esc);
            self.choques_partida(esc, &antes);
        } else {
            // Lo que dispara el jugador y lo que avanzan los proyectiles son de `Obj_UpdateAll`; lo demás, de
            // `Obj_CollideAll`, con las explosiones delante en la lista y las granadas y las balas al final.
            self.disparos(esc, disparos, &esferas_antes);
            self.mover_proyectiles(esc);
            let objetivos = self.objetivos(esc);
            self.tocar_explosiones(esc, &objetivos);
            self.choques(esc, &antes);
            self.montar(esc, &usar);
            self.cuerpo_a_cuerpo(esc, &antes);
            self.chocar_proyectiles_nivel(esc, objetivos);
        }
        // Lo que sueltan los enemigos que acaban de morir.
        let mut sueltos = Vec::new();
        for e in self.entidades.iter_mut() {
            if let Some(b) = &mut e.blanco
                && b.muerto
                && b.suelta != 0
            {
                sueltos.push((b.suelta, e.pos, b.cantidad));
                b.suelta = 0;
            }
        }
        for (tipo, pos, cantidad) in sueltos {
            self.soltar(esc, tipo, pos, [Angulo(0); 3], cantidad, None);
        }
        if !esc.partida.activa {
            self.paso_recogibles(esc);
        }
        self.recoger(esc);
        for e in self.entidades.iter_mut() {
            // Un blanco muerto se queda en su última pose.
            if e.blanco.is_some_and(|b| b.muerto) {
                continue;
            }
            if let Some(a) = &mut e.anim {
                if siguiente {
                    a.siguiente();
                } else {
                    a.avanzar();
                }
            }
        }
        if let Some(c) = &mut self.colores {
            c.paso();
        }
        self.paso_guiones(esc);
        // La cámara de la muerte ya se sacudió en su paso (`CamaraMuerte::paso`).
        for j in &mut self.jugadores {
            j.temblar();
            // El dibujo posa el arma si se ve (`Player_Draw`: con el zum normal y sin `PL_MOUNTED` ni
            // `PL_DEATH_FADE_OUT`).
            if j.armas.zoom == crate::armas::ZOOM_NORMAL
                && j.montado.is_none()
                && !j.arma_caida
                && j.armas.armado(&esc.armas)
            {
                let p = &j.armas.anim.pose;
                j.giro.pose = (p.anim, p.fotograma);
            }
        }
        self.posar_cuerpos(esc);
        // LEVEL2P no cuenta las estadísticas del nivel: `ResetLevelStats` las pone a cero y nada las
        // suma (su `Player_CountMelee` no toca `g_LevelMelee`, su `Player_AddKills` lleva solo las bajas
        // de cada jugador y `Obj_Hurt` no llama a `Player_CountHitTaken`).
        if self.jugadores.len() > 1 {
            self.estadisticas = crate::estadisticas::Estadisticas::default();
        }
    }

    /// Lo que han pedido los jugadores a las voces, en su orden.
    fn a_las_voces(&mut self, esc: &Escenario, voces: Vec<Voces>) {
        for v in voces {
            match v {
                Voces::Suena(s) => self.sonar(esc, s),
                Voces::Apaga(h, pasos) => self.fundir_voces(h, pasos),
            }
        }
    }

    /// Suena ya lo que han pedido las armas del jugador `i` fuera de su paso.
    pub(crate) fn sonar_armas(&mut self, esc: &Escenario, i: usize) {
        let (h, pos) = (self.jugadores[i].entidad, self.pos_jugador(i));
        let voces = voces_del_arma(&mut self.jugadores[i].armas, esc, h, pos);
        self.a_las_voces(esc, voces);
    }

    /// La pasada de choques después de mover a todos (`Obj_CollideAll`): cada jugador con los que le
    /// siguen, con los soldados y los perros y con las cajas de los objetos, y los soldados y los
    /// perros con las cajas. Los que vuelan y los muertos no chocan. Los soldados no chocan entre sí
    /// ni empujan al jugador: no tienen planos de choque, así que su `Enemy_OnTouch` no hace nada con
    /// un personaje.
    pub(crate) fn choques(&mut self, esc: &Escenario, antes: &[Vec3Fx]) {
        let cajas = self.cajas_vivas(esc);
        let datos: Vec<Option<([i16; 3], Vec3Fx)>> = self
            .jugadores
            .iter()
            .map(|j| {
                let e = self.entidades.get(j.entidad)?;
                j.choca().then(|| (objetos::limites(j, e), e.pos))
            })
            .collect();
        // `Obj_Touches` de la cámara de la muerte con los objetos (`collideMask` `OBJ_PROP | OBJ_SCENE`).
        for j in &mut self.jugadores {
            if let Some(c) = &mut j.camara {
                for caja in &cajas {
                    c.tocar_caja(caja);
                }
            }
        }
        // De quién es cada caja: sobre la de un objeto, el jugador pasa a ir con él (`hParent`).
        let duenos: Vec<Option<Handle>> = cajas
            .iter()
            .map(|c| {
                let d = c.objeto?;
                self.objetos.iter().find(|o| o.def == d).map(|o| o.entidad)
            })
            .collect();
        for j in &mut self.jugadores {
            j.padre = None;
        }
        for i in 0..self.jugadores.len() {
            let Some((centro, _)) = datos[i] else {
                continue;
            };
            for k in i + 1..self.jugadores.len() {
                // En los mapas de partida, la pareja va en [`Mundo::tocarse`].
                let Some((otro, _)) = datos[k].filter(|_| !esc.partida.activa) else {
                    continue;
                };
                let (ri, rk) = (
                    self.jugadores[i].armas.radio_limites,
                    self.jugadores[k].armas.radio_limites,
                );
                if !objetos::se_tocan(centro, ri, otro, rk) {
                    continue;
                }
                // `Player_OnTouch` de LEVEL2P, una vez por pareja y sin frenarlos.
                let (pi, pk) = (self.pos_jugador(i), self.pos_jugador(k));
                let (a, b) = self.jugadores.split_at_mut(k);
                objetos::separar(&mut a[i], &mut b[0], pi, pk);
            }
            // `Player_OnTouch` con un soldado o un perro opaco (vivo o muerto: el cuerpo sigue
            // chocando mientras su esfera de límites no sea 0).
            let pi = self.pos_jugador(i);
            let ri = self.jugadores[i].armas.radio_limites;
            for en in &self.enemigos {
                if en.anim.alfa != 0x80 {
                    continue;
                }
                let c = en.centro();
                if objetos::se_tocan(centro, ri, c, en.c.radio_limites) {
                    objetos::apartar(&mut self.jugadores[i], pi, en.c.pos, en.c.radio);
                }
            }
            for (caja, dueno) in cajas.iter().zip(&duenos) {
                let j = &mut self.jugadores[i];
                let Some(e) = self.entidades.get_mut(j.entidad) else {
                    break;
                };
                let toca = objetos::se_tocan(centro, ri, caja.centro, caja.radio);
                let estaba = j.sobre;
                objetos::chocar(caja, j, e, centro, antes[i]);
                if !estaba && j.sobre {
                    j.padre = *dueno;
                }
                if toca {
                    self.poner_limites(i);
                }
            }
        }
        // `Enemy_OnTouch` de los soldados y los perros con las cajas de los objetos.
        for en in &mut self.enemigos {
            for caja in &cajas {
                en.tocar_caja(caja);
            }
            if let Some(e) = self.entidades.get_mut(en.entidad) {
                e.pos = en.c.pos;
                e.rot = en.c.rot.map(Angulo);
            }
        }
    }

    /// Crea un objeto del escenario (`Prop_Create`, `BoxProp_Create`…) con su entidad y la vida de su
    /// definición; su caja empieza a chocar.
    pub fn add_objeto(&mut self, esc: &Escenario, def: u16) -> Option<Handle> {
        let d = esc.objetos.get(usize::from(def))?;
        let pos = Vec3Fx::de_unidades(d.pos);
        let rot = d.rot.map(|r| Angulo::de_unidades(i32::from(r)));
        let h = self.entidades.crear(Entidad {
            pos,
            rot,
            modelo: Some(d.modelo),
            anim: None,
            blanco: None,
        });
        // El V2, con su tobera en el mundo y sus emisores apagados (`V2_Create`).
        let v2 = d.v2.map(|v| {
            let p = [pos.x.0, pos.y.0, pos.z.0];
            Box::new(crate::v2::EstadoV2::new(
                v.boca,
                v.escala,
                p,
                rot.map(|r| r.0),
            ))
        });
        // La animación inicial, y un paso de ella (`Entity_SpawnPosed`).
        let mut anim = d.programas.as_ref().and_then(|m| {
            let mut a = crate::anim::Animador::new(m, d.disparadores);
            a.poner(m, i32::from(m.primera), true, 0).then_some(a)
        });
        // El que gira lleva en la variable 1 el `var5` de su entidad (`AnimSpinProp_Create`).
        if d.gira
            && let Some(a) = &mut anim
            && let Some(e) = esc.guion.entidades.get(usize::from(d.entidad))
        {
            a.poner_var(1, i32::from(e.var5));
        }
        // La ametralladora fija guarda su guiñada de partida (`FixedGun_Create`: `GVAR_BASE_YAW`).
        if d.arma_fija.is_some()
            && let Some(a) = &mut anim
        {
            a.poner_var(crate::arma_fija::gvar::GUINADA_BASE as i32, rot[1].0);
        }
        self.objetos.push(objetos::Objeto {
            def,
            entidad: h,
            vida: i32::from(d.vida) << 16,
            muerto: false,
            roto: false,
            anim,
            giro: [0; 3],
            vel: [0; 3],
            rapidez: 0,
            piezas: d.arma_fija.map_or(0, |f| f.clase),
            v2,
        });
        if self.objetos.last().is_some_and(|o| o.anim.is_some()) {
            self.animar_objeto(esc, self.objetos.len() - 1, false);
        }
        Some(h)
    }

    /// Los objetos del escenario que animan (`AnimProp_Update`, `SolidProp_Update`, `V2_Update`…): sus
    /// disparadores y un paso de su programa.
    /// Del más nuevo al más viejo, como en la lista del original (`ObjList_InsertAfterCamera`).
    fn paso_objetos(&mut self, esc: &Escenario) {
        // Las fuentes de humo (`SmokeSource_Update`), de la más nueva a la más vieja, salvo las de este
        // paso. Van todas antes que los objetos del escenario: divergencia, en el original se mezclan con
        // ellos por orden de creación.
        let paso = self.paso;
        for f in self.fuentes_humo.iter_mut().rev() {
            if f.nacio != paso {
                f.paso(&mut self.rand);
            }
        }
        let hs: Vec<Handle> = self
            .objetos
            .iter()
            .rev()
            .filter(|o| {
                o.anim.is_some() && esc.objetos.get(usize::from(o.def)).is_some_and(|d| d.anima)
            })
            .map(|o| o.entidad)
            .collect();
        for h in hs {
            if let Some(k) = self.objetos.iter().position(|o| o.entidad == h) {
                let gira = esc
                    .objetos
                    .get(usize::from(self.objetos[k].def))
                    .is_some_and(|d| d.gira);
                if gira {
                    // `AnimSpinProp_Update`: mientras la variable 6 no baje de la 2, su programa
                    // (sin disparadores) y el giro de las 3 a 5; si baja, se borra.
                    let var = |o: &objetos::Objeto, n: usize| {
                        o.anim
                            .as_ref()
                            .and_then(|a| a.vars.get(n).copied())
                            .unwrap_or(0)
                    };
                    if var(&self.objetos[k], 6) < var(&self.objetos[k], 2) {
                        self.borrar_objeto(esc, h);
                        continue;
                    }
                    self.animar_objeto(esc, k, false);
                    if let Some(o) = self.objetos.iter_mut().find(|o| o.entidad == h) {
                        o.giro = [3, 4, 5].map(|n| var(o, n).wrapping_shl(16));
                    }
                    self.borrar_bits(h);
                } else if esc
                    .objetos
                    .get(usize::from(self.objetos[k].def))
                    .is_some_and(|d| d.arma_fija.is_some())
                {
                    self.paso_arma_fija(esc, k);
                } else if self.objetos[k].v2.is_some() {
                    self.paso_v2(esc, k);
                    self.borrar_bits(h);
                } else {
                    self.animar_objeto(esc, k, true);
                    self.borrar_bits(h);
                }
                if let Some(k) = self.objetos.iter().position(|o| o.entidad == h) {
                    self.mover_objeto(esc, k);
                }
            }
        }
    }

    /// `Obj_UpdateAll`: tras el `onUpdate` de un objeto se borran su estado, su petición y los bits
    /// de su guion (`state = request = scriptFlags = 0`). La ametralladora fija los borra en su paso.
    fn borrar_bits(&mut self, h: Handle) {
        if let Some(a) = self
            .objetos
            .iter_mut()
            .find(|o| o.entidad == h)
            .and_then(|o| o.anim.as_mut())
        {
            a.estado = 0;
            a.peticion = 0;
            a.guion = 0;
        }
    }

    /// `Obj_Move` de un objeto que no está quieto, sin choques (`OBJ2_NO_FLOOR`, y no traza paredes):
    /// gira lo suyo por paso y avanza con su velocidad en sus ejes.
    fn mover_objeto(&mut self, esc: &Escenario, k: usize) {
        let Some(o) = self.objetos.get(k) else {
            return;
        };
        if !esc.objetos.get(usize::from(o.def)).is_some_and(|d| d.mueve) {
            return;
        }
        let (giro, mut vel, h) = (o.giro, o.vel, o.entidad);
        vel[2] = o.rapidez;
        let Some(e) = self.entidades.get_mut(h) else {
            return;
        };
        let (pos_antes, rot_antes) = (e.pos, e.rot);
        for n in 0..3 {
            e.rot[n] = Angulo(e.rot[n].0.wrapping_add(giro[n]));
        }
        if vel != [0; 3] {
            let m = crate::gte::rot_yxz(e.rot.map(|r| r.unidades()));
            let v = vel.map(|c| (c >> 12) as i16);
            let w = crate::gte::girar(&m, v);
            e.pos.x.0 = e.pos.x.0.wrapping_add(w[0] << 12);
            e.pos.y.0 = e.pos.y.0.wrapping_add(w[1] << 12);
            e.pos.z.0 = e.pos.z.0.wrapping_add(w[2] << 12);
        }
        let (pos, rot) = (e.pos, e.rot);
        self.arrastrar(h, pos_antes, rot_antes, pos, rot);
    }

    /// El arrastre por el padre de `Obj_UpdateAll`: los jugadores que iban encima del objeto `h` se
    /// mueven lo que se movió él (de `antes` a `pos`) y, si giró, lo que los lleva su giro alrededor
    /// de donde estaba (`RotMatrix` de la diferencia de ángulos). La vista del jugador no gira
    /// (`PlayerCtl.yaw`); su cuerpo sí (`obj->rot += parent->rot - prevRot`), hasta que lo rehace su mando
    /// ([`Mundo::apuntar_jugadores`]).
    fn arrastrar(
        &mut self,
        h: Handle,
        antes: Vec3Fx,
        rot_antes: [Angulo; 3],
        pos: Vec3Fx,
        rot: [Angulo; 3],
    ) {
        let d = [
            pos.x.0.wrapping_sub(antes.x.0),
            pos.y.0.wrapping_sub(antes.y.0),
            pos.z.0.wrapping_sub(antes.z.0),
        ];
        let giro: [i32; 3] = std::array::from_fn(|n| rot[n].0.wrapping_sub(rot_antes[n].0));
        if d.iter().all(|&c| c == 0) && giro == [0; 3] {
            return;
        }
        let m = (giro != [0; 3]).then(|| crate::gte::rot_xyz(giro.map(|g| g >> 16)));
        for j in &mut self.jugadores {
            if j.padre != Some(h) {
                continue;
            }
            j.giro.sumar([giro[0], giro[1]]);
            let Some(e) = self.entidades.get_mut(j.entidad) else {
                continue;
            };
            let mut mov = d;
            if let Some(m) = &m {
                let p = [e.pos.x.0, e.pos.y.0, e.pos.z.0];
                let a = [antes.x.0, antes.y.0, antes.z.0];
                let sv: [i16; 3] = std::array::from_fn(|k| (p[k].wrapping_sub(a[k]) >> 16) as i16);
                let out = crate::gte::girar(m, sv);
                for k in 0..3 {
                    mov[k] = mov[k].wrapping_add((out[k] - i32::from(sv[k])) << 16);
                }
            }
            e.pos.x.0 = e.pos.x.0.wrapping_add(mov[0]);
            e.pos.y.0 = e.pos.y.0.wrapping_add(mov[1]);
            e.pos.z.0 = e.pos.z.0.wrapping_add(mov[2]);
        }
    }

    /// Las cajas de choque que existen ahora: las sueltas y las de los objetos creados, en su sitio y
    /// con su giro de este paso.
    pub(crate) fn cajas_vivas<'a>(
        &self,
        esc: &'a Escenario,
    ) -> Vec<std::borrow::Cow<'a, objetos::Caja>> {
        use std::borrow::Cow;
        esc.cajas
            .iter()
            .filter_map(|caja| {
                let Some(def) = caja.objeto else {
                    return Some(Cow::Borrowed(caja));
                };
                let o = self.objetos.iter().find(|x| x.def == def)?;
                Some(self.caja_de(esc, caja, o.entidad))
            })
            .collect()
    }

    /// La caja `caja` del objeto de la entidad `h` donde está ahora: la de los que se mueven
    /// ([`crate::escenario::DefObjeto::mueve`]) y la del V2 siguen a su entidad; las demás, donde se
    /// hicieron.
    pub(crate) fn caja_de<'a>(
        &self,
        esc: &Escenario,
        caja: &'a objetos::Caja,
        h: Handle,
    ) -> std::borrow::Cow<'a, objetos::Caja> {
        use std::borrow::Cow;
        let def = caja.objeto.and_then(|d| esc.objetos.get(usize::from(d)));
        let (Some(def), Some(e)) = (
            def.filter(|d| d.mueve || d.v2.is_some()),
            self.entidades.get(h),
        ) else {
            return Cow::Borrowed(caja);
        };
        let p = objetos::unidades(e.pos);
        let pos: [i16; 3] =
            std::array::from_fn(|k| caja.pos[k].wrapping_add(p[k].wrapping_sub(def.pos[k])));
        let rot = e.rot.map(|r| r.unidades() as i16);
        if pos == caja.pos && rot == caja.rot {
            return Cow::Borrowed(caja);
        }
        let mut c = objetos::Caja::new(pos, rot, caja.lo, caja.hi);
        c.objeto = caja.objeto;
        Cow::Owned(c)
    }

    /// `V2_StartDive` (v2.c:647-665): el V2 se pone en alto al otro lado de su meta `meta` (15000 por
    /// encima), con el morro hacia ella (`Vec_AnglesTo` y un cuarto de vuelta menos de cabeceo) y
    /// quieto (`vel` a 0); apunta que vuela, la fase del bamboleo y su giro de partida (variables 2, 6,
    /// 7 y 8) y la petición 1 arranca la animación del picado. El vuelo lo hace [`Self::paso_v2`].
    pub(crate) fn picado_v2(&mut self, h: Handle, meta: [i16; 3]) {
        use crate::v2::var;
        let Some(e) = self.entidades.get_mut(h) else {
            return;
        };
        let a = meta.map(i32::from);
        let p = [e.pos.x.0 >> 16, e.pos.y.0 >> 16, e.pos.z.0 >> 16];
        let b = [2 * a[0] - p[0], a[1] - 15000, 2 * a[2] - p[2]];
        // `Vec_AnglesTo` de `b` a la meta: la guiñada y el cabeceo; el giro en z queda.
        let (guinada, cabeceo) = crate::arma_fija::angulos(b, a);
        e.rot[1] = Angulo(guinada << 16);
        let cabeceo = cabeceo << 16;
        e.rot[0] = Angulo(cabeceo.wrapping_add(0xFC00_0000_u32 as i32));
        let (giro_x, giro_z) = (e.rot[0].0, e.rot[2].0);
        e.pos = Vec3Fx::new(
            crate::fijo::Fx(b[0] << 16),
            crate::fijo::Fx(b[1] << 16),
            crate::fijo::Fx(b[2] << 16),
        );
        if let Some(o) = self.objetos.iter_mut().find(|o| o.entidad == h) {
            o.vel = [0; 3];
            if let Some(an) = &mut o.anim {
                an.poner_var(var::VUELA, 1);
                an.poner_var(var::BAMBOLEO, 0);
                an.poner_var(var::GIRO_X, giro_x);
                an.poner_var(var::GIRO_Z, giro_z);
                an.peticion |= 1;
            }
        }
    }

    /// `V2_Update` del objeto `k`: a menos de 0x226 del suelo, con la posición de antes de moverse,
    /// marca `ST_BUMPED`; la tobera pasa al mundo; corre su programa; en vuelo se bambolea y gira
    /// (v2.c:353-370); y luego su humo, su estallido y su luz, que pueden sacudir la cámara. Lo mueve
    /// después `Obj_Move` ([`Self::mover_objeto`]), con su velocidad en sus ejes.
    fn paso_v2(&mut self, esc: &Escenario, k: usize) {
        use crate::v2::var;
        let h = self.objetos[k].entidad;
        let Some(e) = self.entidades.get(h) else {
            return;
        };
        let (pos, rot) = (e.pos, e.rot.map(|r| r.0));
        let cerca =
            crate::suelo::suelo(esc, pos).is_some_and(|s| (pos.y.0 >> 16) - s.altura + 0x226 >= 0);
        let o = &mut self.objetos[k];
        if cerca && let Some(a) = o.anim.as_mut() {
            a.estado |= crate::anim::st::CHOCO;
        }
        if let Some(v) = o.v2.as_mut() {
            v.poner_boca([pos.x.0, pos.y.0, pos.z.0], rot);
        }
        self.animar_objeto(esc, k, true);
        let Some(k) = self.objetos.iter().position(|o| o.entidad == h) else {
            return;
        };
        let o = &mut self.objetos[k];
        let mut sacudidas = Vec::new();
        if let Some(a) = o.anim.as_mut() {
            if a.vars.get(var::VUELA as usize).is_some_and(|&v| v != 0) {
                // En vuelo (v2.c:353-370): el bamboleo y el giro ([`crate::v2::vuelo`]) y la velocidad,
                // 300 hacia −y en sus ejes, que gira `Obj_Move`.
                let var_de = |a: &crate::anim::Animador, n: i32| {
                    a.vars.get(n as usize).copied().unwrap_or(0)
                };
                let (gx, gz) = (var_de(a, var::GIRO_X), var_de(a, var::GIRO_Z));
                o.vel[1] = crate::v2::VEL_Y;
                if let Some(e) = self.entidades.get_mut(h) {
                    let mut r = e.rot.map(|r| r.0);
                    let fase = crate::v2::vuelo(var_de(a, var::BAMBOLEO), gx, gz, &mut r);
                    e.rot = r.map(Angulo);
                    a.poner_var(var::BAMBOLEO, fase);
                }
            }
            if let Some(v) = o.v2.as_mut() {
                sacudidas = v.paso(&mut a.vars, &mut self.rand);
            }
        }
        for s in sacudidas {
            for j in &mut self.jugadores {
                if s.si_quieta && j.sacudida != 0 {
                    continue;
                }
                j.sacudir(s.amplitud, s.pasos);
                j.vibrar(false, s.vibracion, 0x1E, 1);
            }
        }
    }

    /// Un paso del programa de animación del objeto `k` (con sus disparadores antes si `disparadores`):
    /// lo que pide sonar suena desde él y los mensajes que manda (orden 67, `AnimCmd_SendMsgSelf`) salen
    /// con él como emisor.
    pub(crate) fn animar_objeto(&mut self, esc: &Escenario, k: usize, disparadores: bool) {
        self.animar_objeto_con(esc, k, disparadores, None);
    }

    /// [`Self::animar_objeto`] que, entre los disparadores y el programa, pone en la variable
    /// `guinada` la guiñada del objeto (`FixedGun_Update`: `Obj_SetVar(obj, GVAR_YAW, obj->rot.y)`).
    pub(crate) fn animar_objeto_con(
        &mut self,
        esc: &Escenario,
        k: usize,
        disparadores: bool,
        guinada: Option<usize>,
    ) {
        let Some(o) = self.objetos.get_mut(k) else {
            return;
        };
        let (h, def) = (o.entidad, o.def);
        let Some(m) = esc
            .objetos
            .get(usize::from(def))
            .and_then(|d| d.programas.as_ref())
        else {
            return;
        };
        let Some(mut a) = o.anim.take() else {
            return;
        };
        let rot = self.entidades.get(h).map_or([0; 3], |e| e.rot.map(|r| r.0));
        let o = &self.objetos[k];
        let fija = esc.objetos[usize::from(def)].arma_fija;
        let mut env = objetos::EntornoObjeto {
            rot,
            giro: o.giro,
            vel: o.vel,
            rapidez: o.rapidez,
            piezas: o.piezas,
            zonas: fija.map_or(0, |f| f.zonas),
            piezas_base: fija.map_or(0, |f| f.clase),
            s: crate::anim::Sistema {
                mision: esc.mision,
                nivel: esc.nivel,
                id_modelo: esc.objetos[usize::from(def)].modelo,
                mando: self.mando0(),
                ..Default::default()
            },
            sonidos: Vec::new(),
            mensajes: Vec::new(),
        };
        if disparadores {
            a.disparadores(m, &mut env, &mut self.rand);
        }
        if let Some(n) = guinada {
            a.poner_var(n as i32, env.rot[1]);
        }
        a.avanzar(m, &mut env, &mut self.rand);
        let borrado = a.borrado;
        if let Some(o) = self.objetos.get_mut(k) {
            o.anim = Some(a);
            o.giro = env.giro;
            o.vel = env.vel;
            o.rapidez = env.rapidez;
            o.piezas = env.piezas;
        }
        if let Some(e) = self.entidades.get_mut(h) {
            e.rot = env.rot.map(Angulo);
        }
        let pos = self.entidades.get(h).map(|e| e.pos).unwrap_or_default();
        for p in env.sonidos {
            let s = p.sonido(esc.objetos[usize::from(def)].banco, Some(h), pos);
            self.sonar(esc, s);
        }
        for msg in env.mensajes {
            self.mandar(esc, msg, Some(h), None, None, None);
        }
        if borrado && self.entidades.get(h).is_some() {
            self.borrar_objeto(esc, h);
        }
    }

    /// Crea un soldado o un perro del nivel (`Enemy_Create`) con su entidad.
    pub fn add_enemigo(&mut self, esc: &Escenario, def: u16) -> Option<Handle> {
        let d = esc.soldados.get(usize::from(def))?;
        let h = self.entidades.crear(Entidad {
            pos: Vec3Fx::de_unidades(d.pos),
            rot: d.rot.map(|r| Angulo(i32::from(r) << 16)),
            modelo: Some(d.modelo),
            anim: None,
            blanco: None,
        });
        let instancia = match d.clase {
            crate::escenario::ClaseActor::Soldado => {
                let n = self.siguiente_soldado;
                self.siguiente_soldado = n.wrapping_add(1);
                i32::from(n)
            }
            crate::escenario::ClaseActor::Perro => 0,
        };
        // La ayuda al apuntar es la del jugador 1 (`g_LevelParams.autoAim = p1AutoAim`, cd.c:740).
        let ayuda = self.jugadores.first().is_none_or(|j| j.mando.ayuda);
        match Enemigo::new(esc, def, h, instancia, ayuda) {
            Some(mut e) => {
                let vista = self.vista(esc);
                let blanco = enemigo::blanco(&vista, e.c.pos);
                let mut sal = Salida {
                    puntos: std::mem::take(&mut self.puntos),
                    ..Default::default()
                };
                e.arrancar(esc, &vista, blanco, &mut sal, &mut self.rand);
                self.enemigos.push(e);
                self.aplicar(esc, sal);
                Some(h)
            }
            None => {
                self.entidades.borrar(h);
                None
            }
        }
    }

    /// Los botones del mando 0 en este paso y en el anterior: los que miran los disparadores de los
    /// programas que no son del jugador (`Obj_CheckAnimTriggers`). Sin jugadores, ninguno salta.
    pub(crate) fn mando0(&self) -> Option<[u32; 2]> {
        self.jugadores.first().map(|j| j.armas.mando)
    }

    /// El soldado o perro de una entidad.
    pub fn enemigo(&self, h: Handle) -> Option<&Enemigo> {
        self.enemigos.iter().find(|e| e.entidad == h)
    }

    /// Lo que ven los personajes en este paso: los jugadores y los demás personajes.
    pub(crate) fn vista(&self, esc: &Escenario) -> Vista {
        let mut otros = self.otros_jugadores(esc);
        for en in &self.enemigos {
            otros.push(Otro {
                h: en.entidad,
                tipo: en.tipo(),
                instancia: en.instancia,
                pos: en.c.pos,
                centro: en.centro(),
                rot_y: en.c.rot[1],
                alto: en.c.alto,
                vida: en.c.vida,
                vivo: !en.muerto(),
                roto: en.anim.flags & enemigo::obj::ROTO != 0,
                sin_toques: en.anim.sin_toques,
                invulnerable: en.anim.invulnerable,
                agachado: false,
                flags2: en.anim.flags2,
                banco: 0,
                jugador: None,
                cabeceo: 0,
                arma: 0,
                anim_arma: -1,
                bits: en.anim.bits,
            });
        }
        // Las ametralladoras fijas (`TYPE_FIXED_GUN`), a las que los soldados buscan (`QRY_OBJECT` del
        // tipo 0x1772) y piden que disparen (`AnimCmd_RequestTo`). Su instancia es su número entre ellas
        // (`g_FixedGunInstances`, `FixedGun_Create`, prop.c:456-464).
        let mut instancia = 0;
        for o in &self.objetos {
            if esc
                .objetos
                .get(usize::from(o.def))
                .is_none_or(|d| d.arma_fija.is_none())
            {
                continue;
            }
            let Some(e) = self.entidades.get(o.entidad) else {
                continue;
            };
            otros.push(Otro {
                h: o.entidad,
                tipo: crate::arma_fija::TIPO,
                instancia,
                pos: e.pos,
                centro: crate::arma_fija::centro_limites(e.pos, e.rot),
                rot_y: e.rot[1].0,
                alto: 0,
                vida: o.vida,
                vivo: !o.muerto,
                roto: o.roto,
                sin_toques: 0,
                invulnerable: 0,
                agachado: false,
                flags2: 0,
                banco: 0,
                jugador: None,
                cabeceo: 0,
                arma: 0,
                anim_arma: -1,
                bits: 0,
            });
            instancia += 1;
        }
        // Las granadas, detrás en la lista de objetos (`TYPE_GRENADE`).
        for p in &self.proyectiles {
            let Some(h) = p.granada.entidad else {
                continue;
            };
            let c = crate::proyectil::unidades(p.pos);
            otros.push(Otro {
                h,
                tipo: enemigo::tipo::GRANADA,
                instancia: 0,
                pos: p.pos,
                centro: c.map(|k| k as i16),
                rot_y: 0,
                alto: 0,
                vida: 0,
                vivo: true,
                roto: false,
                sin_toques: 0,
                invulnerable: 0,
                agachado: false,
                flags2: 0,
                banco: 0,
                jugador: None,
                cabeceo: 0,
                arma: 0,
                anim_arma: -1,
                bits: 0,
            });
        }
        Vista {
            otros,
            mando: self.mando0(),
            oidos: self.oidos.clone(),
            alarma: self.alarma,
            alerta: self.alerta.pos,
            cerca: self.cerca,
            muertas: self.muertas(esc),
        }
    }

    /// Los jugadores tal como los ven los personajes en [`Vista::otros`].
    pub(crate) fn otros_jugadores(&self, esc: &Escenario) -> Vec<Otro> {
        let mut otros = Vec::with_capacity(self.jugadores.len());
        for (i, j) in self.jugadores.iter().enumerate() {
            let Some(e) = self.entidades.get(j.entidad) else {
                continue;
            };
            otros.push(Otro {
                h: j.entidad,
                tipo: enemigo::tipo::JUGADOR,
                instancia: 0,
                pos: e.pos,
                centro: objetos::limites(j, e),
                rot_y: j.giro.rot[1],
                alto: j.altura << 16,
                vida: j.vida,
                vivo: !j.vuelo && j.muerte == 0,
                // El programa de su arma corre sobre él (`Player_SelectWeapon`): sus banderas son las suyas.
                roto: j.armas.anim.flags & enemigo::obj::ROTO != 0,
                sin_toques: j.armas.anim.sin_toques,
                invulnerable: j.armas.anim.invulnerable,
                agachado: j.agachado,
                flags2: j.armas.anim.flags2,
                banco: j.armas.arma(&esc.armas).map_or(0, |d| d.banco),
                jugador: Some(i),
                cabeceo: j.giro.rot[0],
                // `PlayerCtl.weapon`: su número en `g_Weapons`, no la ranura.
                arma: j.armas.arma(&esc.armas).map_or(0, |d| i32::from(d.tipo)),
                anim_arma: j.armas.anim.programa(0).map_or(-1, i32::from),
                bits: 0,
            });
        }
        otros
    }

    /// El paso de los personajes (su parte de `Obj_UpdateAll`): la voz de alerta (`Enemy_AlertStep`) y,
    /// por cada uno, su `onUpdate`, el borrado de sus bits, su movimiento y su paso de IA. Lo que hacen
    /// a los demás (bits, alarma, mensajes directos) se aplica al acabar cada uno, antes del siguiente;
    /// sus disparos salen a la lista de proyectiles. Los que crean los guiones en el paso no se mueven
    /// hasta el siguiente (`ObjList_InsertAfterCamera` los pone delante de los ya actualizados).
    ///
    /// Van del más nuevo al más viejo, como en la lista del original, y ven a los jugadores como
    /// estaban al empezar el paso (`jugadores`): en el original el jugador va detrás en la lista y se
    /// mueve después que ellos.
    fn paso_enemigos(&mut self, esc: &Escenario, jugadores: &[Otro]) {
        if self.enemigos.is_empty() {
            return;
        }
        self.paso_alerta(esc);
        let mut vista = self.vista(esc);
        for o in &mut vista.otros {
            if let Some(antes) = jugadores.iter().find(|a| a.h == o.h) {
                *o = antes.clone();
            }
        }
        let orden: Vec<Handle> = self.enemigos.iter().rev().map(|e| e.entidad).collect();
        for h in orden {
            // Un mensaje directo de otro puede haberlo borrado.
            let Some(k) = self.enemigos.iter().position(|e| e.entidad == h) else {
                continue;
            };
            // `Enemy_AlertOthers`: mientras le dan, rehace la voz con su posición y hasta 5 compañeros
            // que pueden oírla.
            let en = &self.enemigos[k];
            if let Some(a) = voz_de_alerta(en.entidad, en.anim.estado, en.c.pos, &vista.otros) {
                self.alerta = a;
                vista.alerta = self.alerta.pos;
            }
            let mut sal = Salida {
                puntos: std::mem::take(&mut self.puntos),
                ..Default::default()
            };
            let pos = self.enemigos[k].c.pos;
            let blanco = enemigo::blanco(&vista, pos);
            let en = &mut self.enemigos[k];
            en.actualizar(esc, &vista, blanco, &mut sal, &mut self.rand);
            if vista.cerca.is_none() {
                vista.cerca = sal.cerca;
            }
            en.mover_y_pensar(esc, &vista);
            if let Some(e) = self.entidades.get_mut(en.entidad) {
                e.pos = en.c.pos;
                e.rot = en.c.rot.map(Angulo);
            }
            let (h, pos) = (en.entidad, en.c.pos);
            if !esc.guion.celdas.is_empty() {
                self.disparadores(esc, h, pos, false);
            }
            if let Some(en) = self.enemigos.iter().find(|e| e.entidad == h)
                && let Some(o) = vista.otros.iter_mut().find(|o| o.h == en.entidad)
            {
                o.pos = en.c.pos;
                o.centro = en.centro();
                o.rot_y = en.c.rot[1];
                o.vivo = !en.muerto();
                o.roto = en.anim.flags & enemigo::obj::ROTO != 0;
                o.sin_toques = en.anim.sin_toques;
                o.invulnerable = en.anim.invulnerable;
                o.flags2 = en.anim.flags2;
                o.bits = en.anim.bits;
            }
            // Lo que hizo a los demás les llega ya, como en el original (`AnimCmd_RequestTo`,
            // `AnimCmd_SendMsg`, `AnimCmd_Alarm`): los que van detrás lo ven en este paso.
            let mensajes = !sal.mensajes.is_empty();
            self.aplicar(esc, sal);
            vista.alarma = self.alarma;
            if mensajes {
                vista.muertas = self.muertas(esc);
                let vivos: Vec<Handle> = self.enemigos.iter().map(|e| e.entidad).collect();
                vista.otros.retain(|o| {
                    !matches!(o.tipo, enemigo::tipo::SOLDADO | enemigo::tipo::PERRO)
                        || vivos.contains(&o.h)
                });
            }
        }
        self.cerca = vista.cerca;
        // Los que borró su programa (`Obj_Delete`, con el `MSG_REMOVED` de `Enemy_OnDelete`).
        let borrados: Vec<Handle> = self
            .enemigos
            .iter()
            .filter(|e| e.anim.borrado)
            .map(|e| e.entidad)
            .collect();
        for h in borrados {
            self.borrar_objeto(esc, h);
        }
    }

    /// Lo que los personajes dejaron para los demás: bits de estado y petición, la alarma y sus tiros.
    fn aplicar(&mut self, esc: &Escenario, mut sal: Salida) {
        self.puntos = std::mem::take(&mut sal.puntos);
        for s in sal.sonidos {
            self.sonar(esc, s);
        }
        for (h, bits, estado) in sal.bits {
            // Al jugador le llegan en el `Obj` sobre el que corre el programa de su arma.
            let anim = if let Some(en) = self.enemigos.iter_mut().find(|e| e.entidad == h) {
                Some(&mut en.anim)
            } else {
                self.jugadores
                    .iter_mut()
                    .find(|j| j.entidad == h)
                    .map(|j| &mut j.armas.anim)
            };
            if let Some(a) = anim {
                if estado {
                    a.estado |= bits;
                } else {
                    a.peticion |= bits;
                }
            } else if let Some(a) = self
                .objetos
                .iter_mut()
                .find(|o| o.entidad == h)
                .and_then(|o| o.anim.as_mut())
            {
                // La ametralladora fija las ve en su paso, detrás de los personajes (`AnimCmd_RequestTo` y
                // `AnimCmd_StateTo`, anim_cmd.c:1642-1661, sobre cualquier objeto; `FixedGun_Update`).
                if estado {
                    a.estado |= bits;
                } else {
                    a.peticion |= bits;
                }
            } else if !estado
                && let Some(p) = self
                    .proyectiles
                    .iter_mut()
                    .find(|p| p.granada.entidad == Some(h))
            {
                // La granada las ve en su paso, detrás de los personajes (`Grenade_HandleRequests`).
                p.granada.peticion |= bits;
            }
        }
        if let Some((p, quien)) = sal.alarma {
            self.alarma_de_soldado(esc, p, quien);
        }
        self.proyectiles.extend(sal.proyectiles);
        for s in sal.sueltas {
            let rot = s.rot.map(|r| Angulo::de_unidades(r >> 16));
            self.soltar(esc, s.tipo, s.pos, rot, s.cantidad, s.modelo);
        }
        for m in sal.mensajes {
            match m {
                enemigo::Mensaje::Mandar { msg, de } => {
                    self.mandar(esc, msg, Some(de), None, None, None);
                }
                enemigo::Mensaje::Directo { msg, a } => {
                    self.mensaje_directo(esc, Some(a), None, msg);
                }
            }
        }
    }

    /// `Enemy_AlertStep`: el último compañero apuntado en la voz de alerta la oye si ve al que la da.
    fn paso_alerta(&mut self, esc: &Escenario) {
        atender_alerta(esc, &mut self.alerta, &mut self.enemigos);
    }

    pub(crate) fn pos_jugador(&self, i: usize) -> Vec3Fx {
        self.entidad_jugador(i).map_or(Vec3Fx::CERO, |e| e.pos)
    }

    /// El estado serializado.
    pub fn guardar(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("serializar en memoria no falla")
    }

    /// Un estado de [`Mundo::guardar`].
    pub fn cargar(bytes: &[u8]) -> Result<Self, postcard::Error> {
        postcard::from_bytes(bytes)
    }

    /// La huella del estado.
    pub fn huella(&self) -> u64 {
        crate::hash::fnv1a(&self.guardar())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colores::ColorAnimado;
    use crate::entidad::{Anim, Animacion};
    use crate::fijo::{Fx, Vec3Fx};
    use crate::jugador::CABECEO_MAX;
    use crate::suelo::pruebas::{suelo_plano, zona};

    /// Un suelo a 0 de −3000 a 3000 en x y z.
    pub fn escenario() -> Escenario {
        Escenario {
            zonas: vec![zona(
                [-3000, -3000, 3000, 3000],
                &suelo_plano(-3000, -3000, 3000, 3000, 0),
            )],
            ..Default::default()
        }
    }

    /// Un paso en [`escenario`].
    fn paso(m: &mut Mundo, c: &[Comando]) {
        m.paso(&escenario(), c);
    }

    /// Un mundo de prueba: `n` jugadores, dos entidades animadas y colores animados.
    fn mundo(n: usize) -> Mundo {
        let mut m = Mundo::new(1234);
        for i in 0..n {
            m.add_jugador(Inicio {
                pos: Vec3Fx::de_unidades([100 * i as i16, -200, 300]),
                guinada: Angulo::de_unidades(512 * i as i32),
                cabeceo: Angulo(0),
            });
        }
        for (k, largos) in [[10u16, 7], [3, 25]].into_iter().enumerate() {
            m.entidades.crear(Entidad {
                pos: Vec3Fx::de_unidades([k as i16, 0, 0]),
                rot: [Angulo(0); 3],
                modelo: Some(k as u32),
                anim: Some(Anim {
                    animaciones: largos
                        .iter()
                        .enumerate()
                        .map(|(i, &f)| Animacion {
                            numero: i as u16,
                            fotogramas: f,
                        })
                        .collect(),
                    actual: 0,
                    fotograma: 0,
                }),
                blanco: None,
            });
        }
        m.colores = Some(ColoresAnimados {
            lista: vec![ColorAnimado {
                colores: vec![0x0300_00FF, 0x0500_FF00],
                indice: 0,
                color: 0,
                contador: 1,
            }],
        });
        m
    }

    /// Las muestras de cada arma de [`con_armas`]: sacar, recargar, guardar, y las que piden sus programas de sacar,
    /// de recargar y de reposo.
    const SACAR: i16 = 1;
    const RECARGAR: i16 = 2;
    const GUARDAR: i16 = 3;
    const PROGRAMA_SACAR: i16 = 4;
    const PROGRAMA_RECARGAR: i16 = 5;
    const PROGRAMA_REPOSO: i16 = 6;

    /// Un mundo con un jugador ya armado, en reposo con el arma `ranura` en la mano, en un escenario con el Garand, la
    /// granada y otra arma: cada una suena con las muestras de arriba en el banco de su modelo (0, 1 y 2).
    fn con_armas(ranura: u8, municion: [i16; 3], cargador: [i16; 3]) -> (Mundo, Escenario) {
        let mut armas = crate::armas::pruebas::ranuras();
        armas.push(crate::armas::pruebas::arma(
            crate::armas::tipo::THOMPSON,
            3,
            30,
            0,
        ));
        let pide = |n: i16| [(2 << 24) | n as u32, 0x1_0000, 0, 0x1_0000, 0, u32::MAX];
        for (k, d) in armas.iter_mut().enumerate() {
            d.banco = k as i32;
            d.sonido_sacar = [SACAR, -1];
            d.sonido_recarga = [RECARGAR, -1];
            d.sonido_guardar = [GUARDAR, -1];
            let p = &mut d.anim.programas;
            p[9].ordenes = [&pide(PROGRAMA_RECARGAR)[..], &[1, 2 << 16, 0x1D << 24]].concat();
            p[2].ordenes.splice(0..0, pide(PROGRAMA_SACAR));
            p[0].ordenes = [&pide(PROGRAMA_REPOSO)[..], &[0, 0, 7 << 24]].concat();
        }
        let esc = Escenario {
            armas,
            duraciones: vec![vec![40; 8]; 3],
            ..escenario()
        };
        let mut m = Mundo::new(1);
        m.add_jugador(esc.inicio(0));
        m.paso(&esc, &[Comando::default()]);
        let a = &mut m.jugadores[0].armas;
        a.ranura = ranura;
        a.municion = municion.to_vec();
        a.cargador = cargador.to_vec();
        a.anim.cambiar_modelo(&esc.armas[usize::from(ranura)].anim);
        a.poner_anim(&esc.armas, 0, true);
        m.oidos.clear();
        (m, esc)
    }

    /// Lo que pide sonar el paso en su orden, (banco, muestra), con `None` donde se apagan las voces del jugador.
    fn orden_de_sonidos(m: &Mundo) -> Vec<Option<(i16, i16)>> {
        let mut v = Vec::new();
        for k in 0..=m.sonidos.len() {
            v.extend(m.fundidos.iter().filter(|f| f.antes == k).map(|_| None));
            v.extend(m.sonidos.get(k).map(|s| Some((s.banco, s.muestra))));
        }
        v
    }

    /// `Player_Update` con un arma que se saca sin cargador y con reserva (la primera vez): `Player_SelectWeapon` da un
    /// paso de la animación de sacar, apaga las voces (`Sound_FadeOutObj`, player.c:1850-1870) y suena la de sacar;
    /// después, `Player_Reload` (player.c:726-729) suena, y al final el programa de recargar (`Obj_UpdateAnim`,
    /// player.c:786). Lo de después del apagado suena entero, y los soldados lo oyen entero.
    #[test]
    fn la_recarga_al_sacar_un_arma_vacia_suena_entera() {
        let (mut m, esc) = con_armas(0, [10, -1, 40], [8, 0, 0]);
        let pide = crate::anim::pvar::SIGUIENTE_ARMA;
        m.jugadores[0].armas.anim.poner_var(i32::from(pide), 1);
        m.paso(&esc, &[Comando::default()]);
        let a = &m.jugadores[0].armas;
        assert_eq!((a.ranura, a.cargador[2], a.municion[2]), (2, 30, 10));
        assert_eq!(
            orden_de_sonidos(&m),
            [
                Some((2, PROGRAMA_SACAR)),
                None,
                Some((2, SACAR)),
                Some((2, RECARGAR)),
                Some((2, PROGRAMA_RECARGAR)),
            ]
        );
        let vidas: Vec<u8> = m.oidos.iter().map(|o| o.vida).collect();
        // Las de sacar y recargar, a medio tono, duran el doble (hasta el tope de [`crate::sonido::PASOS_OIDO`]).
        assert_eq!(vidas, [10, 60, 60, 40]);
    }

    /// Lo mismo con la tecla de recargar pulsada en el paso en que se saca (player.c:572-578), y la segunda vez, con el
    /// cargador lleno, sin recarga.
    #[test]
    fn recargar_con_la_tecla_al_sacar_y_la_segunda_vez() {
        let pide = i32::from(crate::anim::pvar::SIGUIENTE_ARMA);
        let usar = Comando {
            acciones: accion::USAR,
            ..Default::default()
        };
        let (mut m, esc) = con_armas(0, [10, -1, 40], [8, 0, 12]);
        m.jugadores[0].armas.anim.poner_var(pide, 1);
        m.paso(&esc, &[usar]);
        assert_eq!(
            orden_de_sonidos(&m),
            [
                Some((2, PROGRAMA_SACAR)),
                None,
                Some((2, SACAR)),
                Some((2, RECARGAR)),
                Some((2, PROGRAMA_RECARGAR)),
            ]
        );
        let (mut m, esc) = con_armas(0, [10, -1, 40], [8, 0, 30]);
        m.jugadores[0].armas.anim.poner_var(pide, 1);
        m.paso(&esc, &[Comando::default()]);
        assert_eq!(
            orden_de_sonidos(&m),
            [Some((2, PROGRAMA_SACAR)), None, Some((2, SACAR))]
        );
    }

    /// Una granada sin ninguna salta a la siguiente arma (player.c:564-570). Si en ese paso se pulsa cambiar de arma, la
    /// de guardar suena antes (player.c:542) y es de la granada: con su banco, no con el de la que se saca.
    #[test]
    fn la_granada_vacia_guarda_con_su_banco() {
        let (mut m, esc) = con_armas(1, [10, 0, -1], [0, 0, 0]);
        let enfundar = Comando {
            acciones: accion::ENFUNDAR,
            ..Default::default()
        };
        m.paso(&esc, &[enfundar]);
        assert_eq!(m.jugadores[0].armas.ranura, 0);
        assert_eq!(
            orden_de_sonidos(&m),
            [
                Some((1, GUARDAR)),
                Some((0, PROGRAMA_SACAR)),
                None,
                Some((0, SACAR)),
                Some((0, RECARGAR)),
                Some((0, PROGRAMA_RECARGAR)),
            ]
        );
    }

    /// Vida nueva: `Player_Restart` corre un paso del programa del arma de antes (`ST_RESTARTED`, main_loop.c:283-290)
    /// y saca la elegida; con reserva, el `Player_Update` siguiente (el mismo paso del port) la recarga.
    #[test]
    fn la_vida_nueva_suena_en_orden() {
        let (mut m, mut esc) = con_armas(2, [10, -1, 40], [8, 0, 12]);
        esc.armas[0].municion = 20;
        m.jugadores[0].armas.nueva_vida();
        m.paso(&esc, &[Comando::default()]);
        assert_eq!(
            orden_de_sonidos(&m),
            [
                Some((2, PROGRAMA_REPOSO)),
                Some((0, PROGRAMA_SACAR)),
                None,
                Some((0, SACAR)),
                Some((0, RECARGAR)),
                Some((0, PROGRAMA_RECARGAR)),
            ]
        );
    }

    /// Comandos pseudoaleatorios de `n` jugadores para `pasos` pasos.
    fn comandos(n: usize, pasos: usize, semilla: u32) -> Vec<Vec<Comando>> {
        let mut r = Rand::new(semilla);
        (0..pasos)
            .map(|_| {
                (0..n)
                    .map(|_| Comando {
                        // Sin VOLAR ni REINICIAR, casi nunca.
                        acciones: (r.rand() as u16)
                            & (r.rand() as u16)
                            & !(accion::VOLAR | accion::REINICIAR),
                        andar: [127, -127, 0, r.con_signo(128) as i8][r.hasta(4) as usize],
                        lateral: [127, -127, 0, r.con_signo(128) as i8][r.hasta(4) as usize],
                        girar: [127, -127, 0, 0][r.hasta(4) as usize],
                        mirar: [127, -127, 0, 0][r.hasta(4) as usize],
                        guinada: r.con_signo(0x40_0000),
                        cabeceo: r.con_signo(0x20_0000),
                    })
                    .collect()
            })
            .collect()
    }

    fn jugar(m: &mut Mundo, cmds: &[Vec<Comando>]) {
        for c in cmds {
            paso(m, c);
        }
    }

    #[test]
    fn mismas_entradas_mismo_resultado() {
        for n in [1, 4] {
            let cmds = comandos(n, 300, 99);
            let (mut a, mut b) = (mundo(n), mundo(n));
            jugar(&mut a, &cmds);
            jugar(&mut b, &cmds);
            assert_eq!(a, b);
            assert_eq!(a.huella(), b.huella());
            assert_eq!(a.paso, 300);
            // Otras entradas, otro resultado.
            let mut c = mundo(n);
            jugar(&mut c, &comandos(n, 300, 100));
            assert_ne!(a.huella(), c.huella());
        }
    }

    #[test]
    fn guardar_y_seguir() {
        let cmds = comandos(4, 200, 5);
        let mut a = mundo(4);
        jugar(&mut a, &cmds[..100]);
        let guardado = a.guardar();
        jugar(&mut a, &cmds[100..]);
        let mut b = Mundo::cargar(&guardado).expect("cargar");
        jugar(&mut b, &cmds[100..]);
        assert_eq!(a, b);
    }

    /// El esquema 5, el del mando digital (`CtlLoadScheme`, control.c:353-377): modo de apuntar 2 y
    /// agacharse anulado con R2.
    #[test]
    fn el_esquema_del_mando_digital() {
        use crate::mando::{OpcionesMando, boton, comando, esquema};
        let cinco = esquema(5, false);
        let pad = |botones| {
            comando(
                &cinco,
                &crate::mando::Pad {
                    botones,
                    ..Default::default()
                },
            )
        };
        let mut m = mundo(1);
        m.jugadores[0].aplicar_opciones(OpcionesMando {
            esquema: 5,
            ..Default::default()
        });
        for _ in 0..5 {
            paso(&mut m, &[Comando::default()]);
        }
        // Sin apuntar, el cabeceo vuelve al centro (`PlayerPitchCenter`, player.c:2543).
        let p0 = 0x100_0000;
        m.jugadores[0].cabeceo = Angulo(p0);
        paso(&mut m, &[Comando::default()]);
        assert_eq!(
            m.jugadores[0].cabeceo.0,
            crate::jugador::cabeceo_al_centro(p0)
        );
        // L2 y R2 fijan el cabeceo (`PL_PITCH_LOCK`, player.c:2534-2535); L2 con R2 no agacha
        // (`g_CtlActExcl`, control.c:357).
        paso(&mut m, &[pad(boton::L2 | boton::R2)]);
        assert!(m.jugadores[0].cabeceo_fijo);
        assert!(!m.jugadores[0].agachado);
        m.jugadores[0].cabeceo = Angulo(p0);
        for _ in 0..3 {
            paso(&mut m, &[Comando::default()]);
        }
        assert_eq!(m.jugadores[0].cabeceo.0, p0);
        // Otra vez lo suelta; L2 solo agacha, y agacharse quita el cabeceo fijo (`Player_Crouch`).
        paso(&mut m, &[pad(boton::L2 | boton::R2)]);
        assert!(!m.jugadores[0].cabeceo_fijo);
        paso(&mut m, &[Comando::default()]);
        paso(&mut m, &[pad(boton::L2 | boton::R2)]);
        assert!(m.jugadores[0].cabeceo_fijo);
        paso(&mut m, &[Comando::default()]);
        paso(&mut m, &[pad(boton::L2)]);
        assert!(m.jugadores[0].agachado);
        for _ in 0..30 {
            paso(&mut m, &[Comando::default()]);
        }
        assert!(!m.jugadores[0].cabeceo_fijo);
        // Con el esquema 1 (modo de apuntar 1), sin apuntar libre el cabeceo se queda.
        let mut m = mundo(1);
        m.jugadores[0].cabeceo = Angulo(p0);
        paso(&mut m, &[Comando::default()]);
        assert_eq!(m.jugadores[0].cabeceo.0, p0);
    }

    /// El stick de andar cabecea solo con `g_CtlAxesOn` (no en los esquemas 0 y 5) y, con la vista
    /// invertida, del revés (`CtlAxisValueWith` lee el stick de andar con la configuración del cabeceo).
    #[test]
    fn el_stick_de_andar_y_la_vista_invertida() {
        use crate::mando::OpcionesMando;
        let mut m = mundo(1);
        let j = &mut m.jugadores[0];
        let v = j.cabeceo_del_andar(100);
        assert!(v > 0);
        for (esquema, invertir, esperado) in [
            (0, false, 0),
            (5, false, 0),
            (2, false, v),
            (3, true, -v),
            (4, false, v),
        ] {
            j.aplicar_opciones(OpcionesMando {
                esquema,
                invertir,
                ..Default::default()
            });
            assert_eq!(j.cabeceo_del_andar(100), esperado, "{esquema}");
        }
        // FAST AIM (`PlayerScaleAim`, player.c:2307-2312): 9/16 y no 3/8.
        assert_eq!(j.escala_movil(0x10_0000), 0x6_0000);
        j.aplicar_opciones(OpcionesMando {
            rapida: true,
            ..Default::default()
        });
        assert_eq!(j.escala_movil(0x10_0000), 0x9_0000);
        // ZOOM AIM: el margen de la mira (`PlayerApplyOptions`, player.c:332-340).
        assert_eq!(j.rango_mira, [0x40, 0x1E]);
        j.aplicar_opciones(OpcionesMando {
            zoom: true,
            ..Default::default()
        });
        assert_eq!(j.rango_mira, [0xD0, 0x56]);
    }

    /// `Player_Reset` de LEVEL2P (player.c:1679) no toca la mira: al reaparecer siguen su margen, su centro y su
    /// escala de la pantalla partida (`PlayerApplyOptions`, player.c:847-855; `Player_CenterCrosshair`: 0x47).
    #[test]
    fn la_mira_de_dos_sigue_al_reaparecer() {
        let mut m = mundo(2);
        let h = m.jugadores[1].entidad;
        m.jugadores[1].aplicar_opciones(crate::OpcionesMando {
            zoom: true,
            ..Default::default()
        });
        assert_eq!(m.jugadores[1].cruz, [0x100, 0x47]);
        m.jugadores[1].desvio = [40, 40];
        let mut e = m.entidades.get(h).unwrap().clone();
        m.jugadores[1].reaparecer(&mut e);
        let j = &mut m.jugadores[1];
        assert!(j.mira_2p);
        assert_eq!(j.rango_mira, [0xD0, 0x2B]);
        assert_eq!(j.cruz, [0x100, 0x47]);
        assert_eq!(j.desvio, [40, 0]);
        for _ in 0..40 {
            j.centrar_mira();
        }
        assert_eq!(j.cruz, [0x100, 0x47]);
    }

    /// Lo que lleva al jugador gira su cuerpo (`obj->rot += parent->rot - prevRot`) y no su vista; los soldados ven
    /// el giro del cuerpo (`Obj.rot`), y la cámara de la muerte parte de él.
    #[test]
    fn el_cuerpo_gira_y_la_vista_no() {
        let mut m = mundo(1);
        let h = m.jugadores[0].entidad;
        let plataforma = m.entidades.crear(m.entidades.get(h).unwrap().clone());
        m.jugadores[0].padre = Some(plataforma);
        let vista = (m.entidades.get(h).unwrap().rot[1], m.jugadores[0].cabeceo);
        let antes = m.jugadores[0].giro.rot;
        let giro = [Angulo::de_unidades(8), Angulo::de_unidades(100), Angulo(0)];
        m.arrastrar(plataforma, Vec3Fx::CERO, [Angulo(0); 3], Vec3Fx::CERO, giro);
        let cuerpo = m.jugadores[0].giro.rot;
        assert_eq!(cuerpo, [antes[0] + (8 << 16), antes[1] + (100 << 16)]);
        let ahora = (m.entidades.get(h).unwrap().rot[1], m.jugadores[0].cabeceo);
        assert_eq!(ahora, vista);
        let o = &m.otros_jugadores(&Escenario::default())[0];
        assert_eq!([o.cabeceo, o.rot_y], cuerpo);
        let e = m.entidades.get(h).unwrap();
        let c = crate::camara::CamaraMuerte::new(
            crate::anim::Animador::new(&Default::default(), 0),
            &m.jugadores[0],
            e,
            &mut crate::rand::Rand::new(1),
        );
        assert_eq!(c.rot[1], cuerpo[1]);
    }

    /// Si cambia, algo ha cambiado el resultado de la simulación: si es a propósito, se actualiza.
    #[test]
    fn huella_dorada() {
        let mut m = mundo(2);
        jugar(&mut m, &comandos(2, 500, 7));
        assert_eq!(m.huella(), 0x9B9B_96F9_6090_0CCF);
    }

    #[test]
    fn vuelo_como_la_camara_libre() {
        let mut m = mundo(1);
        let p0 = m.entidad_jugador(0).unwrap().pos;
        paso(
            &mut m,
            &[Comando {
                acciones: accion::VOLAR,
                ..Default::default()
            }],
        );
        assert!(m.jugadores[0].vuelo);
        assert_eq!(m.entidad_jugador(0).unwrap().pos, p0);
        // Mirando a +Z, adelante 10 pasos: 240 unidades en Z.
        let adelante = Comando {
            andar: 127,
            ..Default::default()
        };
        for _ in 0..10 {
            paso(&mut m, &[adelante]);
        }
        let p = m.entidad_jugador(0).unwrap().pos;
        assert_eq!((p.x, p.y, p.z), (p0.x, p0.y, p0.z + Fx::ent(240)));
        // Subir y rápido: 96 hacia −Y.
        paso(
            &mut m,
            &[Comando {
                acciones: accion::SUBIR | accion::RAPIDO,
                ..Default::default()
            }],
        );
        assert_eq!(m.entidad_jugador(0).unwrap().pos.y, p.y - Fx::ent(96));
        // Girar 90° a la derecha y avanzar: hacia +X.
        paso(
            &mut m,
            &[Comando {
                guinada: Angulo::de_unidades(1024).0,
                ..Default::default()
            }],
        );
        let q = m.entidad_jugador(0).unwrap().pos;
        paso(&mut m, &[adelante]);
        let r = m.entidad_jugador(0).unwrap().pos;
        assert_eq!(r.x - q.x, Fx::ent(24));
        assert_eq!(r.z, q.z);
        // El cabeceo no pasa del límite.
        paso(
            &mut m,
            &[Comando {
                cabeceo: Angulo::VUELTA,
                ..Default::default()
            }],
        );
        assert_eq!(m.jugadores[0].cabeceo.0, CABECEO_MAX);
        // Reiniciar solo al pulsar: mantenido no vuelve a actuar.
        let reiniciar = Comando {
            acciones: accion::REINICIAR | accion::VOLAR,
            andar: 127,
            ..Default::default()
        };
        paso(&mut m, &[reiniciar]);
        assert_eq!(m.entidad_jugador(0).unwrap().pos, p0);
        assert_eq!(m.jugadores[0].cabeceo, Angulo(0));
        paso(&mut m, &[reiniciar]);
        assert_ne!(m.entidad_jugador(0).unwrap().pos, p0);
        // Al salir del vuelo, cae al suelo.
        for _ in 0..40 {
            paso(&mut m, &[Comando::default()]);
        }
        assert!(m.jugadores[0].vuelo);
        paso(
            &mut m,
            &[Comando {
                acciones: accion::VOLAR,
                ..Default::default()
            }],
        );
        for _ in 0..40 {
            paso(&mut m, &[Comando::default()]);
        }
        assert!(m.jugadores[0].en_suelo);
        assert_eq!(m.entidad_jugador(0).unwrap().pos.y, Fx::CERO);
    }

    /// Los trucos de salto y de daño son de LEVEL: en la partida su combinación no los pone
    /// (level2p/player.c:808-828).
    #[test]
    fn en_la_partida_no_hay_trucos() {
        let trucos = Comando {
            acciones: accion::TRUCO_SALTO | accion::TRUCO_DANO,
            ..Default::default()
        };
        let mut m = mundo(2);
        paso(&mut m, &[trucos, trucos]);
        assert!(m.jugadores.iter().all(|j| j.truco_salto && j.truco_dano));
        let mut m = mundo(2);
        m.partida.activa = true;
        for _ in 0..3 {
            paso(&mut m, &[trucos, trucos]);
        }
        assert!(m.jugadores.iter().all(|j| !j.truco_salto && !j.truco_dano));
    }

    #[test]
    fn entra_un_jugador_con_su_comando() {
        let mut esc = escenario();
        esc.inicios = vec![
            Inicio::default(),
            Inicio {
                pos: Vec3Fx::de_unidades([500, 0, 0]),
                guinada: Angulo::de_unidades(1024),
                cabeceo: Angulo(0),
            },
        ];
        let mut m = mundo(1);
        let quieto = Comando::default();
        m.paso(&esc, &[quieto]);
        assert_eq!(m.jugadores.len(), 1);
        // Llegan dos comandos más: entran el 1 en su inicio y el 2 en el del 0, y ya dan su paso.
        let adelante = Comando {
            andar: 127,
            ..Default::default()
        };
        m.paso(&esc, &[quieto, quieto, adelante]);
        assert_eq!(m.jugadores.len(), 3);
        let e1 = m.entidad_jugador(1).unwrap();
        assert_eq!(
            (e1.pos.x, e1.rot[1]),
            (Fx::ent(500), Angulo::de_unidades(1024))
        );
        assert_eq!(m.jugadores[2].inicio, Inicio::default());
        assert!(m.entidad_jugador(2).unwrap().pos.z > Fx::CERO);
        // Con menos comandos no sale nadie: los que faltan reciben el vacío.
        m.paso(&esc, &[quieto]);
        assert_eq!(m.jugadores.len(), 3);
        // Lo mismo que si hubieran estado desde el principio en la grabación.
        let mut otro = mundo(1);
        otro.paso(&esc, &[quieto]);
        otro.paso(&esc, &[quieto, quieto, adelante]);
        otro.paso(&esc, &[quieto]);
        assert_eq!(m.huella(), otro.huella());
    }

    #[test]
    fn siguiente_animacion_al_pulsar() {
        let mut m = mundo(2);
        let anim = |m: &Mundo| -> Vec<(u16, u16)> {
            m.entidades
                .iter()
                .filter_map(|(_, e)| e.anim.as_ref().map(|a| (a.numero(), a.fotograma)))
                .collect()
        };
        paso(&mut m, &[]);
        assert_eq!(anim(&m), [(0, 1), (0, 1)]);
        // La pulsa el segundo jugador: cambian todas.
        let sig = Comando {
            acciones: accion::SIGUIENTE_ANIMACION,
            ..Default::default()
        };
        paso(&mut m, &[Comando::default(), sig]);
        assert_eq!(anim(&m), [(1, 0), (1, 0)]);
        paso(&mut m, &[Comando::default(), sig]);
        assert_eq!(anim(&m), [(1, 1), (1, 1)]);
    }
}
