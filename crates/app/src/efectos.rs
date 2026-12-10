//! Los efectos de los disparos en el mundo: el fuego de las explosiones, los fogonazos de los
//! soldados y las marcas de bala en el escenario. Son cuadros de color en el espacio del mundo (con
//! profundidad), semitransparentes como en la PS1: el fuego y los fogonazos suman y las marcas restan.
//! No copian las partículas del original: solo dicen dónde y cuándo pasa algo.

use render::glam::Vec3;
use render::{Camera, Draw, Gpu, MeshData, MeshId, Tri};
use sim::Mundo;

/// Mezcla de la PS1 que suma (B + F) y que resta (B − F).
const SUMA: u8 = 1;
const RESTA: u8 = 2;
/// Pasos que se ve el fuego de una explosión.
const PASOS_FUEGO: f32 = 25.0;
/// Lado de una marca de bala y de un fogonazo, en unidades del mundo.
const LADO_MARCA: f32 = 10.0;
const LADO_FOGONAZO: f32 = 40.0;

pub struct Efectos {
    mesh: MeshId,
}

impl Efectos {
    pub fn new(gpu: &mut Gpu) -> Self {
        Self {
            mesh: gpu.create_mesh(&MeshData::new()),
        }
    }

    pub fn mesh(&self) -> MeshId {
        self.mesh
    }

    /// Rehace la malla para este fotograma, mirando a `camara`, a `alpha` del paso siguiente.
    pub fn actualizar(
        &self,
        gpu: &mut Gpu,
        mundo: &Mundo,
        fogonazos: &[Vec3],
        camara: &Camera,
        alpha: f32,
    ) {
        let mut m = MeshData::new();
        let derecha = camara.right();
        let arriba = camara.forward().cross(derecha).normalize_or(Vec3::Y);
        for ex in &mundo.explosiones {
            let t = f32::from(ex.edad) + alpha;
            if t >= PASOS_FUEGO {
                continue;
            }
            // Crece deprisa los primeros pasos y se apaga hasta el final del fuego.
            let r = ex.dispersion as f32 * 3.0 * (0.4 + 0.6 * (t / 6.0).min(1.0));
            let k = 1.0 - t / PASOS_FUEGO;
            let c = [
                (255.0 * k) as u8,
                (150.0 * k * k) as u8,
                (60.0 * k * k * k) as u8,
            ];
            let centro = Vec3::from(ex.pos.to_f32());
            cuadro(&mut m, centro, derecha * r, arriba * r, c, SUMA);
            let n = [c[0], c[0], c[1]];
            cuadro(&mut m, centro, derecha * r * 0.5, arriba * r * 0.5, n, SUMA);
        }
        for &p in fogonazos {
            let r = LADO_FOGONAZO / 2.0;
            cuadro(&mut m, p, derecha * r, arriba * r, [0xC0, 0xA0, 0x40], SUMA);
        }
        for marca in &mundo.marcas.lista {
            let n = Vec3::from(marca.normal.map(f32::from)).normalize_or_zero();
            if n == Vec3::ZERO {
                continue;
            }
            // En el plano del triángulo, un poco fuera de él.
            let u = n.any_orthonormal_vector() * (LADO_MARCA / 2.0);
            let v = n.cross(u);
            let centro = Vec3::from(marca.punto.map(f32::from)) + n * 1.5;
            cuadro(&mut m, centro, u, v, [0x50; 3], RESTA);
        }
        gpu.update_mesh(self.mesh, &m);
    }

    pub fn draw(&self) -> Draw {
        Draw {
            mesh: self.mesh,
            model: render::glam::Mat4::IDENTITY,
        }
    }
}

/// Un cuadro de color plano con centro `c` y semiejes `u` y `v`, por las dos caras.
fn cuadro(m: &mut MeshData, c: Vec3, u: Vec3, v: Vec3, color: [u8; 3], blend: u8) {
    let q = [c - u - v, c + u - v, c + u + v, c - u + v].map(|p| {
        [
            p.x.clamp(-32768.0, 32767.0) as i16,
            p.y.clamp(-32768.0, 32767.0) as i16,
            p.z.clamp(-32768.0, 32767.0) as i16,
        ]
    });
    for pos in [
        [q[0], q[1], q[2]],
        [q[0], q[2], q[3]],
        [q[2], q[1], q[0]],
        [q[3], q[2], q[0]],
    ] {
        m.push(&Tri {
            pos,
            color: [color; 3],
            tex: None,
            blend: Some(blend),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::fijo::Vec3Fx;
    use sim::proyectil::{Explosion, Marca};

    /// Una explosión delante a la izquierda aclara el fondo gris y una marca de bala a la derecha, en
    /// una pared que mira a la cámara, lo oscurece.
    #[test]
    fn se_ven() {
        let mut gpu = match pollster::block_on(Gpu::headless()) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("prueba saltada: {e}");
                return;
            }
        };
        let mut m = Mundo::new(1);
        m.explosiones.push(Explosion {
            pos: Vec3Fx::de_unidades([-150, 0, 1000]),
            radio: 0,
            dispersion: 0x4B,
            dano: 0,
            fuego: 0,
            edad: 3,
        });
        m.marcas.lista.push(Marca {
            punto: [40, 0, 200],
            normal: [0, 0, -0x1000],
        });
        let efectos = Efectos::new(&mut gpu);
        let camara = Camera::default();
        efectos.actualizar(&mut gpu, &m, &[], &camara, 0.0);
        let gris = [100, 100, 100];
        let img = gpu.capture(
            &render::Frame {
                camera: &camara,
                clear: gris,
                sky: None,
                fog: None,
                anim_colors: None,
                draws: &[efectos.draw()],
            },
            320,
            240,
        );
        let px = |x: usize, y: usize| {
            let i = (y * 320 + x) * 4;
            [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]]
        };
        // Lo que se ve donde cae cada uno, frente al fondo de las esquinas.
        let fondo = px(2, 2);
        let fuego = (0..320)
            .flat_map(|x| (0..240).map(move |y| (x, y)))
            .filter(|&(x, _)| x < 160)
            .map(|(x, y)| px(x, y)[0])
            .max()
            .unwrap();
        let marca = (160..320)
            .flat_map(|x| (0..240).map(move |y| (x, y)))
            .map(|(x, y)| px(x, y)[0])
            .min()
            .unwrap();
        assert!(fuego > fondo[0].saturating_add(60), "{fuego} {fondo:?}");
        assert!(marca + 30 < fondo[0], "{marca} {fondo:?}");
        gpu.free_mesh(efectos.mesh());
    }
}
