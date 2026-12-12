//! Las estrellas y la luna: su parpadeo es cosmético y va con su propio generador, fuera de la
//! simulación.

use assets::bsd::SceneDef;
use render::cielo::{Rand, Stars};
use render::{Gpu, MeshId};

/// Estrellas y luna (decomp: InitMoon, Sky_DrawStars): mallas centradas en el ojo.
pub struct SkyMeshes {
    stars: Stars,
    rng: Rand,
    pub stars_mesh: MeshId,
    /// La malla de la luna, que se rehace cada fotograma con la cámara, y dónde está (`moonY`,
    /// `moonZ`).
    pub moon_mesh: Option<MeshId>,
    luna: (i16, i16),
}

impl SkyMeshes {
    /// Solo si la escena tiene estrellas: la luna se dibuja con ellas.
    pub fn new(gpu: &mut Gpu, scene: &SceneDef) -> Option<Self> {
        if scene.stars == 0 {
            return None;
        }
        let mut rng = Rand::new(1);
        let stars = render::cielo::stars(scene.stars, &mut rng);
        let stars_mesh = gpu.create_mesh(&render::cielo::stars_mesh(&stars, &mut rng));
        let moon_mesh = (scene.moon_y != 0 || scene.moon_z != 0)
            .then(|| gpu.create_mesh(&render::MeshData::new()));
        Some(Self {
            stars,
            rng,
            stars_mesh,
            moon_mesh,
            luna: (scene.moon_y, scene.moon_z),
        })
    }

    /// La luna vista con `camera`: un rectángulo de la pantalla (`Moon_Draw`), o nada si no se ve.
    pub fn mirar(&self, gpu: &mut Gpu, camera: &render::Camera) {
        if let Some(m) = self.moon_mesh {
            let data =
                render::cielo::moon_mesh(self.luna.0, self.luna.1, camera).unwrap_or_default();
            gpu.update_mesh(m, &data);
        }
    }

    /// El parpadeo: cada paso, otras estrellas más oscuras.
    pub fn tick(&mut self, gpu: &mut Gpu) {
        let mesh = render::cielo::stars_mesh(&self.stars, &mut self.rng);
        gpu.update_mesh(self.stars_mesh, &mesh);
    }

    pub fn meshes(&self) -> impl Iterator<Item = MeshId> + '_ {
        std::iter::once(self.stars_mesh).chain(self.moon_mesh)
    }
}

/// Los relámpagos de la misión 2, nivel 3 (`Sky_FillGradientAlt`), con su propio generador: el gris de
/// la base del degradado de este paso.
pub struct Tormenta {
    relampagos: render::cielo::Relampagos,
    rng: Rand,
    pub base: u8,
}

impl Tormenta {
    /// Solo en la misión 2, nivel 3.
    pub fn new(mision: i32, nivel: i32) -> Option<Self> {
        (mision == 2 && nivel == 3).then(|| Self {
            relampagos: Default::default(),
            rng: Rand::new(2),
            base: 0,
        })
    }

    /// Un paso; `true` si suena el trueno.
    pub fn tick(&mut self) -> bool {
        let (base, trueno) = self.relampagos.paso(&mut self.rng);
        self.base = base;
        trueno
    }
}
