//! El menú de pausa de un jugador (`Pause_Update`, `docs/motor/hud.md` del decomp): el panel con los
//! objetivos, las bajas y continuar o salir, y la confirmación de salir. Vive en la aplicación: la
//! simulación no avanza mientras dura.
//!
//! El de la pantalla partida (`Pause_Update` de LEVEL2P, main_loop.c:703-878) hace lo mismo con el mando
//! del jugador que la abrió ([`Pausa::jugador`]), se abre también al desconectarse uno ([`que_abre`]) y
//! reparte el panel y sus textos en las dos mitades ([`Pausa::textos_mitad`]).

use assets::armas::{Pausa as T, Tables};
use platform::mando::boton;
use platform::{Input, Key};
use render::Prim2d;
use sim::Mundo;

use crate::reparto::Reparto;

/// Lo que pide el jugador en la pausa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Salida {
    /// Sigue en pausa.
    Nada,
    /// Vuelve a la partida.
    Continuar,
    /// Abandona la partida (`LVL_QUIT`).
    Salir,
}

/// Lo que suena en un paso de la pausa: `Sound_Play` del banco 0 desde el jugador (`Pause_Update`,
/// `main_loop.c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Efecto {
    /// Cambiar de opción: `Sound_Play(0, SND0_PAUSE_MOVE, g_pPlayerObj, 0x10000, 0, 0x10000, …)`.
    Mover,
    /// Pulsar la X: `Sound_Play(0, SND0_CLICK, g_pPlayerObj, 0x20000, 0, 0x8000, …)`.
    Aceptar,
}

impl Efecto {
    /// La muestra del banco 0 (`SND0_PAUSE_MOVE` 0x21, `SND0_CLICK` 0x13, `level.h`), el volumen y el tono
    /// (16.16) que pide.
    pub fn sonido(self) -> (i16, i32, i32) {
        match self {
            Efecto::Mover => (0x21, 0x1_0000, 0x1_0000),
            Efecto::Aceptar => (0x13, 0x2_0000, 0x8000),
        }
    }
}

/// Lo que el jugador ha tocado en un paso, para [`Pausa::paso`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Teclas {
    /// START (Esc o P) pulsado en este paso.
    pub start: bool,
    /// Izquierda o derecha pulsadas en este paso.
    pub mover: bool,
    /// La X (Intro o espacio) pulsada en este paso, y si sigue abajo.
    pub aceptar: bool,
    pub aceptar_abajo: bool,
    /// Con mando analógico (`g_PadAnalog`), los ejes lateral y de giro (`CtlAxisValue` de `AXIS_STRAFE` y
    /// `AXIS_YAW`): en la pausa cambian la opción al pasar de suelto, o del otro lado, a un lado.
    pub analogico: bool,
    pub lateral: i32,
    pub giro: i32,
}

impl Teclas {
    /// Las de quien la abrió, el jugador `quien` (`g_PausePad`), con el mando de su plaza de `plazas`: la
    /// cruceta, la X y START. Con el del jugador 1, también las del teclado, que en la pantalla partida valen
    /// además si a ese jugador le falta el mando: izquierda y derecha o A y D, Intro o espacio (la X) y Esc o
    /// P (START).
    pub fn leer(input: &Input, quien: usize, plazas: [Option<usize>; 2]) -> Self {
        let plaza = plazas[quien];
        let teclado = quien == 0 || plaza.is_none();
        let aceptar = [Key::Enter, Key::NumpadEnter, Key::Space];
        let mover = [Key::ArrowLeft, Key::ArrowRight, Key::KeyA, Key::KeyD];
        let tecla = |teclas: &[Key]| teclado && teclas.iter().any(|&k| input.pressed(k));
        let pulsado = |m: u16| plaza.is_some_and(|p| input.pulsado_mando_de(p, m));
        let mando = plaza.and_then(|p| input.mando_de(p));
        Self {
            start: tecla(&[Key::Escape, Key::KeyP]) || pulsado(boton::START),
            mover: tecla(&mover) || pulsado(boton::IZQUIERDA | boton::DERECHA),
            aceptar: tecla(&aceptar) || pulsado(boton::CRUZ),
            aceptar_abajo: (teclado && aceptar.iter().any(|&k| input.held(k)))
                || plaza.is_some_and(|p| input.boton_mando_de(p, boton::CRUZ)),
            analogico: mando.is_some(),
            lateral: mando.map_or(0, |m| eje(m.ejes[sim::mando::EJE_DX])),
            giro: mando.map_or(0, |m| eje(m.ejes[sim::mando::EJE_IX])),
        }
    }
}

/// Quién abre la pausa en este paso y si es solo por la desconexión de su mando ([`que_abre`]): con START en
/// su mando (`plazas`) o, el jugador 1, con Esc, P o al irse de la ventana (`ausente`); y en la pantalla
/// partida (`dos`), quien se queda sin el suyo.
pub fn quien_abre(
    input: &Input,
    ausente: bool,
    plazas: [Option<usize>; 2],
    dos: Option<&Reparto>,
) -> Option<(usize, bool)> {
    let mut start = plazas.map(|p| p.is_some_and(|p| input.pulsado_mando_de(p, boton::START)));
    start[0] |= ausente || input.pressed(Key::Escape) || input.pressed(Key::KeyP);
    que_abre(start, dos.map_or([false; 2], Reparto::abren))
}

/// Quién abre la pausa de la partida a dos y si es solo por la desconexión de su mando (`Pause_Update` de
/// LEVEL2P), con los que han pulsado START y los que se han quedado sin mando: gana el primero, y un START
/// de cualquiera hace que se abra como con START.
fn que_abre(start: [bool; 2], faltan: [bool; 2]) -> Option<(usize, bool)> {
    let k = (0..2).find(|&k| start[k] || faltan[k])?;
    Some((k, start == [false; 2]))
}

/// Un eje del mando de escritorio (−1…1) como lo lee la partida (`sim::mando`).
fn eje(v: f32) -> i32 {
    i32::from(sim::mando::stick(sim::mando::byte_de_eje(v)))
}

/// `Pause_StrafeEdge` y `Pause_YawEdge`: el eje `v` pasa de suelto, o del otro lado, a un lado (y se apunta
/// ese lado); suelto, se olvida el lado.
fn borde(previo: &mut i32, v: i32) -> bool {
    if (v > 0 && *previo <= 0) || (v < 0 && *previo >= 0) {
        *previo = v;
        return true;
    }
    if v == 0 {
        *previo = 0;
    }
    false
}

/// Lo que tarda START en valer para cerrar la pausa abierta con START (`g_PauseStartDelay`).
const ESPERA_START: u8 = 0xA;

/// El estado del menú.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pausa {
    /// En la pantalla partida, el jugador cuyo mando la maneja (`g_PausePad`); con uno solo, 0.
    pub jugador: usize,
    /// En la confirmación de salir (`g_PauseConfirm`).
    confirmar: bool,
    /// Elegido «continuar» en el menú (`g_PauseResumeSel`) y «no» en la confirmación (`g_PauseNoSel`).
    continuar: bool,
    no: bool,
    /// La X se ha pulsado y se espera a que se suelte para actuar (`g_PauseKeyHeld`), y ya ha sonado
    /// su clic (`g_PauseKeySound`).
    sostenida: bool,
    sonada: bool,
    /// START ya cierra la pausa (`g_PauseStartArmed`) y los pasos que lleva esperando
    /// (`g_PauseStartDelay`).
    armada: bool,
    espera: u8,
    /// El último lado de los ejes lateral y de giro que cambió la opción (`g_PauseStrafePrev`, `g_PauseYawPrev`).
    lateral_previo: i32,
    giro_previo: i32,
    /// Lo que suena en el último paso ([`Efecto`]): como mucho uno.
    pub efecto: Option<Efecto>,
}

impl Default for Pausa {
    fn default() -> Self {
        Self::new()
    }
}

impl Pausa {
    /// La pausa recién abierta con START, con «continuar» elegido. La llamada a `Pause_Update` que la
    /// abre sigue con el menú y ya cuenta un paso de la espera de START.
    pub fn new() -> Self {
        Self {
            jugador: 0,
            confirmar: false,
            continuar: true,
            no: true,
            sostenida: false,
            sonada: false,
            armada: false,
            espera: 1,
            lateral_previo: 0,
            giro_previo: 0,
            efecto: None,
        }
    }

    /// La de la partida a dos que abre `jugador` ([`que_abre`]). Abierta por desconexión, START ya la
    /// cierra (`g_PauseStartArmed`, `g_PauseStartDelay` a 0xA).
    pub fn de_dos(jugador: usize, desconexion: bool) -> Self {
        let p = Self {
            jugador,
            ..Self::new()
        };
        if desconexion {
            Self {
                armada: true,
                espera: ESPERA_START,
                ..p
            }
        } else {
            p
        }
    }

    /// Un paso de `Pause_Update`: izquierda y derecha (o los ejes, [`Teclas::analogico`]) cambian la opción; la X actúa al soltarla
    /// (continuar, pedir la confirmación, o «sí» y «no» en ella); START vuelve a la partida, pero
    /// solo pasados [`ESPERA_START`] pasos desde que se abrió (la misma pulsación no la cierra). Cambiar
    /// de opción suena, y la X al pulsarla, una vez hasta soltarla ([`Self::efecto`]).
    pub fn paso(&mut self, t: Teclas) -> Salida {
        self.efecto = None;
        if self.confirmar {
            if t.aceptar || self.sostenida {
                self.sostenida = true;
                self.clic();
                if t.aceptar_abajo {
                    return Salida::Nada;
                }
                self.sonada = false;
                self.sostenida = false;
                if self.no {
                    return Salida::Continuar;
                }
                return Salida::Salir;
            }
            if self.movido(t) {
                self.efecto = Some(Efecto::Mover);
                self.no = !self.no;
            } else if self.start_cierra(t.start) {
                return Salida::Continuar;
            }
            return Salida::Nada;
        }
        if self.movido(t) {
            self.efecto = Some(Efecto::Mover);
            self.continuar = !self.continuar;
        } else if t.aceptar || self.sostenida {
            self.sostenida = true;
            self.clic();
            if !t.aceptar_abajo {
                self.sonada = false;
                self.sostenida = false;
                if self.continuar {
                    return Salida::Continuar;
                }
                self.confirmar = true;
                self.no = true;
                self.lateral_previo = 0;
                self.giro_previo = 0;
            }
        } else if self.start_cierra(t.start) {
            return Salida::Continuar;
        }
        Salida::Nada
    }

    /// El clic de la X, si aún no ha sonado en esta pulsación (`g_PauseKeySound`).
    fn clic(&mut self) {
        if !self.sonada {
            self.efecto = Some(Efecto::Aceptar);
            self.sonada = true;
        }
    }

    /// `PAUSE_MOVED`: izquierda o derecha pulsadas o, con mando analógico, un eje que pasa a un lado
    /// (`Pause_StrafeEdge` y, si no, `Pause_YawEdge`; cada una solo se mira si hace falta).
    fn movido(&mut self, t: Teclas) -> bool {
        t.mover
            || (t.analogico
                && (borde(&mut self.lateral_previo, t.lateral)
                    || borde(&mut self.giro_previo, t.giro)))
    }

    /// La rama de START de `Pause_Update`: armada, cierra con START; si no, cuenta la espera.
    fn start_cierra(&mut self, start: bool) -> bool {
        if self.armada {
            return start;
        }
        if self.espera >= ESPERA_START {
            self.armada = true;
        }
        self.espera = self.espera.saturating_add(1);
        false
    }

    /// El panel (`Panel_Create(0, 0, 0x200, 0xF0, 1, 0x6D, 0x77, 0x52, 2, 0, 1)`): dos capas
    /// semitransparentes (mezcla 0) de toda la pantalla; el bisel queda fuera. `Panel_DrawAll` lo enlaza
    /// tras los textos y los objetos: queda encima del icono y debajo de lo demás. En la pantalla partida,
    /// uno en cada mitad, de 0x78 de alto.
    pub fn panel(&self, alto: i16) -> Vec<Prim2d> {
        (0..2)
            .map(|_| Prim2d::F4 {
                xy: [[0, 0], [512, 0], [0, alto], [512, alto]],
                color: [0x6D, 0x77, 0x52],
                blend: Some(0),
            })
            .collect()
    }

    /// Los textos del panel (`ShowMain`, `ShowConfirm`), encima de todo el HUD.
    pub fn textos(&self, mundo: &Mundo, tablas: &Tables) -> Vec<Prim2d> {
        let mut out = Vec::new();
        let t = |k: T| {
            tablas
                .pause_texts
                .get(k as usize)
                .cloned()
                .unwrap_or_default()
        };
        let mut textos: Vec<([i16; 2], String, [u8; 3])> = Vec::new();
        let elegido = [0x80, 0x40, 0x40];
        let otro = [0x3F; 3];
        let naranja = [0x80, 0x60, 0x14];
        if self.confirmar {
            textos.push(([0xE8, 0x44], t(T::Salir), naranja));
            textos.push(([0xB2, 0x66], t(T::Seguro), naranja));
            textos.push(([0x30, 0xBC], t(T::Ayuda), [0x5E; 3]));
            let (si, no) = if self.no {
                (otro, elegido)
            } else {
                (elegido, otro)
            };
            textos.push(([0x136, 0x88], t(T::Si), si));
            textos.push(([0xB2, 0x88], t(T::No), no));
        } else {
            textos.push(([0xDC, 0x1C], t(T::Pausado), [0x80, 0x80, 0]));
            textos.push(([0x94, 0x30], t(T::Objetivos), [0x80; 3]));
            textos.push(([0x64, 0x44], t(T::Bajas), [0x64; 3]));
            textos.push(([0x1A0, 0x44], mundo.estadisticas.bajas.to_string(), naranja));
            textos.push(([0x30, 0xBC], t(T::Ayuda), [0x5E; 3]));
            let (x, mut y) = (0x30, 0x58);
            for o in &mundo.guiones.objetivos {
                textos.push(([x, y], t(T::Casilla), naranja));
                if o.hecho {
                    textos.push(([x, y], t(T::Marca), [0x80, 0, 0]));
                }
                let s = usize::try_from(o.texto)
                    .ok()
                    .and_then(|k| tablas.script_texts.get(k))
                    .cloned()
                    .unwrap_or_default();
                textos.push(([x + 0x18, y], s, naranja));
                y += 0x10;
            }
            let (c, s) = if self.continuar {
                (elegido, otro)
            } else {
                (otro, elegido)
            };
            textos.push(([0x64, 0xD0], t(T::Continuar), c));
            textos.push(([0x184, 0xD0], t(T::Salir), s));
        }
        for (xy, s, color) in &textos {
            crate::hud::texto(&mut out, tablas, *xy, s, *color, false);
        }
        out
    }

    /// Los textos de la mitad `m` en la pantalla partida (`DrawMain`, `DrawConfirm`).
    pub fn textos_mitad(
        &self,
        m: crate::hud::Mitad,
        tablas: &Tables,
        tablas2p: &assets::dos_jugadores::Tables2p,
    ) -> Vec<Prim2d> {
        let mut out = Vec::new();
        for (t, xy, color) in self.lineas_mitad(m.k, m.faltan) {
            let s = match t {
                Linea::Pausa(t) => tablas.pause_texts.get(t as usize),
                Linea::Conecta(k) => tablas2p.insert_controller.get(k),
            };
            let s = s.map_or("", String::as_str);
            crate::hud::texto(&mut out, tablas, xy, s, color, false);
        }
        out
    }

    /// Qué dice, dónde y de qué color, la mitad `k`.
    fn lineas_mitad(&self, k: usize, faltan: [bool; 2]) -> Vec<(Linea, [i16; 2], [u8; 3])> {
        let naranja = [0x80, 0x60, 0x14];
        let opcion = |elegida: bool| {
            if elegida {
                [0x80, 0x40, 0x40]
            } else {
                [0x3F; 3]
            }
        };
        let ayuda = (Linea::Pausa(T::Ayuda), [0x30, 0x44], [0x5E; 3]);
        let mut v = match (self.confirmar, k) {
            (false, 0) => vec![(Linea::Pausa(T::Pausado), [0xDC, 0x1C], [0x80, 0x80, 0])],
            (false, _) => vec![
                ayuda,
                (
                    Linea::Pausa(T::Continuar),
                    [0x64, 0x58],
                    opcion(self.continuar),
                ),
                (
                    Linea::Pausa(T::Salir),
                    [0x184, 0x58],
                    opcion(!self.continuar),
                ),
            ],
            (true, 0) => vec![
                (Linea::Pausa(T::Salir), [0xE8, 0x44], naranja),
                (Linea::Pausa(T::Seguro), [0xB2, 0x66], naranja),
            ],
            (true, _) => vec![
                ayuda,
                (Linea::Pausa(T::Si), [0x136, 0x10], opcion(!self.no)),
                (Linea::Pausa(T::No), [0xB2, 0x10], opcion(self.no)),
            ],
        };
        if !self.confirmar && faltan.get(k) == Some(&true) {
            let y = if k == 0 { 0x3A } else { 0x26 };
            v.push((Linea::Conecta(k), [0x1C, y], [0x64; 3]));
        }
        v
    }
}

/// Un texto de la pausa de dos: uno de los de la pausa de siempre o el del mando que le falta a un jugador
/// (`s_InsertController1`, `s_InsertController2`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Linea {
    Pausa(T),
    Conecta(usize),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Pause_Update` de LEVEL2P: el jugador 1 gana al 2, y con un START de cualquiera la pausa empieza a
    /// contar la espera aunque el otro se haya quedado sin mando.
    #[test]
    fn quien_abre_la_de_dos() {
        let (si, no) = (true, false);
        assert_eq!(que_abre([no, no], [no, no]), None);
        assert_eq!(que_abre([si, no], [no, no]), Some((0, false)));
        assert_eq!(que_abre([no, si], [no, no]), Some((1, false)));
        assert_eq!(que_abre([si, si], [no, no]), Some((0, false)));
        assert_eq!(que_abre([no, no], [no, si]), Some((1, true)));
        assert_eq!(que_abre([no, no], [si, si]), Some((0, true)));
        assert_eq!(que_abre([no, si], [si, no]), Some((0, false)));
    }

    /// Los dos mandos conectados, con estos botones recién pulsados.
    fn mandos(botones: [u16; 2]) -> Input {
        let mut i = Input::default();
        i.leer_mandos(botones.map(|botones| {
            Some(platform::mando::Mando {
                botones,
                ejes: [0.0; 4],
            })
        }));
        i
    }

    /// `g_PausePad`: la abre el START de cada mando, o la falta de uno, y solo la maneja el de quien la abrió.
    #[test]
    fn la_maneja_quien_la_abre() {
        let plazas = [Some(0), Some(1)];
        let r = Reparto::default();
        let abre = |b| quien_abre(&mandos(b), false, plazas, Some(&r));
        assert_eq!(abre([0, 0]), None);
        assert_eq!(abre([0, boton::START]), Some((1, false)));
        assert_eq!(abre([boton::START, 0]), Some((0, false)));
        assert_eq!(
            quien_abre(&mandos([0; 2]), true, plazas, Some(&r)),
            Some((0, false))
        );
        // Con uno solo, el suyo es el primero y nadie abre por desconexión.
        let mut r = Reparto::default();
        r.paso([true; 2]);
        r.paso([true, false]);
        let i = mandos([0; 2]);
        assert_eq!(
            quien_abre(&i, false, [Some(0), None], Some(&r)),
            Some((1, true))
        );
        assert_eq!(quien_abre(&i, false, [Some(0), None], None), None);

        let i = mandos([boton::CRUZ, boton::START]);
        let lee = |quien| {
            let t = Teclas::leer(&i, quien, plazas);
            (t.start, t.aceptar)
        };
        assert_eq!((lee(0), lee(1)), ((false, true), (true, false)));
    }

    /// Abierta por desconexión, START la cierra ya; abierta con START, tras 0xA pasos.
    #[test]
    fn por_desconexion_start_ya_cierra() {
        let start = Teclas {
            start: true,
            ..NADA
        };
        let mut p = Pausa::de_dos(1, true);
        assert_eq!((p.jugador, p.paso(start)), (1, Salida::Continuar));
        let mut p = Pausa::de_dos(1, false);
        assert_eq!(p.paso(start), Salida::Nada);
        for _ in 0..ESPERA_START {
            assert_eq!(p.paso(NADA), Salida::Nada);
        }
        assert_eq!(p.paso(start), Salida::Continuar);
    }

    /// Los textos de cada mitad (`DrawMain` y `DrawConfirm`, main_loop.c:657-702).
    #[test]
    fn los_textos_de_cada_mitad() {
        let mut p = Pausa::de_dos(0, false);
        let sitios = |p: &Pausa, k, faltan| -> Vec<_> {
            p.lineas_mitad(k, faltan)
                .into_iter()
                .map(|(l, xy, _)| (l, xy))
                .collect()
        };
        assert_eq!(
            sitios(&p, 0, [true, true]),
            [
                (Linea::Pausa(T::Pausado), [0xDC, 0x1C]),
                (Linea::Conecta(0), [0x1C, 0x3A])
            ]
        );
        assert_eq!(
            sitios(&p, 1, [true, true]),
            [
                (Linea::Pausa(T::Ayuda), [0x30, 0x44]),
                (Linea::Pausa(T::Continuar), [0x64, 0x58]),
                (Linea::Pausa(T::Salir), [0x184, 0x58]),
                (Linea::Conecta(1), [0x1C, 0x26])
            ]
        );
        assert_eq!(p.lineas_mitad(1, [false; 2])[1].2, [0x80, 0x40, 0x40]);
        p.confirmar = true;
        assert_eq!(
            sitios(&p, 0, [true, true]),
            [
                (Linea::Pausa(T::Salir), [0xE8, 0x44]),
                (Linea::Pausa(T::Seguro), [0xB2, 0x66])
            ]
        );
        assert_eq!(
            sitios(&p, 1, [true, true]),
            [
                (Linea::Pausa(T::Ayuda), [0x30, 0x44]),
                (Linea::Pausa(T::Si), [0x136, 0x10]),
                (Linea::Pausa(T::No), [0xB2, 0x10])
            ]
        );
    }

    const NADA: Teclas = Teclas {
        start: false,
        mover: false,
        aceptar: false,
        aceptar_abajo: false,
        analogico: false,
        lateral: 0,
        giro: 0,
    };

    /// La pausa del nativo del decomp (`grabaciones/oraculo/pausa_salir_1_1.pausa`: `nativo_level --pausa` con
    /// `tools/nativo/entradas/pausa_salir_1_1.txt`, que pausa, continúa, vuelve a pausar, mueve la opción con la
    /// cruceta y las dos palancas y sale confirmando): llamada a llamada, con lo que `Pause_Update` leyó de los
    /// mandos, la de aquí tiene que dejar la pausa igual y pedir los mismos sonidos (desde la v2 del volcado).
    #[test]
    fn igual_que_la_del_nativo() {
        let texto = include_str!("../../../grabaciones/oraculo/pausa_salir_1_1.pausa");
        let mut p: Option<Pausa> = None;
        let mut n = 0;
        let mut efectos = 0;
        for l in texto.lines().filter(|l| !l.starts_with('#')) {
            // Las tres primeras partes (la cuarta, los sonidos, va aparte).
            let cuerpo: String = l.split('|').take(3).collect::<Vec<_>>().join("|");
            let c: Vec<i32> = cuerpo
                .split_whitespace()
                .filter(|x| *x != "|")
                .map(|x| x.parse().unwrap())
                .collect();
            let [
                fot,
                vuelve,
                start,
                lados,
                cruz,
                abajo,
                analogico,
                lateral,
                giro,
            ] = c[..9]
            else {
                panic!("{l}")
            };
            let [
                pausa,
                confirmar,
                continuar,
                no,
                sostenida,
                armada,
                espera,
                lprev,
                gprev,
            ] = c[9..18]
            else {
                panic!("{l}")
            };
            // Los `Sound_Play` de la llamada (v2): `muestra:volumen:tono` o `-`.
            let sonidos: Vec<(i16, i32, i32)> = l
                .rsplit('|')
                .next()
                .unwrap()
                .split_whitespace()
                .filter(|x| *x != "-")
                .map(|x| {
                    let v: Vec<i32> = x.split(':').map(|n| n.parse().unwrap()).collect();
                    (v[0] as i16, v[1], v[2])
                })
                .collect();
            let t = Teclas {
                start: start != 0,
                mover: lados != 0,
                aceptar: cruz != 0,
                aceptar_abajo: abajo != 0,
                analogico: analogico != 0,
                lateral,
                giro,
            };
            let Some(q) = p.as_mut() else {
                // Cerrada: se abre con START (lo hace `tick`, no `paso`).
                if pausa != 0 {
                    p = Some(Pausa::new());
                }
                continue;
            };
            let s = q.paso(t);
            n += 1;
            let suena: Vec<_> = q.efecto.map(Efecto::sonido).into_iter().collect();
            assert_eq!(suena, sonidos, "sonidos del fotograma {fot}: {l}");
            efectos += suena.len();
            let esperada = if vuelve != 0 {
                Salida::Salir
            } else if pausa == 0 {
                Salida::Continuar
            } else {
                Salida::Nada
            };
            assert_eq!(s, esperada, "fotograma {fot}: {l}");
            if s != Salida::Nada {
                p = None;
                continue;
            }
            assert_eq!(
                (
                    q.confirmar,
                    q.continuar,
                    q.no,
                    q.sostenida,
                    q.armada,
                    i32::from(q.espera),
                    q.lateral_previo.signum(),
                    q.giro_previo.signum()
                ),
                (
                    confirmar != 0,
                    continuar != 0,
                    no != 0,
                    sostenida != 0,
                    armada != 0,
                    espera,
                    lprev.signum(),
                    gprev.signum()
                ),
                "fotograma {fot}: {l}"
            );
        }
        assert_eq!(n, 202, "llamadas con la pausa abierta");
        assert_eq!(efectos, 6, "sonidos de la pausa");
    }

    #[test]
    fn la_x_actua_al_soltarla() {
        let mut p = Pausa::new();
        let pulsa = Teclas {
            aceptar: true,
            aceptar_abajo: true,
            ..NADA
        };
        let abajo = Teclas {
            aceptar_abajo: true,
            ..NADA
        };
        // El clic suena al pulsarla y no otra vez mientras sigue abajo.
        assert_eq!(p.paso(pulsa), Salida::Nada);
        assert_eq!(p.efecto, Some(Efecto::Aceptar));
        assert_eq!(p.paso(abajo), Salida::Nada);
        assert_eq!(p.efecto, None);
        assert_eq!(p.paso(NADA), Salida::Continuar);
        assert_eq!(p.efecto, None);
    }

    #[test]
    fn cambiar_de_opcion_suena() {
        let mut p = Pausa::new();
        let mueve = Teclas {
            mover: true,
            ..NADA
        };
        assert_eq!(p.paso(mueve), Salida::Nada);
        assert_eq!(p.efecto, Some(Efecto::Mover));
        assert_eq!(Efecto::Mover.sonido(), (0x21, 0x1_0000, 0x1_0000));
        assert_eq!(Efecto::Aceptar.sonido(), (0x13, 0x2_0000, 0x8000));
    }

    #[test]
    fn start_espera_diez_pasos() {
        let mut p = Pausa::new();
        let start = Teclas {
            start: true,
            ..NADA
        };
        // El paso que la abre cuenta uno; del 1 al 10, START no vale.
        for n in 1..=10 {
            assert_eq!(p.paso(start), Salida::Nada, "paso {n}");
        }
        assert_eq!(p.paso(start), Salida::Continuar);
    }

    #[test]
    fn salir_pide_confirmacion() {
        let mut p = Pausa::new();
        assert!(p.continuar && !p.confirmar);
        p.continuar = false;
        p.confirmar = true;
        assert!(p.no, "la confirmación empieza en «no»");
    }
}
