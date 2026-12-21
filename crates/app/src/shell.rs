//! La shell en la aplicación: carga las texturas de cada pantalla en la VRAM, convierte su dibujo en
//! primitivas de la GPU, lee el teclado como el mando y suena sus efectos. La lógica está en
//! [`game::shell`].

use std::collections::HashMap;
use std::io::{Read, Seek};
use std::sync::Arc;

use assets::rsc::Rsc;
use assets::tim::Depth;
use disc::Disc;
use game::shell::dibujo::Pieza;
use game::shell::flujo::{PadShell, Shell, tipo};
use game::shell::{Efectos, Imagen};
use platform::{Input, Key};
use render::{Prim2d, Tex2d};

/// Una textura cargada (`Tex`): su página, su CLUT y dónde está dentro de la página.
#[derive(Debug, Clone, Copy)]
struct Textura {
    tex: Tex2d,
    u0: u8,
    v0: u8,
    /// En píxeles.
    w: i32,
    h: i32,
}

/// Los efectos de la shell ya decodificados y su tono de la SPU.
type Banco = (Vec<Arc<[i16]>>, Vec<u16>);

/// La shell con lo que necesita de la aplicación.
pub struct ShellApp {
    pub shell: Shell,
    efectos: Option<Banco>,
    texturas: HashMap<String, Textura>,
    global2: Option<(Vec<u8>, Rsc)>,
    /// La SPU calla (`SsSetMute(1)`): lo pone `Snd_ApplyOptions` con `sfxStatus` 2 y dura hasta
    /// que se vuelvan a aplicar las opciones.
    silencio: bool,
    /// La voz del fondo del título (`g_TitleMutedVoice`) y si se oye (`!g_VoiceMuted`).
    fondo: Option<usize>,
    fondo_oye: bool,
    /// La voz que vigila la shell (`g_TitleVoiceChan`, [`game::shell::flujo::Salida::Voz`]).
    vigilada: Option<usize>,
    /// El marco de los vídeos, leído la primera vez que hace falta.
    marco: Option<Arc<game::shell::Marco>>,
}

fn leer_rsc<R: Read + Seek>(disc: &mut Disc<R>, ruta: &str) -> Option<(Vec<u8>, Rsc)> {
    let datos = disc.read_file(ruta).ok()?;
    let rsc = Rsc::parse(&datos).ok()?;
    Some((datos, rsc))
}

impl ShellApp {
    /// Monta las pantallas del disco y empieza por los vídeos de arranque.
    pub fn new<R: Read + Seek>(disc: &mut Disc<R>) -> Result<Self, String> {
        let menus = game::shell::cargar(disc, 1)?;
        let efectos = match game::shell::efectos(disc) {
            Ok(Efectos { pcm, tonos }) => Some((pcm.into_iter().map(Arc::from).collect(), tonos)),
            Err(e) => {
                log::warn!("sin efectos de la shell: {e}");
                None
            }
        };
        let mut shell = Shell::new(menus);
        // La tabla de contraseñas de la pantalla Enigma (`g_Codes` de SHELL.BIN).
        match game::shell::enigma::Contrasenas::leer(disc) {
            Ok(t) => shell.contrasenas = t,
            Err(e) => log::warn!("sin contraseñas: {e}"),
        }
        Ok(Self {
            shell,
            efectos,
            texturas: HashMap::new(),
            global2: leer_rsc(disc, r"DATA\GLOBAL2.RSC"),
            // `Shell_Init` aplica las opciones por defecto (`sfxStatus` 0).
            silencio: false,
            fondo: None,
            fondo_oye: false,
            vigilada: None,
            marco: None,
        })
    }

    /// `TitleMenu_Create` (en cada `Shell_Init`): el efecto 4 a media escala de tono (0x8000, una
    /// octava abajo), que es un bucle (sus bloques ADPCM empiezan con la bandera 0x6 y acaban con
    /// 0x3), en su voz y en silencio hasta que el título lo suelte.
    pub fn crear_fondo(&mut self, sonidos: &mut crate::sonido::Sonidos) {
        self.fondo = self.tocar(sonidos, 4, 0x8000, true);
        self.fondo_oye = false;
        if let Some(k) = self.fondo {
            sonidos.volumen_voz(k, 0.0);
        }
    }

    /// El fondo del título se oye, con el volumen de efectos (`TitleMenu_OnEnter`), o calla (al
    /// acabar su fundido de salida).
    pub fn fondo(&mut self, sonidos: &mut crate::sonido::Sonidos, oye: bool) {
        self.fondo_oye = oye;
        if let Some(k) = self.fondo {
            sonidos.volumen_voz(k, if oye { self.volumen() } else { 0.0 });
        }
    }

    /// El marco de los vídeos de informe y de medalla.
    pub fn marco<R: Read + Seek>(&mut self, disc: &mut Disc<R>) -> Option<Arc<game::shell::Marco>> {
        if self.marco.is_none() {
            match game::shell::Marco::leer(disc) {
                Ok(m) => self.marco = Some(Arc::new(m)),
                Err(e) => log::warn!("sin marco de los vídeos: {e}"),
            }
        }
        self.marco.clone()
    }

    /// Un paso con el mando o con el teclado como el primer mando: flechas o WASD, Intro (START), espacio (X), Esc
    /// o retroceso (triángulo) y tabulador (SELECT). El segundo mando no está conectado.
    pub fn paso(&mut self, input: &Input, sonidos: &crate::sonido::Sonidos) {
        self.shell.voz_suena = self.vigilada.is_some_and(|k| sonidos.suena(k));
        self.shell
            .paso_con(&[pad_de_la_shell(input, tipo_de_mando()), PadShell::default()]);
    }

    /// Carga las texturas de la pantalla en curso (`Screen_Enter`): del primer `.rsc` de `rutas`
    /// que exista o, las marcadas, de `GLOBAL2.RSC`; cada TIM en su sitio de la VRAM.
    pub fn cargar<R: Read + Seek>(
        &mut self,
        disc: &mut Disc<R>,
        gpu: &mut render::Gpu,
        rutas: &[String],
    ) {
        let propio = rutas.iter().find_map(|r| leer_rsc(disc, r));
        if propio.is_none() {
            log::warn!("shell: no está {}", rutas.join(" ni "));
        }
        let p = &self.shell.menus.pantallas[self.shell.actual];
        // El orden del original: fondo, primer plano y elementos (rótulo y opciones).
        let mut imagenes: Vec<&Imagen> = Vec::new();
        for e in p.fondo.iter().chain(&p.primer_plano) {
            imagenes.extend(&e.opciones);
        }
        for e in &p.elementos {
            imagenes.extend(e.rotulo.iter().chain(&e.opciones));
        }
        let mut faltan = 0;
        for img in imagenes {
            if img.vacia() {
                continue;
            }
            let clave = img.nombre.to_ascii_lowercase();
            let (primero, segundo) = if img.alt {
                (self.global2.as_ref(), propio.as_ref())
            } else {
                (propio.as_ref(), self.global2.as_ref())
            };
            let tim = primero
                .or(segundo)
                .and_then(|(d, r)| game::shell::tim_de(d, r, &img.nombre));
            let Some(tim) = tim else {
                faltan += 1;
                continue;
            };
            let t = &tim.pixels;
            gpu.upload_vram(
                u32::from(t.x),
                u32::from(t.y),
                u32::from(t.w),
                u32::from(t.h),
                &t.data,
            );
            if let Some(c) = &tim.clut {
                gpu.upload_vram(
                    u32::from(c.x),
                    u32::from(c.y),
                    u32::from(c.w),
                    u32::from(c.h),
                    &c.data,
                );
            }
            let (modo, mul) = match tim.depth {
                Depth::Bpp4 => (0u16, 4i32),
                Depth::Bpp8 => (1, 2),
                _ => (2, 1),
            };
            let (px, py) = (t.x, t.y);
            let tpage =
                (modo << 7) | ((py & 0x100) >> 4) | ((px & 0x3FF) >> 6) | ((py & 0x200) << 2);
            let clut = tim.clut.as_ref().map_or(0, |c| (c.y << 6) | (c.x >> 4));
            let tex = Textura {
                tex: Tex2d { clut, tpage },
                u0: ((i32::from(px % 64) * mul).min(255)) as u8,
                v0: (py % 256) as u8,
                w: i32::from(t.w) * mul,
                h: i32::from(t.h),
            };
            self.shell.tamanos.insert(clave.clone(), [tex.w, tex.h]);
            self.texturas.insert(clave, tex);
        }
        if faltan > 0 {
            log::warn!("shell: {faltan} imágenes de {} sin textura", p.nombre);
        }
        // Las texturas de los actores (`Menu_LoadActors`, `TexList_Load`): cada TIM en su sitio; sus caras llevan la
        // página y la paleta del modelo.
        for tim in &p.texturas_actores {
            for b in std::iter::once(&tim.pixels).chain(&tim.clut) {
                gpu.upload_vram(
                    u32::from(b.x),
                    u32::from(b.y),
                    u32::from(b.w),
                    u32::from(b.h),
                    &b.data,
                );
            }
        }
    }

    /// El volumen de los efectos con las opciones (`Snd_ApplyOptions`): el del banco es
    /// `sfxVolume · 21` (de 127), por el maestro (`SsSetMVol(0x6E)`, que aquí es 0,8). Con
    /// `sfxStatus` 2, desde que se aplicaron las opciones, la SPU calla (`SsSetMute(1)`); en mono
    /// (1) los efectos suenan igual, porque la shell los pone en el centro.
    fn volumen(&self) -> f32 {
        let o = &self.shell.progreso;
        if self.silencio {
            return 0.0;
        }
        f32::from(o.volumen_efectos) * 21.0 / 127.0 * 0.8
    }

    /// Suena el efecto `id` con `tono` (0x10000, el suyo) al volumen de las opciones.
    pub fn sonar(&self, sonidos: &mut crate::sonido::Sonidos, id: u16, tono: u32) {
        self.tocar(sonidos, id, tono, false);
    }

    /// Suena el efecto `id` y vigila su voz ([`game::shell::flujo::Shell::voz_suena`]).
    pub fn sonar_vigilado(&mut self, sonidos: &mut crate::sonido::Sonidos, id: u16) {
        self.vigilada = self.tocar(sonidos, id, 0x10000, false);
    }

    /// `PlaySfx`: el efecto en una voz libre de la shell, que da si la hay.
    fn tocar(
        &self,
        sonidos: &mut crate::sonido::Sonidos,
        id: u16,
        tono: u32,
        bucle: bool,
    ) -> Option<usize> {
        let (pcm, tonos) = self.efectos.as_ref()?;
        let p = pcm.get(usize::from(id))?;
        let t = f64::from(tonos[usize::from(id)]) * f64::from(tono) / 65536.0;
        sonidos.efecto(Arc::clone(p), t, self.volumen(), bucle)
    }

    /// Aplica las opciones de sonido a lo que ya suena (`Snd_ApplyOptions`: `SsUtSetVVol` en las
    /// voces y `SsSetMute`).
    pub fn aplicar_opciones(&mut self, sonidos: &mut crate::sonido::Sonidos) {
        self.silencio = self.shell.progreso.sonido_mono == 2;
        sonidos.volumen_voces(self.volumen());
        // Las voces calladas (`g_VoiceMuted`), a cero: el fondo del título fuera de él.
        if let (Some(k), false) = (self.fondo, self.fondo_oye) {
            sonidos.volumen_voz(k, 0.0);
        }
    }

    /// El audio de los vídeos va en mono con `sfxStatus` 1 (`MovieMenu_OnDraw`, `Snd_SetCdMix`).
    pub fn cd_en_mono(&self) -> bool {
        self.shell.progreso.sonido_mono == 1
    }

    /// Lo que se ve: las imágenes en su orden y el fundido (un cuadro que resta, `Fade_Draw`).
    pub fn primitivas(&self) -> Vec<Prim2d> {
        let s = &self.shell;
        if s.negro {
            return Vec::new();
        }
        let mut v = Vec::with_capacity(s.dibujos.len() + 1);
        for d in &s.dibujos {
            let d = match d {
                Pieza::Imagen(d) => d,
                Pieza::Triangulo(t, _) => {
                    v.push(Prim2d::Gt3 {
                        xy: t.xy,
                        uv: t.uv,
                        tex: Tex2d {
                            clut: t.clut,
                            tpage: t.tpage,
                        },
                        colors: t.colores,
                        // `SetSemiTrans`: con la mezcla de la página.
                        blend: t.semi.then_some(((t.tpage >> 5) & 3) as u8),
                    });
                    continue;
                }
            };
            let Some(t) = self.texturas.get(&d.nombre.to_ascii_lowercase()) else {
                continue;
            };
            let (w, h) = match (d.tam, d.girada) {
                (Some([w, h]), _) => (w, h),
                (None, false) => (t.w, t.h),
                (None, true) => (t.h, t.w),
            };
            let u1 = (i32::from(t.u0) + t.w - 1).clamp(0, 255) as u8;
            let v1 = (i32::from(t.v0) + t.h - 1).clamp(0, 255) as u8;
            let (u0, v0) = (t.u0, t.v0);
            let uv = if d.girada {
                [[u0, v1], [u0, v0], [u1, v1], [u1, v0]]
            } else {
                [[u0, v0], [u1, v0], [u0, v1], [u1, v1]]
            };
            let (x0, y0) = (d.x as i16, d.y as i16);
            let (x1, y1) = ((d.x + w - 1) as i16, (d.y + h - 1) as i16);
            v.push(Prim2d::Ft4 {
                xy: [[x0, y0], [x1, y0], [x0, y1], [x1, y1]],
                uv,
                tex: t.tex,
                color: d.color,
                // La semitransparente de la shell va con la mezcla 0, la media (`abr = 0`).
                blend: d.semi.then_some(0),
            });
        }
        if s.resta > 0 {
            v.push(Prim2d::F4 {
                xy: [[0, 0], [512, 0], [0, 240], [512, 240]],
                color: [s.resta; 3],
                blend: Some(2),
            });
        }
        v
    }
}

/// El tipo del mando para la shell (`Pad_CheckMode`), por el parámetro `mando`: `digital`, `analogico` (el
/// analógico sin el modo del DualShock, el único que se puede calibrar) o, si no, el DualShock.
fn tipo_de_mando() -> u8 {
    match platform::arg("mando").as_deref() {
        Some("digital") => tipo::DIGITAL,
        Some("analogico") => tipo::ANALOGICO,
        _ => tipo::DUALSHOCK,
    }
}

/// El primer mando de la shell: el mando y el teclado, juntos, siempre conectado.
fn pad_de_la_shell(input: &Input, tipo: u8) -> PadShell {
    use game::shell::flujo::pad;
    let teclas: [(&[Key], u16); 8] = [
        (&[Key::ArrowUp, Key::KeyW], pad::ARRIBA),
        (&[Key::ArrowDown, Key::KeyS], pad::ABAJO),
        (&[Key::ArrowLeft, Key::KeyA], pad::IZQUIERDA),
        (&[Key::ArrowRight, Key::KeyD], pad::DERECHA),
        (&[Key::Space], pad::CRUZ),
        (&[Key::Enter, Key::NumpadEnter], pad::START),
        (&[Key::Escape, Key::Backspace], pad::TRIANGULO),
        (&[Key::Tab], pad::SELECT),
    ];
    let mut botones = (0..16)
        .map(|k| 1u16 << k)
        .filter(|&b| input.boton_mando(b))
        .fold(0, |a, b| a | b);
    for (t, b) in teclas {
        if t.iter().any(|&k| input.held(k)) {
            botones |= b;
        }
    }
    // Los sticks, en el orden de la shell: el izquierdo x e y y el derecho x e y.
    let sticks = input
        .mando()
        .map_or([0x80; 4], |m| m.ejes.map(sim::mando::byte_de_eje));
    PadShell {
        conectado: true,
        tipo,
        botones,
        sticks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game::shell::flujo::botones;

    /// La shell de la aplicación lleva la tabla de contraseñas del disco: las 0x3D de `g_Codes`, que la pantalla
    /// Enigma reconoce.
    #[test]
    fn la_shell_lleva_las_contrasenas() {
        let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
        let sh = ShellApp::new(&mut disc).expect("la shell");
        let t = &sh.shell.contrasenas;
        assert_eq!(t.codigos.len(), game::shell::enigma::CUANTAS);
        let p = game::shell::progreso::Progreso::default();
        for (k, (_, texto)) in t.codigos.iter().enumerate() {
            let esperada = (k != 0x3B).then_some(k);
            assert_eq!(t.buscar(texto, &p, false), esperada, "contraseña {k:#x}");
        }
    }

    /// La galería y las diapositivas piden su `.rsc` (`Salida::Recursos`) y la aplicación encuentra en él las
    /// texturas de todas sus imágenes: las de la galería y las tres (l, r y s) de cada una de las diez
    /// diapositivas de las ocho series.
    #[test]
    fn la_galeria_y_las_diapositivas_cargan_sus_texturas() {
        use game::shell::flujo::Salida;
        let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let mut gpu = match pollster::block_on(render::Gpu::headless()) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("prueba saltada: {e}");
                return;
            }
        };
        let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
        let mut sh = ShellApp::new(&mut disc).expect("la shell");
        sh.shell.progreso.misiones[3].hecha = true;
        let mut entrar = |sh: &mut ShellApp, pantalla: &str| {
            sh.texturas.clear();
            sh.shell.empezar_en(pantalla);
            sh.shell.paso(botones(|_| false));
            let rutas: Vec<String> = sh
                .shell
                .salidas
                .iter()
                .find_map(|o| match o {
                    Salida::Recursos(r) => Some(r.clone()),
                    _ => None,
                })
                .expect("pide sus recursos");
            sh.cargar(&mut disc, &mut gpu, &rutas);
            let p = &sh.shell.menus.pantallas[sh.shell.actual];
            let mut nombres = Vec::new();
            for e in p.fondo.iter().chain(&p.elementos) {
                for img in e.rotulo.iter().chain(&e.opciones) {
                    if !img.vacia() {
                        nombres.push(img.nombre.to_ascii_lowercase());
                    }
                }
            }
            let faltan = nombres
                .iter()
                .filter(|n| !sh.texturas.contains_key(*n))
                .count();
            (nombres, faltan)
        };
        let (n, faltan) = entrar(&mut sh, "m_gallery");
        assert_eq!(sh.shell.galeria.serie, 3);
        assert_eq!((n.len(), faltan), (21, 0), "{n:?}");
        for a in 1..=8 {
            for b in 1..=10 {
                sh.shell.galeria.diapositivas = a;
                sh.shell.galeria.diapositiva = b;
                let (n, faltan) = entrar(&mut sh, "m_slide");
                assert_eq!(
                    n,
                    ["l", "s", "r"].map(|s| format!(r"mslide\m{a}\{b}\{s}.tim")),
                    "{a}/{b}"
                );
                // Los `.rsc` de la serie 8 son copias de los de la 7 (sus imágenes se llaman `mslide\m7\…`): la
                // galería no deja abrirlas (`(u32) (data->set - 7) < 3`, gallery_menu.c:208).
                assert_eq!(faltan, if a == 8 { 3 } else { 0 }, "{a}/{b}");
            }
        }
    }

    /// El título (F8) dibuja sus dos actores: la aplicación sube sus texturas al entrar y convierte sus triángulos en
    /// `POLY_GT3` (`Prim2d::Gt3`) cuya paleta y página caen en esas texturas, entre las imágenes en su orden.
    #[test]
    fn el_titulo_dibuja_sus_actores() {
        use game::shell::flujo::Salida;
        let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let mut gpu = match pollster::block_on(render::Gpu::headless()) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("prueba saltada: {e}");
                return;
            }
        };
        let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
        let mut sh = ShellApp::new(&mut disc).expect("la shell");
        // Desde el arranque, `mtitle2` (`g_TitleCount` de 1 a 2).
        assert_eq!(sh.shell.variante, 2);
        sh.shell.empezar_en("m_title");
        sh.shell.paso(botones(|_| false));
        let rutas = sh
            .shell
            .salidas
            .iter()
            .find_map(|o| match o {
                Salida::Recursos(r) => Some(r.clone()),
                _ => None,
            })
            .expect("pide sus recursos");
        sh.cargar(&mut disc, &mut gpu, &rutas);
        let p = &sh.shell.menus.pantallas[sh.shell.actual];
        assert_eq!(p.actores.len(), 2);
        let tims = p.texturas_actores.clone();
        assert!(!tims.is_empty());
        let prims = sh.primitivas();
        let gt3: Vec<&Prim2d> = prims
            .iter()
            .filter(|p| matches!(p, Prim2d::Gt3 { .. }))
            .collect();
        assert!(gt3.len() > 100, "{} triángulos", gt3.len());
        // Entre las imágenes: hay alguna imagen antes y alguna después de los triángulos.
        let primero = prims
            .iter()
            .position(|p| matches!(p, Prim2d::Gt3 { .. }))
            .unwrap();
        assert!(primero > 0);
        for t in gt3 {
            let Prim2d::Gt3 { tex, .. } = t else {
                unreachable!()
            };
            let (cx, cy) = (u32::from(tex.clut & 0x3F) * 16, u32::from(tex.clut >> 6));
            let (px, py) = (
                u32::from(tex.tpage & 0xF) * 64,
                u32::from((tex.tpage >> 4) & 1) * 256,
            );
            let dentro = |b: &assets::tim::Block, x: u32, y: u32| {
                (u32::from(b.x)..u32::from(b.x) + u32::from(b.w)).contains(&x)
                    && (u32::from(b.y)..u32::from(b.y) + u32::from(b.h)).contains(&y)
            };
            assert!(
                tims.iter()
                    .any(|t| t.clut.as_ref().is_some_and(|c| dentro(c, cx, cy))),
                "paleta {:#06x} sin textura",
                tex.clut
            );
            assert!(
                tims.iter().any(|t| {
                    (px..px + 64).contains(&u32::from(t.pixels.x))
                        && (py..py + 256).contains(&u32::from(t.pixels.y))
                }),
                "página {:#06x} sin textura",
                tex.tpage
            );
        }
    }

    /// La pantalla del nombre pide `data\scr2\mpname.rsc` y la aplicación encuentra en él las texturas de todas sus
    /// imágenes; las letras que se teclean van a sus casillas con la imagen del fondo de esa letra, ya cargada.
    #[test]
    fn la_pantalla_del_nombre_carga_sus_texturas() {
        use game::shell::flujo::{Boton, Salida};
        use game::shell::nombre;
        let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let mut gpu = match pollster::block_on(render::Gpu::headless()) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("prueba saltada: {e}");
                return;
            }
        };
        let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
        let mut sh = ShellApp::new(&mut disc).expect("la shell");
        sh.shell.empezar_en("m_pname");
        sh.shell.paso(botones(|_| false));
        let rutas: Vec<String> = sh
            .shell
            .salidas
            .iter()
            .find_map(|o| match o {
                Salida::Recursos(r) => Some(r.clone()),
                _ => None,
            })
            .expect("pide sus recursos");
        assert_eq!(rutas, [nombre::RECURSOS]);
        sh.cargar(&mut disc, &mut gpu, &rutas);
        let p = &sh.shell.menus.pantallas[sh.shell.actual];
        let mut nombres = Vec::new();
        for e in p.fondo.iter().chain(&p.elementos) {
            for img in e.rotulo.iter().chain(&e.opciones) {
                if !img.vacia() {
                    nombres.push(img.nombre.to_ascii_lowercase());
                }
            }
        }
        // El fondo (tres imágenes y las 26 letras) y las 28 teclas; las casillas, vacías.
        assert_eq!(nombres.len(), 3 + 26 + 28, "{nombres:?}");
        assert!(
            nombres.iter().all(|n| sh.texturas.contains_key(n)),
            "{nombres:?}"
        );
        for _ in 0..40 {
            sh.shell.paso(botones(|_| false));
        }
        // La Q (la primera tecla) dos veces: sus casillas llevan la imagen de la letra, con textura.
        for _ in 0..2 {
            sh.shell.paso(botones(|b| b == Boton::Cruz));
            sh.shell.paso(botones(|_| false));
        }
        let p = &sh.shell.menus.pantallas[sh.shell.actual];
        let k = p.elemento(nombre::CASILLAS).unwrap();
        let casillas: Vec<&str> = p.elementos[k]
            .opciones
            .iter()
            .map(|o| o.nombre.as_str())
            .collect();
        assert_eq!(&casillas[..3], [r"mpname\q.tim", r"mpname\q.tim", "NULL"]);
        assert!(sh.texturas.contains_key(r"mpname\q.tim"));
        assert!(sh.primitivas().len() > 3 + 28);
    }

    /// Sin teclas ni mando, el primer mando de la shell está conectado, sin pulsar, con los sticks en el centro y el
    /// tipo pedido.
    #[test]
    fn el_mando_de_la_shell_sin_pulsar() {
        let input = Input::default();
        let p = pad_de_la_shell(&input, tipo::ANALOGICO);
        assert_eq!(
            p,
            PadShell {
                conectado: true,
                tipo: tipo::ANALOGICO,
                botones: 0,
                sticks: [0x80; 4],
            }
        );
        // Sin el parámetro `mando`, el DualShock.
        assert_eq!(tipo_de_mando(), tipo::DUALSHOCK);
    }

    /// Las pantallas del mando con la aplicación (disco y GPU sin ventana): `m_ctrl` y `m_calib` piden sus `.rsc` y
    /// tienen las texturas de todas sus imágenes; la imagen 3 del fondo de la calibración se dibuja semitransparente,
    /// con la mezcla media (`CalibMenu_OnEnter`).
    #[test]
    fn las_pantallas_del_mando_cargan_sus_texturas() {
        use game::shell::flujo::Salida;
        let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let mut gpu = match pollster::block_on(render::Gpu::headless()) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("prueba saltada: {e}");
                return;
            }
        };
        let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
        let mut sh = ShellApp::new(&mut disc).expect("la shell");
        let analogico = [
            PadShell {
                conectado: true,
                tipo: tipo::ANALOGICO,
                botones: 0,
                sticks: [0x80; 4],
            },
            PadShell::default(),
        ];
        for (menu, rsc, semi) in [("m_ctrl", "MCTRL", 0), ("m_calib", "MCALIB", 1)] {
            sh.shell.empezar_en(menu);
            sh.shell.paso_con(&analogico);
            let rutas: Vec<String> = sh
                .shell
                .salidas
                .iter()
                .find_map(|o| match o {
                    Salida::Recursos(r) => Some(r.clone()),
                    _ => None,
                })
                .expect("pide sus recursos");
            assert_eq!(rutas[0], format!(r"DATA\SCR1\{rsc}.RSC"));
            sh.cargar(&mut disc, &mut gpu, &rutas);
            let p = &sh.shell.menus.pantallas[sh.shell.actual];
            let mut nombres = Vec::new();
            for e in p.fondo.iter().chain(&p.elementos) {
                for img in e.rotulo.iter().chain(&e.opciones) {
                    if !img.vacia() {
                        nombres.push(img.nombre.to_ascii_lowercase());
                    }
                }
            }
            assert!(nombres.len() > 5, "{nombres:?}");
            assert!(
                nombres.iter().all(|n| sh.texturas.contains_key(n)),
                "{nombres:?}"
            );
            for _ in 0..40 {
                sh.shell.paso_con(&analogico);
            }
            let mezcladas = sh
                .primitivas()
                .iter()
                .filter(|q| matches!(q, Prim2d::Ft4 { blend: Some(0), .. }))
                .count();
            assert_eq!(mezcladas, semi, "{menu}");
        }
    }
}
