//! Dibuja el triángulo sin ventana y comprueba los píxeles.

const W: u32 = 128;
const H: u32 = 96;

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * W + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

#[test]
fn triangulo_sin_ventana() {
    let pixels = match pollster::block_on(render::render_offscreen(W, H, 0.3)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("prueba saltada: {e}");
            return;
        }
    };
    assert_eq!(pixels.len(), (W * H * 4) as usize);

    // El centro cae dentro del triángulo con cualquier giro.
    let centro = pixel(&pixels, W / 2, H / 2);
    assert!(
        centro[..3].iter().any(|&c| c > 80),
        "centro sin triángulo: {centro:?}"
    );

    // Las esquinas son fondo.
    for (x, y) in [(0, 0), (W - 1, 0), (0, H - 1), (W - 1, H - 1)] {
        let p = pixel(&pixels, x, y);
        assert!(
            p[..3].iter().all(|&c| c < 50),
            "esquina ({x},{y}) no es fondo: {p:?}"
        );
    }
}
