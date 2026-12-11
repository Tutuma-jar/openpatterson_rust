//! Los efectos de los disparos en el mundo: el fuego de las explosiones, los fogonazos de los
//! soldados, las trazadoras de las balas y las marcas de bala en el escenario. Son cuadros de color en el espacio del mundo (con
//! profundidad), semitransparentes como en la PS1: el fuego y los fogonazos suman y las marcas restan.
//! No copian las partículas del original: solo dicen dónde y cuándo pasa algo.

use render::glam::Vec3;
use render::{Camera, Draw, Gpu, MeshData, MeshId, Tri, TriTex};
use sim::Mundo;
use sim::proyectil::Clase;

/// Mezcla de la PS1 que suma (B + F) y que resta (B − F).
const SUMA: u8 = 1;
const RESTA: u8 = 2;
/// Pasos que se ve el fuego de una explosión.
const PASOS_FUEGO: f32 = 25.0;
/// Lado de una marca de bala y de un fogonazo, en unidades del mundo.
const LADO_MARCA: f32 = 10.0;
const LADO_FOGONAZO: f32 = 40.0;
/// Colores de la trazadora en la punta y en la cola (`Bullet_Create`, `Pellet_Create`:
/// `Projectile_SetTracer`).
const TRAZADORA: [[u8; 3]; 2] = [[0xE6, 0xB4, 0x46], [0x28, 0x14, 0x0A]];
/// La imagen del fogonazo del arma del jugador (`Flash_Init`: 31×31 en (0x3F0, 0x80) de la VRAM, en 4
/// bits, CLUT en (0x3E0, 0xF9), sumando): coordenadas en su página (x 0x3C0), CLUT y página.
const FOGONAZO_UV: [u8; 2] = [0xC0, 0x80];
const FOGONAZO_LADO: u8 = 0x1F;
const FOGONAZO_CLUT: u16 = (0x3E0 >> 4) | (0xF9 << 6);
const FOGONAZO_TPAGE: u16 = (0x3C0 >> 6) | (SUMA as u16) << 5;
/// Medio lado del fogonazo en el mundo: la imagen a escala 0x800 (`Flash_Draw`).
const FOGONAZO_MEDIO: f32 = 7.5;
/// Gris del fogonazo con un fotograma por delante (0x80 − 0x20).
const FOGONAZO_GRIS: u8 = 0x60;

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
        propio: Option<Vec3>,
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
        // El del arma del jugador: su imagen, de cara a la cámara y girada en la pantalla un ángulo que
        // cambia con el paso.
        if let Some(p) = propio {
            let ang = (((mundo.paso & 7) << 9) + 0x80) as f32 * std::f32::consts::TAU / 4096.0;
            let (s, c) = ang.sin_cos();
            let u = (derecha * c + arriba * s) * FOGONAZO_MEDIO;
            let v = (arriba * c - derecha * s) * FOGONAZO_MEDIO;
            imagen(&mut m, p, u, v, FOGONAZO_GRIS);
        }
        // Las trazadoras: una línea de un punto de la pantalla de 240 de la posición anterior a la de
        // ahora (`Projectile_DrawTracer`).
        for p in &mundo.proyectiles {
            if matches!(p.clase, Clase::Bala | Clase::Perdigon) {
                let punta = Vec3::from(p.pos.to_f32());
                let cola = Vec3::from(p.previo.to_f32());
                linea(&mut m, camara, punta, cola, TRAZADORA);
            }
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

/// Una línea de `a` a `b` de un punto de la pantalla del original de ancho, con degradado, opaca: una
/// cinta de cara a la cámara.
fn linea(m: &mut MeshData, camara: &Camera, a: Vec3, b: Vec3, color: [[u8; 3]; 2]) {
    let lado = (b - a).cross(a - camara.pos).normalize_or_zero();
    if lado == Vec3::ZERO {
        return;
    }
    // Medio punto: la pantalla de 240 líneas abarca 2 · tan · distancia.
    let ancho = |p: Vec3| lado * (p - camara.pos).length() * camara.tan_half_fov_y / 240.0;
    let (wa, wb) = (ancho(a), ancho(b));
    let q = [a - wa, a + wa, b + wb, b - wb].map(a_i16);
    let [ca, cb] = color;
    for (pos, color) in [
        ([q[0], q[1], q[2]], [ca, ca, cb]),
        ([q[0], q[2], q[3]], [ca, cb, cb]),
        ([q[2], q[1], q[0]], [cb, ca, ca]),
        ([q[3], q[2], q[0]], [cb, cb, ca]),
    ] {
        m.push(&Tri {
            pos,
            color,
            tex: None,
            blend: None,
        });
    }
}

fn a_i16(p: Vec3) -> [i16; 3] {
    [
        p.x.clamp(-32768.0, 32767.0) as i16,
        p.y.clamp(-32768.0, 32767.0) as i16,
        p.z.clamp(-32768.0, 32767.0) as i16,
    ]
}

/// La imagen del fogonazo en un cuadro con centro `c` y semiejes `u` (derecha) y `v` (arriba).
fn imagen(m: &mut MeshData, c: Vec3, u: Vec3, v: Vec3, gris: u8) {
    let q = [c - u + v, c + u + v, c + u - v, c - u - v].map(a_i16);
    let [u0, v0] = FOGONAZO_UV;
    let (u1, v1) = (u0 + FOGONAZO_LADO, v0 + FOGONAZO_LADO);
    let uv = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
    for t in [[0, 1, 2], [0, 2, 3], [2, 1, 0], [3, 2, 0]] {
        m.push(&Tri {
            pos: t.map(|i| q[i]),
            color: [[gris; 3]; 3],
            tex: Some(TriTex {
                uv: t.map(|i| uv[i]),
                clut: FOGONAZO_CLUT,
                tpage: FOGONAZO_TPAGE,
            }),
            blend: Some(SUMA),
        });
    }
}

/// Un cuadro de color plano con centro `c` y semiejes `u` y `v`, por las dos caras.
fn cuadro(m: &mut MeshData, c: Vec3, u: Vec3, v: Vec3, color: [u8; 3], blend: u8) {
    let q = [c - u - v, c + u - v, c + u + v, c - u + v].map(a_i16);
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
    use sim::proyectil::{Explosion, Marca, Proyectil, Tirador};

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
        efectos.actualizar(&mut gpu, &m, &[], None, &camara, 0.0);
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

    /// Una bala que cruza delante de la cámara deja una línea anaranjada.
    #[test]
    fn la_trazadora_se_ve() {
        let mut gpu = match pollster::block_on(Gpu::headless()) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("prueba saltada: {e}");
                return;
            }
        };
        let mut m = Mundo::new(1);
        m.proyectiles.push(Proyectil {
            clase: Clase::Bala,
            tirador: Tirador::Jugador(1),
            arma: 0,
            pos: Vec3Fx::de_unidades([200, 0, 1000]),
            previo: Vec3Fx::de_unidades([-200, 0, 1000]),
            vel: Vec3Fx::de_unidades([400, 0, 0]),
            vida: 10,
            dano: 0,
            sin_choque: 0,
            espoleta: 0,
            gravedad: 0,
            rodando: false,
        });
        let efectos = Efectos::new(&mut gpu);
        let camara = Camera::default();
        efectos.actualizar(&mut gpu, &m, &[], None, &camara, 0.0);
        let img = gpu.capture(
            &render::Frame {
                camera: &camara,
                clear: [0; 3],
                sky: None,
                fog: None,
                anim_colors: None,
                draws: &[efectos.draw()],
            },
            320,
            240,
        );
        // La punta (a la derecha) es más clara que la cola.
        let fila = |x: usize| (0..240).map(|y| img.rgba[(y * 320 + x) * 4]).max().unwrap();
        assert!(fila(200) > 100, "{}", fila(200));
        assert!(fila(200) > fila(120), "{} {}", fila(200), fila(120));
        gpu.free_mesh(efectos.mesh());
    }
}
