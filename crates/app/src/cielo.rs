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
    pub moon_mesh: Option<MeshId>,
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
            .then(|| gpu.create_mesh(&render::cielo::moon_mesh(scene.moon_y, scene.moon_z)));
        Some(Self {
            stars,
            rng,
            stars_mesh,
            moon_mesh,
        })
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
