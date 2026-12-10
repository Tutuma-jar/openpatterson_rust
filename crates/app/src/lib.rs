//! La aplicación: por ahora, un visor de niveles con cámara libre.
//!
//! Controles: clic para capturar el ratón (Esc lo suelta), WASD para moverse, E y Q para subir y
//! bajar, Mayús para ir rápido, N y B para el nivel siguiente y el anterior, R para volver al inicio,
//! F para quitar o poner la niebla y M para pasar los personajes a su siguiente animación.
//!
//! Parámetros (`--nombre valor` en escritorio, `?nombre=valor` en web): `nivel` (`1_1`), `disco`
//! (escritorio: la imagen, o `OPENPATTERSON_DISC`; web: una dirección de donde descargarla, para
//! desarrollo), `vista` (`x,y,z,guiñada,cabeceo`, ángulos en grados) y `animacion` (número de la
//! animación con la que arrancan los personajes que la tienen). En escritorio además `captura`
//! (dibuja un fotograma en ese PNG y sale) y `pasos` (pasos de lógica antes de la captura).

mod cielo;
mod personajes;

use std::f32::consts::{FRAC_PI_2, TAU};

use disc::Disc;
use platform::{App, Input, Key, MouseButton, Options, Window};
use render::glam::{Mat4, Vec3};
use render::{Camera, Draw, Fog, Frame, MeshId, Renderer};

use game::nivel::{self, Nivel};

#[cfg(not(target_arch = "wasm32"))]
type Fuente = std::io::BufReader<std::fs::File>;
#[cfg(target_arch = "wasm32")]
type Fuente = platform::web::JsBytes;

/// Velocidad de la cámara, en unidades del mundo por paso de lógica (×4 con Mayús).
const SPEED: f32 = 24.0;
/// Radianes por unidad de movimiento del ratón.
const MOUSE: f32 = 0.0025;

/// Lo que se dibuja de un nivel.
struct Escena {
    nivel: Nivel,
    meshes: Vec<MeshId>,
    /// Mallas de los modelos y los objetos que las usan.
    model_meshes: Vec<MeshId>,
    objetos: Vec<Draw>,
    personajes: personajes::Personajes,
    anim: Option<cielo::AnimColors>,
    sky: Option<cielo::SkyMeshes>,
}

pub struct Visor {
    window: Window,
    renderer: Renderer,
    disc: Disc<Fuente>,
    ids: Vec<String>,
    escena: Option<Escena>,
    prev: Camera,
    camera: Camera,
    fog: bool,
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

/// `x,y,z,guiñada,cabeceo` (ángulos en grados).
fn parse_vista(s: &str) -> Option<Camera> {
    let v: Vec<f32> = s
        .split(',')
        .map(|x| x.trim().parse().ok())
        .collect::<Option<_>>()?;
    let [x, y, z, yaw, pitch] = v.as_slice() else {
        return None;
    };
    Some(Camera {
        pos: Vec3::new(*x, *y, *z),
        yaw: yaw.to_radians(),
        pitch: pitch.to_radians(),
        ..Default::default()
    })
}

impl Visor {
    fn cargar(&mut self, id: &str) {
        let t0 = platform::time::Instant::now();
        let nivel = match nivel::cargar(&mut self.disc, id) {
            Ok(n) => n,
            Err(e) => {
                log::error!("no se pudo cargar el nivel {id}: {e}");
                return;
            }
        };
        let gpu = self.renderer.gpu();
        if let Some(old) = self.escena.take() {
            for id in old
                .meshes
                .iter()
                .chain(&old.model_meshes)
                .copied()
                .chain(old.personajes.meshes())
                .chain(old.sky.iter().flat_map(|s| s.meshes()))
            {
                gpu.free_mesh(id);
            }
        }
        gpu.upload_vram(0, 0, 1024, 512, &nivel.vram.data);
        let mut meshes = Vec::new();
        let mut tris = 0;
        for tsp in &nivel.tsps {
            let data = render::escena::tsp_mesh(tsp);
            tris += data.triangles();
            meshes.push(gpu.create_mesh(&data));
        }
        // Objetos del escenario: una malla por ObjDef.
        let mut por_def = std::collections::HashMap::new();
        let mut model_meshes = Vec::new();
        let mut objetos = Vec::new();
        let mut personajes = personajes::Personajes::default();
        let (mut sin_def, mut sin_malla) = (0, 0);
        for o in nivel.objetos() {
            let Some(def) = nivel.bsd.obj_def(o.def) else {
                sin_def += 1;
                continue;
            };
            let model = render::escena::obj_matrix(o.pos, o.rot, def.scale);
            if personajes::tiene_esqueleto(def) {
                if !personajes.add(gpu, &nivel.bsd, def, model) {
                    sin_malla += 1;
                }
                continue;
            }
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
            objetos.push(Draw { mesh, model });
        }
        log::info!(
            "objetos: {} rígidos, {} con esqueleto, {sin_malla} sin malla, {sin_def} sin ObjDef",
            objetos.len(),
            personajes.len()
        );
        let anim = cielo::AnimColors::new(&nivel.bsd.scene);
        let sky = cielo::SkyMeshes::new(gpu, &nivel.bsd.scene);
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
        self.escena = Some(Escena {
            nivel,
            meshes,
            model_meshes,
            objetos,
            personajes,
            anim,
            sky,
        });
        self.al_inicio();
    }

    fn al_inicio(&mut self) {
        let Some(e) = &self.escena else { return };
        let (pos, yaw) = match e.nivel.inicio(0) {
            Some((p, rot)) => (p, f32::from(rot) * TAU / 4096.0),
            None => {
                log::warn!("el nivel no tiene punto de inicio: al centro");
                (e.nivel.centro(), 0.0)
            }
        };
        log::info!("inicio: {pos:?}, guiñada {:.0}°", yaw.to_degrees());
        self.camera = Camera {
            pos: Vec3::new(
                f32::from(pos[0]),
                f32::from(pos[1]) + f32::from(nivel::EYE_HEIGHT),
                f32::from(pos[2]),
            ),
            yaw,
            ..Default::default()
        };
        self.prev = self.camera;
    }

    fn cambiar_nivel(&mut self, delta: isize) {
        if self.ids.is_empty() {
            return;
        }
        let cur = self
            .escena
            .as_ref()
            .and_then(|e| self.ids.iter().position(|i| *i == e.nivel.id))
            .unwrap_or(0) as isize;
        let n = self.ids.len() as isize;
        let id = self.ids[(cur + delta).rem_euclid(n) as usize].clone();
        self.cargar(&id);
    }

    /// Lo que se dibuja con la cámara `camera`; `anim` guarda los colores animados para el fotograma.
    fn frame_desc<'a>(
        &self,
        camera: &'a Camera,
        draws: &'a [Draw],
        anim: &'a mut Vec<[u8; 3]>,
    ) -> Frame<'a> {
        let Some(e) = &self.escena else {
            return Frame {
                camera,
                clear: [0; 3],
                sky: None,
                fog: None,
                anim_colors: None,
                draws,
            };
        };
        let s = &e.nivel.bsd.scene;
        let fog = (self.fog && s.fog_dist != 0).then_some(Fog {
            dist: s.fog_dist,
            far_color: if s.fog_gray != 0 {
                [0x80; 3]
            } else {
                s.back_color
            },
        });
        *anim = e.anim.as_ref().map(|a| a.current()).unwrap_or_default();
        Frame {
            camera,
            clear: if s.no_back_color != 0 {
                [0; 3]
            } else {
                s.back_color
            },
            sky: (s.sky_color != [0; 3])
                .then(|| render::cielo::sky_bands(s.sky_color, camera.pitch)),
            fog,
            anim_colors: e.anim.as_ref().map(|_| anim.as_slice()),
            draws,
        }
    }

    /// Los compartimentos, los objetos y, centrados en el ojo, las estrellas y la luna.
    fn draws(&self, eye: Vec3) -> Vec<Draw> {
        let Some(e) = &self.escena else {
            return Vec::new();
        };
        let sky = e.sky.iter().flat_map(|s| s.meshes()).map(|mesh| Draw {
            mesh,
            model: Mat4::from_translation(eye),
        });
        sky.chain(e.meshes.iter().map(|&mesh| Draw {
            mesh,
            model: Mat4::IDENTITY,
        }))
        .chain(e.objetos.iter().copied())
        .chain(e.personajes.draws())
        .collect()
    }

    /// Un paso de lo que se anima en la escena; con `otra`, los personajes pasan a su siguiente
    /// animación.
    fn avanzar(&mut self, otra: bool) {
        let Some(e) = &mut self.escena else { return };
        let gpu = self.renderer.gpu();
        if let Some(a) = &mut e.anim {
            a.tick();
        }
        if let Some(s) = &mut e.sky {
            s.tick(gpu);
        }
        if otra {
            e.personajes.siguiente(gpu, &e.nivel.bsd);
        } else {
            e.personajes.tick(gpu, &e.nivel.bsd);
        }
    }

    /// `--captura`: dibuja un fotograma en un PNG y sale.
    #[cfg(not(target_arch = "wasm32"))]
    fn capturar(&mut self, path: &str) {
        let pasos: u32 = platform::arg("pasos")
            .and_then(|p| p.parse().ok())
            .unwrap_or(0);
        for _ in 0..pasos {
            self.avanzar(false);
        }
        let camera = self.camera;
        let draws = self.draws(camera.pos);
        let mut anim = Vec::new();
        let frame = self.frame_desc(&camera, &draws, &mut anim);
        let img = self.renderer.capture(&frame);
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
        std::process::exit(if self.escena.is_some() { 0 } else { 1 });
    }
}

impl App for Visor {
    async fn create(window: Window) -> Self {
        let (w, h) = window.size();
        let renderer = match Renderer::new(window.clone(), w, h).await {
            Ok(r) => r,
            Err(e) => panic!("{e}"),
        };
        let disc = match abrir_disco().await {
            Ok(d) => d,
            Err(e) => panic!("{e}"),
        };
        let ids = nivel::ids(&disc);
        log::info!("niveles: {}", ids.join(" "));
        let mut visor = Self {
            window,
            renderer,
            disc,
            ids,
            escena: None,
            prev: Camera::default(),
            camera: Camera::default(),
            fog: true,
            #[cfg(not(target_arch = "wasm32"))]
            captura: platform::arg("captura").filter(|p| !p.is_empty()),
        };
        let id = platform::arg("nivel")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "1_1".into());
        visor.cargar(&id);
        let animacion = platform::arg("animacion").and_then(|a| a.parse().ok());
        if let (Some(n), Some(e)) = (animacion, &mut visor.escena) {
            e.personajes.poner(visor.renderer.gpu(), &e.nivel.bsd, n);
        }
        if let Some(cam) = platform::arg("vista").as_deref().and_then(parse_vista) {
            visor.camera = cam;
            visor.prev = cam;
        }
        visor
    }

    fn tick(&mut self, input: &Input) {
        self.prev = self.camera;
        self.avanzar(input.pressed(Key::KeyM));

        if input.clicked(MouseButton::Left) && !self.window.grabbed() {
            self.window.set_grab(true);
        }
        if input.pressed(Key::Escape) {
            self.window.set_grab(false);
        }
        if input.pressed(Key::KeyN) {
            self.cambiar_nivel(1);
        }
        if input.pressed(Key::KeyB) {
            self.cambiar_nivel(-1);
        }
        if input.pressed(Key::KeyR) {
            self.al_inicio();
        }
        if input.pressed(Key::KeyF) {
            self.fog = !self.fog;
            log::info!("niebla: {}", if self.fog { "sí" } else { "no" });
        }

        let cam = &mut self.camera;
        if self.window.grabbed() {
            let (dx, dy) = input.mouse_delta();
            cam.yaw = (cam.yaw + dx as f32 * MOUSE).rem_euclid(TAU);
            cam.pitch = (cam.pitch - dy as f32 * MOUSE).clamp(-FRAC_PI_2 + 0.01, FRAC_PI_2 - 0.01);
        }
        let axis = |pos: Key, neg: Key| {
            f32::from(u8::from(input.held(pos))) - f32::from(u8::from(input.held(neg)))
        };
        let fwd = axis(Key::KeyW, Key::KeyS);
        let side = axis(Key::KeyD, Key::KeyA);
        // Subir es −Y en la PS1.
        let up = axis(Key::KeyE, Key::KeyQ);
        let mut dir = cam.forward() * fwd + cam.right() * side + Vec3::NEG_Y * up;
        if dir != Vec3::ZERO {
            dir = dir.normalize();
            let fast = input.held(Key::ShiftLeft) || input.held(Key::ShiftRight);
            cam.pos += dir * SPEED * if fast { 4.0 } else { 1.0 };
        }
        // Al girar no se interpola la guiñada a través de la vuelta completa.
        if (self.camera.yaw - self.prev.yaw).abs() > std::f32::consts::PI {
            self.prev.yaw = self.camera.yaw;
        }
    }

    fn frame(&mut self, alpha: f32) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = self.captura.take() {
            self.capturar(&path);
        }
        let camera = Camera {
            pos: self.prev.pos.lerp(self.camera.pos, alpha),
            yaw: self.prev.yaw + (self.camera.yaw - self.prev.yaw) * alpha,
            pitch: self.prev.pitch + (self.camera.pitch - self.prev.pitch) * alpha,
            ..self.camera
        };
        let draws = self.draws(camera.pos);
        let mut anim = Vec::new();
        let frame = self.frame_desc(&camera, &draws, &mut anim);
        self.window.pre_present_notify();
        self.renderer.render(&frame);
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.renderer.resize(width, height);
    }
}

/// Punto de entrada común a escritorio y web.
pub fn run() {
    platform::run::<Visor>(Options::from_env("openpatterson"));
}

/// Con `OPENPATTERSON_DISC`, carga cada nivel de la misión 1 y lo dibuja sin ventana desde el punto de
/// inicio. Sin la variable, se salta: el repositorio no contiene datos del disco.
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use render::Gpu;

    #[test]
    fn mision_1_se_dibuja() {
        let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let mut gpu = match pollster::block_on(Gpu::headless()) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("prueba saltada: {e}");
                return;
            }
        };
        let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
        let ids: Vec<String> = nivel::ids(&disc)
            .into_iter()
            .filter(|id| id.starts_with("1_"))
            .collect();
        assert_eq!(ids, ["1_1", "1_2", "1_3"]);
        for id in &ids {
            let nivel = nivel::cargar(&mut disc, id).expect("cargar el nivel");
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
            let mut personajes = personajes::Personajes::default();
            for o in nivel.objetos() {
                let Some(def) = nivel.bsd.obj_def(o.def) else {
                    continue;
                };
                let model = render::escena::obj_matrix(o.pos, o.rot, def.scale);
                if personajes::tiene_esqueleto(def) {
                    personajes.add(&mut gpu, &nivel.bsd, def, model);
                } else if let Some(m) = render::escena::objdef_mesh(def) {
                    let id = gpu.create_mesh(&m);
                    meshes.push(id);
                    draws.push(Draw { mesh: id, model });
                }
            }
            assert!(personajes.len() > 0, "{id}: sin personajes");
            for _ in 0..30 {
                personajes.tick(&mut gpu, &nivel.bsd);
            }
            draws.extend(personajes.draws());
            let (pos, rot) = nivel.inicio(0).expect("punto de inicio");
            let camera = Camera {
                pos: Vec3::new(
                    f32::from(pos[0]),
                    f32::from(pos[1]) + f32::from(nivel::EYE_HEIGHT),
                    f32::from(pos[2]),
                ),
                yaw: f32::from(rot) * TAU / 4096.0,
                ..Default::default()
            };
            // Magenta: 255 y 0 salen iguales con cualquier conversión.
            let clear = [255, 0, 255];
            let img = gpu.capture(
                &Frame {
                    camera: &camera,
                    clear,
                    sky: None,
                    fog: None,
                    anim_colors: None,
                    draws: &draws,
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
