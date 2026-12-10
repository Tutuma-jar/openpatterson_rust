//! Lo que cambia con el tiempo en la escena sin guiones: los colores animados, las estrellas y la luna.

use assets::bsd::SceneDef;
use render::cielo::{Rand, Stars};
use render::{Gpu, MeshId};

/// Plazas de colores animados (`SceneDef.animColorTab`).
const ANIM_COLORS: usize = 40;

/// Un color animado (decomp: AnimColor, Scene_UpdateAnimColors).
#[derive(Debug, Clone)]
struct AnimColor {
    /// r, g, b y en el byte alto los pasos que dura.
    colors: Vec<u32>,
    index: usize,
    color: u32,
    timer: i32,
}

/// Los colores animados de la escena.
#[derive(Debug, Clone)]
pub struct AnimColors {
    list: Vec<AnimColor>,
}

impl AnimColors {
    /// Desde `SceneDef`: las listas y el estado inicial que trae el archivo (índice, color y contador
    /// de cada `AnimColor`, en +0xDC + 0x14 · i).
    pub fn new(scene: &SceneDef) -> Option<Self> {
        if scene.anim_colors == 0 {
            return None;
        }
        let word = |at: usize| {
            scene
                .raw
                .get(at..at + 4)
                .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        let n = (scene.anim_colors.max(0) as usize).min(ANIM_COLORS);
        let list = (0..ANIM_COLORS)
            .map(|i| {
                let at = 0xDC + 0x14 * i;
                AnimColor {
                    colors: if i < n {
                        scene.anim_color_tab.get(i).cloned().unwrap_or_default()
                    } else {
                        Vec::new()
                    },
                    index: word(at + 8) as usize,
                    color: word(at + 0xC),
                    timer: word(at + 0x10) as i32,
                }
            })
            .collect();
        Some(Self { list })
    }

    /// Un paso de lógica: cada color con lista avanza al siguiente cuando se le acaba el tiempo.
    pub fn tick(&mut self) {
        for c in &mut self.list {
            if c.colors.is_empty() {
                continue;
            }
            c.timer -= 1;
            if c.timer <= 0 {
                c.index += 1;
                if c.index >= c.colors.len() {
                    c.index = 0;
                }
                let v = c.colors[c.index];
                c.timer = (v >> 24) as i32;
                c.color = v;
            }
        }
    }

    /// Los 40 colores en curso (r, g, b).
    pub fn current(&self) -> Vec<[u8; 3]> {
        self.list
            .iter()
            .map(|c| {
                let [r, g, b, _] = c.color.to_le_bytes();
                [r, g, b]
            })
            .collect()
    }
}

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
