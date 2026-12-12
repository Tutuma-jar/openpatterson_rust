//! El archivo de entrada: una línea por paso de lógica con los botones del mando 1 en hexadecimal, en el formato de
//! `g_PadButtons` del juego (`(byte 2 << 8) | byte 3` del búfer de libpad, a lógica positiva: 0x1000 arriba, 0x4000
//! abajo, 0x8000 izquierda, 0x2000 derecha, 0x0800 START...). `#` empieza un comentario; `N*MASCARA` repite la
//! máscara N pasos. Sin archivo, o pasado su final, no se pulsa nada.

/// Lee el texto del archivo de entrada.
pub fn leer(texto: &str) -> Result<Vec<u16>, String> {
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
        let m = u16::from_str_radix(m.trim_start_matches("0x"), 16)
            .map_err(|e| format!("línea {}: {e}", n + 1))?;
        v.extend(std::iter::repeat_n(m, veces));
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
0800
",
        )
        .unwrap();
        assert_eq!(v, vec![0x1000, 0x1000, 0x0800]);
        assert!(super::leer("zz").is_err());
    }
}
