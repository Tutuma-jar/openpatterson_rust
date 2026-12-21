//! Las grabaciones del oráculo (`grabaciones/oraculo`) pasan exactas al nativo: cada comando tiene su
//! mando, y el archivo de entrada leído de vuelta da los mismos comandos (ida y vuelta).
//!
//! Con `OPENPATTERSON_DISC`, además, los adaptadores de los soldados van y vuelven sobre los del
//! port en una partida de verdad, y la traza del port escrita en el formato del nativo se vuelve a
//! leer igual.

use std::path::{Path, PathBuf};

use oraculo::adaptador::{Adaptador, ObjEnemigo};
use oraculo::entrada::Entrada;
use sim::Grabacion;

fn carpeta() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo")
}

fn grabaciones() -> Vec<(String, Grabacion)> {
    let mut v: Vec<_> = std::fs::read_dir(carpeta())
        .expect("grabaciones/oraculo")
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "opgrab"))
        .map(|p| {
            let g = Grabacion::from_bytes(&std::fs::read(&p).unwrap()).unwrap();
            (p.file_stem().unwrap().to_string_lossy().into_owned(), g)
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

#[test]
fn ida_y_vuelta_exacta() {
    let v = grabaciones();
    assert!(v.len() >= 22, "{} grabaciones", v.len());
    for (nombre, g) in &v {
        let e = Entrada::de_grabacion(g, 0).unwrap();
        assert!(
            e.aproximados.is_empty(),
            "{nombre}: {} pasos sin mando exacto (el primero, {:?})",
            e.aproximados.len(),
            e.aproximados.first()
        );
        let vuelta = Entrada::leer(&e.texto(nombre)).unwrap();
        assert_eq!(vuelta.len(), g.comandos.len(), "{nombre}");
        for (k, (p, c)) in vuelta.iter().zip(&g.comandos).enumerate() {
            let cfg = g.arranque.partida.mando(0).config();
            assert_eq!(sim::mando::comando(&cfg, p), c[0], "{nombre}, paso {k}");
        }
        oraculo::entrada::opciones_nativo(g).unwrap_or_else(|x| panic!("{nombre}: {x}"));
    }
}

#[test]
fn adaptadores_y_traza_del_port_en_una_partida() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disco = disc::open_path(Path::new(&path)).unwrap();
    let g =
        Grabacion::from_bytes(&std::fs::read(carpeta().join("nivel_1_1.opgrab")).unwrap()).unwrap();
    let nivel = game::nivel::cargar(&mut disco, &g.arranque.nivel).unwrap();
    let esc = game::escenario::escenario(&nivel);
    let mut m = game::partida::crear(&nivel, &g.arranque);
    let mut w = oraculo::traza::Escritor::new("port");
    let mut estados = Vec::new();
    let mut soldados = 0;
    for (k, c) in g.comandos.iter().enumerate().take(600) {
        m.paso(&esc, c);
        let e = oraculo::volcado::estado(&m).a_estado();
        w.bloque(k as u32 + 1, &e);
        estados.push((k as u32 + 1, e));
        for en in &mut m.enemigos {
            let antes = en.clone();
            let campos = ObjEnemigo::leer(en);
            ObjEnemigo::montar(&campos, en).unwrap();
            assert_eq!(*en, antes);
            soldados += 1;
        }
    }
    assert!(
        soldados > 0,
        "la grabación de 1_1 no crea soldados en 600 pasos"
    );
    assert_eq!(oraculo::traza::estados(&w.texto()).unwrap(), estados);
}
