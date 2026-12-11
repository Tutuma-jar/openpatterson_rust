//! Los efectos de los disparos en el mundo: el fuego de las explosiones, los fogonazos de los
//! soldados, las trazadoras de las balas y las marcas de bala en el escenario. Son cuadros de color en el espacio del mundo (con
//! profundidad), semitransparentes como en la PS1: el fuego y los fogonazos suman y las marcas restan.
//! No copian las partículas del original: solo dicen dónde y cuándo pasa algo.

use render::glam::{EulerRot, Mat3, Vec3};
use render::{Camera, Draw, Gpu, MeshData, MeshId, Tri, TriTex};
use sim::Mundo;
use sim::proyectil::Clase;

/// Radianes de una unidad de ángulo de 4096 por vuelta.
const TAU_4096: f32 = std::f32::consts::TAU / 4096.0;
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
const FOGONAZO_CLUT: u16 = (0x3E0 >> 4) | (0xF9 << 6);
/// Lado de las imágenes de los efectos (de 0 a 0x1F) y su página: x 0x3C0, 4 bits, sumando.
const LADO_IMAGEN: u8 = 0x1F;
const TPAGE_IMAGENES: u16 = (0x3C0 >> 6) | (SUMA as u16) << 5;
/// Medio lado del fogonazo en el mundo: la imagen de 31 a escala 0x800, × 2 por las filas de la
/// matriz de la cámara (`Flash_Draw`, `Sprite_Draw`).
const FOGONAZO_MEDIO: f32 = 15.0;
/// La imagen de las nubes de polvo de los impactos en los personajes (`DustPuffs_Draw`: 32×32 en
/// (0xC0, 0) de la página x 0x3C0, CLUT en (0x3F0, 0xFB), sumando).
const POLVO_UV: [u8; 2] = [0xC0, 0];
const POLVO_CLUT: u16 = (0x3F0 >> 4) | (0xFB << 6);
/// Medio lado de una nube en la pantalla, en unidades del mundo a su distancia: un cuadrado de 15 a
/// escala 2 en la vista, con la x al doble y las filas de la cámara × 2 (y × 5/4 la de arriba).
const POLVO_MEDIO: f32 = 30.0;
/// Gris del fogonazo con un fotograma por delante (0x80 − 0x20).
const FOGONAZO_GRIS: u8 = 0x60;

/// Una chispa de un impacto (`Spark`): un triángulo de la base a la punta.
struct Chispa {
    base: Vec3,
    punta: Vec3,
    color: [u8; 3],
    /// Pasos que le quedan.
    vida: u8,
}

/// Chispas por impacto, pasos que viven y su color (`Projectile_Sparks`, `Sparks_Spawn`,
/// `Sparks_Create`).
const CHISPAS: usize = 8;
const VIDA_CHISPA: u8 = 4;
const COLOR_CHISPA: [u8; 3] = [0xF0, 0x48, 0];
/// Mezcla de las chispas: B + F/4.
const CUARTO: u8 = 3;

pub struct Efectos {
    mesh: MeshId,
    chispas: Vec<Chispa>,
    /// Generador de lo que es solo para verse (las chispas salen al azar en el original), aparte del
    /// de la simulación.
    azar: u32,
}

impl Efectos {
    pub fn new(gpu: &mut Gpu) -> Self {
        Self {
            mesh: gpu.create_mesh(&MeshData::new()),
            chispas: Vec::new(),
            azar: 1,
        }
    }

    /// `rand()` aparte: 0–0x7FFF.
    fn rand(&mut self) -> i32 {
        self.azar = self.azar.wrapping_mul(0x41C6_4E6D).wrapping_add(12345);
        ((self.azar >> 16) & 0x7FFF) as i32
    }

    /// Un paso de los efectos que viven más de un paso: las chispas de los impactos de este paso.
    pub fn paso(&mut self, mundo: &Mundo) {
        // `Sparks_Update`: en sus tres últimos pasos el color baja a la mitad en cada uno.
        self.chispas.retain_mut(|c| {
            c.vida -= 1;
            if c.vida < 3 {
                c.color = c.color.map(|k| k >> 1);
            }
            c.vida > 0
        });
        for &(punto, normal) in &mundo.impactos {
            let n = Vec3::from(normal.map(f32::from)).normalize_or_zero() * 0.75;
            let p = Vec3::from(punto.map(f32::from));
            for _ in 0..CHISPAS {
                // Sale de ±8 del punto, hacia la normal desviada hasta 45° por eje y de 16 a 0x5B de
                // 4096 de largo (× 0xC00 de la normal).
                let r = self.rand();
                let jitter = |k: i32| ((r >> k) & 0xF) as f32 - 8.0;
                let base = p + Vec3::new(jitter(0), jitter(4), jitter(8));
                let largo = ((self.rand() & 0x4B) + 0x10) as f32;
                let r = self.rand();
                let giro = |k: i32| (((r >> k) & 0x1F) - 0x10) as f32 * 32.0 * TAU_4096;
                let rot = Mat3::from_euler(EulerRot::ZYX, giro(10), giro(5), giro(0));
                let dir = rot * n * largo;
                self.chispas.push(Chispa {
                    base,
                    punta: base + dir,
                    color: COLOR_CHISPA,
                    vida: VIDA_CHISPA,
                });
            }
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
            imagen(&mut m, p, u, v, FOGONAZO_UV, FOGONAZO_CLUT, FOGONAZO_GRIS);
        }
        // Las nubes de polvo de los personajes, giradas en el plano de la pantalla.
        for n in mundo.enemigos.iter().flat_map(|en| &en.c.polvo) {
            if n.vida == 0 {
                continue;
            }
            let ang = n.angulo as f32 * std::f32::consts::TAU / 4096.0;
            let (s, c) = ang.sin_cos();
            let u = derecha * (c * POLVO_MEDIO) + arriba * (s * POLVO_MEDIO * 0.8);
            let v = arriba * (c * POLVO_MEDIO * 0.8) - derecha * (s * POLVO_MEDIO);
            let p = Vec3::from(n.pos.map(|k| k as f32));
            imagen(&mut m, p, u, v, POLVO_UV, POLVO_CLUT, n.gris);
        }
        // Las chispas: un triángulo de la base a la punta, de un dieciseisavo del largo a cada lado
        // (`Sparks_Draw`).
        for c in &self.chispas {
            let lado = (c.punta - c.base)
                .cross(c.base - camara.pos)
                .normalize_or_zero()
                * ((c.punta - c.base).length() / 16.0);
            let t = [c.base - lado, c.base + lado, c.punta].map(a_i16);
            for pos in [t, [t[2], t[1], t[0]]] {
                m.push(&Tri {
                    pos,
                    color: [c.color; 3],
                    tex: None,
                    blend: Some(CUARTO),
                });
            }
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

/// Una imagen de 32×32 de la página x 0x3C0 en 4 bits, sumando, en un cuadro con centro `c` y semiejes
/// `u` (derecha) y `v` (arriba).
fn imagen(m: &mut MeshData, c: Vec3, u: Vec3, v: Vec3, uv0: [u8; 2], clut: u16, gris: u8) {
    let q = [c - u + v, c + u + v, c + u - v, c - u - v].map(a_i16);
    let [u0, v0] = uv0;
    let (u1, v1) = (u0 + LADO_IMAGEN, v0 + LADO_IMAGEN);
    let uv = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
    for t in [[0, 1, 2], [0, 2, 3], [2, 1, 0], [3, 2, 0]] {
        m.push(&Tri {
            pos: t.map(|i| q[i]),
            color: [[gris; 3]; 3],
            tex: Some(TriTex {
                uv: t.map(|i| uv[i]),
                clut,
                tpage: TPAGE_IMAGENES,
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
            choco: false,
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

    /// Un impacto en una pared delante de la cámara saca chispas rojizas, que se apagan a los 4 pasos.
    #[test]
    fn las_chispas_se_ven_y_se_apagan() {
        let mut gpu = match pollster::block_on(Gpu::headless()) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("prueba saltada: {e}");
                return;
            }
        };
        let mut m = Mundo::new(1);
        m.impactos.push(([0, 0, 300], [0, 0, -0x1000]));
        let mut efectos = Efectos::new(&mut gpu);
        efectos.paso(&m);
        assert_eq!(efectos.chispas.len(), CHISPAS);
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
        let rojo = img.rgba.chunks(4).map(|p| p[0]).max().unwrap();
        assert!(rojo > 20, "{rojo}");
        m.impactos.clear();
        for _ in 0..VIDA_CHISPA {
            efectos.paso(&m);
        }
        assert!(efectos.chispas.is_empty());
        gpu.free_mesh(efectos.mesh());
    }
}
