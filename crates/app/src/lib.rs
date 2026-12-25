//! La aplicación: el jugador 0 de la simulación recorre el nivel con los comandos que salen del
//! teclado y el ratón (o de una grabación), con la cámara en su ojo.
//!
//! Controles: clic para capturar el ratón (Esc lo suelta), WASD para andar y moverse de lado, las
//! flechas para girar y mirar arriba y abajo, Espacio para saltar, C o Ctrl para agacharse o
//! levantarse. Herramientas de desarrollo, sin la shell o con `desarrollo`: V para el modo vuelo (sin
//! gravedad ni choques: ahí E y Q suben y bajan y Mayús va rápido), Retroceso para volver al inicio, N
//! y B para el nivel siguiente y el anterior (solo sin la shell), F para quitar o poner la niebla y M
//! para pasar los personajes a su siguiente animación. Con el ratón capturado, el
//! botón izquierdo dispara y el derecho (o X) apunta; R recarga y Tab cambia de arma. En un mapa de
//! partida, T (SELECT en el mando) enseña o quita el marcador y, acabada la partida, sale.
//!
//! Parámetros (`--nombre valor` en escritorio, `?nombre=valor` en web): `nivel` (`1_1`), `disco`
//! (escritorio: la imagen, o `OPENPATTERSON_DISC`; web: una dirección de donde descargarla, para
//! desarrollo), `vista` (`x,y,z,guiñada,cabeceo`, ángulos en grados; el jugador arranca ahí en modo
//! vuelo), `animacion` (número de la animación con la que arrancan los personajes que la tienen),
//! `semilla` (del generador de la simulación, 1 por defecto) y `reproducir` (una grabación:
//! escritorio, su archivo; web, una dirección). En escritorio además `grabar` (guarda la sesión en ese archivo al salir o al cambiar de
//! nivel), `traza` (escribe la traza de la sesión o de la reproducción), `captura` (dibuja un
//! fotograma en ese PNG y sale), `pasos` (pasos de lógica antes de la captura) y `botones` (los que se
//! pulsan solos en la shell antes de la captura: `45:abajo,60:x`). `bot` (con una
//! semilla) hace que el jugador propio juegue solo con comandos al azar, para probar la red sin manos.
//! `desarrollo` (sin valor) deja las herramientas de desarrollo también en la partida de la shell.
//!
//! En red (`servidor`: `ws://equipo:7777`), el nivel y la semilla los pone el servidor y los comandos
//! de cada paso, de todos los jugadores, llegan de él (`net`); la cámara va en el jugador propio y los
//! demás se dibujan con su cuerpo (`cuerpos`).
//!
//! `jugadores` a 2 con un mapa de partida (`nivel` 12_n): los dos en este equipo, con la pantalla partida
//! en dos mitades, como LEVEL2P. El 1 lleva el teclado, el ratón y el primer mando; el 2, el otro, o el
//! único que haya (`reparto`).

pub mod chispas;
mod cielo;
mod cuerpos;
mod efectos;
pub mod estallidos;
mod fija;
pub mod fundido;
#[cfg(test)]
mod gpu_pruebas;
mod hud;
mod pausa;
mod personajes;
mod quemadura;
mod reparto;
mod shell;
mod sonido;
mod vibracion;
mod video;

/// `FormatNumber`, para las pruebas del oráculo.
pub use efectos::{TRAZADORA, con_trazadora, primitiva_marca};
pub use hud::{cifras, colores_anillo, lista_potenciadores};
/// La pose de un fotograma y la mezcla al cambiar de animación (`RenderObj_UnpackPose`, `Obj_PoseSkeleton`), para
/// las pruebas del oráculo; la esfera de límites de un modelo rígido por su caja (`Obj_SetBoundsFromBox`), también.
pub use personajes::{Postura, limites_caja, mezcla, postura};
pub use sonido::{
    OpcionesSonido, al_oyente, matriz_oyente, volumen_distancia, volumen_voz, volumen_voz_dos,
};

use std::f32::consts::{PI, TAU};

use disc::Disc;
use game::nivel::{self, Nivel};
use platform::mando::boton;
use platform::{App, Input, Key, MouseButton, Options, Window};
use render::glam::{Mat4, Vec3};
use render::{Camera, Draw, Fog, Frame, MeshId, Renderer};
use sim::fijo::Angulo;
use sim::proyectil::Clase;
use sim::{Arranque, Comando, Escenario, Grabacion, Mundo, Traza, accion};

use platform::red::{Conexion, Estado};

#[cfg(not(target_arch = "wasm32"))]
type Fuente = std::io::BufReader<std::fs::File>;
#[cfg(target_arch = "wasm32")]
type Fuente = platform::web::JsBytes;

/// Radianes por unidad de movimiento del ratón.
const MOUSE: f64 = 0.0025;
/// Lo mismo en ángulo 16.16 de la simulación.
const MOUSE_ANGULO: f64 = MOUSE * Angulo::VUELTA as f64 / std::f64::consts::TAU;

/// La malla de un modelo rígido y su escala, si tiene.
type Rigido = Option<(MeshId, [i32; 3])>;
/// Un objeto del escenario: su entidad, la malla, la escala y la esfera de límites (centro y radio).
type ObjetoEscena = (Option<usize>, Draw, [i32; 3], (Vec3, f32));

/// Lo que se dibuja de un nivel, y su simulación.
struct Escena {
    nivel: Nivel,
    mundo: Mundo,
    /// Lo fijo del nivel que usa la simulación.
    escenario: Escenario,
    meshes: Vec<MeshId>,
    /// Mallas de los modelos y los objetos que las usan.
    model_meshes: Vec<MeshId>,
    /// Con la entidad de los objetos del escenario, que solo se dibujan mientras existen, en el sitio
    /// y con el giro de su entidad (las puertas giran), la escala de su modelo y su esfera de límites
    /// (centro en el modelo y radio).
    objetos: Vec<ObjetoEscena>,
    personajes: personajes::Personajes,
    /// Los demás jugadores.
    cuerpos: cuerpos::Cuerpos,
    /// Lo de cada vista, en el orden de [`Visor::locales`].
    vistas: Vec<VistaEscena>,
    /// La malla del modelo de cada clase de recogible (índice de `Escenario::recogibles`) y su escala.
    recogibles: Vec<Rigido>,
    /// La de cada arma de los soldados (por su modelo), con la que se dibuja el recogible que sueltan.
    recogibles_arma: Vec<(u32, Rigido)>,
    /// Las mallas de la granada, la granada alemana y el cohete en vuelo, con su escala.
    proyectiles: [Rigido; 3],
    sky: Option<cielo::SkyMeshes>,
    /// Los relámpagos de la misión 2, nivel 3.
    tormenta: Option<cielo::Tormenta>,
    efectos: efectos::Efectos,
    /// El fundido a negro de `InitNewLife`, al empezar el nivel y cada vida.
    negro: fundido::FundidoVida,
    /// El fotograma de cada textura animada que tienen las mallas de los compartimentos
    /// (`Escenario::texturas`, en su orden).
    texturas: Vec<i32>,
    /// Los compartimentos van en alambre (el truco `CHEAT_WIREFRAME`): sus mallas no tienen texturas
    /// que animar.
    alambre: bool,
    /// Los colores de las paredes quemadas por las explosiones.
    quemaduras: quemadura::Quemaduras,
    /// En un mapa de partida, el nombre del personaje de cada jugador (`Match_CharacterName`).
    nombres: Vec<String>,
    /// Dónde estaba y cómo estaba girado cada objeto del escenario al empezar el último paso, para
    /// dibujarlo a medio camino entre ese paso y el actual (como los personajes). Se vacía al
    /// cambiar de mundo.
    objetos_antes: Vec<(sim::entidad::Handle, sim::fijo::Vec3Fx, [Angulo; 3])>,
}

impl Escena {
    /// Lo que han hecho los cuerpos de los jugadores en el último paso.
    fn sync_cuerpos(&mut self, gpu: &mut render::Gpu) {
        let n = &self.nivel;
        self.cuerpos
            .sync(gpu, &n.bsd, &n.tablas2p, &self.escenario, &self.mundo);
    }

    /// Rehace la malla de los compartimentos cuyas texturas animadas han cambiado de fotograma en
    /// la simulación (`TexAnim_ApplyFrame`).
    fn sync_texturas(&mut self, gpu: &mut render::Gpu) {
        let ahora = &self.mundo.guiones.texturas;
        let mut zonas = Vec::new();
        for (k, d) in self.escenario.texturas.iter().enumerate() {
            let f = ahora.get(k).map_or(0, |t| t[0]);
            if self.texturas.get(k).is_some_and(|&v| v != f) {
                self.texturas[k] = f;
                if !zonas.contains(&d.zona) {
                    zonas.push(d.zona);
                }
            }
        }
        self.rehacer(gpu, zonas);
    }

    /// Quema las paredes a las que alcanza la explosión nacida en este paso, vistas desde `camara` (la de la primera
    /// vista: `Scene_Draw` borra `g_DynLightOn` tras dibujarla).
    fn quemar(&mut self, gpu: &mut render::Gpu, camara: &Camera) {
        if let Some((centro, radio2)) = self.efectos.quema(&self.mundo) {
            let q = &mut self.quemaduras;
            let zonas = q.quemar(&self.nivel.tsps, centro, radio2, camara);
            self.rehacer(gpu, zonas.into_iter().map(|z| z as u16).collect());
        }
    }

    /// Las paredes vuelven a su color.
    fn limpiar_quemaduras(&mut self, gpu: &mut render::Gpu) {
        let zonas = self.quemaduras.limpiar();
        self.rehacer(gpu, zonas.into_iter().map(|z| z as u16).collect());
    }

    /// Rehace la malla de los compartimentos `zonas` con sus texturas y colores de ahora.
    fn rehacer(&mut self, gpu: &mut render::Gpu, zonas: Vec<u16>) {
        if self.alambre {
            return;
        }
        for z in zonas {
            let (Some(tsp), Some(&mesh)) = (
                self.nivel.tsps.get(usize::from(z)),
                self.meshes.get(usize::from(z)),
            ) else {
                continue;
            };
            let fotogramas: Vec<Option<i32>> = self
                .escenario
                .texturas
                .iter()
                .zip(&self.texturas)
                .filter(|(d, _)| d.zona == z)
                .map(|(_, &f)| Some(f))
                .collect();
            let colores = self.quemaduras.colores(usize::from(z), tsp);
            gpu.update_mesh(
                mesh,
                &render::escena::tsp_mesh_con(tsp, colores, &fotogramas),
            );
        }
    }
}

/// Lo que tiene la vista de un jugador de este equipo.
#[derive(Default)]
struct VistaEscena {
    /// El arma en primera persona.
    arma: personajes::ArmaFp,
    /// Con varios jugadores, pasos desde que reapareció, mientras duran sus fundidos
    /// ([`hud::fundidos_reaparicion`]).
    reaparicion: Option<u8>,
    /// Las líneas de su marcador mientras se enseña (`Player_ShowScore`), que se escriben al enseñarlo, y
    /// si lo enseñaba la simulación en el último paso.
    marcador: Vec<String>,
    marcador_sim: bool,
}

/// Lo que mira la vista de un jugador en un paso.
#[derive(Clone, Copy, Default)]
struct PasoVista {
    /// La simulación enseña su marcador (muerto).
    marcador: bool,
    muerto: bool,
    /// Ha vuelto a la vida en este paso, con más jugadores en la partida.
    vuelve: bool,
    /// Ha muerto alguien en este paso.
    muere: bool,
    /// La partida: si tiene límite de tiempo, si ha acabado y por qué paso va.
    con_tiempo: bool,
    acabada: bool,
    paso: u32,
}

impl VistaEscena {
    /// Un paso de su marcador, con las líneas que tendría ahora, y de sus fundidos.
    ///
    /// El marcador lo enseña la simulación al morir y lo quita al volver o al acabar. Enseñado, se vuelve a
    /// escribir al morir otro y, con límite de tiempo, cada 256 pasos, o 32 muerto (`Player_StartDeath`,
    /// `Player_Update` y `Player_UpdateDead` de LEVEL2P). Los fundidos son los de reaparecer
    /// (`Player_UpdateDead`).
    fn paso(&mut self, p: PasoVista, lineas: &[String]) {
        if p.marcador != self.marcador_sim {
            self.marcador_sim = p.marcador;
            self.marcador = if p.marcador {
                lineas.to_vec()
            } else {
                Vec::new()
            };
        } else if !self.marcador.is_empty() {
            let cada = if p.muerto { 0x1F } else { 0xFF };
            if p.muere || (p.con_tiempo && p.paso & cada == 0) {
                self.marcador = lineas.to_vec();
            }
        }
        if p.acabada {
            self.marcador.clear();
        }
        // El original crea los fundidos en el paso en que el muerto pide volver, que aún se ve desde su cuerpo; el
        // sitio nuevo se ve por primera vez con el primer paso de negro ya dado (`Player_UpdateDead`,
        // `Level_Respawn` tras `MainLoop`). Aquí el paso en que vuelve ya se ve desde el sitio nuevo.
        self.reaparicion = if p.vuelve {
            Some(1)
        } else {
            self.reaparicion
                .map(|n| n + 1)
                .filter(|&n| n <= hud::FIN_REAPARICION)
        };
    }

    /// SELECT con la partida en marcha: enseña o quita el marcador (`Player_ShowScore`, `Player_HideScore`);
    /// muerto, nada.
    fn select(&mut self, muerto: bool, lineas: Vec<String>) {
        if muerto {
            return;
        }
        self.marcador = if self.marcador.is_empty() {
            lineas
        } else {
            Vec::new()
        };
    }
}

/// Un jugador de este equipo y su cámara: la del último paso y la de antes.
#[derive(Clone, Copy)]
struct Local {
    jugador: usize,
    prev: Camera,
    camera: Camera,
}

impl Local {
    fn new(jugador: usize) -> Self {
        Self {
            jugador,
            prev: Camera::default(),
            camera: Camera::default(),
        }
    }

    /// La cámara en `mundo`, sin camino desde la de antes.
    fn saltar(&mut self, mundo: &Mundo) {
        if let Some(c) = camara(mundo, self.jugador, (0, 0)) {
            self.camera = c;
            self.prev = c;
        }
    }

    /// La cámara tras un paso, con los `giro` de [`camara`]; sin camino si el jugador aparece en otro sitio.
    fn seguir(&mut self, mundo: &Mundo, giro: (i32, i32)) {
        if let Some(c) = camara(mundo, self.jugador, giro) {
            self.camera = c;
            if mundo.jugadores[self.jugador].aparece {
                self.prev = c;
            }
        }
    }

    /// La cámara a `alpha` del último paso.
    fn vista(&self, alpha: f32) -> Camera {
        let (a, b) = (&self.prev, &self.camera);
        // Con la cabeza del cuerpo, que mira también hacia arriba y de lado, los tres ángulos no llevan de una vista a
        // otra: la mirada y la vertical, por separado.
        if a.roll != 0.0 || b.roll != 0.0 {
            let entre = |x: Vec3, y: Vec3| x.lerp(y, alpha).try_normalize().unwrap_or(y);
            let d = entre(a.forward(), b.forward());
            let mut c = Camera {
                pos: a.pos.lerp(b.pos, alpha),
                yaw: d.x.atan2(d.z),
                pitch: (-d.y).atan2(d.x.hypot(d.z)),
                escala: a.escala + (b.escala - a.escala) * alpha,
                roll: 0.0,
                ..*b
            };
            c.roll = c.roll_to(entre(a.down(), b.down()));
            return c;
        }
        Camera {
            pos: a.pos.lerp(b.pos, alpha),
            yaw: (a.yaw + (b.yaw - a.yaw) * alpha).rem_euclid(TAU),
            pitch: a.pitch + (b.pitch - a.pitch) * alpha,
            roll: a.roll + ((b.roll - a.roll + PI).rem_euclid(TAU) - PI) * alpha,
            ..*b
        }
    }
}

/// Los que oyen los sonidos ([`sonido::Sonidos::paso`]).
fn oyentes(locales: &[Local]) -> Vec<(usize, Camera)> {
    locales.iter().map(|l| (l.jugador, l.camera)).collect()
}

/// El comando de cada jugador de la partida con las `entradas` de los de este equipo. Tras una partida en red
/// el propio puede no ser el 0: los demás se quedan quietos.
fn de_la_partida(locales: &[Local], entradas: &[Comando]) -> Vec<Comando> {
    let mut out = Vec::new();
    for (l, &c) in locales.iter().zip(entradas) {
        if out.len() <= l.jugador {
            out.resize(l.jugador + 1, Comando::default());
        }
        out[l.jugador] = c;
    }
    out
}

/// Qué jugadores de la partida lleva este equipo sin red: los dos en un mapa de partida a dos, en la
/// pantalla partida; si no, el primero.
fn locales_de(mapa_de_partida: bool, jugadores: u8) -> &'static [usize] {
    if mapa_de_partida && jugadores == 2 {
        &[0, 1]
    } else {
        &[0]
    }
}

/// Qué se hace con los comandos de la sesión.
enum Modo {
    /// Salen de la entrada y no se guardan.
    Libre,
    /// Salen de la entrada y se guardan en la grabación.
    Grabando,
    /// Salen de la grabación, desde el paso `siguiente`.
    Reproduciendo { siguiente: usize },
    /// La entrada va al servidor y los comandos de cada paso, de todos, llegan de él; con `grabar`, se
    /// guardan en la grabación (que empieza con la partida que trae la bienvenida).
    Red { grabar: bool },
}

/// La partida en red.
struct Red {
    conexion: Conexion,
    cliente: net::Cliente,
    abierta: bool,
}

/// La sesión en curso: su grabación y, si se pide, su traza.
struct Sesion {
    modo: Modo,
    grabacion: Grabacion,
    traza: Option<Traza>,
}

/// Lo que ocupa la pantalla.
enum Pantalla {
    /// El nivel en curso.
    Nivel,
    /// La imagen del juego que se apaga antes de la de fin (`Screen_FadeOut(0x200, 0xF0, 5, 1, 0, 0)`):
    /// los VSync que lleva y la imagen de fin que sigue (ruta y color de su barra).
    Apagando {
        vsync: u16,
        fin: Option<(String, [u8; 3])>,
    },
    /// La imagen de fin de nivel, los pasos que le quedan y el color de la barra de carga; al acabar,
    /// el nivel siguiente.
    Fin { pasos: u16, color: [u8; 3] },
    /// Un vídeo; al acabar, el nivel o la shell.
    Video(Box<video::Video>),
    /// Los menús.
    Shell,
    /// Una imagen fija de carga de la shell y lo que viene al acabar.
    Fija(Box<fija::Fija>, Tras),
}

/// Lo que sigue a una imagen fija de la shell.
enum Tras {
    /// Los menús (tras el aviso legal).
    Shell,
    /// El nivel con la munición de lo lanzado (tras la de misión nueva o fase siguiente).
    Nivel(Box<Arranque>, Option<Vec<i16>>),
    /// La shell al volver de un nivel, con el resultado si se ganó.
    Volver(Option<game::partida::ResultadoNivel>),
}

/// Pasos que se ve la imagen de fin de nivel (en el original, lo que tarda en cargarse el siguiente).
const PASOS_FIN: u16 = 90;

/// VSync (dos por paso) que dura `Screen_FadeOut(0x200, 0xF0, 5, 1, 0, 0)`: dos quieta y luego la
/// imagen baja de 0x80 a 0 de 5 en 5, hasta el negro.
const VSYNC_APAGADO: u16 = 2 + 0x80 / 5 + 1;

/// El brillo de la imagen del juego en el VSync `vsync` de `Screen_FadeOut` (0x80, tal cual), con
/// `alpha` del paso siguiente.
fn brillo_apagado(vsync: u16, alpha: f32) -> u8 {
    let n = i32::from(vsync) + (alpha * 2.0).clamp(0.0, 1.0) as i32;
    if n < 2 {
        0x80
    } else {
        (0x80 - 5 * (n - 1)).max(0) as u8
    }
}

pub struct Visor {
    window: Window,
    renderer: Renderer,
    disc: Disc<Fuente>,
    ids: Vec<String>,
    escena: Option<Escena>,
    sesion: Sesion,
    /// El arranque de la línea de órdenes (o de la dirección), del que salen los niveles que lanza la shell.
    base: Arranque,
    red: Option<Red>,
    /// Los jugadores de este equipo, con una vista cada uno: el 0 (o la plaza que da el servidor) o, en la
    /// pantalla partida, los dos.
    locales: Vec<Local>,
    /// La partida empezó en red: aunque luego se siga en local, el propio sigue siendo uno.
    de_red: bool,
    /// De quién es cada mando en la pantalla partida.
    reparto: reparto::Reparto,
    /// `bot`: los jugadores de este equipo juegan solos, con comandos al azar (pruebas).
    bots: Option<[sim::bot::Bot; 2]>,
    /// Lo que queda del movimiento del ratón por debajo de una unidad de ángulo.
    raton: (f64, f64),
    /// La vibración del mando de cada jugador de este equipo.
    vibradores: vibracion::Vibradores,
    fog: bool,
    sonidos: sonido::Sonidos,
    /// Lo que ocupa la pantalla: el nivel o una pantalla sin mundo.
    pantalla: Pantalla,
    /// El menú de pausa abierto (Esc, P o, fuera de red, al perder el foco). Con un jugador fuera de
    /// red la partida se para; en red el panel solo se superpone.
    pausa: Option<pausa::Pausa>,
    /// La ventana perdió el foco y no lo ha recuperado: fuera de red, la pausa se abre en cuanto se
    /// pueda (no la hay en la consola, que no pierde el foco; ver `docs/divergencias.md`).
    ausente: bool,
    /// La shell, si se arrancó en ella (sin nivel, reproducción, servidor ni vídeo pedidos): tras cada
    /// nivel se vuelve a ella.
    shell: Option<shell::ShellApp>,
    /// `--desarrollo`: las herramientas de desarrollo también en la partida que lanza la shell (ver
    /// [`Self::herramientas`]).
    desarrollo: bool,
    /// El resultado del nivel ganado, mientras se ve la pantalla de fin.
    ganado: Option<game::partida::ResultadoNivel>,
    /// El último paso de la aplicación no avanzó el mundo (pausa, o en red sin pasos que llegaran):
    /// no hay nada entre lo que interpolar y se dibuja el estado del último paso.
    quieto: bool,
    #[cfg(not(target_arch = "wasm32"))]
    captura: Option<String>,
}

async fn abrir_disco() -> Result<Disc<Fuente>, String> {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(url) = platform::arg("disco").filter(|u| !u.is_empty()) {
            let bytes = platform::web::fetch_disc(&url).await?;
            return Disc::open(bytes).map_err(|e| format!("{url}: {e}"));
        }
        loop {
            let bytes = platform::web::pick_disc().await?;
            match Disc::open(bytes) {
                Ok(d) => return Ok(d),
                Err(e) => platform::web::set_disc_status(&format!(
                    "No es una imagen del disco: {e}. Elige el .bin o el .iso."
                )),
            }
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = platform::arg("disco")
            .filter(|p| !p.is_empty())
            .or_else(|| std::env::var("OPENPATTERSON_DISC").ok())
            .ok_or("falta la imagen del disco: --disco <imagen.cue> u OPENPATTERSON_DISC")?;
        disc::open_path(std::path::Path::new(&path)).map_err(|e| format!("{path}: {e}"))
    }
}

/// La grabación de `--reproducir`: en escritorio, un archivo; en web, una dirección.
async fn leer_grabacion(donde: &str) -> Result<Grabacion, String> {
    #[cfg(target_arch = "wasm32")]
    let bytes = {
        use std::io::Read;
        let mut js = platform::web::fetch_disc(donde).await?;
        let mut v = Vec::new();
        js.read_to_end(&mut v).map_err(|e| e.to_string())?;
        v
    };
    #[cfg(not(target_arch = "wasm32"))]
    let bytes = std::fs::read(donde).map_err(|e| e.to_string())?;
    Grabacion::from_bytes(&bytes)
}

/// `x,y,z,guiñada,cabeceo` (ángulos en grados) en unidades del mundo y de 4096 por vuelta.
fn parse_vista(s: &str) -> Option<[i32; 5]> {
    let v: Vec<f64> = s
        .split(',')
        .map(|x| x.trim().parse().ok())
        .collect::<Option<_>>()?;
    let [x, y, z, yaw, pitch] = v.as_slice() else {
        return None;
    };
    let ang = |g: f64| (g * 4096.0 / 360.0).round() as i32;
    Some([
        x.round() as i32,
        y.round() as i32,
        z.round() as i32,
        ang(*yaw),
        ang(*pitch),
    ])
}

/// `botones` (para capturas de la shell): los pasos en que se pulsa cada botón del mando 1, como `45:abajo,60:x`; cada
/// uno, dos pasos. Lo que no se entiende se deja.
#[cfg(not(target_arch = "wasm32"))]
fn botones_de_captura(texto: &str) -> Vec<(u32, u16)> {
    use game::shell::flujo::pad;
    texto
        .split(',')
        .filter_map(|t| {
            let (paso, b) = t.trim().split_once(':')?;
            let b = match b {
                "arriba" => pad::ARRIBA,
                "abajo" => pad::ABAJO,
                "izquierda" => pad::IZQUIERDA,
                "derecha" => pad::DERECHA,
                "x" => pad::CRUZ,
                "triangulo" => pad::TRIANGULO,
                "start" => pad::START,
                _ => return None,
            };
            Some((paso.parse().ok()?, b))
        })
        .collect()
}

/// Lo que hay en los quince bloques de las partidas guardadas.
fn leer_tarjeta() -> Vec<game::shell::tarjeta::Bloque> {
    use game::shell::tarjeta::{BLOQUES, Bloque, archivo};
    (0..BLOQUES)
        .map(|b| match platform::almacen::leer(&archivo(b)) {
            Ok(Some(d)) => Bloque::Datos(d),
            Ok(None) => Bloque::Libre,
            Err(e) => {
                log::warn!("partida ilegible: {e}");
                Bloque::Ilegible
            }
        })
        .collect()
}

/// Guarda una captura en PNG.
#[cfg(not(target_arch = "wasm32"))]
fn guardar_png(path: &str, img: &render::Image) {
    let res = std::fs::File::create(path)
        .map_err(|e| e.to_string())
        .and_then(|f| {
            let mut enc = png::Encoder::new(std::io::BufWriter::new(f), img.width, img.height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()
                .and_then(|mut w| w.write_image_data(&img.rgba))
                .map_err(|e| e.to_string())
        });
    match res {
        Ok(()) => log::info!("captura: {path}"),
        Err(e) => log::error!("no se pudo guardar {path}: {e}"),
    }
}

/// El tramado del dibujo, por el parámetro `tramado` (`no`, `suave` o `ps1`): sin él, el color completo.
fn tramado() -> render::Tramado {
    let Some(s) = platform::arg("tramado") else {
        return Default::default();
    };
    render::Tramado::de_nombre(&s).unwrap_or_else(|| {
        log::warn!("tramado «{s}»: no es no, suave ni ps1; se dibuja sin él");
        Default::default()
    })
}

/// Si el mando es digital (`mando=digital` en la línea de órdenes o en la dirección): LEVEL carga entonces el
/// esquema 5 (`PlayerApplyOptions`, player.c:346-377).
fn mando_digital() -> bool {
    platform::arg("mando").as_deref() == Some("digital")
}

/// El arranque de un nivel lanzado desde la shell (`Shell_Exit` y lo que LEVEL lee de `g_GameOpts`): el de `base`
/// (la línea de órdenes) en el nivel `l`, con los trucos encendidos en la shell (`cheatsOn`, `SecretMenu`) además de
/// los de `base`, la salud de cada vida con el código de medalla y las opciones del mando de cada jugador
/// (`PlayerApplyOptions`: el esquema, el 5 con el mando digital, la vista del revés, FAST AIM, ZOOM AIM y la ayuda
/// al apuntar).
fn arranque_de_shell(
    base: &Arranque,
    p: &game::shell::progreso::Progreso,
    l: &game::shell::progreso::Lanzado,
    digital: bool,
) -> Arranque {
    Arranque {
        nivel: l.id(),
        partida: sim::OpcionesPartida {
            trucos: base.partida.trucos | p.trucos_activos,
            salud: p.salud_vida(l),
            mandos: p
                .mandos
                .iter()
                .take(usize::from(base.jugadores))
                .map(|m| m.opciones(digital))
                .collect(),
            ..base.partida.clone()
        },
        ..base.clone()
    }
}

/// El arranque de la partida a dos `d` de la shell (`Shell_Exit` con `LAUNCH_MULTI` y lo que LEVEL2P lee de las
/// `g_Mult*`): el de `base` en su nivel con dos jugadores, el límite, las armas y los personajes elegidos, y los trucos
/// y las opciones del mando de cada uno como en [`arranque_de_shell`]. El código de medalla no cuenta en LEVEL2P.
fn arranque_de_dos(
    base: &Arranque,
    p: &game::shell::progreso::Progreso,
    d: &game::shell::dos::PartidaDos,
    digital: bool,
) -> Arranque {
    Arranque {
        nivel: d.id(),
        jugadores: 2,
        partida: sim::OpcionesPartida {
            limite: Some(d.limite),
            armas: d.armas,
            personajes: d.personajes,
            trucos: base.partida.trucos | p.trucos_activos,
            salud: None,
            mandos: p.mandos.iter().map(|m| m.opciones(digital)).collect(),
        },
        ..base.clone()
    }
}

/// Los jugadores de `--jugadores` en el nivel `nivel`: 2 solo en los mapas de partida (`12_n`), los únicos
/// de LEVEL2P.
fn jugadores_locales(nivel: &str, pedidos: Option<&str>) -> u8 {
    match pedidos.and_then(|s| s.parse().ok()) {
        Some(2) if nivel.starts_with("12_") => 2,
        None | Some(1) => 1,
        Some(n) => {
            log::warn!("{n} jugadores en {nivel}: solo hay dos, en los mapas 12_n; juega uno");
            1
        }
    }
}

/// El arranque de los parámetros de la línea de órdenes (o de la dirección).
fn arranque_de_parametros() -> Arranque {
    let nivel = platform::arg("nivel")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "1_1".into());
    let jugadores = jugadores_locales(&nivel, platform::arg("jugadores").as_deref());
    let mut partida = opciones_partida();
    // Con el mando digital, los jugadores de este equipo con el esquema 5 y lo demás de serie.
    if mando_digital() {
        let m = game::shell::progreso::MandoJugador::default().opciones(true);
        partida.mandos = vec![m; usize::from(jugadores)];
    }
    Arranque {
        nivel,
        semilla: platform::arg("semilla")
            .and_then(|s| s.parse().ok())
            .unwrap_or(1),
        jugadores,
        animacion: platform::arg("animacion").and_then(|a| a.parse().ok()),
        vista: platform::arg("vista").as_deref().and_then(parse_vista),
        partida,
    }
}

/// Las opciones de la partida entre jugadores de la línea de órdenes (o de la dirección):
/// `limite` (0 a 7, la opción de límites de la shell), `armas` (0 a 4), `personajes` (`1,0`) y
/// `soltar` (el truco de los potenciadores que suelta un jugador), y los trucos: `trucos` (los bits de
/// `CHEAT_*`, en decimal o con `0x`) y `municion` (el de munición).
fn opciones_partida() -> sim::OpcionesPartida {
    let mut o = sim::OpcionesPartida {
        limite: platform::arg("limite").and_then(|s| s.parse().ok()),
        ..Default::default()
    };
    if let Some(a) = platform::arg("armas").and_then(|s| s.parse().ok()) {
        o.armas = a;
    }
    if let Some(p) = platform::arg("personajes") {
        for (k, v) in p.split(',').take(2).enumerate() {
            if let Ok(v) = v.trim().parse() {
                o.personajes[k] = v;
            }
        }
    }
    if platform::arg("soltar").is_some() {
        o.trucos |= sim::grabacion::truco::SOLTAR;
    }
    if platform::arg("municion").is_some() {
        o.trucos |= sim::grabacion::truco::MUNICION;
    }
    if let Some(t) = platform::arg("trucos").as_deref().and_then(numero_trucos) {
        o.trucos |= t;
    }
    o
}

/// Los trucos de `--trucos`: un número en decimal o en hexadecimal con `0x`.
fn numero_trucos(s: &str) -> Option<u32> {
    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(h) => u32::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    }
}

/// La cámara en el ojo del jugador `yo`, con los giros `giro` (guiñada, cabeceo; los del ratón que aún
/// no han entrado en el mundo, en red) sumados. Mira a un punto 200 por delante y 2 por debajo del ojo,
/// subido o bajado según el cabeceo (`Camera_ResetOffsets`: lookHeight −238 con el ojo a −240;
/// `Player_AimCamera`): con el cabeceo a 0, la vista baja 0,57°. Con el zum de apuntar. `None` si el
/// jugador no existe.
fn camara(m: &Mundo, yo: usize, giro: (i32, i32)) -> Option<Camera> {
    let (e, j) = (m.entidad_jugador(yo)?, m.jugadores.get(yo)?);
    let fov = render::TAN_HALF_FOV_Y * sim::armas::ZOOM_NORMAL as f32 / j.armas.zoom.max(1) as f32;
    // La cámara de la muerte (`CAM_ANIM`): el ojo, lo que mira y el punto de al lado, que salen de
    // su animación (el temblor ya va en la mirada y el punto de al lado). Abajo en la pantalla queda
    // la mirada × la dirección al punto de al lado (`Camera_BuildMatrix`).
    // En el paso de `Player_Die`, la vista aún es la de primera persona.
    if let Some(c) = j.camara.as_ref().filter(|c| c.animada) {
        return Some(camara_de_puntos(
            c.vista_ojo,
            c.vista_mira,
            c.vista_lado,
            fov,
        ));
    }
    // La de LEVEL2P (`CAM_BODY`): desde la cabeza de su cuerpo.
    if let Some([ojo, mira, lado]) = j.partida.visible.as_ref().and_then(|v| v.vista) {
        return Some(camara_de_puntos(ojo, mira, lado, fov));
    }
    let [x, y, z] = e.pos.to_f32();
    // En una ametralladora fija, el ojo a su altura y mirando a la altura que mueve el cabeceo, a 200
    // en planta (`FixedGun_Update`), sin el giro del ratón por dibujar.
    if let Some(subida) = j.mira_montado() {
        return Some(Camera {
            pos: Vec3::new(x, y + j.ojo as f32 + f32::from(j.temblor), z),
            yaw: e.rot[1].radianes(),
            pitch: (subida as f32).atan2(sim::arma_fija::MIRA_LEJOS as f32),
            tan_half_fov_y: fov,
            roll: 0.0,
            escala: 1.0,
        });
    }
    let cabeceo = Angulo(
        j.cabeceo
            .0
            .saturating_add(giro.1)
            .clamp(-sim::jugador::CABECEO_MAX, sim::jugador::CABECEO_MAX),
    );
    let subida = 200.0 * cabeceo.radianes().tan() - 2.0;
    Some(Camera {
        // El temblor sube y baja el ojo y lo que mira a la vez (`Camera_Update`).
        pos: Vec3::new(x, y + j.ojo as f32 + f32::from(j.temblor), z),
        yaw: e.rot[1].envuelto(giro.0).radianes(),
        pitch: subida.atan2(200.0),
        // El zum es la distancia de proyección (`SetGeomScreen(zoom)`, 0x190 sin apuntar).
        tan_half_fov_y: fov,
        roll: 0.0,
        escala: 1.0,
    })
}

/// La cámara que mira desde `ojo` hacia `mira` con el punto `lado` al lado (en unidades), como la cámara de la
/// muerte (`CAM_ANIM`): abajo en la pantalla queda la mirada × la dirección al punto de al lado, y la derecha y la
/// vertical encogen lo que en `Camera_BuildMatrix` ([`sim::camara::matriz_vista`]).
pub fn camara_de_puntos(ojo: [i32; 3], mira: [i32; 3], lado: [i32; 3], fov: f32) -> Camera {
    // La matriz del original: su mirada y su vertical dan la orientación, y lo que encogen la derecha y la
    // vertical, la escala.
    let vista = sim::camara::matriz_vista(ojo, mira, lado);
    let fila = |k: usize| Vec3::from_array(vista.m[k].map(|c| c as f32)).normalize_or_zero();
    let (d, abajo) = (fila(2), fila(1));
    let mut cam = Camera {
        pos: Vec3::from_array(ojo.map(|v| v as f32)),
        yaw: d.x.atan2(d.z),
        pitch: (-d.y).atan2(d.x.hypot(d.z)),
        tan_half_fov_y: fov,
        roll: 0.0,
        escala: vista.escala(),
    };
    if abajo != Vec3::ZERO {
        cam.roll = cam.roll_to(abajo);
    }
    cam
}

/// `g_TspNearZ` con el jugador `j`: 250 de pie y 300 agachado (en la misión 5, nivel 4, no cambia), y
/// lo que ha subido el zum de la mira (`zoomStep` por paso, lo mismo que el zum).
fn tsp_near_z(j: &sim::jugador::Jugador, esc: &Escenario) -> u16 {
    let base = if j.agachado && !(esc.mision == 5 && esc.nivel == 4) {
        300
    } else {
        250
    };
    (base + (j.armas.zoom - sim::armas::ZOOM_NORMAL).max(0)).clamp(0, 0xFFFF) as u16
}

/// La distancia de visión de la cámara (`Camera_Init`: `CameraCtl.viewDist`): la de la escena (`SceneDef.viewDist`),
/// o 4500 si no la da.
pub fn distancia_vision(view_dist: i32) -> i32 {
    if view_dist <= 0 { 0x1194 } else { view_dist }
}

/// Si una esfera de límites (centro en el mundo y radio) puede verse por distancia
/// (`Obj_BoundsInView`): la esquina más cercana de su caja no pasa de la distancia de visión de la
/// escena (`SceneDef.viewDist`, 4500 si no la da) en la profundidad SZ del GTE, que es el doble de la
/// distancia a lo largo de la mirada. Los bordes de la pantalla y el plano cercano los recorta la GPU.
fn vista_lejos(camera: &Camera, view_dist: i32) -> impl Fn(Vec3, f32) -> bool + use<> {
    let lejos = distancia_vision(view_dist) as f32;
    let (eye, f) = (camera.pos, camera.forward());
    let ancho = f.abs().element_sum();
    move |centro: Vec3, radio: f32| 2.0 * ((centro - eye).dot(f) - radio * ancho) <= lejos
}

/// Los modelos de la granada, la granada alemana (`Player_ThrowGrenade`: MODEL_GRENADE,
/// MODEL_GERMAN_GRENADE) y el cohete (`Rocket_Create`).
const MODELOS_PROYECTIL: [u32; 3] = [0x55A5_1DAB, 0x6128_2777, sim::proyectil::MODELO_COHETE];

/// El giro con que se ve una granada (`Projectile_Draw`: `Matrix_FromPosRotScale` con su `spin`), a
/// `alpha` del paso: el del paso anterior es el de ahora menos lo que ha girado (`spinVel`).
fn giro_granada(p: &sim::proyectil::Proyectil, alpha: f32) -> [i16; 3] {
    let g = &p.granada;
    std::array::from_fn(|k| {
        let atras = f64::from(g.giro_vel[k]) * f64::from(1.0 - alpha);
        ((f64::from(g.giro[k]) - atras) as i64 >> 16) as i16 & 0xFFF
    })
}

/// El punto a `alpha` del camino de `a` a `b`, en unidades.
fn entre(a: sim::fijo::Vec3Fx, b: sim::fijo::Vec3Fx, alpha: f32) -> Vec3 {
    Vec3::from(a.to_f32()).lerp(Vec3::from(b.to_f32()), alpha)
}

/// El ángulo a `alpha` del camino corto de `a` a `b`, en unidades de 4096 por vuelta.
fn giro_entre(a: Angulo, b: Angulo, alpha: f32) -> i16 {
    let (a, b) = (a.unidades(), b.unidades());
    let d = (b - a + 2048).rem_euclid(4096) - 2048;
    (a as f32 + d as f32 * alpha).round() as i32 as i16
}

/// `obj_matrix` con la posición en coma flotante: para lo que se dibuja entre dos pasos.
fn en_sitio(pos: Vec3, rot: [i16; 3], scale: [i32; 3]) -> Mat4 {
    Mat4::from_translation(pos) * render::escena::obj_matrix([0; 3], rot, scale)
}

/// El rumbo de una velocidad (`Vec_AnglesTo`): guiñada y cabeceo, en unidades de 4096 por vuelta.
fn rumbo(v: sim::fijo::Vec3Fx) -> [i16; 3] {
    let [x, y, z] = v.to_f32();
    let tau = std::f32::consts::TAU;
    let guinada = x.atan2(z) / tau * 4096.0;
    let cabeceo = -y.atan2(x.hypot(z)) / tau * 4096.0;
    [cabeceo as i16, guinada as i16, 0]
}

/// Escribe un archivo (escritorio) y lo anota en el registro.
#[cfg(not(target_arch = "wasm32"))]
fn escribir(path: &str, que: &str, bytes: &[u8]) {
    match std::fs::write(path, bytes) {
        Ok(()) => log::info!("{que}: {path}"),
        Err(e) => log::error!("no se pudo guardar {path}: {e}"),
    }
}

/// Los personajes de las entidades con modelo y animación de `mundo`; cuenta en `sin_malla` los que no
/// se pueden dibujar.
fn personajes_de(
    gpu: &mut render::Gpu,
    nivel: &Nivel,
    mundo: &Mundo,
    sin_malla: &mut usize,
) -> personajes::Personajes {
    let mut p = personajes::Personajes::default();
    for (h, e) in mundo.entidades.iter() {
        let Some(id) = e.modelo else {
            continue;
        };
        let enemigo = mundo.enemigo(h).is_some();
        let pose = match (&e.anim, mundo.enemigo(h)) {
            (_, Some(en)) => {
                let p = en.anim.pose;
                (p.anim.max(0) as u16, p.fotograma.max(0) as u16)
            }
            (Some(anim), None) => (anim.numero(), anim.fotograma),
            (None, None) => continue,
        };
        let Some(def) = nivel.bsd.obj_def(id) else {
            continue;
        };
        let pos = [e.pos.x, e.pos.y, e.pos.z].map(|c| c.entero() as i16);
        let rot = e.rot.map(|r| r.unidades() as i16);
        let model = render::escena::obj_matrix(pos, rot, def.scale);
        if !p.add(gpu, &nivel.bsd, def, h, (!enemigo).then_some(model), pose) {
            *sin_malla += 1;
        }
    }
    p
}

impl Visor {
    /// Carga el nivel de `arranque` y crea su partida.
    fn cargar(&mut self, arranque: &Arranque) {
        let id = arranque.nivel.as_str();
        let t0 = platform::time::Instant::now();
        let o = &arranque.partida;
        let nivel = match nivel::cargar_con(&mut self.disc, id, o) {
            Ok(n) => n,
            Err(e) => {
                log::error!("no se pudo cargar el nivel {id}: {e}");
                return;
            }
        };
        let mundo = game::partida::crear(&nivel, arranque);
        if !self.de_red {
            let locales = locales_de(nivel.partida, arranque.jugadores);
            self.locales = locales.iter().map(|&k| Local::new(k)).collect();
        }
        // Los demás jugadores llevan el personaje de su paridad.
        let nombres = (0..mundo.jugadores.len())
            .map(|k| nivel::nombre_personaje(&nivel.tablas2p, o.personajes, k))
            .collect();
        self.sonidos.nivel(&nivel);
        let escenario = game::escenario::escenario(&nivel);
        let gpu = self.renderer.gpu();
        if let Some(old) = self.escena.take() {
            for id in old
                .meshes
                .iter()
                .chain(&old.model_meshes)
                .copied()
                .chain(old.personajes.meshes())
                .chain(old.cuerpos.meshes())
                .chain(old.vistas.iter().filter_map(|v| v.arma.mesh()))
                .chain(old.sky.iter().flat_map(|s| s.meshes()))
                .chain(old.efectos.meshes())
            {
                gpu.free_mesh(id);
            }
        }
        gpu.upload_vram(0, 0, 1024, 512, &nivel.vram.data);
        let mut meshes = Vec::new();
        let mut tris = 0;
        // Con el truco de alambre, el borde de las caras del color de su plaza (`level_entry`, main_loop.c:982:
        // `g_TspDebugDraw`; `Compartment_Draw`); los objetos, como siempre.
        let alambre = arranque.truco(sim::grabacion::truco::ALAMBRE);
        for (k, tsp) in nivel.tsps.iter().enumerate() {
            let data = if alambre {
                render::escena::tsp_alambre(tsp, k)
            } else {
                render::escena::tsp_mesh(tsp)
            };
            tris += data.triangles();
            meshes.push(gpu.create_mesh(&data));
        }
        // Objetos del escenario: una malla por ObjDef. Los que tienen esqueleto son entidades de la
        // simulación.
        let mut por_def = std::collections::HashMap::new();
        let mut model_meshes = Vec::new();
        let mut objetos = Vec::new();
        let (mut sin_def, mut sin_malla) = (0, 0);
        for o in nivel.objetos() {
            let Some(def) = nivel.bsd.obj_def(o.def) else {
                sin_def += 1;
                continue;
            };
            if nivel::tiene_esqueleto(def) {
                continue;
            }
            let model = render::escena::obj_matrix(o.pos, o.rot, def.scale);
            let mesh = *por_def.entry(o.def).or_insert_with(|| {
                render::escena::objdef_mesh(def).map(|m| {
                    let id = gpu.create_mesh(&m);
                    model_meshes.push(id);
                    id
                })
            });
            let Some(mesh) = mesh else {
                sin_malla += 1;
                continue;
            };
            objetos.push((
                o.del_escenario.then_some(o.entidad),
                Draw { mesh, model },
                def.scale,
                personajes::limites_caja(def),
            ));
        }
        // Los recogibles y los proyectiles con modelo: rígidos.
        let mut rigido = |id: u32| {
            let def = nivel.bsd.obj_def(id)?;
            let mesh = *por_def.entry(def.id).or_insert_with(|| {
                render::escena::objdef_mesh(def).map(|m| {
                    let id = gpu.create_mesh(&m);
                    model_meshes.push(id);
                    id
                })
            });
            Some((mesh?, def.scale))
        };
        let recogibles = escenario
            .recogibles
            .iter()
            .map(|c| rigido(c.modelo?))
            .collect();
        // Con los modelos de lo que suelta un jugador con el truco de soltar.
        let recogibles_arma = escenario
            .armas_enemigo
            .iter()
            .map(|w| w.modelo)
            .chain(sim::partida::MODELOS_SUELTA)
            .map(|m| (m, rigido(m)))
            .collect();
        let proyectiles = MODELOS_PROYECTIL.map(&mut rigido);
        log::debug!(
            "modelos de granada, granada alemana y cohete: {:?}",
            proyectiles.map(|p| p.is_some())
        );
        let personajes = personajes_de(gpu, &nivel, &mundo, &mut sin_malla);
        let mut vistas = Vec::new();
        for l in &mut self.locales {
            l.camera = Camera::default();
            l.prev = l.camera;
            l.saltar(&mundo);
            let mut v = VistaEscena::default();
            v.arma.sync(gpu, &nivel.bsd, &escenario, &mundo, l.jugador);
            vistas.push(v);
        }
        let mut cuerpos = cuerpos::Cuerpos::new(gpu, &nivel);
        cuerpos.sync(gpu, &nivel.bsd, &nivel.tablas2p, &escenario, &mundo);
        log::info!(
            "objetos: {} rígidos, {} con esqueleto, {sin_malla} sin malla, {sin_def} sin ObjDef",
            objetos.len(),
            personajes.len()
        );
        let sky = cielo::SkyMeshes::new(gpu, &nivel.bsd.scene);
        let efectos = efectos::Efectos::new();
        let s = &nivel.bsd.scene;
        log::info!(
            "nivel {id}: {} compartimentos, {tris} triángulos, niebla {} ({:?}), fondo {:?}, cielo {:?}, en {:.0} ms",
            nivel.tsps.len(),
            s.fog_dist,
            if s.fog_gray != 0 { "gris" } else { "fondo" },
            s.back_color,
            s.sky_color,
            t0.elapsed().as_secs_f64() * 1000.0
        );
        if let Some(e) = mundo.entidad_jugador(0) {
            log::info!(
                "inicio: {:?}, guiñada {}",
                [e.pos.x.entero(), e.pos.y.entero(), e.pos.z.entero()],
                e.rot[1].unidades()
            );
        }
        let tormenta = cielo::Tormenta::new(escenario.mision, escenario.nivel);
        let negro = fundido::FundidoVida::al_empezar(mundo.jugadores.len());
        self.escena = Some(Escena {
            nivel,
            mundo,
            escenario,
            meshes,
            model_meshes,
            objetos,
            personajes,
            cuerpos,
            vistas,
            recogibles,
            recogibles_arma,
            proyectiles,
            sky,
            tormenta,
            efectos,
            negro,
            alambre,
            texturas: Vec::new(),
            quemaduras: quemadura::Quemaduras::default(),
            nombres,
            objetos_antes: Vec::new(),
        });
        if let Some(e) = &mut self.escena {
            e.texturas = vec![0; e.escenario.texturas.len()];
            e.sync_texturas(gpu);
            // Lo que suena al crear la partida (el sonido de entrada del último nivel).
            self.sonidos
                .paso(&e.nivel, &e.mundo, &oyentes(&self.locales));
        }
    }

    /// Si valen las herramientas de desarrollo, que el original no tiene: el modo vuelo (V), volver al
    /// inicio (Retroceso), la siguiente animación (M), cambiar de nivel (N, B) y la niebla (F). Sin la
    /// shell (con `nivel`, `reproducir`, `video` o en red) siempre; con ella, solo con `--desarrollo`.
    fn herramientas(&self) -> bool {
        self.shell.is_none() || self.desarrollo
    }

    fn cambiar_nivel(&mut self, delta: isize) {
        if self.ids.is_empty() {
            return;
        }
        // La campaña la lleva la shell: el resultado del nivel se apunta al que lanzó.
        if self.shell.is_some() {
            log::info!("con la shell el nivel lo elige la shell");
            return;
        }
        if self.red.is_some() {
            log::info!("en red el nivel lo pone el servidor");
            return;
        }
        let cur = self
            .escena
            .as_ref()
            .and_then(|e| self.ids.iter().position(|i| *i == e.nivel.id))
            .unwrap_or(0) as isize;
        let n = self.ids.len() as isize;
        let id = self.ids[(cur + delta).rem_euclid(n) as usize].clone();
        // La sesión es de un nivel: la grabación se guarda aquí y no sigue en el otro.
        self.terminar_sesion();
        let arranque = Arranque {
            nivel: id,
            vista: None,
            animacion: None,
            ..self.sesion.grabacion.arranque.clone()
        };
        self.sesion.grabacion = Grabacion::new(arranque.clone());
        self.cargar(&arranque);
    }

    /// Guarda lo que haya que guardar de la sesión y sigue sin grabar ni reproducir.
    fn terminar_sesion(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let grabar = platform::arg("grabar").filter(|p| !p.is_empty());
            if let (Modo::Grabando | Modo::Red { grabar: true }, Some(path)) =
                (&self.sesion.modo, grabar)
            {
                escribir(
                    &path,
                    &format!(
                        "grabación de {} pasos",
                        self.sesion.grabacion.comandos.len()
                    ),
                    &self.sesion.grabacion.to_bytes(),
                );
            }
            if let (Some(t), Some(path)) = (
                &self.sesion.traza,
                platform::arg("traza").filter(|p| !p.is_empty()),
            ) {
                escribir(&path, "traza", t.texto().as_bytes());
            }
        }
        if let Some(t) = &self.sesion.traza {
            log::info!("último paso: {}", t.ultima().unwrap_or("-"));
        }
        self.sesion.modo = Modo::Libre;
        self.sesion.traza = None;
    }

    /// El comando de cada jugador de este equipo: el primero, del teclado, el ratón y su mando; el otro, del
    /// suyo. Con uno solo, su mando es el primero conectado.
    fn comandos(&mut self, input: &Input) -> Vec<Comando> {
        let teclado = self.teclado(input);
        let plazas = self.plazas(input);
        // El esquema y la vista del revés de cada uno (los que carga `PlayerApplyOptions`).
        let esquemas = self.locales.iter().map(|l| {
            self.escena
                .as_ref()
                .and_then(|e| e.mundo.jugadores.get(l.jugador))
                .map_or(sim::mando::esquema(1, false), |j| j.mando.config())
        });
        comandos_de(teclado, input, plazas, esquemas)
    }

    /// La plaza del mando de cada jugador de este equipo.
    fn plazas(&self, input: &Input) -> [Option<usize>; 2] {
        reparto::plazas(self.reparto_en_dos(), input)
    }

    /// De quién es cada mando, en la pantalla partida.
    fn reparto_en_dos(&self) -> Option<&reparto::Reparto> {
        self.partida_en_dos().then_some(&self.reparto)
    }

    /// La pantalla va partida en dos mitades.
    fn partida_en_dos(&self) -> bool {
        self.locales.len() > 1
    }

    /// Un paso de la vibración de cada mando.
    fn vibrar(&mut self, input: &Input) {
        let plazas = self.plazas(input);
        platform::mando::motores(self.vibradores.paso(plazas));
    }

    /// Lo que piden el teclado y el ratón. Las acciones cuentan aunque se suelten antes del paso.
    fn teclado(&mut self, input: &Input) -> Comando {
        let mut c = Comando::default();
        let eje =
            |pos: Key, neg: Key| 127 * (i8::from(input.held(pos)) - i8::from(input.held(neg)));
        c.andar = eje(Key::KeyW, Key::KeyS);
        c.lateral = eje(Key::KeyD, Key::KeyA);
        c.girar = eje(Key::ArrowRight, Key::ArrowLeft);
        c.mirar = eje(Key::ArrowUp, Key::ArrowDown);
        for (k, a) in [
            (Key::Space, accion::SALTAR),
            (Key::KeyC, accion::AGACHARSE),
            (Key::ControlLeft, accion::AGACHARSE),
            (Key::ControlRight, accion::AGACHARSE),
            (Key::KeyV, accion::VOLAR),
            (Key::KeyE, accion::SUBIR),
            (Key::KeyQ, accion::BAJAR),
            (Key::ShiftLeft, accion::RAPIDO),
            (Key::ShiftRight, accion::RAPIDO),
            (Key::Backspace, accion::REINICIAR),
            (Key::KeyM, accion::SIGUIENTE_ANIMACION),
            (Key::KeyR, accion::USAR),
            (Key::Tab, accion::ENFUNDAR),
            (Key::KeyX, accion::APUNTAR),
            // `CTL_FREE_AIM`: con la mira movida, la vuelve al centro.
            (Key::KeyZ, accion::APUNTAR_LIBRE),
        ] {
            if input.held(k) || input.pressed(k) {
                c.acciones |= a;
            }
        }
        if !self.herramientas() {
            c.acciones &= !(accion::VOLAR | accion::REINICIAR | accion::SIGUIENTE_ANIMACION);
        }
        // Con el ratón capturado: el izquierdo dispara y el derecho apunta (el clic que lo captura no
        // dispara: aún no estaba capturado).
        if self.window.grabbed() {
            if input.button(MouseButton::Left) || input.clicked(MouseButton::Left) {
                c.acciones |= accion::DISPARAR;
            }
            if input.button(MouseButton::Right) || input.clicked(MouseButton::Right) {
                c.acciones |= accion::APUNTAR;
            }
            if input.button(MouseButton::Middle) || input.clicked(MouseButton::Middle) {
                c.acciones |= accion::APUNTAR_LIBRE;
            }
        }
        if self.window.grabbed() {
            let (dx, dy) = input.mouse_delta();
            // Mover el ratón hacia abajo baja la mirada.
            self.raton.0 += dx * MOUSE_ANGULO;
            self.raton.1 -= dy * MOUSE_ANGULO;
            let (g, p) = (self.raton.0.trunc(), self.raton.1.trunc());
            self.raton.0 -= g;
            self.raton.1 -= p;
            c.guinada = g as i32;
            c.cabeceo = p as i32;
        }
        c
    }

    /// Un paso de la simulación con los comandos `c` (uno por jugador), y lo que cambia en la GPU.
    fn avanzar(&mut self, c: &[Comando]) {
        let Some(e) = &mut self.escena else { return };
        self.quieto = false;
        e.objetos_antes = e
            .mundo
            .objetos
            .iter()
            .filter_map(|o| {
                let en = e.mundo.entidades.get(o.entidad)?;
                Some((o.entidad, en.pos, en.rot))
            })
            .collect();
        let antes = e
            .mundo
            .entidades
            .iter()
            .find_map(|(_, e)| e.anim.as_ref().map(|a| a.actual));
        let muertos =
            |m: &Mundo| -> Vec<bool> { m.jugadores.iter().map(|j| j.muerte > 0).collect() };
        let antes_muertos = muertos(&e.mundo);
        e.mundo.paso(&e.escenario, c);
        e.negro.paso();
        let ahora_muertos = muertos(&e.mundo);
        let muerto_antes = |k: usize| antes_muertos.get(k).copied().unwrap_or(false);
        let muere = (0..ahora_muertos.len()).any(|k| ahora_muertos[k] && !muerto_antes(k));
        let lineas = if e.escenario.partida.activa {
            marcador(e)
        } else {
            Vec::new()
        };
        for (n, (l, v)) in self.locales.iter().zip(&mut e.vistas).enumerate() {
            let Some(j) = e.mundo.jugadores.get(l.jugador) else {
                continue;
            };
            let muerto = j.muerte > 0;
            v.paso(
                PasoVista {
                    marcador: j.partida.marcador,
                    muerto,
                    vuelve: muerto_antes(l.jugador) && !muerto && e.mundo.jugadores.len() > 1,
                    muere,
                    con_tiempo: e.mundo.partida.limite_tiempo != -1,
                    acabada: e.mundo.partida.acabada,
                    paso: e.mundo.paso,
                },
                &lineas,
            );
            if let Some(q) = j.vibracion {
                self.vibradores.pedir(n, q);
            }
        }
        if let Some(t) = &mut self.sesion.traza {
            t.anotar(&e.mundo);
        }
        if let Some(r) = &mut self.red {
            if e.mundo.paso % net::protocolo::PASOS_POR_HUELLA == 0 {
                r.cliente.huella(e.mundo.paso, e.mundo.huella());
            }
            if let Modo::Red { grabar: true } = self.sesion.modo {
                self.sesion.grabacion.comandos.push(c.to_vec());
            }
        }
        let ahora = e.mundo.entidades.iter().find_map(|(_, e)| e.anim.as_ref());
        if let Some(a) = ahora.filter(|a| Some(a.actual) != antes) {
            log::info!(
                "animación {} de {} (el primero: número {})",
                a.actual + 1,
                a.animaciones.len(),
                a.numero()
            );
        }
        e.efectos.paso(&e.mundo);
        let gpu = self.renderer.gpu();
        e.personajes.sync(gpu, &e.nivel.bsd, &e.escenario, &e.mundo);
        e.sync_texturas(gpu);
        for (l, v) in self.locales.iter().zip(&mut e.vistas) {
            v.arma
                .sync(gpu, &e.nivel.bsd, &e.escenario, &e.mundo, l.jugador);
        }
        if let Some(s) = &mut e.sky {
            s.tick(gpu);
        }
        // El trueno, desde el jugador (`Sound_Play(0, SND0_THUNDER, g_pPlayerObj, 0x8000, 0, 0x8000,
        // 0x199A, …)`).
        if let Some(t) = &mut e.tormenta
            && t.tick()
            && let Some(j) = e.mundo.jugadores.first()
            && let Some(en) = e.mundo.entidades.get(j.entidad)
        {
            self.sonidos.pedir(
                sim::sonido::Sonido::new(
                    0,
                    sim::sonido::snd0::TRUENO,
                    Some(j.entidad),
                    en.pos,
                    0x8000,
                )
                .tono(0x8000, 0x199A),
            );
        }
        let giro = self.red.as_ref().map_or((0, 0), |r| r.cliente.prediccion());
        for l in &mut self.locales {
            l.seguir(&e.mundo, giro);
        }
        if let Some(l) = self.locales.first() {
            e.quemar(self.renderer.gpu(), &l.camera);
        }
        e.cuerpos.aparecen(&e.mundo);
        self.sonidos
            .paso(&e.nivel, &e.mundo, &oyentes(&self.locales));
        // El guion pide la música (`Level_SetState(1)`): una vez por nivel.
        if e.mundo.guiones.musica && !self.sonidos.con_musica && !self.sonidos.reanudar() {
            match nivel::musica(&mut self.disc, &e.nivel.id) {
                Ok(pcm) => {
                    log::info!(
                        "música de {}: {:.0} s",
                        e.nivel.id,
                        pcm.len() as f64 / 22_050.0
                    );
                    self.sonidos.musica(pcm);
                }
                Err(err) => {
                    log::warn!("sin música: {err}");
                    self.sonidos.con_musica = true;
                }
            }
        }
        self.pasar_si_ganado();
        self.vida_nueva_si_muerto();
    }

    /// Con el nivel ganado (`LVL_WON`), el siguiente de la campaña, con los mismos jugadores y sin cortar la
    /// sesión: los pasos que siguen son ya del nivel nuevo, igual en cada máquina de la red y al
    /// reproducir.
    fn pasar_si_ganado(&mut self) {
        let Some(e) = &self.escena else { return };
        if !e.mundo.guiones.ganado || !matches!(self.pantalla, Pantalla::Nivel) {
            return;
        }
        // Fuera de red, antes la pantalla de fin (`Level_ShowEndScreen`); en red se pasa en el mismo
        // paso en todos los equipos.
        if self.red.is_none() {
            let r = game::partida::resultado(&e.mundo, &e.escenario);
            let fin = nivel::imagen_de_fin(&e.nivel.tablas, &e.nivel.id, r.completo)
                .map(|(ruta, color)| (ruta.to_owned(), color));
            log::info!(
                "nivel {} ganado: {}/{} objetivos, {} bajas",
                e.nivel.id,
                r.cumplidos,
                r.objetivos,
                r.estadisticas.bajas
            );
            self.ganado = Some(r);
            self.apagar(fin);
            return;
        }
        self.pasar_nivel();
    }

    /// Las cámaras, sin camino desde el paso anterior.
    fn quietas(&mut self) {
        for l in &mut self.locales {
            l.prev = l.camera;
        }
    }

    /// `Level_ShowEndScreen`: con todo callado, la imagen del juego se apaga
    /// ([`Pantalla::Apagando`]) y luego viene la de fin ([`Visor::mostrar_fin`]).
    fn apagar(&mut self, fin: Option<(String, [u8; 3])>) {
        self.sonidos.callar();
        self.quietas();
        self.pantalla = Pantalla::Apagando { vsync: 0, fin };
    }

    /// La imagen `fin` (ruta y color de su barra de carga) a pantalla completa
    /// durante [`PASOS_FIN`], con todo callado.
    fn mostrar_fin(&mut self, fin: Option<(String, [u8; 3])>) {
        let color = fin.as_ref().map_or([0; 3], |f| f.1);
        let img = fin.and_then(|(ruta, _)| match nivel::imagen(&mut self.disc, &ruta) {
            Ok((width, height, rgba)) => Some(render::Image {
                width,
                height,
                rgba,
            }),
            Err(err) => {
                log::warn!("sin pantalla de fin: {err}");
                None
            }
        });
        self.renderer.gpu().set_image(img.as_ref());
        self.sonidos.callar();
        self.pantalla = Pantalla::Fin {
            pasos: PASOS_FIN,
            color,
        };
    }

    /// Pasa al nivel siguiente de la campaña, si lo hay.
    fn pasar_nivel(&mut self) {
        let Some(e) = &self.escena else { return };
        let Some(id) = game::campana::siguiente(&e.nivel.id) else {
            return;
        };
        log::info!("nivel {} ganado: sigue el {id}", e.nivel.id);
        let antes = e.mundo.clone();
        let id_antes = e.nivel.id.clone();
        let esc_antes = e.escenario.clone();
        let arranque = Arranque {
            nivel: id,
            ..self.sesion.grabacion.arranque.clone()
        };
        self.cargar(&arranque);
        if let Some(e) = &mut self.escena {
            e.mundo = game::partida::pasar(
                &e.nivel,
                &self.sesion.grabacion.arranque,
                &antes,
                &id_antes,
                &esc_antes,
            );
            e.objetos_antes.clear();
            for v in &mut e.vistas {
                v.arma.olvidar();
            }
            let gpu = self.renderer.gpu();
            e.personajes.sync(gpu, &e.nivel.bsd, &e.escenario, &e.mundo);
            e.sync_texturas(gpu);
            e.sync_cuerpos(gpu);
            for l in &mut self.locales {
                l.saltar(&e.mundo);
            }
        }
    }

    /// Con el único jugador muerto hace [`game::partida::PASOS_MUERTE`] pasos, la vida nueva
    /// (`InitNewLife`): el nivel vuelve a empezar sin recargarlo, sin los efectos de antes, en negro
    /// unos pasos, en silencio y sin música hasta que el guion la pida.
    fn vida_nueva_si_muerto(&mut self) {
        let Some(e) = &mut self.escena else { return };
        if !game::partida::toca_vida_nueva(&e.mundo) {
            return;
        }
        log::info!("vida nueva en {}", e.nivel.id);
        e.mundo = game::partida::vida_nueva(
            &e.nivel,
            &e.escenario,
            &self.sesion.grabacion.arranque,
            &e.mundo,
        );
        e.objetos_antes.clear();
        self.sonidos.callar();
        e.efectos.reiniciar();
        e.negro = fundido::FundidoVida::nuevo();
        for v in &mut e.vistas {
            v.reaparicion = None;
            v.arma.olvidar();
        }
        let gpu = self.renderer.gpu();
        e.limpiar_quemaduras(gpu);
        e.personajes.sync(gpu, &e.nivel.bsd, &e.escenario, &e.mundo);
        e.sync_texturas(gpu);
        e.sync_cuerpos(gpu);
        for l in &mut self.locales {
            l.saltar(&e.mundo);
        }
        self.sonidos
            .paso(&e.nivel, &e.mundo, &oyentes(&self.locales));
    }

    /// Un paso de lógica en red: lo que llega del servidor, el comando local hacia él y los pasos que
    /// tocan. Si la conexión se cierra, se sigue en local con el mundo como está.
    fn tick_red(&mut self, entrada: Comando) {
        let Some(r) = &mut self.red else { return };
        let mut fin = None;
        match r.conexion.estado() {
            Estado::Abierta if !r.abierta => {
                r.abierta = true;
                log::info!("conectado con el servidor");
            }
            Estado::Cerrada(m) => fin = Some(m),
            _ => {}
        }
        for b in r.conexion.recibir() {
            if let Err(e) = r.cliente.recibir(&b) {
                fin = Some(e);
                break;
            }
        }
        for a in r.cliente.avisos() {
            match a {
                net::cliente::Aviso::Desincronia(paso) => log::error!(
                    "desincronía en el paso {paso}: este mundo y el de otro jugador se han separado"
                ),
            }
        }
        if let Some(m) = fin {
            log::error!("fin de la partida en red: {m}");
            self.red = None;
            self.terminar_sesion();
            return;
        }
        if let Some((yo, g)) = r.cliente.bienvenida() {
            log::info!(
                "jugador {yo} en el nivel {} (semilla {}), con la partida en el paso {}",
                g.arranque.nivel,
                g.arranque.semilla,
                g.comandos.len()
            );
            self.locales = vec![Local::new(yo)];
            self.ponerse_al_dia(g);
        }
        let Some(r) = &mut self.red else { return };
        r.cliente.comando(entrada);
        let pasos = r.cliente.pasos();
        for p in &pasos {
            self.avanzar(p);
        }
        let Some(r) = &mut self.red else { return };
        for b in r.cliente.salida() {
            r.conexion.enviar(b);
        }
        // La predicción ha cambiado aunque no haya habido paso.
        let giro = r.cliente.prediccion();
        for l in &mut self.locales {
            if let Some(c) = self
                .escena
                .as_ref()
                .and_then(|e| camara(&e.mundo, l.jugador, giro))
            {
                l.camera = c;
            }
        }
    }

    /// Carga el nivel de la partida en red `g` y da de golpe sus pasos hasta ahora.
    fn ponerse_al_dia(&mut self, g: Grabacion) {
        let t0 = platform::time::Instant::now();
        self.cargar(&g.arranque);
        // Los niveles que siguen al ganar salen del arranque de la partida.
        self.sesion.grabacion.arranque = g.arranque.clone();
        let Some(e) = &mut self.escena else { return };
        if let Some(t) = &mut self.sesion.traza {
            t.anotar(&e.mundo);
        }
        for c in &g.comandos {
            let Some(e) = &mut self.escena else { return };
            e.mundo.paso(&e.escenario, c);
            if let Some(t) = &mut self.sesion.traza {
                t.anotar(&e.mundo);
            }
            self.pasar_si_ganado();
            self.vida_nueva_si_muerto();
        }
        let Some(e) = &mut self.escena else { return };
        e.efectos.paso(&e.mundo);
        let gpu = self.renderer.gpu();
        e.personajes.sync(gpu, &e.nivel.bsd, &e.escenario, &e.mundo);
        e.sync_texturas(gpu);
        for (l, v) in self.locales.iter().zip(&mut e.vistas) {
            v.arma.olvidar();
            v.arma
                .sync(gpu, &e.nivel.bsd, &e.escenario, &e.mundo, l.jugador);
        }
        // Dos veces: el paso anterior queda igual al actual y la interpolación no salta.
        e.sync_cuerpos(gpu);
        e.sync_cuerpos(gpu);
        for l in &mut self.locales {
            l.saltar(&e.mundo);
        }
        log::info!(
            "al día: {} pasos en {:.0} ms",
            g.comandos.len(),
            t0.elapsed().as_secs_f64() * 1000.0
        );
        self.sesion.grabacion = g;
    }

    /// Lo que se dibuja en la vista `k`, con la cámara `camera`; `anim` guarda los colores animados para el
    /// fotograma.
    fn frame_desc<'a>(
        &self,
        k: usize,
        camera: &'a Camera,
        draws: &'a [Draw],
        encima: &'a [Draw],
        anim: &'a mut Vec<[u8; 3]>,
    ) -> Frame<'a> {
        let Some(e) = &self.escena else {
            return Frame {
                camera,
                clear: [0; 3],
                sky: None,
                fog: None,
                anim_colors: None,
                luz: None,
                draws,
                encima,
            };
        };
        let s = &e.nivel.bsd.scene;
        let jugador = e.mundo.jugadores.get(self.locales[k].jugador);
        // La distancia de la niebla del archivo, o la que puso un guion (`Level_SetState(0, …)`), sin
        // signo (`Compartment_DrawPolys` la lee con LHU). Con 0, el color lejano es el de fondo.
        let dist = e
            .mundo
            .guiones
            .niebla
            .map_or(s.fog_dist as u16, |v| v as u16);
        let fog = self.fog.then_some(Fog {
            dist,
            far_color: if s.fog_gray != 0 && dist != 0 {
                [0x80; 3]
            } else {
                s.back_color
            },
            near_z: jugador.map_or(250, |j| tsp_near_z(j, &e.escenario)),
        });
        let colores = e.mundo.colores.as_ref();
        *anim = colores.map(|c| c.actuales()).unwrap_or_default();
        Frame {
            camera,
            clear: if s.no_back_color != 0 {
                [0; 3]
            } else {
                s.back_color
            },
            // Con el cabeceo del jugador (`PlayerCtl.pitch`), no el de la mirada. En la pantalla partida no
            // hay cielo (`DrawFrame` de LEVEL2P).
            sky: (s.sky_color != [0; 3] && !self.partida_en_dos()).then(|| {
                let cabeceo = jugador.map_or(0, |j| j.cabeceo.0 >> 16);
                let base = e.tormenta.as_ref().map_or(0, |t| t.base);
                render::cielo::sky_bands(s.sky_color, cabeceo, base)
            }),
            fog,
            anim_colors: colores.map(|_| anim.as_slice()),
            luz: e.efectos.luz(&e.mundo),
            draws,
            encima,
        }
    }

    /// El HUD de la vista `k`, con el menú de pausa.
    fn hud(&self, k: usize) -> Vec<render::Prim2d> {
        let Some(e) = &self.escena else {
            return Vec::new();
        };
        let Some(v) = e.vistas.get(k) else {
            return Vec::new();
        };
        hud::primitivas(
            &e.mundo,
            &e.escenario,
            &e.nivel.tablas,
            self.locales[k].jugador,
            self.pausa.as_ref(),
            hud::Pantalla {
                negro: e.negro.color().is_some()
                    || (e.mundo.jugadores.len() == 1
                        && e.mundo.jugadores.first().is_some_and(|j| j.negro_muerte())),
                destello: e.efectos.destello(),
                reaparicion: v.reaparicion,
                mitad: self.partida_en_dos().then(|| hud::Mitad {
                    k,
                    faltan: self.reparto.faltan(),
                }),
            },
            e.nivel.bsd.obj_def(hud::MODELO_MASCARA),
            Some(&hud::Partida {
                tablas2p: &e.nivel.tablas2p,
                nombres: &e.nombres,
                marcador: &v.marcador,
            }),
        )
    }

    /// SELECT del jugador `k` de este equipo en un mapa de partida: acabada la partida, sale (`MainLoop` de
    /// LEVEL2P, `Match_End`); si no, y está vivo, enseña o quita su marcador (`Player_ShowScore`,
    /// `Player_HideScore`).
    fn select(&mut self, k: usize) {
        let Some(e) = &mut self.escena else { return };
        if !e.escenario.partida.activa {
            return;
        }
        if e.mundo.partida.acabada {
            self.abandonar();
            return;
        }
        let Some(j) = e.mundo.jugadores.get(self.locales[k].jugador) else {
            return;
        };
        let (muerto, lineas) = (j.muerte > 0, marcador(e));
        if let Some(v) = e.vistas.get_mut(k) {
            v.select(muerto, lineas);
        }
    }

    /// Hay un fundido de pantalla vivo (`ScreenFade_Find`): el de `InitNewLife`, el de la muerte del
    /// único jugador o los de la reaparición con varios. Mientras, no se entra en pausa
    /// (`Pause_Update`).
    fn fundiendo(&self) -> bool {
        self.escena.as_ref().is_some_and(|e| {
            e.negro.vivo()
                || e.vistas.iter().any(|v| v.reaparicion.is_some())
                || (e.mundo.jugadores.len() == 1
                    && e.mundo.jugadores.first().is_some_and(|j| j.fundido > 0))
        })
    }

    /// Abandonar la partida desde la pausa (`LVL_QUIT`): con la shell, la pantalla «return»
    /// (`Level_ShowEndScreen(EXIT_MENU)`) y luego la shell; sin ella, el nivel vuelve a empezar desde
    /// el arranque de la sesión.
    fn abandonar(&mut self) {
        let Some(e) = &self.escena else { return };
        log::info!("partida abandonada en {}", e.nivel.id);
        if self.shell.is_some() && self.red.is_none() {
            let fin =
                nivel::imagen_de_salida(&e.nivel.tablas).map(|(ruta, c)| (ruta.to_owned(), c));
            self.ganado = None;
            self.apagar(fin);
            return;
        }
        self.terminar_sesion();
        // En red se deja la partida y se sigue en local con el mundo como está.
        if self.red.take().is_some() {
            return;
        }
        let a = self.sesion.grabacion.arranque.clone();
        self.sesion = Sesion {
            modo: Modo::Libre,
            grabacion: Grabacion::new(a.clone()),
            traza: None,
        };
        self.cargar(&a);
    }

    /// Deja el nivel y vuelve a la shell, con el resultado si se ganó.
    fn volver_a_shell(&mut self, r: Option<game::partida::ResultadoNivel>) {
        self.terminar_sesion();
        self.escena = None;
        self.pausa = None;
        self.sonidos.callar();
        self.renderer.gpu().set_image(None);
        self.window.set_grab(false);
        if let Some(sh) = &mut self.shell {
            sh.shell.volver(r);
            // `Shell_Init` vuelve a aplicar las opciones de sonido y crea el título, con su fondo.
            sh.aplicar_opciones(&mut self.sonidos);
            sh.crear_fondo(&mut self.sonidos);
        }
        self.pantalla = Pantalla::Shell;
    }

    /// Lanza el nivel `a` desde la shell, con la munición `dotacion` (`None`: la de partida nueva).
    fn jugar(&mut self, a: &Arranque, dotacion: Option<Vec<i16>>) {
        log::info!("shell: al nivel {}", a.nivel);
        self.sesion = Sesion {
            modo: Modo::Libre,
            grabacion: Grabacion::new(a.clone()),
            traza: None,
        };
        self.pantalla = Pantalla::Nivel;
        self.cargar(a);
        if let (Some(e), Some(d)) = (&mut self.escena, dotacion)
            && let Some(j) = e.mundo.jugadores.first_mut()
        {
            j.dotacion = d;
        }
        self.window.set_grab(true);
    }

    /// `Shell_Exit`: hacia el nivel `a`, con la munición `dotacion`, tras la `imagen` con su barra mientras carga.
    fn lanzar(&mut self, a: Arranque, dotacion: Option<Vec<i16>>, imagen: game::shell::Fija) {
        let Some(sh) = &self.shell else { return };
        let p = &sh.shell.progreso;
        self.vibradores.encendida = [0, 1].map(|k| p.mandos[k].vibracion);
        // `Level_ReadOptions`: el nivel toma los volúmenes y el estéreo de las opciones.
        self.sonidos.opciones(sonido::OpcionesSonido::de(
            p.volumen_efectos,
            p.volumen_musica,
            p.sonido_mono,
        ));
        let color = fija::Fija::color_hacia_nivel(p.nivel == 0 || a.jugadores > 1);
        match game::shell::imagen_fija(&mut self.disc, imagen) {
            Ok(rgba) => {
                self.mostrar_fija(rgba);
                self.pantalla = Pantalla::Fija(
                    Box::new(fija::Fija::hacia_nivel(color)),
                    Tras::Nivel(Box::new(a), dotacion),
                );
            }
            Err(e) => {
                log::warn!("sin imagen de carga: {e}");
                self.jugar(&a, dotacion);
            }
        }
    }

    /// Pone a pantalla completa una imagen fija de la shell.
    fn mostrar_fija(&mut self, rgba: Vec<u8>) {
        let gpu = self.renderer.gpu();
        let img = imagen_de_fija(rgba, gpu.tramado());
        gpu.set_image(Some(&img));
    }

    /// Lo que pide la shell en el último paso.
    fn atender_shell(&mut self) {
        use game::shell::flujo::Salida;
        use game::shell::tarjeta;
        loop {
            let Some(sh) = &mut self.shell else { return };
            let salidas = std::mem::take(&mut sh.shell.salidas);
            if salidas.is_empty() {
                return;
            }
            for o in salidas {
                let Some(sh) = &mut self.shell else { return };
                match o {
                    Salida::Recursos(rutas) => {
                        sh.cargar(&mut self.disc, self.renderer.gpu(), &rutas);
                    }
                    Salida::Sonido { id, tono } => sh.sonar(&mut self.sonidos, id, tono),
                    Salida::Voz(id) => sh.sonar_vigilado(&mut self.sonidos, id),
                    Salida::FondoTitulo(oye) => sh.fondo(&mut self.sonidos, oye),
                    Salida::Video {
                        ruta,
                        ultimo,
                        doble,
                        marco,
                    } => match video::Video::abrir(&mut self.disc, &ruta, ultimo, doble) {
                        Ok(mut v) => {
                            if marco {
                                v.marco = sh.marco(&mut self.disc);
                            }
                            self.pantalla = Pantalla::Video(Box::new(v));
                        }
                        Err(e) => {
                            log::warn!("sin vídeo: {e}");
                            sh.shell.video_acabado(false);
                        }
                    },
                    Salida::Jugar(l) => {
                        let p = &sh.shell.progreso;
                        let a = arranque_de_shell(&self.base, p, &l, mando_digital());
                        let (dotacion, imagen) = (p.dotacion(&l), game::shell::Fija::de_salida(p));
                        self.lanzar(a, dotacion, imagen);
                    }
                    Salida::JugarDos(d) => {
                        let p = &sh.shell.progreso;
                        let a = arranque_de_dos(&self.base, p, &d, mando_digital());
                        self.lanzar(a, None, game::shell::Fija::MisionNueva);
                    }
                    Salida::LeerTarjeta => sh.shell.tarjeta_leida(&leer_tarjeta()),
                    Salida::Guardar(b) => {
                        let datos = sh.shell.progreso.guardar();
                        let nombre = tarjeta::archivo(b);
                        let r = platform::almacen::guardar(&nombre, &datos);
                        match &r {
                            Ok(()) => log::info!("{nombre} guardada ({} bytes)", datos.len()),
                            Err(e) => log::warn!("no se pudo guardar: {e}"),
                        }
                        sh.shell.guardado(r.is_ok());
                    }
                    Salida::Cargar(b) => {
                        let nombre = tarjeta::archivo(b);
                        let p = platform::almacen::leer(&nombre)
                            .and_then(|d| d.ok_or_else(|| format!("{nombre}: ya no está")))
                            .and_then(|d| {
                                game::shell::progreso::Progreso::leer(&d)
                                    .ok_or_else(|| format!("{nombre}: dañada"))
                            });
                        if let Err(e) = &p {
                            log::warn!("no se pudo cargar: {e}");
                        }
                        sh.shell.cargado(p.ok());
                    }
                    Salida::IconoPartida(en) => {
                        sh.icono_partida(&mut self.disc, self.renderer.gpu(), &en)
                    }
                    Salida::Opciones => sh.aplicar_opciones(&mut self.sonidos),
                }
            }
        }
    }

    /// Lo que va delante de todo el mundo en la vista `k`: el arma en primera persona.
    fn encima(&self, k: usize, camera: &Camera) -> Vec<Draw> {
        self.escena
            .as_ref()
            .and_then(|e| e.vistas.get(k)?.arma.draw(camera))
            .into_iter()
            .collect()
    }

    /// Lo de la vista `k`: los compartimentos, los objetos, los recogibles, los personajes y, centrados en el
    /// ojo, las estrellas y la luna (en la pantalla partida, no). Los objetos que el original recorta (`OBJ_CULL_DRAW`) no se dibujan con su
    /// esfera de límites entera más allá de la distancia de visión (`Obj_BoundsInView`).
    fn draws(&self, k: usize, camera: &Camera, alpha: f32) -> Vec<Draw> {
        let Some(e) = &self.escena else {
            return Vec::new();
        };
        let eye = camera.pos;
        let vista = vista_lejos(camera, e.nivel.bsd.scene.view_dist);
        // Los escondidos hasta reaparecer no se ven.
        let recogibles = e
            .mundo
            .recogibles
            .iter()
            .filter(|r| r.oculto == 0)
            .filter_map(|r| {
                // El del arma que soltó un soldado o el de su clase.
                let arma = r
                    .modelo
                    .and_then(|m| e.recogibles_arma.iter().find(|x| x.0 == m));
                let (mesh, scale) = match arma {
                    Some(&(_, m)) => m?,
                    None => (*e.recogibles.get(usize::from(r.clase))?)?,
                };
                let pos = [r.pos.x, r.pos.y, r.pos.z].map(|c| c.entero() as i16);
                let rot = r.rot.map(|a| a.unidades() as i16);
                let model = render::escena::obj_matrix(pos, rot, scale);
                // La esfera de límites del modelo del arma o la de su clase.
                // (lo que suelta un jugador, la de su clase).
                let arma = r.modelo.and_then(|m| {
                    e.escenario
                        .armas_enemigo
                        .iter()
                        .find(|w| w.modelo == m)
                        .map(|w| w.limites)
                });
                let (centro, radio) = match arma {
                    Some(l) => l?,
                    None => {
                        let c = e.escenario.recogibles.get(usize::from(r.clase))?;
                        (c.centro, c.radio)
                    }
                };
                let centro = model.transform_point3(Vec3::from(centro.map(f32::from)));
                vista(centro, radio as f32).then_some(Draw { mesh, model })
            });
        // A medio camino entre donde estaban al empezar el paso y donde están.
        let proyectiles = e.mundo.proyectiles.iter().filter_map(|p| {
            let (i, rot) = match p.clase {
                Clase::Granada if p.arma == sim::armas::tipo::GRANADA_ALEMANA => {
                    (1, giro_granada(p, alpha))
                }
                Clase::Granada => (0, giro_granada(p, alpha)),
                Clase::Cohete => (2, rumbo(p.vel)),
                Clase::Bala | Clase::Perdigon => return None,
            };
            let (mesh, scale) = e.proyectiles[i]?;
            Some(Draw {
                mesh,
                model: en_sitio(entre(p.previo, p.pos, alpha), rot, scale),
            })
        });
        let cielo = e.sky.iter().filter(|_| !self.partida_en_dos());
        let sky = cielo.flat_map(|s| s.meshes()).map(|mesh| Draw {
            mesh,
            model: Mat4::from_translation(eye),
        });
        sky.chain(e.meshes.iter().map(|&mesh| Draw {
            mesh,
            model: Mat4::IDENTITY,
        }))
        .chain(
            e.objetos
                .iter()
                .filter_map(|&(k, d, scale, (centro, radio))| {
                    let ver = |d: Draw| vista(d.model.transform_point3(centro), radio).then_some(d);
                    let Some(k) = k else {
                        return ver(d);
                    };
                    // Sin objeto (no creado o borrado, `Obj_Delete`), no se ve.
                    let h = e.mundo.guiones.objetos.get(k).copied().flatten()?;
                    let en = e.mundo.entidades.get(h)?;
                    // A medio camino entre el paso anterior y este, como los personajes.
                    let (mut pos, mut rot) = match e.objetos_antes.iter().find(|a| a.0 == h) {
                        Some(&(_, p, r)) => (
                            entre(p, en.pos, alpha),
                            std::array::from_fn(|n| giro_entre(r[n], en.rot[n], alpha)),
                        ),
                        None => (
                            Vec3::from(en.pos.to_f32()),
                            en.rot.map(|r| r.unidades() as i16),
                        ),
                    };
                    // La ametralladora fija, con el retroceso del disparo (`FixedGun_Draw`): hacia atrás en
                    // su eje, torcida en los dos giros y sin alabeo.
                    if let Some(a) = e
                        .mundo
                        .objetos
                        .iter()
                        .find(|o| o.entidad == h)
                        .and_then(|o| {
                            e.escenario
                                .objetos
                                .get(usize::from(o.def))?
                                .arma_fija
                                .and(o.anim.as_ref())
                        })
                    {
                        use sim::arma_fija::gvar;
                        pos = en_sitio(pos, rot, [0x1_0000; 3]).transform_point3(Vec3::new(
                            0.0,
                            0.0,
                            a.vars[gvar::RETROCESO_Z] as f32,
                        ));
                        rot[0] = rot[0].wrapping_add(a.vars[gvar::RETROCESO_X] as i16);
                        rot[1] = rot[1].wrapping_add(a.vars[gvar::RETROCESO_Y] as i16);
                        rot[2] = 0;
                    }
                    ver(Draw {
                        model: en_sitio(pos, rot, scale),
                        ..d
                    })
                }),
        )
        .chain(e.personajes.draws(alpha, &vista))
        .chain(e.cuerpos.draws(self.locales[k].jugador, alpha))
        .chain(recogibles)
        .chain(proyectiles)
        .chain(e.efectos.draw(k))
        .collect()
    }

    /// Dibuja las vistas a `alpha` del último paso, en la ventana o, con `captura`, en una imagen; con
    /// `apagado`, la imagen por ese brillo (`Screen_FadeOut`; 0x80, tal cual).
    fn dibujar(&mut self, alpha: f32, apagado: Option<u8>, captura: bool) -> Option<render::Image> {
        let camaras: Vec<Camera> = self.locales.iter().map(|l| l.vista(alpha)).collect();
        if let Some(e) = &mut self.escena {
            let gpu = self.renderer.gpu();
            e.personajes.posar(gpu, &e.nivel.bsd, alpha);
            e.cuerpos.posar(gpu, &e.nivel.bsd, alpha);
            if let (Some(s), [camera]) = (&e.sky, camaras.as_slice()) {
                s.mirar(gpu, camera);
            }
            for (k, (camera, v)) in camaras.iter().zip(&mut e.vistas).enumerate() {
                v.arma.posar(gpu, &e.nivel.bsd, alpha);
                let propios: Vec<Vec3> = v
                    .arma
                    .fogonazo(camera)
                    .into_iter()
                    .chain(e.personajes.fijas.iter().copied())
                    .collect();
                let fogonazos = &e.personajes.fogonazos;
                e.efectos
                    .actualizar(gpu, k, &e.mundo, fogonazos, &propios, camera, alpha);
            }
        }
        /// Lo que se dibuja en una vista.
        struct Parte {
            draws: Vec<Draw>,
            encima: Vec<Draw>,
            hud: Vec<render::Prim2d>,
            anim: Vec<[u8; 3]>,
        }
        let mut partes: Vec<Parte> = camaras
            .iter()
            .enumerate()
            .map(|(k, camera)| {
                let mut hud = self.hud(k);
                if let Some(b) = apagado {
                    let gris = (u32::from(b) * 255 / 0x80).min(255) as u8;
                    hud.push(hud::toda_la_vista([gris; 3], render::MULTIPLICA));
                }
                Parte {
                    draws: self.draws(k, camera, alpha),
                    encima: self.encima(k, camera),
                    hud,
                    anim: Vec::new(),
                }
            })
            .collect();
        let vistas: Vec<(Frame, &[render::Prim2d])> = partes
            .iter_mut()
            .zip(&camaras)
            .enumerate()
            .map(|(k, (p, camera))| {
                let f = self.frame_desc(k, camera, &p.draws, &p.encima, &mut p.anim);
                (f, p.hud.as_slice())
            })
            .collect();
        let vistas: Vec<render::Vista> = vistas
            .iter()
            .map(|(frame, hud)| render::Vista { frame, hud })
            .collect();
        if captura {
            return Some(self.renderer.capture_vistas(&vistas));
        }
        self.window.pre_present_notify();
        self.renderer.render_vistas(&vistas);
        None
    }

    /// `--captura`: dibuja un fotograma en un PNG y sale, tras avanzar `--pasos` pasos con los comandos
    /// de la grabación que se reproduce (o sin hacer nada).
    #[cfg(not(target_arch = "wasm32"))]
    fn capturar(&mut self, path: &str) {
        let pasos: u32 = platform::arg("pasos")
            .and_then(|p| p.parse().ok())
            .unwrap_or(0);
        if let Pantalla::Fija(f, _) = &mut self.pantalla {
            for _ in 0..pasos {
                if f.paso(false) {
                    break;
                }
            }
            let prims = f.primitivas();
            let img = self.renderer.capture_2d([0; 3], &prims);
            guardar_png(path, &img);
            std::process::exit(0);
        }
        if let Pantalla::Shell = self.pantalla {
            let botones = botones_de_captura(&platform::arg("botones").unwrap_or_default());
            for n in 0..pasos {
                if let Some(sh) = &mut self.shell {
                    let b = botones
                        .iter()
                        .filter(|(p, _)| (*p..p + 2).contains(&n))
                        .fold(0, |a, (_, b)| a | b);
                    sh.paso_con(b, &self.sonidos);
                }
                self.atender_shell();
            }
            let prims = self
                .shell
                .as_ref()
                .map(|s| s.primitivas())
                .unwrap_or_default();
            let img = self.renderer.capture_2d([0; 3], &prims);
            guardar_png(path, &img);
            std::process::exit(0);
        }
        // En red los pasos llegan del servidor: se espera a tenerlos (ver `frame`).
        for _ in 0..if self.red.is_some() { 0 } else { pasos } {
            let s = &mut self.sesion;
            let c = match &mut s.modo {
                Modo::Reproduciendo { siguiente } => {
                    let c = s.grabacion.comandos.get(*siguiente).cloned();
                    *siguiente += 1;
                    c.unwrap_or_default()
                }
                _ => Vec::new(),
            };
            self.avanzar(&c);
            self.fin_de_tick();
        }
        self.quietas();
        let img = self.dibujar(1.0, None, true).expect("la captura");
        guardar_png(path, &img);
        std::process::exit(if self.escena.is_some() { 0 } else { 1 });
    }
}

impl Visor {
    /// Lo que se hace al final de cada paso de lógica: los cuerpos de los demás pasan al estado nuevo y
    /// la guiñada no se interpola a través de la vuelta completa.
    fn fin_de_tick(&mut self) {
        self.sonidos.bombear();
        if let Some(e) = &mut self.escena {
            e.sync_cuerpos(self.renderer.gpu());
        }
        for l in &mut self.locales {
            if (l.camera.yaw - l.prev.yaw).abs() > PI {
                l.prev.yaw = l.camera.yaw;
            }
        }
    }
}

impl App for Visor {
    async fn create(window: Window) -> Self {
        let (w, h) = window.size();
        let renderer = match Renderer::new(window.clone(), w, h, tramado()).await {
            Ok(r) => r,
            Err(e) => panic!("{e}"),
        };
        let disc = match abrir_disco().await {
            Ok(d) => d,
            Err(e) => panic!("{e}"),
        };
        let ids = nivel::ids(&disc);
        log::info!("niveles: {}", ids.join(" "));

        let servidor = platform::arg("servidor").filter(|p| !p.is_empty());
        let red = servidor.as_ref().map(|url| {
            log::info!("conectando con {url}…");
            Red {
                conexion: Conexion::abrir(url),
                cliente: net::Cliente::new(),
                abierta: false,
            }
        });
        let pedido = |nombre: &str| {
            cfg!(not(target_arch = "wasm32"))
                && platform::arg(nombre).is_some_and(|p| !p.is_empty())
        };
        let reproducir = platform::arg("reproducir").filter(|p| !p.is_empty());
        let sesion = match reproducir.filter(|_| red.is_none()) {
            Some(donde) => match leer_grabacion(&donde).await {
                Ok(g) => {
                    log::info!(
                        "reproduciendo {donde}: nivel {}, {} pasos, semilla {}",
                        g.arranque.nivel,
                        g.comandos.len(),
                        g.arranque.semilla
                    );
                    Sesion {
                        modo: Modo::Reproduciendo { siguiente: 0 },
                        grabacion: g,
                        traza: Some(Traza::default()),
                    }
                }
                Err(e) => panic!("{donde}: {e}"),
            },
            None if red.is_some() => Sesion {
                modo: Modo::Red {
                    grabar: pedido("grabar"),
                },
                grabacion: Grabacion::default(),
                traza: pedido("traza").then(Traza::default),
            },
            None => Sesion {
                modo: if pedido("grabar") {
                    Modo::Grabando
                } else {
                    Modo::Libre
                },
                grabacion: Grabacion::new(arranque_de_parametros()),
                traza: pedido("traza").then(Traza::default),
            },
        };
        let arranque = sesion.grabacion.arranque.clone();
        let de_red = red.is_some();
        let mut visor = Self {
            window,
            renderer,
            disc,
            ids,
            escena: None,
            sesion,
            base: arranque.clone(),
            red,
            locales: vec![Local::new(0)],
            de_red,
            reparto: reparto::Reparto::default(),
            bots: platform::arg("bot").map(|s| {
                let semilla = s.parse().unwrap_or(1);
                [semilla, semilla + 1].map(sim::bot::Bot::new)
            }),
            raton: (0.0, 0.0),
            vibradores: Default::default(),
            fog: true,
            sonidos: sonido::Sonidos::new(),
            pantalla: Pantalla::Nivel,
            pausa: None,
            ausente: false,
            shell: None,
            desarrollo: platform::arg("desarrollo").is_some(),
            ganado: None,
            quieto: false,
            #[cfg(not(target_arch = "wasm32"))]
            captura: platform::arg("captura").filter(|p| !p.is_empty()),
        };
        // `video`: primero ese vídeo del disco (`MOVIE\INTRO\EA_LOGO.STR`), y luego el nivel.
        if let Some(ruta) = platform::arg("video").filter(|p| !p.is_empty()) {
            match video::Video::abrir(&mut visor.disc, &ruta, u32::MAX, true) {
                Ok(v) => visor.pantalla = Pantalla::Video(Box::new(v)),
                Err(e) => log::warn!("sin vídeo: {e}"),
            }
        }
        // Sin nada pedido, la shell, como el juego.
        let pedido_nivel = ["nivel", "reproducir", "video"]
            .iter()
            .any(|p| platform::arg(p).is_some());
        if visor.red.is_none() && !pedido_nivel {
            match shell::ShellApp::new(&mut visor.disc) {
                Ok(mut sh) => {
                    let pantalla = platform::arg("pantalla").filter(|p| !p.is_empty());
                    match pantalla.as_deref() {
                        // La evaluación tras ganar el 1_1 con unas estadísticas de ejemplo.
                        Some(p @ ("m_pmeval" | "m_postmis")) => {
                            sh.shell.de_campana = true;
                            sh.shell.volver(Some(game::partida::ResultadoNivel {
                                municion: vec![-1; 13],
                                bajas_arma: vec![0, 12, 0, 3, 0, 0, 9, 0, 0, 0, 0, 0, 0],
                                cumplidos: 2,
                                objetivos: 3,
                                completo: true,
                                salud: 0x50_0000,
                                estadisticas: sim::estadisticas::Estadisticas {
                                    disparos: 412,
                                    aciertos: 187,
                                    recibidos: 23,
                                    bajas: 24,
                                    rotos: 7,
                                    zonas: [9, 3, 1, 0, 0, 2, 4, 30, 5, 2, 2, 1, 1, 0, 3, 1, 0],
                                    ..Default::default()
                                },
                            }));
                            if p == "m_postmis" {
                                sh.shell.empezar_en(p);
                            }
                        }
                        Some(p) => sh.shell.empezar_en(p),
                        None => {}
                    }
                    // `TitleMenu_Create`: el fondo del título, callado hasta entrar en él.
                    sh.crear_fondo(&mut visor.sonidos);
                    visor.shell = Some(sh);
                    visor.pantalla = Pantalla::Shell;
                    // Al encender, el aviso legal (`Shell_ShowStill(0)` con `g_ShowLegal`); no al
                    // empezar en otra pantalla.
                    if pantalla.is_none() {
                        match game::shell::imagen_fija(&mut visor.disc, game::shell::Fija::Legal) {
                            Ok(rgba) => {
                                visor.mostrar_fija(rgba);
                                visor.pantalla =
                                    Pantalla::Fija(Box::new(fija::Fija::legal()), Tras::Shell);
                            }
                            Err(e) => log::warn!("sin aviso legal: {e}"),
                        }
                    }
                }
                Err(e) => log::warn!("sin shell: {e}"),
            }
        }
        // `pausa`: se empieza con el menú de pausa abierto (para capturas).
        if platform::arg("pausa").is_some() {
            visor.pausa = Some(pausa::Pausa::new());
        }
        // En red, el nivel llega con la bienvenida del servidor; tras un vídeo, al acabar.
        if visor.red.is_none() && matches!(visor.pantalla, Pantalla::Nivel) {
            visor.cargar(&arranque);
            if let (Some(t), Some(e)) = (&mut visor.sesion.traza, &visor.escena) {
                t.anotar(&e.mundo);
            }
        }
        visor
    }

    fn tick(&mut self, input: &Input) {
        self.quietas();
        // En la shell lo lleva ella ([`reparto::Reparto::paso_shell`]).
        if self.partida_en_dos() && !matches!(self.pantalla, Pantalla::Shell) {
            self.reparto
                .paso(std::array::from_fn(|k| input.mando_de(k).is_some()));
        }
        self.ausente = (self.ausente || input.desenfocada()) && !input.focused();
        // Lo vuelve a `false` [`Self::avanzar`] si el mundo da un paso.
        self.quieto = true;
        self.vibrar(input);
        if let Pantalla::Video(v) = &mut self.pantalla {
            // `Movie_PollSkip`: se salta con START, triángulo, X, cuadrado o círculo; en el teclado,
            // con las teclas que la shell toma por START, X y triángulo.
            let saltar = [
                Key::Enter,
                Key::NumpadEnter,
                Key::Space,
                Key::Escape,
                Key::Backspace,
            ]
            .iter()
            .any(|&k| input.pressed(k))
                || input.pulsado_mando(
                    boton::START
                        | boton::TRIANGULO
                        | boton::CRUZ
                        | boton::CUADRADO
                        | boton::CIRCULO,
                );
            let sonidos = &mut self.sonidos;
            let mono = self.shell.as_ref().is_some_and(shell::ShellApp::cd_en_mono);
            v.avanzar(
                &mut self.disc,
                1.0 / platform::time::TICKS_PER_SECOND,
                |hz, pcm| {
                    sonidos.empezar_flujo(hz);
                    if mono {
                        let mut pcm = pcm.to_vec();
                        sonido::cd_en_mono(&mut pcm);
                        sonidos.meter(&pcm);
                    } else {
                        sonidos.meter(pcm);
                    }
                },
            );
            if let Some(img) = v.imagen() {
                self.renderer.gpu().set_image(Some(&img));
            }
            if saltar || v.acabado {
                self.sonidos.flujo(None);
                self.renderer.gpu().set_image(None);
                if let Some(sh) = &mut self.shell {
                    // `g_MovieSkipped`: solo con START.
                    let start = input.pressed(Key::Enter)
                        || input.pressed(Key::NumpadEnter)
                        || input.pulsado_mando(boton::START);
                    sh.shell.video_acabado(saltar && start);
                    self.pantalla = Pantalla::Shell;
                    self.atender_shell();
                    self.sonidos.bombear();
                    return;
                }
                self.pantalla = Pantalla::Nivel;
                if self.escena.is_none() && self.red.is_none() {
                    let a = self.sesion.grabacion.arranque.clone();
                    self.cargar(&a);
                }
            }
            self.sonidos.bombear();
            return;
        }
        if let Pantalla::Apagando { vsync, fin } = &mut self.pantalla {
            *vsync += 2;
            if *vsync >= VSYNC_APAGADO {
                let fin = fin.take();
                self.mostrar_fin(fin);
            }
            self.sonidos.bombear();
            return;
        }
        if let Pantalla::Fin { pasos, color } = &mut self.pantalla {
            let color = *color;
            let saltar = [Key::Enter, Key::Space, Key::Escape]
                .iter()
                .any(|&k| input.pressed(k))
                || input.pulsado_mando(boton::CRUZ | boton::START);
            *pasos = if saltar { 0 } else { pasos.saturating_sub(1) };
            let hay_siguiente = self
                .escena
                .as_ref()
                .is_some_and(|e| game::campana::siguiente(&e.nivel.id).is_some());
            if *pasos == 0 && self.shell.is_some() {
                // `Shell_Init`: la imagen de fin se apaga (`Shell_ShowStill(1)`) antes de los menús.
                let r = self.ganado.take();
                self.pantalla =
                    Pantalla::Fija(Box::new(fija::Fija::hacia_shell(color)), Tras::Volver(r));
                self.sonidos.bombear();
                return;
            }
            // Tras el último nivel, la imagen de victoria se queda.
            if *pasos == 0 && hay_siguiente {
                self.pantalla = Pantalla::Nivel;
                self.renderer.gpu().set_image(None);
                self.pasar_nivel();
            }
            self.sonidos.bombear();
            return;
        }

        if let Pantalla::Fija(f, _) = &mut self.pantalla {
            let saltar = [Key::Enter, Key::Space, Key::Escape]
                .iter()
                .any(|&k| input.pressed(k))
                || input.pulsado_mando(boton::CRUZ | boton::START);
            if f.paso(saltar) {
                let Pantalla::Fija(_, tras) =
                    std::mem::replace(&mut self.pantalla, Pantalla::Shell)
                else {
                    unreachable!()
                };
                self.renderer.gpu().set_image(None);
                match tras {
                    Tras::Shell => {}
                    Tras::Nivel(a, dotacion) => self.jugar(&a, dotacion),
                    Tras::Volver(r) => self.volver_a_shell(r),
                }
            }
            self.sonidos.bombear();
            return;
        }

        if let Pantalla::Shell = self.pantalla {
            if let Some(sh) = &mut self.shell {
                let plazas = self.reparto.paso_shell(
                    std::array::from_fn(|k| input.mando_de(k).is_some()),
                    sh.shell.mando_solo_del_segundo(),
                );
                sh.paso(input, plazas, &self.sonidos);
            }
            self.atender_shell();
            self.sonidos.bombear();
            return;
        }
        if input.clicked(MouseButton::Left) && !self.window.grabbed() {
            self.window.set_grab(true);
        }
        if let Some(quien) = self.pausa.as_ref().map(|p| p.jugador) {
            let teclas = pausa::Teclas::leer(input, quien, self.plazas(input));
            let Some(p) = &mut self.pausa else { return };
            let salida = p.paso(teclas);
            // Lo que suena al mover la opción o pulsar la X, y el `Sound_Update` del fotograma con las
            // voces calladas (en red la partida sigue y suena con sus pasos).
            if let (Some(efecto), Some(e)) = (p.efecto, &self.escena) {
                self.sonidos
                    .efecto_pausa(&e.nivel, &e.mundo, &oyentes(&self.locales), efecto);
            }
            if salida == pausa::Salida::Nada && self.red.is_none() {
                self.sonidos.paso_pausa();
            }
            match salida {
                pausa::Salida::Nada => {}
                pausa::Salida::Continuar => {
                    self.pausa = None;
                    self.sonidos.pausar(false);
                    self.window.set_grab(true);
                }
                pausa::Salida::Salir => {
                    self.pausa = None;
                    self.sonidos.pausar(false);
                    self.abandonar();
                }
            }
            // En red la partida sigue, sin la entrada propia.
            if self.red.is_some() {
                self.tick_red(Comando::default());
                self.fin_de_tick();
            }
            return;
        }
        // Sin red, al cambiar de ventana o minimizarla la partida se para con la pausa abierta.
        let ausente = self.ausente && self.red.is_none();
        let plazas = self.plazas(input);
        if let Some((quien, desconexion)) =
            pausa::quien_abre(input, ausente, plazas, self.reparto_en_dos())
            && !self.fundiendo()
        {
            let puede =
                self.escena.is_some() && !matches!(self.sesion.modo, Modo::Reproduciendo { .. });
            // Al reproducir los mandos no cuentan: solo suelta el ratón quien lo pide.
            if puede || !desconexion {
                self.window.set_grab(false);
            }
            if puede {
                self.ausente = false;
                self.reparto.abierta();
                self.pausa = Some(pausa::Pausa::de_dos(quien, desconexion));
                if self.red.is_none() {
                    self.sonidos.pausar(true);
                }
                return;
            }
        }
        for (k, plaza) in plazas.into_iter().enumerate() {
            if (k == 0 && input.pressed(Key::KeyT))
                || plaza.is_some_and(|p| input.pulsado_mando_de(p, boton::SELECT))
            {
                self.select(k);
                // Con la partida acabada, ha salido.
                if self.escena.is_none() || !matches!(self.pantalla, Pantalla::Nivel) {
                    return;
                }
            }
        }
        if input.pressed(Key::KeyN) && self.herramientas() {
            self.cambiar_nivel(1);
        }
        if input.pressed(Key::KeyB) && self.herramientas() {
            self.cambiar_nivel(-1);
        }
        if input.pressed(Key::KeyF) && self.herramientas() {
            self.fog = !self.fog;
            log::info!("niebla: {}", if self.fog { "sí" } else { "no" });
        }

        let mut entradas = self.comandos(input);
        if let Some(bots) = &mut self.bots {
            for (c, b) in entradas.iter_mut().zip(bots) {
                *c = b.comando();
            }
        }
        if self.red.is_some() {
            self.tick_red(entradas.first().copied().unwrap_or_default());
            self.fin_de_tick();
            return;
        }
        let mut comandos = de_la_partida(&self.locales, &entradas);
        match &mut self.sesion.modo {
            Modo::Libre | Modo::Red { .. } => {}
            Modo::Grabando => self.sesion.grabacion.comandos.push(comandos.clone()),
            Modo::Reproduciendo { siguiente } => {
                match self.sesion.grabacion.comandos.get(*siguiente) {
                    Some(c) => {
                        // Los de todos los jugadores de la grabación.
                        comandos.clone_from(c);
                        *siguiente += 1;
                    }
                    None => {
                        log::info!("reproducción terminada: {} pasos", *siguiente);
                        self.terminar_sesion();
                    }
                }
            }
        }
        self.avanzar(&comandos);
        self.fin_de_tick();
    }

    fn frame(&mut self, alpha: f32) {
        // Mientras se apaga, la imagen del juego queda quieta.
        let (alpha, apagado) = match self.pantalla {
            Pantalla::Apagando { vsync, .. } => (1.0, Some(brillo_apagado(vsync, alpha))),
            // Sin paso nuevo (en la pausa, o en red sin pasos), el último estado tal cual: si no, lo
            // interpolado volvería al paso anterior cada vez que el reloj diera la vuelta.
            _ if self.quieto => (1.0, None),
            _ => (alpha, None),
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = self.captura.take() {
            // En red, cuando el mundo ha llegado a `pasos`.
            let pasos: u32 = platform::arg("pasos")
                .and_then(|p| p.parse().ok())
                .unwrap_or(0);
            let listo =
                self.red.is_none() || self.escena.as_ref().is_some_and(|e| e.mundo.paso >= pasos);
            if listo {
                self.capturar(&path);
            } else {
                self.captura = Some(path);
            }
        }
        if let Pantalla::Video(_) = self.pantalla {
            self.window.pre_present_notify();
            self.renderer.render_2d([0; 3], &[]);
            return;
        }
        if let Pantalla::Fija(f, _) = &self.pantalla {
            let prims = f.primitivas();
            self.window.pre_present_notify();
            self.renderer.render_2d([0; 3], &prims);
            return;
        }
        if let (Pantalla::Shell, Some(sh)) = (&self.pantalla, &self.shell) {
            let prims = sh.primitivas();
            self.window.pre_present_notify();
            self.renderer.render_2d([0; 3], &prims);
            return;
        }
        if let Pantalla::Fin { pasos, color } = self.pantalla {
            // La barra de carga (`ClearImage` en 0x8E, 0xCF, de 6 de alto) crece de 0x1E a 0xF1.
            let hecho = u32::from(PASOS_FIN - pasos.min(PASOS_FIN));
            let ancho = 0x1E + ((0xF1 - 0x1E) * hecho / u32::from(PASOS_FIN)) as i16;
            let barra = render::Prim2d::F4 {
                xy: [
                    [0x8E, 0xCF],
                    [0x8E + ancho, 0xCF],
                    [0x8E, 0xCF + 6],
                    [0x8E + ancho, 0xCF + 6],
                ],
                color,
                blend: None,
            };
            self.window.pre_present_notify();
            self.renderer.render_2d([0; 3], &[barra]);
            return;
        }
        self.dibujar(alpha, apagado, false);
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.renderer.resize(width, height);
    }
}

impl Drop for Visor {
    /// Al salir se guardan la grabación y la traza de la sesión.
    fn drop(&mut self) {
        self.terminar_sesion();
    }
}

/// Punto de entrada común a escritorio y web.
pub fn run() {
    platform::run::<Visor>(Options::from_env("openpatterson"));
}

/// Las líneas del marcador (`Player_ShowScore`): las bajas de cada jugador y, con límite de tiempo, lo
/// que queda (a 30 pasos por segundo).
fn marcador(e: &Escena) -> Vec<String> {
    let mut out: Vec<String> = e
        .mundo
        .jugadores
        .iter()
        .enumerate()
        .map(|(k, j)| {
            let nombre = e.nombres.get(k).map_or("", String::as_str);
            assets::dos_jugadores::linea_marcador(nombre, i32::from(j.partida.bajas))
        })
        .collect();
    let limite = e.mundo.partida.limite_tiempo;
    if limite != -1 {
        let d = (limite as u32).saturating_sub(e.mundo.paso);
        out.push(assets::dos_jugadores::linea_tiempo(d / 1800, d % 1800 / 30));
    }
    out
}

/// El comando de cada jugador de este equipo, uno por esquema de `esquemas`: el primero, el del `teclado` y el
/// mando de su plaza de `plazas`; el otro, el del suyo.
fn comandos_de(
    teclado: Comando,
    input: &Input,
    plazas: [Option<usize>; 2],
    esquemas: impl Iterator<Item = sim::mando::Config>,
) -> Vec<Comando> {
    let mut c = teclado;
    esquemas
        .zip(plazas)
        .map(|(cfg, plaza)| {
            if let Some(pad) = plaza.and_then(|p| pad_del_mando(input, p)) {
                con_mando(&cfg, &pad, &mut c);
            }
            std::mem::take(&mut c)
        })
        .collect()
}

/// Añade al comando `c` el mando, traducido con el esquema de control de serie del original
/// ([`sim::mando::comando`], la función pura que también sirve para pasar las grabaciones al nativo
/// del decomp). Los botones son los mantenidos y los pulsados y soltados desde el paso anterior; los
/// sticks pasan a los bytes del mando analógico. Las acciones se suman a las del teclado y los ejes
/// que ya da el teclado se quedan.
/// El mando de la plaza `plaza` como lo lee el juego (`PadRead`): los botones y los cuatro ejes en bytes.
fn pad_del_mando(input: &Input, plaza: usize) -> Option<sim::mando::Pad> {
    let m = input.mando_de(plaza)?;
    let [ix, iy, dx, dy] = m.ejes;
    let mut ejes = [0; 4];
    ejes[sim::mando::EJE_IX] = sim::mando::byte_de_eje(ix);
    ejes[sim::mando::EJE_IY] = sim::mando::byte_de_eje(iy);
    ejes[sim::mando::EJE_DX] = sim::mando::byte_de_eje(dx);
    ejes[sim::mando::EJE_DY] = sim::mando::byte_de_eje(dy);
    let botones = (0..16)
        .map(|k| 1u16 << k)
        .filter(|&b| input.boton_mando_de(plaza, b))
        .fold(0, |a, b| a | b);
    Some(sim::mando::Pad { botones, ejes })
}

/// Suma a `c` (el del teclado y el ratón) lo que da el mando `pad` con el esquema `cfg` (`CtlLoadScheme`): sus
/// acciones y, en los ejes que el teclado deja a 0, los suyos.
fn con_mando(cfg: &sim::mando::Config, pad: &sim::mando::Pad, c: &mut Comando) {
    let d = sim::mando::comando(cfg, pad);
    c.acciones |= d.acciones;
    for (actual, mando) in [
        (&mut c.andar, d.andar),
        (&mut c.lateral, d.lateral),
        (&mut c.girar, d.girar),
        (&mut c.mirar, d.mirar),
    ] {
        if *actual == 0 {
            *actual = mando;
        }
    }
}

/// Una imagen fija de la shell ([`game::shell::FIJA`]) como la dibuja la GPU, con ese tramado.
fn imagen_de_fija(rgba: Vec<u8>, tramado: render::Tramado) -> render::Image {
    let (width, height) = game::shell::FIJA;
    let mut img = render::Image {
        width,
        height,
        rgba,
    };
    // Son dos `POLY_FT4` de color neutro (`Shell_ShowStill`), un téxel por píxel: van tramados. Las de fin de nivel
    // no (`Screen_ShowImage`: sprites y `dtd` 0).
    img.tramar(tramado);
    img
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    /// Un nivel lanzado desde la shell lleva las opciones del mando del jugador 1 de la partida (`PlayerApplyOptions`):
    /// su esquema (el 5 con el mando digital), la vista del revés, FAST AIM, ZOOM AIM y la ayuda al apuntar; y los
    /// trucos de la shell con los de la línea de órdenes.
    #[test]
    fn el_nivel_de_la_shell_lleva_el_mando() {
        let base = Arranque {
            nivel: "1_1".into(),
            semilla: 7,
            jugadores: 1,
            animacion: None,
            vista: None,
            partida: sim::OpcionesPartida {
                trucos: 0x40,
                ..Default::default()
            },
        };
        let mut p = game::shell::progreso::Progreso {
            trucos_activos: 0x80,
            ..Default::default()
        };
        p.mandos[0] = game::shell::progreso::MandoJugador {
            invertir: true,
            ayuda: false,
            rapida: true,
            zoom: true,
            config: 3,
            ..Default::default()
        };
        // El jugador 2 no cuenta con uno solo.
        p.mandos[1].config = 2;
        let l = game::shell::progreso::Lanzado {
            mision: 1,
            nivel: 0,
        };
        let a = arranque_de_shell(&base, &p, &l, false);
        assert_eq!(a.nivel, l.id());
        assert_eq!(a.semilla, 7);
        assert_eq!(a.partida.trucos, 0xC0);
        let o = sim::OpcionesMando {
            esquema: 3,
            invertir: true,
            zoom: true,
            rapida: true,
            ayuda: false,
        };
        assert_eq!(a.partida.mandos, vec![o]);
        let a = arranque_de_shell(&base, &p, &l, true);
        assert_eq!(
            a.partida.mandos,
            vec![sim::OpcionesMando { esquema: 5, ..o }]
        );
        // En la partida a dos, las de cada uno.
        let dos = Arranque {
            jugadores: 2,
            ..base
        };
        let a = arranque_de_shell(&dos, &p, &l, false);
        assert_eq!(a.jugadores, 2);
        assert_eq!(a.partida.mandos[0], o);
        assert_eq!(a.partida.mandos[1].esquema, 2);
    }

    /// La partida a dos de la shell de principio a fin, con el teclado del jugador 1 y un solo mando, que es del 2: sin
    /// él no se empieza; con él se eligen los personajes, las opciones y se lanza; el nivel de LEVEL2P lleva lo
    /// elegido y corre; y al dejarlo se vuelve a `m_play` con todo como estaba, del que se sale al título, y la campaña
    /// sigue siendo de uno.
    #[test]
    fn la_partida_a_dos_ida_y_vuelta() {
        use game::shell::control::SFX_NO;
        use game::shell::flujo::Salida;
        use platform::mando::{Mando, PLAZAS, boton};
        let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
        let mut sh = shell::ShellApp::new(&mut disc).expect("la shell").shell;
        let mut reparto = reparto::Reparto::default();
        // Un paso como el de `Visor::tick`, con las teclas y el mando de la plaza 0 (`None`, sin enchufar).
        let mut paso = |sh: &mut game::shell::flujo::Shell, teclas: &[Key], mando: Option<u16>| {
            let mut input = Input::default();
            let m = mando.map(|botones| Mando {
                botones,
                ejes: [0.0; 4],
            });
            input.leer_mandos([m, None]);
            let conectadas: [bool; PLAZAS] = std::array::from_fn(|k| input.mando_de(k).is_some());
            let plazas = reparto.paso_shell(conectadas, sh.mando_solo_del_segundo());
            let t = shell::teclado_de_la_shell(|k| teclas.contains(&k));
            sh.paso_con(&shell::pads_de_la_shell(&input, plazas, t, 2));
            std::mem::take(&mut sh.salidas)
        };
        // Pulsa y suelta, y espera a que acabe lo que empiece.
        let mut pulsa = |sh: &mut game::shell::flujo::Shell, teclas: &[Key], mando: Option<u16>| {
            let mut v = Vec::new();
            for n in 0..90 {
                let (t, m) = if n < 4 {
                    (teclas, mando)
                } else {
                    (&[][..], mando.map(|_| 0))
                };
                v.extend(paso(sh, t, m));
            }
            v
        };
        let suena = |v: &[Salida], n: u16| {
            v.iter()
                .any(|o| matches!(o, Salida::Sonido { id, .. } if *id == n))
        };
        sh.empezar_en("m_title");
        pulsa(&mut sh, &[], None);
        // Con las flechas hasta la partida a dos, y la X del espacio.
        for _ in 0..3 {
            pulsa(&mut sh, &[Key::ArrowRight], None);
        }
        pulsa(&mut sh, &[Key::Space], None);
        assert_eq!(sh.nombre(), "m_play");
        // Sin el mando del 2, la negativa.
        let v = pulsa(&mut sh, &[Key::Space], None);
        assert!(suena(&v, SFX_NO));
        assert_eq!(sh.nombre(), "m_play");
        // A los personajes: el 1 con el teclado y el 2 con el mando, cada uno el suyo.
        pulsa(&mut sh, &[Key::ArrowLeft], Some(0));
        pulsa(&mut sh, &[Key::Space], Some(0));
        assert_eq!(sh.nombre(), "m_uniform");
        pulsa(&mut sh, &[Key::KeyD], Some(0));
        pulsa(&mut sh, &[Key::Space], Some(boton::DERECHA));
        assert_eq!(sh.dos.fijados.map(|f| f.is_some()), [true, false]);
        pulsa(&mut sh, &[], Some(boton::CRUZ));
        assert_eq!(sh.nombre(), "m_play");
        let personajes = sh.dos.partida.personajes;
        assert_ne!(personajes, [1, 0]);
        // Las opciones, con el teclado.
        for _ in 0..2 {
            pulsa(&mut sh, &[Key::ArrowRight], Some(0));
        }
        pulsa(&mut sh, &[Key::Enter], Some(0));
        assert_eq!(sh.nombre(), "m_multopt");
        pulsa(&mut sh, &[Key::Space], Some(0));
        pulsa(&mut sh, &[Key::ArrowRight], Some(0));
        pulsa(&mut sh, &[Key::Space], Some(0));
        pulsa(&mut sh, &[Key::Escape], Some(0));
        assert_eq!(sh.nombre(), "m_play");
        let elegida = game::shell::dos::PartidaDos {
            limite: 1,
            armas: 1,
            escenario: 0,
            personajes,
        };
        assert_eq!(sh.dos.partida, elegida);
        // Empezar: la primera fila es la anterior a la de las opciones.
        while sh.menus.pantallas[sh.actual].cursor != game::shell::dos::FILA_EMPEZAR {
            pulsa(&mut sh, &[Key::ArrowLeft], Some(0));
        }
        let v = pulsa(&mut sh, &[Key::Enter], Some(0));
        let Some(Salida::JugarDos(d)) = v.iter().find(|o| matches!(o, Salida::JugarDos(_))) else {
            panic!("no se lanza: {v:?}");
        };
        assert_eq!(*d, elegida);

        // El nivel, con el truco de la línea de órdenes y el de la shell, y las opciones del mando de cada uno.
        let base = Arranque {
            nivel: "1_1".into(),
            semilla: 7,
            jugadores: 1,
            animacion: None,
            vista: None,
            partida: sim::OpcionesPartida {
                trucos: 0x40,
                ..Default::default()
            },
        };
        sh.progreso.trucos_activos = 0x80;
        sh.progreso.mandos[1].config = 2;
        let a = arranque_de_dos(&base, &sh.progreso, d, false);
        assert_eq!((a.nivel.as_str(), a.jugadores), ("12_4", 2));
        let o = &a.partida;
        assert_eq!((o.limite, o.armas, o.personajes), (Some(1), 1, personajes));
        assert_eq!((o.trucos, o.salud), (0xC0, None));
        assert_eq!([o.mando(0).esquema, o.mando(1).esquema], [1, 2]);
        let nivel = nivel::cargar_con(&mut disc, &a.nivel, &a.partida).expect("el nivel");
        assert!(nivel.partida);
        assert_eq!(locales_de(nivel.partida, a.jugadores), [0, 1]);
        let escenario = game::escenario::escenario(&nivel);
        let mut mundo = game::partida::crear(&nivel, &a);
        for _ in 0..30 {
            mundo.paso(&escenario, &[Comando::default(); 2]);
        }
        assert!(escenario.partida.activa && mundo.jugadores.len() == 2);

        // Se deja (la pausa o SELECT): otra vez en `m_play`, con lo elegido y sin tocar el progreso.
        let antes = sh.progreso.clone();
        sh.volver(None);
        pulsa(&mut sh, &[], Some(0));
        assert_eq!(sh.nombre(), "m_play");
        assert_eq!((&sh.dos.partida, &sh.progreso), (&elegida, &antes));
        pulsa(&mut sh, &[Key::Escape], Some(0));
        assert_eq!(sh.nombre(), "m_title");
        // Un nivel de la campaña sale otra vez de la línea de órdenes.
        let l = game::shell::progreso::Lanzado {
            mision: 1,
            nivel: 0,
        };
        let a = arranque_de_shell(&base, &sh.progreso, &l, false);
        assert_eq!((a.jugadores, a.partida.limite), (1, None));
    }

    /// El mando se traduce con el esquema del jugador: la X dispara en el 1 y enfunda en el 2; los ejes que da el
    /// teclado se quedan.
    #[test]
    fn el_mando_con_el_esquema_del_jugador() {
        let pad = sim::mando::Pad {
            botones: platform::mando::boton::CRUZ,
            ejes: [sim::mando::CENTRO; 4],
        };
        for (n, accion) in [(1, accion::DISPARAR), (2, accion::ENFUNDAR)] {
            let mut c = Comando {
                andar: 127,
                ..Comando::default()
            };
            con_mando(&sim::mando::esquema(n, false), &pad, &mut c);
            assert_eq!((c.acciones, c.andar), (accion, 127), "esquema {n}");
        }
    }

    /// En la pantalla partida cada uno lleva lo de su mando con su esquema, y el primero además el teclado; y
    /// cada comando va a su jugador.
    #[test]
    fn el_comando_de_cada_jugador() {
        use platform::mando::Mando;
        let mut input = Input::default();
        let m = |botones| {
            Some(Mando {
                botones,
                ejes: [0.0; 4],
            })
        };
        input.leer_mandos([m(boton::CRUZ), m(boton::CRUZ)]);
        let teclado = Comando {
            andar: 127,
            ..Comando::default()
        };
        let esquemas = || [1, 2].map(|n| sim::mando::esquema(n, false)).into_iter();
        let c = comandos_de(teclado, &input, [Some(0), Some(1)], esquemas());
        let ve = |c: &[Comando]| -> Vec<_> { c.iter().map(|c| (c.andar, c.acciones)).collect() };
        assert_eq!(ve(&c), [(127, accion::DISPARAR), (0, accion::ENFUNDAR)]);
        // El primero sin mando: el teclado.
        let c = comandos_de(teclado, &input, [None, Some(0)], esquemas());
        assert_eq!(ve(&c), [(127, 0), (0, accion::ENFUNDAR)]);
        let dos = de_la_partida(&[Local::new(0), Local::new(1)], &c);
        assert_eq!(ve(&dos), ve(&c));
        // El que fue el 2 en una partida en red: el 0 y el 1, quietos.
        let tras_red = de_la_partida(&[Local::new(2)], &c);
        assert_eq!(ve(&tras_red), [(0, 0), (0, 0), (127, 0)]);
    }

    /// La cámara no barre el mapa cuando el jugador aparece en otro sitio; en los demás pasos va del anterior al nuevo.
    #[test]
    fn la_camara_aparece_sin_camino() {
        use personajes::saltos;
        for salto in saltos::SALTOS {
            let (esc, mut m) = saltos::mundo();
            let mut l = Local::new(0);
            l.saltar(&m);
            saltos::dar(salto, &esc, &mut m, |m| {
                l.prev = l.camera;
                l.seguir(m, (0, 0));
            });
            assert_eq!(l.prev.pos, l.camera.pos, "{salto:?}");
            assert_eq!(l.prev.yaw, l.camera.yaw, "{salto:?}");
            let antes = l.camera.pos;
            saltos::andar(&esc, &mut m);
            l.prev = l.camera;
            l.seguir(&m, (0, 0));
            assert_eq!(l.prev.pos, antes);
            assert_ne!(l.camera.pos, antes);
        }
    }

    /// La cámara del muerto (`CAM_BODY`) es la de los tres puntos de su cuerpo, y entre dos pasos la mirada va por el
    /// camino corto y la pantalla gira con ella.
    #[test]
    fn la_camara_del_muerto_es_la_de_su_cuerpo() {
        let (esc, mut m) = personajes::saltos::mundo();
        let mut l = Local::new(0);
        l.saltar(&m);
        let v = m.jugadores[0].partida.visible.as_mut().unwrap();
        v.vista = Some([[0, -200, 0], [-200, -200, 0], [0, 0, 200]]);
        l.seguir(&m, (0, 0));
        l.prev = l.camera;
        assert!(l.camera.forward().angle_between(Vec3::NEG_X) < 1e-3);
        let v = m.jugadores[0].partida.visible.as_mut().unwrap();
        v.vista = Some([[0, -100, 0], [-200, 100, 0], [0, 0, 200]]);
        l.seguir(&m, (0, 0));
        let c = l.vista(0.5);
        assert_eq!(c.pos, Vec3::new(0.0, -150.0, 0.0));
        let medio = (l.prev.forward() + l.camera.forward()).normalize();
        assert!(c.forward().angle_between(medio) < 1e-3, "{c:?}");
        for (alpha, a) in [(0.0, l.prev), (1.0, l.camera)] {
            let c = l.vista(alpha);
            assert!(c.forward().angle_between(a.forward()) < 1e-3);
            assert!(c.down().angle_between(a.down()) < 1e-2, "{alpha}");
        }
        // Al pasar mirando casi al techo, por el techo y no dando la vuelta.
        for z in [40, -40] {
            l.prev = l.camera;
            let v = m.jugadores[0].partida.visible.as_mut().unwrap();
            v.vista = Some([[0; 3], [0, -200, z], [50, 0, 0]]);
            l.seguir(&m, (0, 0));
        }
        assert!(l.vista(0.5).forward().angle_between(Vec3::NEG_Y) < 1e-3);
        // De vuelta en primera persona, la pantalla está derecha.
        m.jugadores[0].partida.visible.as_mut().unwrap().vista = None;
        personajes::saltos::parar(&esc, &mut m);
        l.seguir(&m, (0, 0));
        assert_eq!(l.camera.roll, 0.0);
    }

    /// El que entra en una partida en marcha con una plaza nueva nace en el primer paso que se le reproduce, cuando ya
    /// se ha buscado su cámara: sale en su sitio, sin camino desde el origen.
    #[test]
    fn la_camara_del_que_entra_no_cruza_el_mapa() {
        let (esc, mut m) = personajes::saltos::mundo();
        let mut l = Local::new(2);
        l.saltar(&m);
        let paso = |l: &mut Local, m: &mut Mundo| {
            m.paso(&esc, &[Comando::default(); 3]);
            l.prev = l.camera;
            l.seguir(m, (0, 0));
        };
        paso(&mut l, &mut m);
        assert_ne!(l.camera.pos, Camera::default().pos);
        assert_eq!(l.prev.pos, l.camera.pos);
        assert!(m.jugadores[2].aparece && !m.jugadores[0].aparece);
        paso(&mut l, &mut m);
        assert!(!m.jugadores[2].aparece);
    }

    /// Los dos de la pantalla partida oyen, cada uno desde su cámara.
    #[test]
    fn oyen_los_dos() {
        let mut l = [Local::new(0), Local::new(1)];
        l[1].camera.yaw = 1.0;
        let v: Vec<_> = oyentes(&l).iter().map(|(k, c)| (*k, c.yaw)).collect();
        assert_eq!(v, [(0, 0.0), (1, 1.0)]);
    }

    /// El marcador de cada uno en LEVEL2P: al morir, al volver, con SELECT solo vivo, y cuándo se reescribe.
    #[test]
    fn el_marcador_de_cada_vista() {
        let lineas = |s: &str| vec![s.to_owned()];
        let mut v = VistaEscena::default();
        let vivo = PasoVista {
            con_tiempo: true,
            paso: 1,
            ..Default::default()
        };
        // Sin enseñar, nada lo escribe.
        let muere = PasoVista {
            muere: true,
            ..vivo
        };
        v.paso(muere, &lineas("a"));
        assert!(v.marcador.is_empty());
        v.select(false, lineas("a"));
        assert_eq!(v.marcador, ["a"]);
        let en = |paso, muerto| PasoVista {
            paso,
            muerto,
            marcador: muerto,
            ..vivo
        };
        for (p, l, queda) in [
            (vivo, "b", "a"),
            (muere, "c", "c"),
            (en(0x20, false), "d", "c"),
            (en(0x100, false), "e", "e"),
            // Al morir, se escribe; muerto, cada 32.
            (en(0x101, true), "f", "f"),
            (en(0x110, true), "g", "f"),
            (en(0x120, true), "h", "h"),
            (
                PasoVista {
                    con_tiempo: false,
                    ..en(0x140, true)
                },
                "i",
                "h",
            ),
        ] {
            v.paso(p, &lineas(l));
            assert_eq!(v.marcador, [queda]);
        }
        // Muerto, SELECT no lo quita; al volver, se quita; vivo, SELECT lo pone y lo quita.
        v.select(true, lineas("j"));
        assert_eq!(v.marcador, ["h"]);
        v.paso(vivo, &lineas("k"));
        assert!(v.marcador.is_empty());
        v.select(true, lineas("k"));
        assert!(v.marcador.is_empty());
        v.select(false, lineas("k"));
        assert_eq!(v.marcador, ["k"]);
        v.select(false, lineas("l"));
        assert!(v.marcador.is_empty());
        // Acabada la partida, los resultados van en su lugar.
        v.select(false, lineas("m"));
        v.paso(
            PasoVista {
                acabada: true,
                ..vivo
            },
            &lineas("n"),
        );
        assert!(v.marcador.is_empty());
    }

    /// Los fundidos de reaparecer son de la vista de quien vuelve, y duran sus pasos.
    #[test]
    fn el_fundido_de_cada_vista() {
        let mut v = VistaEscena::default();
        v.paso(PasoVista::default(), &[]);
        assert_eq!(v.reaparicion, None);
        let vuelve = PasoVista {
            vuelve: true,
            ..Default::default()
        };
        v.paso(vuelve, &[]);
        assert_eq!(v.reaparicion, Some(1));
        assert_eq!(hud::fundidos_reaparicion(1), [Some(51), None]);
        for n in 2..=hud::FIN_REAPARICION {
            v.paso(PasoVista::default(), &[]);
            assert_eq!(v.reaparicion, Some(n));
        }
        v.paso(PasoVista::default(), &[]);
        assert_eq!(v.reaparicion, None);
    }

    /// Dos jugadores en este equipo solo en los mapas de partida; lo demás, uno.
    #[test]
    fn cuantos_juegan_en_este_equipo() {
        for (nivel, pedidos, n) in [
            ("12_1", None, 1),
            ("12_1", Some("1"), 1),
            ("12_1", Some("2"), 2),
            ("12_1", Some("3"), 1),
            ("1_1", Some("2"), 1),
        ] {
            assert_eq!(jugadores_locales(nivel, pedidos), n, "{nivel} {pedidos:?}");
        }
        assert_eq!(locales_de(true, 2), [0, 1]);
        assert_eq!(locales_de(true, 1), [0]);
        // Las grabaciones a dos en un nivel de LEVEL se ven desde el primero, como antes.
        assert_eq!(locales_de(false, 2), [0]);
    }

    #[test]
    fn vista_en_unidades() {
        assert_eq!(
            parse_vista("-7662, 150,15418.4,90,-45"),
            Some([-7662, 150, 15418, 1024, -512])
        );
        assert_eq!(parse_vista("1,2,3"), None);
    }

    /// Con `OPENPATTERSON_DISC`, carga cada nivel de la misión 1, avanza su partida y lo dibuja sin
    /// ventana desde el punto de inicio. Sin la variable, se salta: el repositorio no contiene datos
    /// del disco.
    /// Un vídeo se reproduce desde el disco por sectores: fotogramas de 320 × 240 con su audio, al
    /// ritmo del lector. Con `OPENPATTERSON_CAPTURAS`, el fotograma de los 3 s en PNG.
    #[test]
    fn video_por_sectores() {
        let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
        let mut v = video::Video::abrir(&mut disc, r"\MOVIE\INTRO\MEDAL.STR", u32::MAX, true)
            .expect("abrir el vídeo");
        let (mut fotogramas, mut muestras, mut hz) = (0, 0, 0);
        let t0 = std::time::Instant::now();
        let mut ultima = None;
        // 3 s.
        for _ in 0..90 {
            v.avanzar(&mut disc, 1.0 / 29.97, |h, pcm| {
                hz = h;
                muestras += pcm.len() / 2;
            });
            if let Some(img) = v.imagen() {
                assert_eq!((img.width, img.height), (320, 240));
                fotogramas += 1;
                ultima = Some(img);
            }
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        eprintln!("vídeo: {fotogramas} fotogramas y {muestras} muestras a {hz} Hz en {ms:.0} ms");
        assert!(fotogramas >= 40, "{fotogramas} fotogramas en 3 s");
        // 37 800 Hz durante 3 s, más lo que se adelanta el primer trozo.
        assert_eq!(hz, 37_800);
        assert!(
            (muestras as i64 - 3 * 37_800).abs() < 37_800 / 2,
            "{muestras} muestras"
        );
        assert!(!v.acabado);
        if let (Some(dir), Some(img)) = (std::env::var_os("OPENPATTERSON_CAPTURAS"), ultima) {
            let f = std::path::Path::new(&dir).join("video.png");
            let mut enc = png::Encoder::new(
                std::io::BufWriter::new(std::fs::File::create(f).unwrap()),
                img.width,
                img.height,
            );
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()
                .unwrap()
                .write_image_data(&img.rgba)
                .unwrap();
        }
    }

    /// Las imágenes de fin de nivel y la de salir al menú se leen del disco y se dibujan a pantalla
    /// completa. Con `OPENPATTERSON_CAPTURAS=<carpeta>` se guardan en PNG para verlas.
    #[test]
    fn pantallas_de_fin() {
        let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let Some((_turno, mut gpu)) = crate::gpu_pruebas::gpu() else {
            return;
        };
        let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
        let nivel = nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
        let rutas = [("9_4", true), ("1_1", true), ("1_1", false)]
            .map(|(id, completo)| nivel::imagen_de_fin(&nivel.tablas, id, completo));
        let salida = nivel::imagen_de_salida(&nivel.tablas);
        for fin in rutas.into_iter().chain([salida]) {
            let (ruta, _) = fin.expect("ruta");
            let (width, height, rgba) = nivel::imagen(&mut disc, ruta).expect("imagen");
            assert_eq!((width, height), (512, 240), "{ruta}");
            gpu.set_image(Some(&render::Image {
                width,
                height,
                rgba,
            }));
            let camera = Camera::default();
            let img = gpu.capture_with_hud(&Frame::vacio(&camera, [0; 3]), &[], 640, 480);
            let claros = img.rgba.chunks_exact(4).filter(|p| p[0] > 40).count();
            assert!(claros > 640 * 480 / 20, "{ruta}: casi negra");
            if let Some(dir) = std::env::var_os("OPENPATTERSON_CAPTURAS") {
                let f = std::path::Path::new(&dir).join(format!(
                    "{}.png",
                    ruta.trim_start_matches('\\').replace('.', "_")
                ));
                let mut enc = png::Encoder::new(
                    std::io::BufWriter::new(std::fs::File::create(f).unwrap()),
                    img.width,
                    img.height,
                );
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                enc.write_header()
                    .unwrap()
                    .write_image_data(&img.rgba)
                    .unwrap();
            }
        }
    }

    /// El HUD de las dos mitades en un mapa de partida (`DrawFrame` de LEVEL2P): nada empieza por debajo de las
    /// 120 líneas; encima de todo, el radar y la línea de separación (y 0x76 a 0x78 arriba, 0 a 2 abajo), que
    /// en la pausa faltan; la mira, donde la lleva la simulación (0x100, 0x47); y los dos paneles.
    #[test]
    fn el_hud_de_cada_mitad() {
        use render::Prim2d;
        let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
        let nivel = nivel::cargar(&mut disc, "12_1").expect("cargar el nivel");
        // Ningún mapa de partida trae la máscara de la mira telescópica (ni el fusil): la de 1_2.
        let con_mascara = nivel::cargar(&mut disc, "1_2").expect("cargar el nivel");
        assert!(con_mascara.bsd.obj_def(hud::MODELO_MASCARA).is_some());
        let esc = game::escenario::escenario(&nivel);
        let mut mundo = game::partida::crear(
            &nivel,
            &Arranque {
                nivel: "12_1".into(),
                jugadores: 2,
                ..Default::default()
            },
        );
        mundo.paso(&esc, &[]);
        for j in &mut mundo.jugadores {
            j.armas.apuntando = true;
            j.sin_mira = false;
        }
        let mundo = std::cell::RefCell::new(mundo);
        let nombres = ["A".to_owned(), "B".to_owned()];
        let marcador = ["A 1".to_owned()];
        let con = |k: usize, pausa: Option<&pausa::Pausa>, pantalla: hud::Pantalla| {
            hud::primitivas(
                &mundo.borrow(),
                &esc,
                &nivel.tablas,
                k,
                pausa,
                hud::Pantalla {
                    mitad: Some(hud::Mitad {
                        k,
                        faltan: [false; 2],
                    }),
                    ..pantalla
                },
                con_mascara.bsd.obj_def(hud::MODELO_MASCARA),
                Some(&hud::Partida {
                    tablas2p: &nivel.tablas2p,
                    nombres: &nombres,
                    marcador: &marcador,
                }),
            )
        };
        let hud = |k: usize, p: Option<&pausa::Pausa>| con(k, p, hud::Pantalla::default());
        let gris = [0x1E, 0x1E, 0x22];
        let separa = |p: &Prim2d| matches!(p, Prim2d::F4 { color, .. } if *color == gris);
        let propia =
            |p: &Prim2d| matches!(p, Prim2d::LineF2 { color, .. } if *color == [0x40, 0x40, 0xDC]);
        for (k, y) in [(0, [0x76, 0x78]), (1, [0, 2])] {
            let v = hud(k, None);
            let Some(&Prim2d::F4 { xy, color, .. }) = v.last() else {
                panic!("sin línea de separación");
            };
            assert_eq!((color, [xy[0][1], xy[3][1]]), (gris, y));
            assert!(propia(&v[v.len() - 2]), "el radar, justo debajo");
            // La mira: sus trazos rodean (0x100, 0x47).
            let trazo = |tramada| Prim2d::LineF2 {
                a: [0x100, 0x47 - 0xC],
                b: [0x100, 0x47 - 5],
                color: [0x80, 0x20, 0x20],
                blend: None,
                tramada,
            };
            assert!(v.contains(&trazo(true)), "vista {k}");
            for p in &v {
                if let Prim2d::Sprt { xy, .. } = p {
                    assert!(xy[1] < 0x78, "{p:?}");
                }
            }
            let p = pausa::Pausa::de_dos(1, false);
            let v = hud(k, Some(&p));
            assert!(!v.iter().any(|p| separa(p) || propia(p)));
            let panel = |p: &&Prim2d| matches!(p, Prim2d::F4 { xy, color: [0x6D, 0x77, 0x52], .. } if xy[3] == [512, 0x78]);
            assert_eq!(v.iter().filter(panel).count(), 2);
            // La mira de `Player_DrawAimCross`, justo encima del panel y sin tramar; con una animación que la suelta va
            // a la entrada 1: debajo del panel y tramada.
            let en = |v: &[Prim2d], q: Prim2d| v.iter().position(|p| *p == q);
            let ultimo = |v: &[Prim2d]| v.iter().rposition(|p| panel(&p)).expect("el panel");
            assert_eq!(en(&v, trazo(true)), None, "vista {k}");
            // Es el primero de los cuatro que se enlazan: el último que se dibuja.
            assert_eq!(en(&v, trazo(false)), Some(ultimo(&v) + 4), "vista {k}");
            mundo.borrow_mut().jugadores[k].sin_mira = true;
            let suelta = hud(k, Some(&p));
            mundo.borrow_mut().jugadores[k].sin_mira = false;
            assert_eq!(en(&suelta, trazo(false)), None, "vista {k}");
            assert!(en(&suelta, trazo(true)).expect("la mira") < ultimo(&suelta));
            // El marcador sigue en la pausa (una letra de su primera línea, en y 0x30).
            let letra = |v: &[Prim2d]| {
                v.iter()
                    .any(|p| matches!(p, Prim2d::Sprt { xy, .. } if xy[1] == 0x30))
            };
            assert!(letra(&v) && letra(&hud(k, None)), "vista {k}");
        }
        // El fundido de reaparecer (51 en el paso 1) y el destello, en toda la vista.
        let v = con(
            1,
            None,
            hud::Pantalla {
                reaparicion: Some(1),
                destello: Some(0x33),
                ..Default::default()
            },
        );
        assert!(v.contains(&hud::restar(0x33)));
        assert!(v.contains(&hud::toda_la_vista([0x33; 3], 1)));
        // Con la mira telescópica, la máscara de la media pantalla: los lados, de 0x80, y la cruz por
        // (0x100, 0x3C).
        for j in &mut mundo.borrow_mut().jugadores {
            j.armas.mira = true;
        }
        let v = hud(0, None);
        let cruz = |a, b| Prim2d::LineF2 {
            a,
            b,
            color: [0x80; 3],
            blend: None,
            tramada: true,
        };
        assert!(v.contains(&cruz([0x80, 0x3C], [0x180, 0x3C])));
        assert!(v.contains(&cruz([0x100, 0], [0x100, 0x78])));
        for x in [0, 0x180] {
            assert!(v.contains(&Prim2d::F4 {
                xy: [[x, 0], [x + 0x80, 0], [x, 0x78], [x + 0x80, 0x78]],
                color: [0xC, 4, 0],
                blend: None,
            }));
        }
    }

    /// Las imágenes fijas de la shell salen tramadas: un gris de 13 baja a 12 donde la matriz de la GPU resta (−4 en
    /// la primera celda) y se queda donde no (0 en la siguiente).
    #[test]
    fn la_imagen_fija_va_tramada() {
        let (w, h) = game::shell::FIJA;
        let gris = || [107, 107, 107, 255].repeat((w * h) as usize);
        let img = imagen_de_fija(gris(), render::Tramado::Ps1);
        assert_eq!((img.width, img.height), (w, h));
        assert_eq!(img.pixel(0, 0), [99, 99, 99, 255]);
        assert_eq!(img.pixel(1, 0), [107, 107, 107, 255]);
        // Con el color completo no cambia.
        assert_eq!(imagen_de_fija(gris(), render::Tramado::No).rgba, gris());
    }

    #[test]
    fn mision_1_se_dibuja() {
        let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let Some((_turno, mut gpu)) = crate::gpu_pruebas::gpu() else {
            return;
        };
        let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
        let ids: Vec<String> = nivel::ids(&disc)
            .into_iter()
            .filter(|id| id.starts_with("1_"))
            .collect();
        assert_eq!(ids, ["1_1", "1_2", "1_3"]);
        for id in &ids {
            let nivel = nivel::cargar(&mut disc, id).expect("cargar el nivel");
            let mut mundo = game::partida::crear(
                &nivel,
                &Arranque {
                    nivel: id.clone(),
                    jugadores: 1,
                    ..Default::default()
                },
            );
            gpu.upload_vram(0, 0, 1024, 512, &nivel.vram.data);
            let mut meshes = Vec::new();
            let mut draws = Vec::new();
            for tsp in &nivel.tsps {
                let id = gpu.create_mesh(&render::escena::tsp_mesh(tsp));
                meshes.push(id);
                draws.push(Draw {
                    mesh: id,
                    model: Mat4::IDENTITY,
                });
            }
            for o in nivel.objetos() {
                let Some(def) = nivel.bsd.obj_def(o.def) else {
                    continue;
                };
                if nivel::tiene_esqueleto(def) {
                    continue;
                }
                if let Some(m) = render::escena::objdef_mesh(def) {
                    let id = gpu.create_mesh(&m);
                    meshes.push(id);
                    let model = render::escena::obj_matrix(o.pos, o.rot, def.scale);
                    draws.push(Draw { mesh: id, model });
                }
            }
            // Los soldados los crean los guiones según avanza el jugador: aquí, todos.
            let escenario = game::escenario::escenario(&nivel);
            for k in 0..escenario.soldados.len() {
                mundo.add_enemigo(&escenario, k as u16);
            }
            let mut sin_malla = 0;
            let mut personajes = personajes_de(&mut gpu, &nivel, &mundo, &mut sin_malla);
            assert!(personajes.len() > 0, "{id}: sin personajes");
            for _ in 0..30 {
                mundo.paso(&escenario, &[]);
                personajes.sync(&mut gpu, &nivel.bsd, &escenario, &mundo);
                personajes.posar(&mut gpu, &nivel.bsd, 1.0);
            }
            draws.extend(personajes.draws(1.0, &|_, _| true));
            let camera = camara(&mundo, 0, (0, 0)).expect("jugador 0");
            let (inicio, _) = nivel.inicio(0).expect("punto de inicio");
            assert_eq!(camera.pos.x, f32::from(inicio[0]));
            // Magenta: 255 y 0 salen iguales con cualquier conversión.
            let clear = [255, 0, 255];
            let img = gpu.capture(
                &Frame {
                    camera: &camera,
                    clear,
                    sky: None,
                    fog: None,
                    anim_colors: None,
                    luz: None,
                    draws: &draws,
                    encima: &[],
                },
                320,
                240,
            );
            // Lo dibujado tapa al menos la mitad del fondo.
            let fondo = img.rgba.chunks(4).filter(|p| p[..3] == clear).count();
            assert!(fondo * 2 < 320 * 240, "{id}: {fondo} píxeles de fondo");
            for m in meshes.into_iter().chain(personajes.meshes()) {
                gpu.free_mesh(m);
            }
        }
    }
}
