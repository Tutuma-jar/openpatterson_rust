//! Dibuja triángulos sin ventana y comprueba los píxeles contra la VRAM de `assets`.

use assets::tim::{Block, Vram, rgba5551};
use render::{
    Camera, Draw, FACE_LIT, FACE_SKY, Fog, Frame, Gpu, HudViewport, Image, MULTIPLICA, MeshData,
    Prim2d, Tex2d, Tramado, Tri, TriTex, Vista, cielo::SkyBands,
};

const W: u32 = 256;
const H: u32 = 192;

/// Las pruebas comparten un dispositivo a la vez: con varios creados en paralelo, algún controlador se
/// queda esperando en `poll` para siempre.
static UNA_A_LA_VEZ: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Una GPU que trama como la de la PS1.
fn gpu() -> Option<(std::sync::MutexGuard<'static, ()>, Gpu)> {
    gpu_con(Tramado::Ps1)
}

/// El cerrojo va primero en la tupla para soltarse después del dispositivo.
fn gpu_con(tramado: Tramado) -> Option<(std::sync::MutexGuard<'static, ()>, Gpu)> {
    let turno = UNA_A_LA_VEZ.lock().unwrap_or_else(|e| e.into_inner());
    match pollster::block_on(Gpu::headless(tramado)) {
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

/// La matriz de tramado de la GPU de la PS1, por líneas (psx-spx, «24bit RGB to 15bit RGB Dithering»).
const MATRIZ: [[i32; 4]; 4] = [
    [-4, 0, -3, 1],
    [2, -2, 3, -1],
    [-3, 1, -4, 0],
    [3, -1, 2, -2],
];

/// Lo que deja la GPU de la PS1 en su píxel (x, y) con el color de 8 bits `c`: la matriz si va `tramado`, saturar y
/// quitar 3 bits; de vuelta a 8.
fn psx(c: [i32; 3], tramado: bool, x: i32, y: i32) -> [i32; 3] {
    let d = MATRIZ[y.rem_euclid(4) as usize][x.rem_euclid(4) as usize];
    c.map(|v| {
        let m = (v + if tramado { d } else { 0 }).clamp(0, 255) >> 3;
        (m << 3) | (m >> 2)
    })
}

/// Lo que tapa de la pantalla del original (512 × 240) el píxel (px, py) de una ventana de `w` × `h`: x y y, de dónde
/// a dónde. El alto son las 240 líneas; la columna 256, el centro.
fn tapa((w, h): (u32, u32), (px, py): (u32, u32)) -> [[f64; 2]; 2] {
    let (w, h) = (f64::from(w), f64::from(h));
    let (ancho, alto) = (h * 4.0 / 3.0 / 512.0, h / 240.0);
    let x = (f64::from(px) - w / 2.0) / ancho + 256.0;
    let y = f64::from(py) / alto;
    [[x, x + 1.0 / ancho], [y, y + 1.0 / alto]]
}

/// El píxel (px, py) de una ventana `v` con el color de 8 bits `c` tramado: la media de los píxeles del original que
/// tapa, según cuánto.
fn tramado(c: [i32; 3], v: (u32, u32), en: (u32, u32)) -> [u8; 4] {
    let [[x0, x1], [y0, y1]] = tapa(v, en);
    let mut suma = [0.0; 3];
    for y in y0.floor() as i32..y1.ceil() as i32 {
        for x in x0.floor() as i32..x1.ceil() as i32 {
            let (fx, fy) = (f64::from(x), f64::from(y));
            let parte = ((fx + 1.0).min(x1) - fx.max(x0)).max(0.0)
                * ((fy + 1.0).min(y1) - fy.max(y0)).max(0.0);
            let p = psx(c, true, x, y);
            suma = std::array::from_fn(|i| suma[i] + parte * f64::from(p[i]));
        }
    }
    let area = (x1 - x0) * (y1 - y0);
    let [r, g, b] = suma.map(|s| (s / area).round() as u8);
    [r, g, b, 255]
}

/// Los 8 bits por canal del téxel `t` por el color `color`, antes de tramar.
fn modulado(t: u16, color: [u8; 3]) -> [i32; 3] {
    std::array::from_fn(|i| ((i32::from((t >> (5 * i)) & 31) * i32::from(color[i])) >> 4).min(255))
}

/// Un color de 8 bits en los 5 del búfer, sin tramar.
fn plano(c: [u8; 3]) -> [u8; 4] {
    let [r, g, b] = psx(c.map(i32::from), false, 0, 0).map(|v| v as u8);
    [r, g, b, 255]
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
                let t = vram.texel(tpage, clut, u as u8, v as u8);
                let want = tramado(modulado(t, [128; 3]), (W, H), (x, y));
                let got = img.pixel(x, y);
                assert!(
                    near(got, want, 1),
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
    let (x, y) = at(u.into(), v.into());
    let want = tramado(modulado(t, [64, 255, 128]), (W, H), (x, y));
    let got = img.pixel(x, y);
    assert!(near(got, want, 1), "{got:?} ≠ {want:?}");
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
    assert_eq!(img.pixel(20, 20), plano([10, 20, 30]));
    // De frente sí.
    let img = draw(
        &mut gpu,
        &quad(None, [200, 100, 50], None, 400),
        [10, 20, 30],
        None,
    );
    let medio = (W / 2, H / 2);
    let want = tramado([200, 100, 50], (W, H), medio);
    assert!(near(img.pixel(medio.0, medio.1), want, 1));
}

#[test]
fn mezclas_semitransparentes() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let clear = [100, 100, 100];
    // Sin textura, color 60, tramado antes de mezclarlo: media, suma, resta y suma de un cuarto.
    let fondo = f32::from(plano(clear)[0]);
    let cara = f32::from(tramado([60; 3], (W, H), (W / 2, H / 2))[0]);
    let cases = [
        (0, (fondo + cara) / 2.0),
        (1, fondo + cara),
        (2, fondo - cara),
        (3, fondo + cara / 4.0),
    ];
    for (mode, want) in cases {
        let want = want.round() as u8;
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
    // 0x2108: 8 en cada canal. Suma sobre fondo 100 a la izquierda; opaco a la derecha.
    let cara = |en| tramado([64; 3], (W, H), en);
    let suma = |en| {
        let mut p = cara(en);
        for c in &mut p[..3] {
            *c += plano([100; 3])[0];
        }
        p
    };
    let img = draw(&mut gpu, &quad(tex, [128; 3], Some(1), 400), [100; 3], None);
    let (lx, ly) = at(64, 128);
    let (rx, ry) = at(192, 128);
    assert!(
        near(img.pixel(lx, ly), suma((lx, ly)), 1),
        "{:?}",
        img.pixel(lx, ly)
    );
    assert!(
        near(img.pixel(rx, ry), cara((rx, ry)), 1),
        "{:?}",
        img.pixel(rx, ry)
    );
    // La misma cara opaca: el STP no cuenta.
    let img = draw(&mut gpu, &quad(tex, [128; 3], None, 400), [100; 3], None);
    assert!(
        near(img.pixel(lx, ly), cara((lx, ly)), 1),
        "{:?}",
        img.pixel(lx, ly)
    );
}

/// El color de 8 bits `c`, tramado, en el píxel del centro.
fn medio(c: [i32; 3]) -> [u8; 4] {
    tramado(c, (W, H), (W / 2, H / 2))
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
    assert!(near(img.pixel(W / 2, H / 2), medio([40, 80, 120]), 1));
    // Con fogDist 640: p = 1,25 · (1 − 640/800) = 0,25.
    let fog = Some(Fog {
        dist: 640,
        far_color: [55, 55, 55],
        near_z: 250,
    });
    let img = draw(&mut gpu, &quad(None, white, None, 400), [0; 3], fog);
    let want = (255.0 + 0.25 * (55.0 - 255.0)) as i32;
    assert!(
        near(img.pixel(W / 2, H / 2), medio([want; 3]), 1),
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
        near(img.pixel(W / 2, H / 2), medio([want; 3]), 1),
        "{:?}",
        img.pixel(W / 2, H / 2)
    );
    // Partido (SZ 800 bajo g_TspNearZ × 4 = 1000): sin niebla.
    let img = draw(&mut gpu, &mesh, [0; 3], fog(288, 250));
    assert!(near(img.pixel(W / 2, H / 2), medio([255; 3]), 1));
    // La profundidad de orden × 4 (800) no pasa de fogDist: sin niebla.
    let img = draw(&mut gpu, &mesh, [0; 3], fog(800, 100));
    assert!(near(img.pixel(W / 2, H / 2), medio([255; 3]), 1));
    // Con fogDist 0 los compartimentos llegan al color lejano a SZ 2048, y los modelos no tienen niebla.
    let img = draw(&mut gpu, &mesh, [0; 3], fog(0, 100));
    let want = (255.0 - 200.0 * 1600.0 / 4096.0) as i32;
    assert!(
        near(img.pixel(W / 2, H / 2), medio([want; 3]), 1),
        "{:?}",
        img.pixel(W / 2, H / 2)
    );
    let img = draw(&mut gpu, &quad(None, white, None, 400), [0; 3], fog(0, 100));
    assert!(near(img.pixel(W / 2, H / 2), medio([255; 3]), 1));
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
            tramada: true,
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
    let fondo = plano(clear);
    // Un píxel del HUD, tramado, donde lo mira `px`.
    let tram = |c: [i32; 3], x: u32, y: u32| {
        let (wx, wy) = vp.to_window(x as f32 + 0.5, y as f32 + 0.5);
        tramado(c, (640, 480), (wx as u32, wy as u32))
    };
    // El cuadro de color plano no se trama.
    assert!(
        near(px(100, 50), plano([200, 40, 40]), 0),
        "{:?}",
        px(100, 50)
    );
    assert!(
        near(px(139, 69), plano([200, 40, 40]), 0),
        "{:?}",
        px(139, 69)
    );
    assert_eq!(px(140, 60), fondo);
    assert_eq!(px(120, 70), fondo);
    // La línea: sus 11 píxeles y nada por encima, por debajo ni más allá de los extremos.
    for x in 10..=20 {
        assert!(
            near(px(x, 100), tram([40, 200, 40], x, 100), 1),
            "x {x}: {:?}",
            px(x, 100)
        );
    }
    assert_eq!(px(9, 100), fondo);
    assert_eq!(px(21, 100), fondo);
    assert_eq!(px(15, 99), fondo);
    assert_eq!(px(15, 101), fondo);
    // El sprite, un téxel por píxel y sin tramar.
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
    // Suma: fondo + 50, los dos en 5 bits.
    let suma: [u8; 4] = std::array::from_fn(|i| match i {
        3 => 255,
        _ => fondo[i] + plano([50; 3])[i],
    });
    assert!(near(px(320, 20), suma, 1), "{:?}", px(320, 20));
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
    let t = vram.texel(tpage, clut, 0, 0);
    for (x, c) in [(110, 0x80), (310, 0x40)] {
        let (wx, wy) = vp.to_window(x as f32 + 0.5, 110.5);
        let want = tramado(modulado(t, [c; 3]), (640, 480), (wx as u32, wy as u32));
        assert!(near(px(x, 110), want, 1), "{:?} ≠ {want:?}", px(x, 110));
    }
    // Al otro lado de la hipotenusa, el fondo.
    assert_eq!(px(170, 170), plano(clear));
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
    assert_eq!(out.pixel(5, 100), plano([10; 3]), "margen");
    assert_eq!(out.pixel(40, 100)[..3], [255, 0, 0], "izquierda");
    assert_eq!(out.pixel(280, 100)[..3], [0, 0, 255], "derecha");
    assert_eq!(out.pixel(33, 1)[..3], [0, 255, 0], "el HUD encima");
    gpu.set_image(None);
    let out = gpu.capture_with_hud(&Frame::vacio(&camera, [10, 10, 10]), &[], 320, 192);
    assert_eq!(out.pixel(40, 100), plano([10; 3]));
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

/// Tamaños de ventana: el de la pantalla del original por un número entero, otros que no son múltiplo, anchas y una
/// más estrecha que 4:3.
const VENTANAS: [(u32, u32); 6] = [
    (2560, 1920),
    (1920, 1080),
    (1440, 1080),
    (1280, 720),
    (1700, 1000),
    (900, 1000),
];

/// Los píxeles de una ventana que caen enteros dentro de uno del original: cuál y en cuál.
fn enteros(v: (u32, u32)) -> impl Iterator<Item = ((u32, u32), (i32, i32))> {
    let dentro = |[a, b]: [f64; 2]| {
        let c = (a + 1e-6).floor();
        (b <= c + 1.0 + 1e-6).then_some(c as i32)
    };
    (0..v.1).flat_map(move |py| {
        (0..v.0).filter_map(move |px| {
            let [x, y] = tapa(v, (px, py));
            Some(((px, py), (dentro(x)?, dentro(y)?)))
        })
    })
}

/// El degradado del cielo da, píxel a píxel, lo que un cálculo aparte de la GPU de la PS1 (ocho `POLY_G4` de 30 líneas
/// tramados), y lo mismo a cualquier tamaño de ventana, también a los lados del 4:3.
#[test]
fn el_cielo_tramado_como_la_gpu_de_la_ps1() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let mut bandas: SkyBands = [[[0; 3]; 2]; 8];
    for (i, b) in bandas.iter_mut().enumerate() {
        let i = i as u8;
        // Casi planas, como las de 1_1, menos una que cambia mucho.
        *b = [[3 * i, 40 + 2 * i, 41], [3 * i + 3, 42 + 2 * i, 47 - i]];
    }
    bandas[2] = [[255, 0, 200], [0, 255, 7]];
    let camera = Camera::default();
    let frame = Frame {
        sky: Some(bandas),
        ..Frame::vacio(&camera, [0; 3])
    };
    for v in VENTANAS {
        let img = gpu.capture(&frame, v.0, v.1);
        let mut vistos = std::collections::HashSet::new();
        for ((px, py), (x, y)) in enteros(v) {
            let [abajo, arriba] = bandas[(7 - y / 30) as usize];
            let k = f64::from(y % 30) / 30.0;
            let c = [0, 1, 2].map(|i| {
                let (a, b) = (f64::from(arriba[i]), f64::from(abajo[i]));
                (a + (b - a) * k + 0.5 + 1e-9).floor() as i32
            });
            let want = psx(c, true, x, y).map(|v| v as u8);
            let got = img.pixel(px, py);
            assert_eq!(got[..3], want, "{v:?}: ({px}, {py}) es ({x}, {y})");
            vistos.insert((x, y));
        }
        // Todas las celdas de las 240 líneas y de las columnas que se ven, menos las de los bordes.
        let columnas = f64::from(v.0) * 384.0 / f64::from(v.1);
        assert!(vistos.len() as f64 >= (columnas - 2.0) * 240.0, "{v:?}");
    }
}

/// Un color liso no hace rayas ni muaré en una ventana que no es múltiplo de la del original: la media de cada trozo
/// de la ventana es la de la matriz entera. Tampoco en una más pequeña que 240 líneas.
#[test]
fn el_tramado_no_hace_muare() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let camera = Camera::default();
    let c = [36, 45, 131];
    let frame = Frame {
        sky: Some([[c; 2]; 8]),
        ..Frame::vacio(&camera, [0; 3])
    };
    let want: [f64; 3] = std::array::from_fn(|i| {
        let suma: i32 = (0..16)
            .map(|k| psx(c.map(i32::from), true, k % 4, k / 4)[i])
            .sum();
        f64::from(suma) / 16.0
    });
    for (w, h) in [
        (1700, 1000),
        (1366, 768),
        (1001, 701),
        (900, 1000),
        (320, 200),
        (160, 90),
    ] {
        let img = gpu.capture(&frame, w, h);
        // Trozos de unos 16 × 16 píxeles del original.
        let (tx, ty) = (
            (h as f64 / 24.0).ceil() as u32,
            (h as f64 / 15.0).ceil() as u32,
        );
        for y0 in (0..=h - ty).step_by(ty as usize) {
            for x0 in (0..=w - tx).step_by(tx as usize) {
                for (i, want) in want.iter().enumerate() {
                    let mut suma = 0.0;
                    for y in y0..y0 + ty {
                        for x in x0..x0 + tx {
                            suma += f64::from(img.pixel(x, y)[i]);
                        }
                    }
                    let media = suma / f64::from(tx * ty);
                    assert!(
                        (media - want).abs() < 1.0,
                        "{w} × {h}, trozo ({x0}, {y0}), canal {i}: {media} ≠ {want}"
                    );
                }
            }
        }
    }
}

/// El mundo trama las caras con Gouraud y con textura por color, sumando la matriz a los 8 bits del producto; las
/// estrellas (`TILE_1`) no, y salen truncadas.
#[test]
fn el_mundo_tramado_como_la_gpu_de_la_ps1() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let mut vram = Vram::new();
    // Un téxel liso (13, 20, 7).
    let t = 13 | (20 << 5) | (7 << 10);
    vram.upload(&Block {
        x: 0,
        y: 0,
        w: 256,
        h: 256,
        data: vec![t; 256 * 256],
    });
    upload(&gpu, &vram);
    let tex = Some((0, 2 << 7));
    let color = [101, 75, 203];
    let v = (1280, 960);
    let casos = [
        (quad(None, color, None, 400), color.map(i32::from), true),
        (quad(tex, color, None, 400), modulado(t, color), true),
        (quad(tex, [128; 3], None, 400), modulado(t, [128; 3]), true),
        (
            quad_flags(None, color, None, 400, FACE_SKY),
            color.map(i32::from),
            false,
        ),
    ];
    let camera = Camera::default();
    for (n, (malla, c, trama)) in casos.into_iter().enumerate() {
        let draws = [Draw {
            mesh: gpu.create_mesh(&malla),
            model: render::glam::Mat4::IDENTITY,
        }];
        let frame = Frame {
            draws: &draws,
            ..Frame::vacio(&camera, [0; 3])
        };
        let img = gpu.capture(&frame, v.0, v.1);
        for ((px, py), (x, y)) in enteros(v) {
            // Los bordes del cuadro caen en los de la ventana.
            if px < 2 || py < 2 || px > v.0 - 3 || py > v.1 - 3 {
                continue;
            }
            let want = psx(c, trama, x, y).map(|v| v as u8);
            assert_eq!(img.pixel(px, py)[..3], want, "caso {n}, ({x}, {y})");
        }
    }
}

/// En el HUD se traman las caras de Gouraud o con textura y las líneas; no, las de color plano ni los `SPRT`. El
/// apagado, que no es de la PS1, conserva los 8 bits.
#[test]
fn que_se_trama_en_el_hud() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let mut vram = Vram::new();
    let t = 13 | (20 << 5) | (7 << 10);
    vram.upload(&Block {
        x: 0,
        y: 0,
        w: 256,
        h: 256,
        data: vec![t; 256 * 256],
    });
    upload(&gpu, &vram);
    let tex = Tex2d {
        clut: 0,
        tpage: 2 << 7,
    };
    let color = [101, 75, 203];
    let xy = [[0, 0], [512, 0], [0, 240], [512, 240]];
    let c = color.map(i32::from);
    let m = modulado(t, color);
    let casos = [
        (
            Prim2d::F4 {
                xy,
                color,
                blend: None,
            },
            c,
            false,
        ),
        (
            Prim2d::G3 {
                xy: [[0, 0], [1023, 0], [0, 480]],
                colors: [color; 3],
                blend: None,
            },
            c,
            true,
        ),
        (
            Prim2d::Ft4 {
                xy,
                uv: [[0, 0], [255, 0], [0, 239], [255, 239]],
                tex,
                color,
                blend: None,
            },
            m,
            true,
        ),
        (
            Prim2d::Sprt {
                xy: [0, 0],
                size: [512, 240],
                uv: [0, 0],
                tex,
                color,
                blend: None,
            },
            m,
            false,
        ),
        (
            Prim2d::LineF2 {
                a: [0, 101],
                b: [511, 101],
                color,
                blend: None,
                tramada: true,
            },
            c,
            true,
        ),
        // Con el tramado quitado, como la mira en la pausa.
        (
            Prim2d::LineF2 {
                a: [0, 101],
                b: [511, 101],
                color,
                blend: None,
                tramada: false,
            },
            c,
            false,
        ),
    ];
    let v = (1280, 960);
    for (n, (prim, c, trama)) in casos.into_iter().enumerate() {
        let linea = matches!(prim, Prim2d::LineF2 { .. });
        let img = draw_hud(&mut gpu, &[prim], [0; 3], v.0, v.1);
        for ((px, py), (x, y)) in enteros(v) {
            // La hipotenusa del triángulo y los bordes, aparte.
            if (linea && y != 101) || x + y > 700 {
                continue;
            }
            let want = psx(c, trama, x, y).map(|v| v as u8);
            assert_eq!(img.pixel(px, py)[..3], want, "caso {n}, ({x}, {y})");
        }
    }
    let blanco = Prim2d::F4 {
        xy,
        color: [255; 3],
        blend: None,
    };
    let apagado = Prim2d::F4 {
        xy,
        color,
        blend: Some(MULTIPLICA),
    };
    let img = draw_hud(&mut gpu, &[blanco, apagado], [0; 3], 640, 480);
    assert_eq!(img.pixel(300, 300)[..3], color);
}

/// En la pantalla partida, cada mitad (512 × 120) lleva la matriz desde su primera línea.
#[test]
fn el_tramado_en_las_dos_mitades() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let color = [101, 75, 203];
    let draws = [Draw {
        mesh: gpu.create_mesh(&quad(None, color, None, 400)),
        model: render::glam::Mat4::IDENTITY,
    }];
    let camera = Camera::default();
    let frame = Frame {
        draws: &draws,
        ..Frame::vacio(&camera, [0; 3])
    };
    let linea = |y: i16| {
        [Prim2d::LineF2 {
            a: [0, y],
            b: [511, y],
            color,
            blend: None,
            tramada: true,
        }]
    };
    let (h0, h1) = (linea(30), linea(31));
    let v = (1280, 960);
    let vistas = [&h0, &h1].map(|hud| Vista { frame: &frame, hud });
    let img = gpu.capture_vistas(&vistas, v.0, v.1);
    for ((px, py), (x, y)) in enteros(v) {
        if (2..v.0 - 2).contains(&px) {
            let want = psx(color.map(i32::from), true, x, y).map(|v| v as u8);
            assert_eq!(img.pixel(px, py)[..3], want, "({x}, {y})");
        }
    }
}

/// Un `POLY_G3` de color liso que tapa toda la ventana.
fn liso(color: [u8; 3]) -> [Prim2d; 1] {
    [Prim2d::G3 {
        xy: [[-2000, -2000], [4000, -2000], [-2000, 4000]],
        colors: [color; 3],
        blend: None,
    }]
}

/// El patrón del HUD empieza en la esquina de su 4:3, también con barras a los lados o arriba y abajo, donde esa
/// esquina no cae en un múltiplo de cuatro píxeles del original.
#[test]
fn el_tramado_del_hud_desde_su_esquina() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let color = [101, 75, 203];
    for v in [(1280, 720), (1700, 1000), (900, 1075)] {
        let img = draw_hud(&mut gpu, &liso(color), [0; 3], v.0, v.1);
        // En una más estrecha que 4:3, las barras son de un número entero de píxeles.
        let alto = v.1.min(v.0 * 3 / 4);
        let arriba = (v.1 - alto) / 2;
        for ((px, py), (x, y)) in enteros((v.0, alto)) {
            let want = psx(color.map(i32::from), true, x, y).map(|v| v as u8);
            let got = img.pixel(px, py + arriba);
            assert_eq!(got[..3], want, "{v:?}: ({px}, {py}) es ({x}, {y})");
        }
    }
}

/// Con un alto impar, las dos mitades no miden lo mismo y el patrón de la segunda empieza en su primera línea, en el
/// mundo y en el HUD.
#[test]
fn el_tramado_de_la_segunda_mitad_desde_su_primera_linea() {
    let Some((_turno, mut gpu)) = gpu() else {
        return;
    };
    let color = [101, 75, 203];
    let draws = [Draw {
        mesh: gpu.create_mesh(&quad(None, color, None, 400)),
        model: render::glam::Mat4::IDENTITY,
    }];
    let camera = Camera::default();
    let vacio = Frame::vacio(&camera, [0; 3]);
    let mundo = Frame {
        draws: &draws,
        ..Frame::vacio(&camera, [0; 3])
    };
    let hud = liso(color);
    let (w, h) = (1700, 1001);
    // El cuadro del mundo mide lo que la mitad de alto: se miran las columnas del centro.
    for (que, frame, hud) in [("mundo", &mundo, &[][..]), ("hud", &vacio, &hud[..])] {
        let vista = || Vista { frame, hud };
        let img = gpu.capture_vistas(&[vista(), vista()], w, h);
        for (desde, alto) in [(0, 500), (500, 501)] {
            for ((px, py), (x, y)) in enteros((w, 2 * alto)) {
                if py >= alto || !(700..1000).contains(&px) {
                    continue;
                }
                let want = psx(color.map(i32::from), true, x, y).map(|v| v as u8);
                let got = img.pixel(px, py + desde);
                assert_eq!(got[..3], want, "{que}: ({px}, {py}) desde {desde}");
            }
        }
    }
}

/// La imagen fija tramada en la CPU, como una cara con su textura y el color neutro.
#[test]
fn imagen_tramada() {
    let t = 13 | (20 << 5) | (31 << 10);
    let mut img = Image {
        width: 5,
        height: 6,
        rgba: rgba5551(t).repeat(30),
    };
    img.tramar(Tramado::Ps1);
    for y in 0..6 {
        for x in 0..5 {
            let want = psx(modulado(t, [128; 3]), true, x as i32, y as i32).map(|v| v as u8);
            assert_eq!(img.pixel(x, y)[..3], want, "({x}, {y})");
        }
    }
}

/// El color completo: `c` de 248 (el blanco de una textura con el color neutro) a 255, sin truncar.
fn completo(c: i32) -> f64 {
    (f64::from(c) * 255.0 / 248.0).min(255.0)
}

/// Sin tramado, el cielo, el fondo, las caras y el HUD salen lisos y con sus 8 bits; con el suave, a 0,4 del camino
/// entre eso y lo que da la PS1.
#[test]
fn el_tramado_no_y_suave() {
    for (modo, fuerza) in [(Tramado::No, 0.0), (Tramado::Suave, 0.4)] {
        let Some((_turno, mut gpu)) = gpu_con(modo) else {
            return;
        };
        let color = [101, 75, 203];
        let c = color.map(i32::from);
        let v = (1280, 960);
        let camera = Camera::default();
        let draws = [Draw {
            mesh: gpu.create_mesh(&quad(None, color, None, 400)),
            model: render::glam::Mat4::IDENTITY,
        }];
        let vacio = Frame::vacio(&camera, [0; 3]);
        let cielo = Frame {
            sky: Some([[color; 2]; 8]),
            ..Frame::vacio(&camera, [0; 3])
        };
        let mundo = Frame {
            draws: &draws,
            ..Frame::vacio(&camera, [0; 3])
        };
        let fondo = Frame::vacio(&camera, color);
        let plana = [Prim2d::F4 {
            xy: [[-2000, -2000], [4000, -2000], [-2000, 4000], [4000, 4000]],
            color,
            blend: None,
        }];
        let casos = [
            ("cielo", &cielo, &[][..], true),
            ("mundo", &mundo, &[][..], true),
            ("fondo", &fondo, &[][..], false),
            ("hud", &vacio, &liso(color)[..], true),
            ("hud plano", &vacio, &plana[..], false),
        ];
        for (que, frame, hud, trama) in casos {
            let img = gpu.capture_with_hud(frame, hud, v.0, v.1);
            for ((px, py), (x, y)) in enteros(v) {
                if px < 2 || py < 2 || px > v.0 - 3 || py > v.1 - 3 {
                    continue;
                }
                let consola = psx(c, trama, x, y);
                for (i, got) in img.pixel(px, py)[..3].iter().enumerate() {
                    let sin = completo(c[i]);
                    let want = sin + (f64::from(consola[i]) - sin) * fuerza;
                    assert!(
                        (f64::from(*got) - want).abs() <= 0.51,
                        "{modo:?}, {que}, ({x}, {y}), canal {i}: {got} ≠ {want}"
                    );
                }
            }
        }
    }
}

/// Los nombres del parámetro `tramado`; sin él, el color completo.
#[test]
fn nombres_del_tramado() {
    let modos = ["no", "suave", "ps1", ""].map(Tramado::de_nombre);
    let want = [Tramado::No, Tramado::Suave, Tramado::Ps1].map(Some);
    assert_eq!(modos[..3], want);
    assert_eq!(modos[3], None);
    assert_eq!(Tramado::default(), Tramado::No);
}
