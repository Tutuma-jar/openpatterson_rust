//! Los efectos de los disparos en el mundo: el fuego y el humo de las explosiones
//! ([`crate::estallidos`]), los fogonazos, las chispas, las trazadoras de las balas y las marcas de
//! bala en el escenario, en el espacio del mundo (con profundidad) y, salvo los restos y las marcas,
//! semitransparentes como en la PS1: el fuego, el humo y los fogonazos suman.

use render::glam::Vec3;
use render::{Camera, Draw, Gpu, MeshData, MeshId, Tri, TriTex};
use sim::Mundo;
use sim::proyectil::Clase;

/// Radianes de una unidad de ángulo de 4096 por vuelta.
const TAU_4096: f32 = std::f32::consts::TAU / 4096.0;
/// Mezcla de la PS1 que suma (B + F).
const SUMA: u8 = 1;
/// La imagen del agujero de bala (`Decal_Add`: 7 de ancho en la VRAM, 28 texels en 4 bits, por 0x1F
/// en (0x3E0, 0xC0); CLUT en (0x3E0, 0xFC)) y su gris (`Decal_InitPrim`).
const MARCA_UV: [u8; 2] = [((0x3E0u16 & 0x3F) << 2) as u8, 0xC0];
const MARCA_LADO: [u8; 2] = [7 << 2, 0x1F];
const MARCA_CLUT: u16 = (0x3E0 >> 4) | (0xFC << 6);
const MARCA_GRIS: u8 = 0x50;

/// La primitiva de una marca (`Decal_InitPrim`, con lo que le pasa `Decals_Draw` de `Decal_Add`): las UV de sus
/// cuatro esquinas (arriba a la izquierda, arriba a la derecha, abajo a la izquierda, abajo a la derecha), la CLUT, la
/// página (x 0x3C0, y 0, 4 bits, sin mezcla) y el gris.
pub fn primitiva_marca() -> ([[u8; 2]; 4], u16, u16, u8) {
    let [u0, v0] = MARCA_UV;
    let (u1, v1) = (u0 + MARCA_LADO[0], v0 + MARCA_LADO[1]);
    (
        [[u0, v0], [u1, v0], [u0, v1], [u1, v1]],
        MARCA_CLUT,
        0x3C0 >> 6,
        MARCA_GRIS,
    )
}
/// Colores de la trazadora en la punta y en la cola (`Bullet_Create`, `Pellet_Create`:
/// `Projectile_SetTracer`).
pub const TRAZADORA: [[u8; 3]; 2] = [[0xE6, 0xB4, 0x46], [0x28, 0x14, 0x0A]];

/// Si el proyectil lleva trazadora (`PROJ_TRACER`, que pone `Projectile_SetTracer`: las balas y los
/// perdigones de `Bullet_Create` y `Pellet_Create`).
pub fn con_trazadora(clase: Clase) -> bool {
    matches!(clase, Clase::Bala | Clase::Perdigon)
}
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

use crate::chispas::{GrupoChispas, avanzar_chispas, crear_chispas};

/// La imagen de las chispas (`Sparks_Create`): el téxel (0xFC, 0) de la página x 0x3C0 en 4 bits, con
/// la CLUT de (0x3E0, 0xFD), y su página con la mezcla B + F/4.
const CHISPA_UV: [u8; 2] = [0xFC, 0];
const CHISPA_CLUT: u16 = (0x3E0 >> 4) | (0xFD << 6);
const CHISPA_TPAGE: u16 = (0x3C0 >> 6) | (CUARTO as u16) << 5;
/// Lo que se adelantan en la tabla de orden las chispas y las estelas (`Sparks_Draw`, `Burst_Draw`):
/// con el SZ de la punta menos esto por debajo de 0 o de 0x2000 o más, no se dibujan.
const ADELANTO_CHISPA: i32 = 0x96;
const ADELANTO_ESTELA: i32 = 0x80;
/// El ancho de las estelas: su largo en la pantalla >> 2 a cada lado (`Burst_Spawn`).
const ANCHO_ESTELA: i32 = 2;
/// Las imágenes (`Sprite_Draw`) no se dibujan con el SZ por debajo de esto.
const SZ_IMAGEN: f32 = 128.0;
/// La distancia de proyección del original (`projDist`).
const PROYECCION: i32 = 400;

/// Mezcla de las chispas: B + F/4.
const CUARTO: u8 = 3;
/// Mezcla de la luz de la tobera del V2: B − F.
const RESTA: u8 = 2;
/// La CLUT de la luz de la tobera del V2, en (0x3F0, 0xF8).
const LUZ_V2_CLUT: u16 = (0x3F0 >> 4) | (0xF8 << 6);
/// Las bocanadas de las fuentes de humo de los guiones (`Smoke_SetTexture(smoke, 0x360, 0x1C0, 0x1F,
/// 0x1F, 0x370, 0x1FD, 2)`, debris.c:524): cuatro imágenes de 32 × 32 en 4 bits desde (0x360, 0x1C0),
/// la página (0x340, 0x100), sumando (`blend` 2: el modo 1), con la CLUT en (0x370, 0x1FD).
const HUMO_FUENTE_UV: [u8; 2] = [((0x360u16 & 0x3F) << 2) as u8, 0xC0];
const HUMO_FUENTE_CLUT: u16 = (0x370 >> 4) | (0x1FD << 6);
const HUMO_FUENTE_TPAGE: u16 = (0x340 >> 6) | (0x100 >> 4) | (SUMA as u16) << 5;
/// Sus imágenes (`texFrames`) y los dibujos que dura cada una (`texFrameTime`).
const HUMO_FUENTE_IMAGENES: i16 = 4;
const HUMO_FUENTE_DIBUJOS: i16 = 5;
/// Su medio tamaño en el mundo (`SmokeObj_DrawPuffs`): `puffSizeX` (0x1F) por la fila x de la matriz
/// de la cámara (× 2) y `puffSizeY · 0x600 / 960` (49) por la fila y (× 5/4).
const HUMO_FUENTE_MEDIO: [f32; 2] = [62.0, 61.25];
/// Lo que se adelanta en la tabla de orden (`sz − 0x80`).
const ADELANTO_HUMO: i32 = 0x80;

/// La pantalla del original vista con la cámara del port: 240 líneas de alto y la x a 1,6 por unidad
/// de la y (512 de ancho en 4:3), en píxeles enteros como los da la GTE.
struct Vista {
    pos: Vec3,
    derecha: Vec3,
    vertical: Vec3,
    adelante: Vec3,
    /// Píxeles de la y por unidad a la distancia 1.
    k: f32,
}

impl Vista {
    fn new(camara: &Camera) -> Self {
        let derecha = camara.right();
        let adelante = camara.forward();
        Self {
            pos: camara.pos,
            derecha,
            vertical: adelante.cross(derecha).normalize_or(Vec3::Y),
            adelante,
            k: 120.0 / camara.tan_pantalla(),
        }
    }

    /// La profundidad de `p` en la vista.
    fn hondo(&self, p: Vec3) -> f32 {
        (p - self.pos).dot(self.adelante)
    }

    /// El SZ de `p` en el original (la matriz de la cámara dobla la profundidad).
    fn sz(&self, p: Vec3) -> i32 {
        (self.hondo(p) * 2.0) as i32
    }

    /// El píxel de `p`, si está delante.
    fn pixel(&self, p: Vec3) -> Option<[i32; 2]> {
        let d = p - self.pos;
        let z = d.dot(self.adelante);
        (z > 0.0).then(|| {
            [
                (d.dot(self.derecha) * self.k * 1.6 / z).floor() as i32,
                (d.dot(self.vertical) * self.k / z).floor() as i32,
            ]
        })
    }

    /// Un desplazamiento `o` en píxeles, en el mundo a la profundidad `z`.
    fn al_mundo(&self, o: [i32; 2], z: f32) -> Vec3 {
        self.derecha * (o[0] as f32 * z / (self.k * 1.6))
            + self.vertical * (o[1] as f32 * z / self.k)
    }

    /// Lo que se abren a cada lado los extremos de una línea de `a` a `b` en la pantalla
    /// (`Sparks_Draw`, `Burst_Draw`): el largo en píxeles >> `shift`, en perpendicular.
    fn abrir(&self, a: Vec3, b: Vec3, shift: i32) -> Option<(Vec3, Vec3)> {
        let (pa, pb) = (self.pixel(a)?, self.pixel(b)?);
        let dx = (pa[0] - pb[0]) >> shift;
        let dy = (pa[1] - pb[1]) >> shift;
        let o = [dy, -dx];
        Some((
            self.al_mundo(o, self.hondo(a)),
            self.al_mundo(o, self.hondo(b)),
        ))
    }
}

/// Los semiejes de una imagen de medio ancho `mx` y medio alto `my` girada `angulo` en la pantalla
/// (`Sprite_Draw`: escala, gira y luego estira la y): la esquina (W, H) va a (cW − sH, sW + cH).
fn semiejes(derecha: Vec3, arriba: Vec3, angulo: f32, mx: f32, my: f32) -> (Vec3, Vec3) {
    let (s, c) = angulo.sin_cos();
    (
        derecha * (c * mx) + arriba * (s * mx),
        arriba * (c * my) - derecha * (s * my),
    )
}

/// Las imágenes del V2 (`V2_DrawParticles`): las del estallido mientras dura, con el fuego que se
/// apaga tirando a rojo, y las del humo, grises con su brillo; como las de las explosiones, con su
/// textura y su escala, y a `alpha` del paso siguiente.
fn dibujos_v2(mundo: &Mundo, alpha: f32) -> Vec<crate::estallidos::Dibujo> {
    use crate::estallidos::{Dibujo, TEXTURA_FUEGO, TEXTURA_HUMO};
    use sim::v2::{ACABADA, SE_APAGA};
    let mut out = Vec::new();
    for v in mundo.objetos.iter().filter_map(|o| o.v2.as_deref()) {
        let grupos = [
            (&v.estallido, v.estallido_acabado, TEXTURA_FUEGO, true),
            (&v.humo, v.humo_acabado, TEXTURA_HUMO, false),
        ];
        for (e, acabado, textura, fuego) in grupos {
            if acabado {
                continue;
            }
            let escala = (e.escala >> 4) as f32 / 4096.0;
            for p in e.imagenes.iter().take(usize::from(e.cuenta)) {
                if p.estado == ACABADA || p.espera > 0 {
                    continue;
                }
                let b = (p.brillo >> 16) as u8;
                let menos = |k: u8| {
                    let c = b.wrapping_sub(k);
                    if c > 0x80 { 0 } else { c }
                };
                let color = if fuego && p.estado == SE_APAGA {
                    [b, menos(10), menos(15)]
                } else {
                    [b; 3]
                };
                let pos = Vec3::from(p.pos.map(|c| c as f32 / 65536.0))
                    + Vec3::from(p.vel.map(|c| c as f32 / 65536.0)) * alpha;
                out.push(Dibujo {
                    pos,
                    medio: [
                        crate::estallidos::medio(i32::from(p.ancho), escala),
                        crate::estallidos::medio(i32::from(p.alto), escala),
                    ],
                    angulo: f32::from(p.angulo) * TAU_4096,
                    color,
                    textura,
                });
            }
        }
    }
    out
}

pub struct Efectos {
    /// La malla de cada vista: las imágenes van de cara a su cámara.
    mallas: Vec<MeshId>,
    chispas: Vec<GrupoChispas>,
    estallidos: crate::estallidos::Estallidos,
    /// Generador de lo que es solo para verse (las chispas salen al azar en el original), aparte del
    /// de la simulación.
    azar: sim::rand::Rand,
}

impl Efectos {
    pub fn new() -> Self {
        Self {
            mallas: Vec::new(),
            chispas: Vec::new(),
            estallidos: crate::estallidos::Estallidos::new(),
            azar: sim::rand::Rand::new(1),
        }
    }

    /// Un paso de los efectos que viven más de un paso: las explosiones y los restos nuevos, la luz y
    /// las chispas de los impactos de este paso.
    pub fn paso(&mut self, mundo: &Mundo) {
        self.estallidos
            .paso(&mundo.estallidos, &mundo.restos, mundo.jugadores.len() > 1);
        self.estallidos.seguir_luz(mundo);
        avanzar_chispas(&mut self.chispas);
        for &(punto, normal) in &mundo.impactos {
            let pos = punto.map(|c| i32::from(c) << 16);
            self.chispas
                .push(crear_chispas(pos, normal, &mut self.azar));
        }
    }

    /// Vuelve a empezar con la vida nueva (`InitNewLife` borra los objetos): sin chispas, explosiones,
    /// restos ni luz. Los generadores siguen.
    pub fn reiniciar(&mut self) {
        self.chispas.clear();
        self.estallidos.reiniciar();
    }

    /// La luz dinámica de la escena en este paso.
    pub fn luz(&self, mundo: &Mundo) -> Option<render::LuzDinamica> {
        self.estallidos.luz(mundo)
    }

    /// El gris del destello de pantalla de este paso, si lo hay.
    pub fn destello(&self) -> Option<u8> {
        self.estallidos.destello()
    }

    pub fn meshes(&self) -> impl Iterator<Item = MeshId> + '_ {
        self.mallas.iter().copied()
    }

    /// Rehace la malla de la vista `k` para este fotograma, mirando a `camara`, a `alpha` del paso
    /// siguiente.
    #[allow(clippy::too_many_arguments)]
    pub fn actualizar(
        &mut self,
        gpu: &mut Gpu,
        k: usize,
        mundo: &Mundo,
        fogonazos: &[Vec3],
        propios: &[Vec3],
        camara: &Camera,
        alpha: f32,
    ) {
        let mut m = MeshData::new();
        let vista = Vista::new(camara);
        let derecha = vista.derecha;
        let arriba = vista.vertical;
        let cerca = |p: Vec3| (vista.sz(p) as f32) < SZ_IMAGEN;
        // El fuego y el humo de las explosiones y del V2, girados en el plano de la pantalla.
        for d in self
            .estallidos
            .dibujos(alpha)
            .into_iter()
            .chain(dibujos_v2(mundo, alpha))
        {
            if cerca(d.pos) {
                continue;
            }
            let [mx, my] = d.medio;
            let (u, v) = semiejes(derecha, arriba, d.angulo, mx, my);
            let t = d.textura;
            imagen(&mut m, d.pos, u, v, t.uv, t.lado, t.clut, d.color);
        }
        // Los fogonazos (`Flash_Draw`), del arma del jugador, de las ametralladoras fijas y de los
        // soldados: su imagen, de cara a la cámara y girada en la pantalla un ángulo que cambia con el
        // paso.
        for &p in propios.iter().chain(fogonazos) {
            if cerca(p) {
                continue;
            }
            let ang = (((mundo.paso & 7) << 9) + 0x80) as f32 * std::f32::consts::TAU / 4096.0;
            let (u, v) = semiejes(derecha, arriba, ang, FOGONAZO_MEDIO, FOGONAZO_MEDIO);
            let gris = [FOGONAZO_GRIS; 3];
            imagen(
                &mut m,
                p,
                u,
                v,
                FOGONAZO_UV,
                LADO_IMAGEN,
                FOGONAZO_CLUT,
                gris,
            );
        }
        // Las estelas de los estallidos (`Burst_Draw`): de la base a la punta, abiertas a cada lado una
        // cuarta parte de su largo en la pantalla (lo mismo en los dos extremos), sumando.
        for t in self.estallidos.estelas() {
            let z = vista.sz(t.hasta) - ADELANTO_ESTELA;
            if z < 0 || (z >> 4) >= 0x200 {
                continue;
            }
            let Some((la, lb)) = vista.abrir(t.desde, t.hasta, ANCHO_ESTELA) else {
                continue;
            };
            let q = [t.desde + la, t.desde - la, t.hasta + lb, t.hasta - lb].map(a_i16);
            let [u0, v0] = t.textura.uv;
            let (u1, v1) = (u0 + t.textura.lado, v0 + t.textura.lado);
            let uv = [[u0, v1], [u1, v1], [u0, v0], [u1, v0]];
            let gris = [[0x40; 3], [0x40; 3], [0x20; 3], [0x20; 3]];
            for c in [[0, 1, 2], [1, 3, 2], [2, 1, 0], [2, 3, 1]] {
                m.push(&Tri {
                    pos: c.map(|i| q[i]),
                    color: c.map(|i| gris[i]),
                    tex: Some(TriTex {
                        uv: c.map(|i| uv[i]),
                        clut: t.textura.clut,
                        tpage: TPAGE_IMAGENES,
                    }),
                    blend: Some(SUMA),
                });
            }
        }
        // Los trozos de los restos: opacos, por las dos caras.
        for t in self.estallidos.trozos(|p| vista.hondo(p)) {
            let [u0, v0] = t.textura.uv;
            let (u1, v1) = (u0 + t.textura.lado, v0 + t.textura.lado);
            let uv = [[u0, v0], [u1, v0], [u0, v1], [u1, v1]];
            let q: Vec<[i16; 3]> = t.esquinas.iter().map(|&p| a_i16(p)).collect();
            let mut caras = vec![[0, 1, 2], [2, 1, 0]];
            if q.len() == 4 {
                caras.extend([[1, 3, 2], [2, 3, 1]]);
            }
            for c in caras {
                m.push(&Tri {
                    pos: c.map(|i| q[i]),
                    color: [[t.gris; 3]; 3],
                    tex: Some(TriTex {
                        uv: c.map(|i| uv[i]),
                        clut: t.textura.clut,
                        tpage: 0x3C0 >> 6,
                    }),
                    blend: None,
                });
            }
        }
        // La luz de la tobera del V2 (`V2_DrawParticles`): un cuadro vertical en sus ejes, de su medio
        // ancho a cada lado y su alto bajo la tobera, que resta lo de detrás.
        for o in &mundo.objetos {
            let (Some(v), Some(e)) = (o.v2.as_deref(), mundo.entidades.get(o.entidad)) else {
                continue;
            };
            if !v.luz {
                continue;
            }
            let [x, y, z] = v.boca_local;
            let (w, h) = (v.luz_medio as i16, v.luz_actual as i16);
            let q = [
                [x, y, z.wrapping_sub(w)],
                [x, y, z.wrapping_add(w)],
                [x, y.wrapping_add(h), z.wrapping_sub(w)],
                [x, y.wrapping_add(h), z.wrapping_add(w)],
            ];
            let pos = [e.pos.x, e.pos.y, e.pos.z].map(|c| c.entero() as i16);
            let rot = e.rot.map(|r| r.unidades() as i16);
            let mat = render::escena::obj_matrix(pos, rot, v.escala);
            let q = q.map(|c| a_i16(mat.transform_point3(Vec3::from(c.map(f32::from)))));
            let uv = [[0xC0, 0xC0], [0xDF, 0xC0], [0xC0, 0xDF], [0xDF, 0xDF]];
            for t in [[0, 1, 2], [1, 3, 2], [2, 1, 0], [2, 3, 1]] {
                m.push(&Tri {
                    pos: t.map(|i| q[i]),
                    color: [[0x80; 3]; 3],
                    tex: Some(TriTex {
                        uv: t.map(|i| uv[i]),
                        clut: LUZ_V2_CLUT,
                        tpage: (0x3C0 >> 6) | (u16::from(RESTA) << 5),
                    }),
                    blend: Some(RESTA),
                });
            }
        }
        // Las nubes de polvo de los personajes, giradas en el plano de la pantalla con `RotMatrixZ` en
        // la vista, que tiene la y hacia abajo. Solo las de los que se ven o están muertos
        // (`Enemy_Draw`, `Dog_Draw`: el port da por visto al que tiene el centro delante de la cámara),
        // y solo entre 0x320 y 0x2320 de profundidad en la vista, al doble que en el mundo
        // (`DustPuffs_Draw`).
        let adelante = vista.adelante;
        let hondo = |p: Vec3| vista.hondo(p);
        let visibles = mundo
            .enemigos
            .iter()
            .filter(|en| en.muerto() || hondo(Vec3::from(en.centro().map(|k| k as f32))) > 0.0);
        for n in visibles.flat_map(|en| &en.c.polvo) {
            if n.vida == 0 {
                continue;
            }
            let p = Vec3::from(n.pos.map(|k| k as f32));
            let z = (hondo(p) * 2.0) as i32 - 0x320;
            if z < 0 || (z >> 4) >= 0x200 {
                continue;
            }
            let ang = n.angulo as f32 * std::f32::consts::TAU / 4096.0;
            let (s, c) = ang.sin_cos();
            let u = derecha * (c * POLVO_MEDIO) - arriba * (s * POLVO_MEDIO * 0.8);
            let v = arriba * (c * POLVO_MEDIO * 0.8) + derecha * (s * POLVO_MEDIO);
            imagen(
                &mut m,
                p,
                u,
                v,
                POLVO_UV,
                LADO_IMAGEN,
                POLVO_CLUT,
                [n.gris; 3],
            );
        }
        // Las chispas (`Sparks_Draw`): un triángulo de la base a la punta, abierto en la base un
        // dieciseisavo de su largo en la pantalla a cada lado, con el téxel de su imagen.
        for c in self.chispas.iter().flat_map(|g| &g.chispas) {
            let a_vec = |p: [i32; 3]| Vec3::from(p.map(|k| k as f32 / 65536.0));
            let (base, punta) = (a_vec(c.desde), a_vec(c.hasta));
            let z = vista.sz(punta) - ADELANTO_CHISPA;
            if z < 0 || (z >> 4) >= 0x200 {
                continue;
            }
            let Some((lado, _)) = vista.abrir(base, punta, 4) else {
                continue;
            };
            let t = [base + lado, base - lado, punta].map(a_i16);
            for pos in [t, [t[2], t[1], t[0]]] {
                m.push(&Tri {
                    pos,
                    color: [c.color; 3],
                    tex: Some(TriTex {
                        uv: [CHISPA_UV; 3],
                        clut: CHISPA_CLUT,
                        tpage: CHISPA_TPAGE,
                    }),
                    blend: Some(CUARTO),
                });
            }
        }
        // Las trazadoras: una línea de un punto de la pantalla de 240 de la posición anterior a la de
        // ahora (`Projectile_DrawTracer`). No se dibuja con la punta detrás de la cámara o a 8192 o más
        // de profundidad, ni con la cola detrás.
        for p in &mundo.proyectiles {
            if con_trazadora(p.clase) {
                let punta = Vec3::from(p.pos.to_f32());
                // Tras su primer paso, la bala del soldado sale de la boca (`PROJ_FROM_START`).
                let cola = Vec3::from(p.salida.map_or(p.previo, |(s, _)| s).to_f32());
                let z = hondo(punta);
                if z < 0.0 || z >= 8192.0 || hondo(cola) <= 0.0 {
                    continue;
                }
                linea(&mut m, camara, punta, cola, TRAZADORA);
            }
        }
        // El humo de los cohetes (`Projectile_DrawSmoke`): cada bocanada, un cuadro de la pantalla que
        // sube desde su punto, más pequeño cuanto más lejos (en línea con la profundidad) y que crece y
        // se oscurece al apagarse. Sumando y sin su imagen, que no está en la VRAM de los niveles.
        for b in mundo
            .proyectiles
            .iter()
            .filter_map(|p| p.humo.as_ref())
            .flat_map(|h| h.bocanadas.iter().filter(|b| b.viva))
        {
            let p = Vec3::from(b.pos.to_f32());
            let z = (p - camara.pos).dot(adelante);
            if z < 0.0 || (z as i32 >> 4) >= 0x200 {
                continue;
            }
            let lado = ((0x40 - (z as i32 * 4) / PROYECCION) << 16) >> 5;
            let r = (i32::from(10 - b.vida) * lado) >> 16;
            if r == 0 {
                continue;
            }
            // Un punto de la pantalla de 240 líneas a esa profundidad.
            let w = r as f32 * z * camara.tan_pantalla() / 120.0;
            let (u, v) = (derecha * w, arriba * w);
            let gris = (b.vida * 2 + 10).clamp(0, 0xFF) as u8;
            cuadro(&mut m, p + v * 0.5, u, v * 0.5, [gris; 3], SUMA);
        }
        // Las fuentes de humo de los guiones (`SmokeObj_DrawPuffs`): cada bocanada viva, su imagen de
        // cara a la cámara, con el gris de 16 · la vida que le queda en un byte (con más de 15 da la
        // vuelta, como en el original). La imagen cambia cada 5 dibujos: aquí, cada 5 pasos de su vida.
        for b in mundo
            .fuentes_humo
            .iter()
            .flat_map(|f| f.humo.bocanadas.iter().filter(|b| b.viva))
        {
            let p = Vec3::from(b.pos.to_f32());
            let z = vista.sz(p) - ADELANTO_HUMO;
            if z < 0 || (z >> 4) >= 0x200 {
                continue;
            }
            let edad = (sim::proyectil::HUMO_FUENTE.vida.0 as i16 - b.vida).max(0);
            let k = (edad / HUMO_FUENTE_DIBUJOS) % HUMO_FUENTE_IMAGENES;
            let uv = [HUMO_FUENTE_UV[0] + (k as u8) * 0x20, HUMO_FUENTE_UV[1]];
            let gris = ((b.vida as i32) << 4) as u8;
            let [mx, my] = HUMO_FUENTE_MEDIO;
            imagen_en(
                &mut m,
                p,
                derecha * mx,
                arriba * my,
                uv,
                LADO_IMAGEN,
                (HUMO_FUENTE_CLUT, HUMO_FUENTE_TPAGE),
                [gris; 3],
            );
        }
        // Las marcas: el agujero de bala (`Decal_InitPrim`: 28×32 en (0x3E0, 0xC0), CLUT en (0x3E0,
        // 0xFC), gris 0x50, opaco) en sus esquinas, un poco fuera de la pared. Solo por delante y no
        // más lejos de lo que pinta `Decals_Draw` (`(3·máx + mín) / 16` de la profundidad de las
        // esquinas, por 4, por debajo de 0x200).
        for marca in &mundo.marcas.lista {
            let n = Vec3::from(marca.normal.map(f32::from)).normalize_or_zero();
            let esquinas = marca.esquinas.map(|c| Vec3::from(c.map(f32::from)));
            if (camara.pos - esquinas[0]).dot(n) <= 0.0 {
                continue;
            }
            let z = esquinas.map(hondo);
            let (lo, hi) = z
                .iter()
                .fold((f32::MAX, f32::MIN), |(a, b), &z| (a.min(z), b.max(z)));
            if lo <= 0.0 || (hi * 3.0 + lo) / 16.0 / 4.0 >= 512.0 {
                continue;
            }
            let q = esquinas.map(|c| a_i16(c + n * 1.5));
            let (uv, clut, tpage, gris) = primitiva_marca();
            // De una cara (`inl_TriVisible`: NCLIP > 0): el giro que, mirado de frente, va como las
            // agujas del reloj en la pantalla (su normal geométrica se aleja de quien mira). Sin
            // niebla (`Decals_Draw` no la pone).
            let p = esquinas.map(|c| c + n * 1.5);
            let caras = if (p[1] - p[0]).cross(p[2] - p[0]).dot(n) < 0.0 {
                [[0, 1, 2], [1, 3, 2]]
            } else {
                [[2, 1, 0], [2, 3, 1]]
            };
            for c in caras {
                m.push_flags(
                    &Tri {
                        pos: c.map(|i| q[i]),
                        color: [[gris; 3]; 3],
                        tex: Some(TriTex {
                            uv: c.map(|i| uv[i]),
                            clut,
                            tpage,
                        }),
                        blend: None,
                    },
                    render::FACE_NO_FOG,
                );
            }
        }
        match self.mallas.get(k) {
            Some(&mesh) => gpu.update_mesh(mesh, &m),
            None => self.mallas.push(gpu.create_mesh(&m)),
        }
    }

    /// Lo que se dibuja en la vista `k`.
    pub fn draw(&self, k: usize) -> Option<Draw> {
        Some(Draw {
            mesh: *self.mallas.get(k)?,
            model: render::glam::Mat4::IDENTITY,
        })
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
    let ancho = |p: Vec3| lado * (p - camara.pos).length() * camara.tan_pantalla() / 240.0;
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

/// Una imagen de `lado` + 1 de la página x 0x3C0 en 4 bits, sumando, en un cuadro con centro `c` y
/// semiejes `u` (derecha) y `v` (arriba).
#[allow(clippy::too_many_arguments)]
fn imagen(
    m: &mut MeshData,
    c: Vec3,
    u: Vec3,
    v: Vec3,
    uv0: [u8; 2],
    lado: u8,
    clut: u16,
    color: [u8; 3],
) {
    imagen_en(m, c, u, v, uv0, lado, (clut, TPAGE_IMAGENES), color);
}

/// [`imagen`] de cualquier página: `textura` es su CLUT y su página (`tpage`).
#[allow(clippy::too_many_arguments)]
fn imagen_en(
    m: &mut MeshData,
    c: Vec3,
    u: Vec3,
    v: Vec3,
    uv0: [u8; 2],
    lado: u8,
    textura: (u16, u16),
    color: [u8; 3],
) {
    let (clut, tpage) = textura;
    let q = [c - u + v, c + u + v, c + u - v, c - u - v].map(a_i16);
    let [u0, v0] = uv0;
    let (u1, v1) = (u0 + lado, v0 + lado);
    let uv = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
    for t in [[0, 1, 2], [0, 2, 3], [2, 1, 0], [3, 2, 0]] {
        m.push(&Tri {
            pos: t.map(|i| q[i]),
            color: [color; 3],
            tex: Some(TriTex {
                uv: t.map(|i| uv[i]),
                clut,
                tpage,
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
    use crate::chispas::{CHISPAS, VIDA_CHISPA};
    use sim::fijo::Vec3Fx;
    use sim::proyectil::{Proyectil, Tirador};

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
            humo: None,
            salida: None,
            contado: false,
            rebota: false,
            granada: Default::default(),
            quieto: false,
        });
        let mut efectos = Efectos::new();
        let camara = Camera::default();
        efectos.actualizar(&mut gpu, 0, &m, &[], &[], &camara, 0.0);
        let img = gpu.capture(
            &render::Frame {
                camera: &camara,
                clear: [0; 3],
                sky: None,
                fog: None,
                anim_colors: None,
                luz: None,
                draws: &[efectos.draw(0).expect("la malla")],
                encima: &[],
            },
            320,
            240,
        );
        // La punta (a la derecha) es más clara que la cola.
        let fila = |x: usize| (0..240).map(|y| img.rgba[(y * 320 + x) * 4]).max().unwrap();
        assert!(fila(200) > 100, "{}", fila(200));
        assert!(fila(200) > fila(120), "{} {}", fila(200), fila(120));
        efectos.meshes().for_each(|m| gpu.free_mesh(m));
    }

    /// Un impacto en una pared delante de la cámara saca chispas rojizas, que se ven 5 pasos.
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
        m.impactos.push(([0, 0, 300], [0x1000, 0, 0]));
        // Su téxel (el índice 1 en (0x3FF, 0), el nibble bajo) y su CLUT, en blanco.
        gpu.upload_vram(0x3FF, 0, 1, 1, &[1]);
        let mut clut = [0u16; 16];
        clut[1] = 0x7FFF;
        gpu.upload_vram(0x3E0, 0xFD, 16, 1, &clut);
        let mut efectos = Efectos::new();
        efectos.paso(&m);
        assert_eq!(efectos.chispas[0].chispas.len(), CHISPAS);
        let camara = Camera::default();
        efectos.actualizar(&mut gpu, 0, &m, &[], &[], &camara, 0.0);
        let img = gpu.capture(
            &render::Frame {
                camera: &camara,
                clear: [0; 3],
                sky: None,
                fog: None,
                anim_colors: None,
                luz: None,
                draws: &[efectos.draw(0).expect("la malla")],
                encima: &[],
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
        assert_eq!(efectos.chispas.len(), 1);
        efectos.paso(&m);
        assert!(efectos.chispas.is_empty());
        efectos.meshes().for_each(|m| gpu.free_mesh(m));
    }
}
