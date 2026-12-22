//! Dibuja triángulos sin ventana y comprueba los píxeles contra la VRAM de `assets`.

use assets::tim::{Block, Vram, rgba5551};
use render::{
    Camera, Draw, FACE_LIT, Fog, Frame, Gpu, HudViewport, Image, MeshData, Prim2d, Tex2d, Tri,
    TriTex, Vista,
};

const W: u32 = 256;
const H: u32 = 192;

/// Las pruebas comparten un dispositivo a la vez: con varios creados en paralelo, algún controlador se
/// queda esperando en `poll` para siempre.
static UNA_A_LA_VEZ: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// El cerrojo va primero en la tupla para soltarse después del dispositivo.
fn gpu() -> Option<(std::sync::MutexGuard<'static, ()>, Gpu)> {
    let turno = UNA_A_LA_VEZ.lock().unwrap_or_else(|e| e.into_inner());
    match pollster::block_on(Gpu::headless()) {
        Ok(g) => Some((turno, g)),
        Err(e) => {
            eprintln!("prueba saltada: {e}");
            None
        }
    }
}

fn upload(gpu: &Gpu, vram: &Vram) {
    gpu.upload_vram(0, 0, 1024, 512, &vram.data);
}

/// Un cuadro que llena la imagen (4:3) con la cámara por defecto: z = 400, esquinas en ±256 × ±192, uv
/// de 0 a 255. Los dos triángulos van en el sentido de las agujas del reloj en pantalla (de frente).
fn quad(tex: Option<(u16, u16)>, color: [u8; 3], blend: Option<u8>, z: i16) -> MeshData {
    quad_flags(tex, color, blend, z, 0)
}

/// Como [`quad`], con banderas `FACE_*`.
fn quad_flags(
    tex: Option<(u16, u16)>,
    color: [u8; 3],
    blend: Option<u8>,
    z: i16,
    flags: i16,
) -> MeshData {
    let (l, r, t, b) = (-256, 256, -192, 192);
    let tl = ([l, t, z], [0, 0]);
    let tr = ([r, t, z], [255, 0]);
    let bl = ([l, b, z], [0, 255]);
    let br = ([r, b, z], [255, 255]);
    let mut m = MeshData::new();
    for tri in [[tl, tr, bl], [tr, br, bl]] {
        m.push_flags(
            &Tri {
                pos: tri.map(|v| v.0),
                color: [color; 3],
                tex: tex.map(|(clut, tpage)| TriTex {
                    uv: tri.map(|v| v.1),
                    clut,
                    tpage,
                }),
                blend,
            },
            flags,
        );
    }
    m
}

fn draw(gpu: &mut Gpu, mesh: &MeshData, clear: [u8; 3], fog: Option<Fog>) -> Image {
    let id = gpu.create_mesh(mesh);
    let camera = Camera::default();
    let draws = [Draw {
        mesh: id,
        model: render::glam::Mat4::IDENTITY,
    }];
    gpu.capture(
        &Frame {
            camera: &camera,
            clear,
            sky: None,
            fog,
            anim_colors: None,
            luz: None,
            draws: &draws,
            encima: &[],
        },
        W,
        H,
    )
}

/// Píxel de la imagen donde cae el téxel (u, v) del cuadro.
fn at(u: u32, v: u32) -> (u32, u32) {
    ((u * W + W / 2) / 255, (v * H + H / 2) / 255)
}

fn near(a: [u8; 4], b: [u8; 4], tol: i32) -> bool {
    (0..3).all(|i| (i32::from(a[i]) - i32::from(b[i])).abs() <= tol)
}

/// Página, CLUT y una VRAM sintética con bloques de 16 × 16 téxeles del mismo color en una página de
/// cada profundidad.
fn vram_de_prueba() -> (Vram, [(u16, u16); 3]) {
    let mut vram = Vram::new();
    let color = |i: u32| -> u16 {
        // Colores distintos y nunca 0x0000.
        let r = (i * 7 + 3) % 32;
        let g = (i * 13 + 5) % 32;
        let b = (i * 3 + 1) % 32;
        (r | (g << 5) | (b << 10)) as u16
    };
    // 16 bpp: página 0 (x 0).
    let mut d = vec![0u16; 256 * 256];
    for v in 0..256u32 {
        for u in 0..256u32 {
            d[(v * 256 + u) as usize] = color((v / 16) * 16 + u / 16);
        }
    }
    vram.upload(&Block {
        x: 0,
        y: 0,
        w: 256,
        h: 256,
        data: d,
    });
    // 4 bpp: página 4 (x 256), CLUT de 16 en (0, 480). Índice = (u/16 + v/16) % 16.
    let mut d = vec![0u16; 64 * 256];
    for v in 0..256u32 {
        for unit in 0..64u32 {
            let mut w = 0u16;
            for k in 0..4 {
                let u = unit * 4 + k;
                w |= (((u / 16 + v / 16) % 16) as u16) << (k * 4);
            }
            d[(v * 64 + unit) as usize] = w;
        }
    }
    vram.upload(&Block {
        x: 256,
        y: 0,
        w: 64,
        h: 256,
        data: d,
    });
    vram.upload(&Block {
        x: 0,
        y: 480,
        w: 16,
        h: 1,
        data: (0..16).map(|i| color(100 + i)).collect(),
    });
    // 8 bpp: página 6 (x 384), CLUT de 256 en (0, 481). Índice = v/16 * 16 + u/16.
    let mut d = vec![0u16; 128 * 256];
    for v in 0..256u32 {
        for unit in 0..128u32 {
            let mut w = 0u16;
            for k in 0..2 {
                let u = unit * 2 + k;
                w |= (((v / 16) * 16 + u / 16) as u16) << (k * 8);
            }
            d[(v * 128 + unit) as usize] = w;
        }
    }
    vram.upload(&Block {
        x: 384,
        y: 0,
        w: 128,
        h: 256,
        data: d,
    });
    vram.upload(&Block {
        x: 0,
        y: 481,
        w: 256,
        h: 1,
        data: (0..256).map(|i| color(300 + i)).collect(),
    });
    let clut = |x: u16, y: u16| (y << 6) | (x / 16);
    let pages = [
        (0, 2 << 7),                  // 16 bpp, página 0
        (clut(0, 480), 4),            // 4 bpp, página 4
        (clut(0, 481), 6 | (1 << 7)), // 8 bpp, página 6
    ];
    (vram, pages)
}

#[test]
fn texeles_como_la_vram_de_assets() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let (vram, pages) = vram_de_prueba();
    upload(&gpu, &vram);
    for (clut, tpage) in pages {
        let img = draw(
            &mut gpu,
            &quad(Some((clut, tpage)), [128; 3], None, 400),
            [0; 3],
            None,
        );
        for bv in 0..16u32 {
            for bu in 0..16u32 {
                let (u, v) = (bu * 16 + 8, bv * 16 + 8);
                let (x, y) = at(u, v);
                let want = rgba5551(vram.texel(tpage, clut, u as u8, v as u8));
                let got = img.pixel(x, y);
                assert!(
                    near(got, want, 2),
                    "tpage {tpage:#x}, téxel ({u}, {v}) en ({x}, {y}): {got:?}, se esperaba {want:?}"
                );
            }
        }
    }
}

#[test]
fn color_de_vertice_modula_x2() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let (vram, pages) = vram_de_prueba();
    upload(&gpu, &vram);
    let (clut, tpage) = pages[0];
    // Color 64: la mitad del téxel; 255: casi el doble (tope 31).
    let img = draw(
        &mut gpu,
        &quad(Some((clut, tpage)), [64, 255, 128], None, 400),
        [0; 3],
        None,
    );
    let (u, v) = (8, 8);
    let t = vram.texel(tpage, clut, u, v);
    let ch = |s: u16| u32::from((t >> s) & 31);
    let exp = |c: u32| ((c * 255) / 31) as u8;
    let want = [
        exp(ch(0) * 64 / 128),
        exp((ch(5) * 255 / 128).min(31)),
        exp(ch(10)),
        255,
    ];
    let (x, y) = at(u.into(), v.into());
    let got = img.pixel(x, y);
    assert!(near(got, want, 2), "{got:?} ≠ {want:?}");
}

#[test]
fn caras_de_espaldas_no_se_ven() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let mut m = MeshData::new();
    // El mismo cuadro, en sentido contrario a las agujas del reloj.
    m.push(&Tri {
        pos: [[-256, -192, 400], [-256, 192, 400], [256, -192, 400]],
        color: [[255; 3]; 3],
        tex: None,
        blend: None,
    });
    let img = draw(&mut gpu, &m, [10, 20, 30], None);
    assert_eq!(img.pixel(20, 20), [10, 20, 30, 255]);
    // De frente sí.
    let img = draw(
        &mut gpu,
        &quad(None, [200, 100, 50], None, 400),
        [10, 20, 30],
        None,
    );
    assert!(near(img.pixel(W / 2, H / 2), [200, 100, 50, 255], 1));
}

#[test]
fn mezclas_semitransparentes() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let clear = [100, 100, 100];
    // Sin textura, color 60: media, suma, resta y suma de un cuarto.
    let cases = [(0, 80), (1, 160), (2, 40), (3, 115)];
    for (mode, want) in cases {
        let img = draw(&mut gpu, &quad(None, [60; 3], Some(mode), 400), clear, None);
        let got = img.pixel(W / 2, H / 2);
        assert!(
            near(got, [want, want, want, 255], 1),
            "modo {mode}: {got:?}, se esperaba {want}"
        );
    }
}

#[test]
fn texeles_stp_solo_se_mezclan_en_caras_semitransparentes() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let mut vram = Vram::new();
    // Página 16 bpp con un téxel blanco con STP en la mitad izquierda y sin STP en la derecha.
    let mut d = vec![0u16; 256 * 256];
    for v in 0..256usize {
        for u in 0..256usize {
            d[v * 256 + u] = if u < 128 { 0x8000 | 0x2108 } else { 0x2108 };
        }
    }
    vram.upload(&Block {
        x: 0,
        y: 0,
        w: 256,
        h: 256,
        data: d,
    });
    upload(&gpu, &vram);
    let tex = Some((0, 2 << 7));
    // 0x2108: 8 en cada canal (66 en 8 bits). Suma sobre fondo 100 a la izquierda; opaco a la derecha.
    let img = draw(&mut gpu, &quad(tex, [128; 3], Some(1), 400), [100; 3], None);
    let (lx, ly) = at(64, 128);
    let (rx, ry) = at(192, 128);
    assert!(
        near(img.pixel(lx, ly), [166, 166, 166, 255], 2),
        "{:?}",
        img.pixel(lx, ly)
    );
    assert!(
        near(img.pixel(rx, ry), [65, 65, 65, 255], 2),
        "{:?}",
        img.pixel(rx, ry)
    );
    // La misma cara opaca: el STP no cuenta.
    let img = draw(&mut gpu, &quad(tex, [128; 3], None, 400), [100; 3], None);
    assert!(
        near(img.pixel(lx, ly), [65, 65, 65, 255], 2),
        "{:?}",
        img.pixel(lx, ly)
    );
}

#[test]
fn niebla_hacia_el_color_lejano() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let white = [255; 3];
    // A z = 400 la SZ es 800. Con fogDist 100: p = 1,25 · (1 − 100/800) > 1, todo color lejano.
    let fog = Some(Fog {
        dist: 100,
        far_color: [40, 80, 120],
        near_z: 250,
    });
    let img = draw(&mut gpu, &quad(None, white, None, 400), [0; 3], fog);
    assert!(near(img.pixel(W / 2, H / 2), [40, 80, 120, 255], 1));
    // Con fogDist 640: p = 1,25 · (1 − 640/800) = 0,25.
    let fog = Some(Fog {
        dist: 640,
        far_color: [55, 55, 55],
        near_z: 250,
    });
    let img = draw(&mut gpu, &quad(None, white, None, 400), [0; 3], fog);
    let want = (255.0 + 0.25 * (55.0 - 255.0)) as u8;
    assert!(
        near(img.pixel(W / 2, H / 2), [want, want, want, 255], 2),
        "{:?}",
        img.pixel(W / 2, H / 2)
    );
}

#[test]
fn niebla_de_los_compartimentos() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let white = [255; 3];
    let fog = |dist, near_z| {
        Some(Fog {
            dist,
            far_color: [55, 55, 55],
            near_z,
        })
    };
    let mesh = quad_flags(None, white, None, 400, FACE_LIT);
    // A z = 400 la SZ es 800; con fogDist 288, IR0 = (800 − 288) · 2 = 1024: un cuarto del camino.
    let img = draw(&mut gpu, &mesh, [0; 3], fog(288, 100));
    let want = 255 - 200 / 4;
    assert!(
        near(img.pixel(W / 2, H / 2), [want, want, want, 255], 1),
        "{:?}",
        img.pixel(W / 2, H / 2)
    );
    // Partido (SZ 800 bajo g_TspNearZ × 4 = 1000): sin niebla.
    let img = draw(&mut gpu, &mesh, [0; 3], fog(288, 250));
    assert!(near(img.pixel(W / 2, H / 2), [255, 255, 255, 255], 1));
    // La profundidad de orden × 4 (800) no pasa de fogDist: sin niebla.
    let img = draw(&mut gpu, &mesh, [0; 3], fog(800, 100));
    assert!(near(img.pixel(W / 2, H / 2), [255, 255, 255, 255], 1));
    // Con fogDist 0 los compartimentos llegan al color lejano a SZ 2048, y los modelos no tienen niebla.
    let img = draw(&mut gpu, &mesh, [0; 3], fog(0, 100));
    let want = (255.0 - 200.0 * 1600.0 / 4096.0) as u8;
    assert!(
        near(img.pixel(W / 2, H / 2), [want, want, want, 255], 1),
        "{:?}",
        img.pixel(W / 2, H / 2)
    );
    let img = draw(&mut gpu, &quad(None, white, None, 400), [0; 3], fog(0, 100));
    assert!(near(img.pixel(W / 2, H / 2), [255, 255, 255, 255], 1));
}

#[test]
fn encima_tapa_lo_que_esta_mas_cerca() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    // Una pared roja a z = 100 y, encima, un cuadro verde a z = 400 (detrás): se ve el verde.
    let cerca = gpu.create_mesh(&quad(None, [255, 0, 0], None, 100));
    let lejos = gpu.create_mesh(&quad(None, [0, 255, 0], None, 400));
    let camera = Camera::default();
    let id = render::glam::Mat4::IDENTITY;
    let img = gpu.capture(
        &Frame {
            camera: &camera,
            clear: [0; 3],
            sky: None,
            fog: None,
            anim_colors: None,
            luz: None,
            draws: &[Draw {
                mesh: cerca,
                model: id,
            }],
            encima: &[Draw {
                mesh: lejos,
                model: id,
            }],
        },
        W,
        H,
    );
    assert!(near(img.pixel(W / 2, H / 2), [0, 255, 0, 255], 1));
}

/// Solo el HUD sobre el color de fondo, en una ventana de `w` × `h`.
fn draw_hud(gpu: &mut Gpu, hud: &[Prim2d], clear: [u8; 3], w: u32, h: u32) -> Image {
    let camera = Camera::default();
    gpu.capture_with_hud(
        &Frame {
            camera: &camera,
            clear,
            sky: None,
            fog: None,
            anim_colors: None,
            luz: None,
            draws: &[],
            encima: &[],
        },
        hud,
        w,
        h,
    )
}

#[test]
fn hud_cuadro_linea_y_sprite() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let (vram, pages) = vram_de_prueba();
    upload(&gpu, &vram);
    let (clut, tpage) = pages[0];
    let clear = [10, 20, 30];
    let hud = [
        // POLY_F4 de 100 a 140 × 50 a 70.
        Prim2d::F4 {
            xy: [[100, 50], [140, 50], [100, 70], [140, 70]],
            color: [200, 40, 40],
            blend: None,
        },
        // LINE_F2 de (10, 100) a (20, 100), extremos incluidos.
        Prim2d::LineF2 {
            a: [10, 100],
            b: [20, 100],
            color: [40, 200, 40],
            blend: None,
        },
        // SPRT de 32 × 16 con los téxeles desde (16, 0).
        Prim2d::Sprt {
            xy: [200, 100],
            size: [32, 16],
            uv: [16, 0],
            tex: Tex2d { clut, tpage },
            color: [128; 3],
            blend: None,
        },
        // Suma sobre el fondo.
        Prim2d::F3 {
            xy: [[300, 10], [400, 10], [300, 60]],
            color: [50, 50, 50],
            blend: Some(1),
        },
    ];
    // 640 × 480: un píxel del HUD es 1,25 × 2 de la imagen; se mira el centro de cada uno.
    let img = draw_hud(&mut gpu, &hud, clear, 640, 480);
    let vp = HudViewport::new(640, 480);
    let px = |x: u32, y: u32| {
        let (wx, wy) = vp.to_window(x as f32 + 0.5, y as f32 + 0.5);
        img.pixel(wx as u32, wy as u32)
    };
    let fondo = [10, 20, 30, 255];
    assert!(
        near(px(100, 50), [200, 40, 40, 255], 1),
        "{:?}",
        px(100, 50)
    );
    assert!(
        near(px(139, 69), [200, 40, 40, 255], 1),
        "{:?}",
        px(139, 69)
    );
    assert_eq!(px(140, 60), fondo);
    assert_eq!(px(120, 70), fondo);
    // La línea: sus 11 píxeles y nada por encima, por debajo ni más allá de los extremos.
    for x in 10..=20 {
        assert!(
            near(px(x, 100), [40, 200, 40, 255], 1),
            "x {x}: {:?}",
            px(x, 100)
        );
    }
    assert_eq!(px(9, 100), fondo);
    assert_eq!(px(21, 100), fondo);
    assert_eq!(px(15, 99), fondo);
    assert_eq!(px(15, 101), fondo);
    // El sprite, un téxel por píxel.
    for (x, y) in [(200, 100), (204, 104), (231, 115)] {
        let (u, v) = ((x - 200 + 16) as u8, (y - 100) as u8);
        let want = rgba5551(vram.texel(tpage, clut, u, v));
        assert!(
            near(px(x, y), want, 2),
            "({x}, {y}): {:?} ≠ {want:?}",
            px(x, y)
        );
    }
    assert_eq!(px(232, 104), fondo);
    assert_eq!(px(204, 116), fondo);
    // Suma: fondo + 50.
    assert!(near(px(320, 20), [60, 70, 80, 255], 1), "{:?}", px(320, 20));
}

/// `POLY_GT3`: la textura por el color de cada vértice (0x80 la deja igual, 0x40 a la mitad) y nada fuera del
/// triángulo.
#[test]
fn hud_triangulo_texturizado_con_color_por_vertice() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let (vram, pages) = vram_de_prueba();
    upload(&gpu, &vram);
    let (clut, tpage) = pages[0];
    let clear = [10, 20, 30];
    // Las UV dentro del primer bloque de 16 × 16, de un solo color.
    let tri = |x: i16, c: u8| Prim2d::Gt3 {
        xy: [[x, 100], [x + 80, 100], [x, 180]],
        uv: [[0, 0], [15, 0], [0, 15]],
        tex: Tex2d { clut, tpage },
        colors: [[c; 3]; 3],
        blend: None,
    };
    let hud = [tri(100, 0x80), tri(300, 0x40)];
    let img = draw_hud(&mut gpu, &hud, clear, 640, 480);
    let vp = HudViewport::new(640, 480);
    let px = |x: u32, y: u32| {
        let (wx, wy) = vp.to_window(x as f32 + 0.5, y as f32 + 0.5);
        img.pixel(wx as u32, wy as u32)
    };
    let t = rgba5551(vram.texel(tpage, clut, 0, 0));
    assert!(near(px(110, 110), t, 2), "{:?} ≠ {t:?}", px(110, 110));
    // En 5 bits, como la GPU: `(c · 0x40) >> 7`.
    let m = |c: u8| ((u32::from(c) / 8 * 0x40) >> 7) as u8 * 8;
    let mitad = [m(t[0]), m(t[1]), m(t[2]), 255];
    assert!(
        near(px(310, 110), mitad, 2),
        "{:?} ≠ {mitad:?}",
        px(310, 110)
    );
    // Al otro lado de la hipotenusa, el fondo.
    assert_eq!(px(170, 170), [10, 20, 30, 255]);
}

#[test]
fn hud_en_el_4_3_central() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    // Toda la pantalla del HUD en una ventana de 16:9: solo se llena el 4:3 del centro.
    let hud = [Prim2d::F4 {
        xy: [[0, 0], [512, 0], [0, 240], [512, 240]],
        color: [255, 255, 0],
        blend: None,
    }];
    let img = draw_hud(&mut gpu, &hud, [0, 0, 255], 640, 360);
    // 4:3 de 480 × 360 desde x = 80.
    assert_eq!(img.pixel(79, 180), [0, 0, 255, 255]);
    assert_eq!(img.pixel(80, 0), [255, 255, 0, 255]);
    assert_eq!(img.pixel(559, 359), [255, 255, 0, 255]);
    assert_eq!(img.pixel(560, 180), [0, 0, 255, 255]);
}

/// La imagen a pantalla completa cubre el área 4:3 entre el fondo y el HUD, y se quita con `None`.
#[test]
fn imagen_a_pantalla_completa() {
    let Some((_t, mut gpu)) = gpu() else {
        return;
    };
    // 2 × 1: izquierda roja, derecha azul.
    let img = Image {
        width: 2,
        height: 1,
        rgba: vec![255, 0, 0, 255, 0, 0, 255, 255],
    };
    gpu.set_image(Some(&img));
    let camera = Camera::default();
    // 320 × 192: el área 4:3 es de 256 × 192, con 32 de margen a cada lado.
    let hud = [Prim2d::F4 {
        xy: [[0, 0], [16, 0], [0, 16], [16, 16]],
        color: [0, 255, 0],
        blend: None,
    }];
    let out = gpu.capture_with_hud(&Frame::vacio(&camera, [10, 10, 10]), &hud, 320, 192);
    assert_eq!(out.pixel(5, 100)[..3], [10, 10, 10], "margen");
    assert_eq!(out.pixel(40, 100)[..3], [255, 0, 0], "izquierda");
    assert_eq!(out.pixel(280, 100)[..3], [0, 0, 255], "derecha");
    assert_eq!(out.pixel(33, 1)[..3], [0, 255, 0], "el HUD encima");
    gpu.set_image(None);
    let out = gpu.capture_with_hud(&Frame::vacio(&camera, [10, 10, 10]), &[], 320, 192);
    assert_eq!(out.pixel(40, 100)[..3], [10, 10, 10]);
}

/// La pantalla partida de LEVEL2P: cada vista en su mitad, con su cámara y su HUD, sin salirse de ella y
/// con la misma proyección en horizontal y las mismas líneas por ángulo en vertical que una sola.
#[test]
fn dos_vistas_en_sus_mitades() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    // El cuadro llena la pantalla entera a z = 400: en media se ve su mitad de en medio.
    let rojo = gpu.create_mesh(&quad(None, [0xFF, 0, 0], None, 400));
    // Otro de la mitad de ancho y de alto, a la misma distancia: llena la media pantalla en vertical.
    let azul = gpu.create_mesh(&quad(None, [0, 0, 0xFF], None, 800));
    let camera = Camera::default();
    let draws = |mesh| {
        [Draw {
            mesh,
            model: render::glam::Mat4::IDENTITY,
        }]
    };
    let (d0, d1) = (draws(rojo), draws(azul));
    let frame = |draws| Frame {
        camera: &camera,
        clear: [0, 0xFF, 0],
        sky: None,
        fog: None,
        anim_colors: None,
        luz: None,
        draws,
        encima: &[],
    };
    let (f0, f1) = (frame(&d0), frame(&d1));
    // En cada mitad, un cuadro blanco de la línea 0x3C a la 240: no pasa a la otra.
    let blanco = [Prim2d::F4 {
        xy: [[0, 0x3C], [64, 0x3C], [0, 240], [64, 240]],
        color: [0xFF; 3],
        blend: None,
    }];
    let (w, h) = (512, 384);
    let img = gpu.capture_vistas(
        &[
            Vista {
                frame: &f0,
                hud: &blanco,
            },
            Vista {
                frame: &f1,
                hud: &[],
            },
        ],
        w,
        h,
    );
    let (rojo, azul, verde, blanco) = (
        [0xFF, 0, 0, 0xFF],
        [0, 0, 0xFF, 0xFF],
        [0, 0xFF, 0, 0xFF],
        [0xFF; 4],
    );
    // Arriba: el rojo entero, con el blanco del centro de la mitad a su última línea.
    assert_eq!(img.pixel(256, 1), rojo);
    assert_eq!(img.pixel(500, 190), rojo);
    assert_eq!(img.pixel(10, 94), rojo);
    assert_eq!(img.pixel(10, 97), blanco);
    assert_eq!(img.pixel(10, 191), blanco);
    // Abajo: el azul, a 800, ocupa la mitad de ancho y todo el alto; a los lados, el fondo.
    assert_eq!(img.pixel(256, 193), azul);
    assert_eq!(img.pixel(256, 382), azul);
    assert_eq!(img.pixel(130, 288), azul);
    assert_eq!(img.pixel(126, 288), verde);
    assert_eq!(img.pixel(10, 193), verde);
}
