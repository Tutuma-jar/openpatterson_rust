//! El archivo de entrada: una línea por paso de lógica (el juego lee los mandos una vez por fotograma, en `PadUpdate`)
//! con los botones del mando 1 en hexadecimal, en el formato de `g_PadButtons` del juego (`(byte 2 << 8) | byte 3` del
//! búfer de libpad, a lógica positiva: 0x1000 arriba, 0x4000 abajo, 0x8000 izquierda, 0x2000 derecha, 0x0800
//! START...), y opcionalmente los cuatro bytes de los ejes tal como van en el búfer (bytes 4 a 7, 0x80 en el centro):
//! con ejes el mando es analógico (0x73) en ese paso; sin ellos, digital (0x41). `#` empieza un comentario;
//! `N*LÍNEA` repite la línea N pasos. Sin archivo, o pasado su final, no se pulsa nada.

/// Lo que da el mando 1 en un paso.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Paso {
    pub botones: u16,
    pub ejes: Option<[u8; 4]>,
}

/// Lee el texto del archivo de entrada.
pub fn leer(texto: &str) -> Result<Vec<Paso>, String> {
    let mut v = Vec::new();
    for (n, l) in texto.lines().enumerate() {
        let l = l.split('#').next().unwrap().trim();
        if l.is_empty() {
            continue;
        }
        let (veces, m) = match l.split_once('*') {
            Some((a, b)) => (
                a.trim()
                    .parse::<usize>()
                    .map_err(|e| format!("línea {}: {e}", n + 1))?,
                b.trim(),
            ),
            None => (1, l),
        };
        let hex = |t: &str| u32::from_str_radix(t.trim_start_matches("0x"), 16);
        let partes: Vec<&str> = m.split_whitespace().collect();
        let error = |e: String| format!("línea {}: {e}", n + 1);
        let botones = hex(partes[0]).map_err(|e| error(e.to_string()))?;
        let ejes = match partes.len() {
            1 => None,
            5 => {
                let mut e = [0u8; 4];
                for (k, t) in partes[1..].iter().enumerate() {
                    e[k] = hex(t).map_err(|x| error(x.to_string()))?.min(0xFF) as u8;
                }
                Some(e)
            }
            _ => return Err(error("botones y, si acaso, cuatro ejes".into())),
        };
        let paso = Paso {
            botones: botones as u16,
            ejes,
        };
        v.extend(std::iter::repeat_n(paso, veces));
    }
    Ok(v)
}

#[cfg(test)]
mod pruebas {
    #[test]
    fn entrada() {
        let v = super::leer(
            "# nada
2*0x1000
0800 80 80 00 FF
",
        )
        .unwrap();
        let b = |botones, ejes| super::Paso { botones, ejes };
        assert_eq!(
            v,
            vec![
                b(0x1000, None),
                b(0x1000, None),
                b(0x0800, Some([0x80, 0x80, 0x00, 0xFF]))
            ]
        );
        assert!(super::leer("zz").is_err());
        assert!(super::leer("1 2").is_err());
    }
}
