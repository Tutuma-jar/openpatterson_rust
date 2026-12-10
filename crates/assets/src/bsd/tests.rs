use super::*;

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

/// Un `.BSD` mínimo: la tabla de partes, `SceneDef`, una `ObjDef` con tres vértices y un
/// triángulo, y una de cada sección del nivel (guiones, rutas, conjuntos, puntos y una entidad).
pub(crate) fn bsd() -> Vec<u8> {
    let mut s = vec![0u8; 0x7E0];
    s[..10].copy_from_slice(b"data\\x_1_c");
    put32(&mut s, 0x80, 3); // numFiles
    put16(&mut s, 0xCC, 0x1644); // fogDist
    s[0xCE..0xD1].copy_from_slice(&[1, 2, 3]);
    s[0x58C..0x58F].copy_from_slice(&[10, 30, 20]); // r, b, g
    put32(&mut s, 0x5A4, 1);

    // ObjDef en 0x5A8.
    let d = 0x5A8;
    put32(&mut s, d, 0xCAFE);
    put32(&mut s, d + 8, u32::MAX); // anim: −1
    put32(&mut s, d + 0x2C, 0x6CC); // tris
    put32(&mut s, d + 0x38, u32::MAX); // skinMesh
    put32(&mut s, d + 0x84, u32::MAX); // skinVerts
    put32(&mut s, d + 0x88, 0x6A8); // verts
    put16(&mut s, d + 0x8C, 3);
    put32(&mut s, d + 0x9C, u32::MAX); // bones
    put32(&mut s, d + 0xC4, 0x6C0); // colors
    put32(&mut s, d + 0xE8, u32::MAX); // parentId
    put32(&mut s, d + 0xFC, 6000);
    for (i, v) in [[0i16, 0, 0], [100, 0, 0], [0, -100, 0]].iter().enumerate() {
        for (k, c) in v.iter().enumerate() {
            put16(&mut s, 0x6A8 + i * 8 + k * 2, *c as u16);
        }
        put32(&mut s, 0x6C0 + i * 4, 0x80_8080);
    }
    put32(&mut s, 0x6CC, 1);
    s[0x6D0..0x6DC].copy_from_slice(&[1, 2, 0x40, 0x7F, 3, 4, 0x18, 0, 5, 6, 0xCD, 0xCD]);
    put32(&mut s, 0x6DC, 0xC000_0000 | 2 << 20 | 1 << 10);

    // Tabla de mensajes en 0x6E0: dos mensajes, dos guiones (el 1 vacío).
    put32(&mut s, 0x59C, 0x6E0);
    put32(&mut s, 0x6E0, 2);
    put32(&mut s, 0x6E4, 2);
    put32(&mut s, 0x6E8, 0x10);
    put32(&mut s, 0x6F0, 1); // numHandlers
    put16(&mut s, 0x6F4, 0); // msg
    put16(&mut s, 0x6F6, 8); // pos
    put32(&mut s, 0x6F8, 0xDDCC_BBAA);

    // Rutas en 0x6FC: una ruta de un punto.
    put32(&mut s, 0x5A0, 0x6FC);
    s[0x6FC] = 1;
    s[0x6FE] = 1;
    put16(&mut s, 0x700, 7);
    put16(&mut s, 0x714, 0x1234);

    // Conjuntos de propiedades en 0x718: N = 0, un conjunto con dos volúmenes.
    put32(&mut s, 0x598, 0x718);
    s[0x71C] = 0xFD;
    put16(&mut s, 0x71E, 5);
    put16(&mut s, 0x720, 7);

    // Puntos en 0x724.
    put32(&mut s, 0x540, 0x724);
    put32(&mut s, 0x724, 1);
    put32(&mut s, 0x72C + 4, 42);

    // Entidades en 0x760: una, recogible (clase 4).
    put32(&mut s, 0x53C, 0x760);
    put32(&mut s, 0x760, 1);
    let e = 0x778;
    put32(&mut s, e, 0x1111);
    put32(&mut s, e + 4, 0x68);
    put32(&mut s, e + 0xC, 4);
    put16(&mut s, e + 0x10, 500);
    s[e + 0x5C] = 25;
    put32(&mut s, e + 0x60, 0x2222);
    put32(&mut s, e + 0x64, 0);

    let mut d = vec![0u8; SECTOR];
    put32(&mut d, 0, 1);
    put32(&mut d, 4, 0x800);
    d.extend(s);
    d
}

#[test]
fn bsd_minimo() {
    let data = bsd();
    let b = Bsd::parse(&data).unwrap();
    assert_eq!(b.parts, [0x800]);
    assert_eq!(b.scene.name, "data\\x_1_c");
    assert_eq!(b.scene.num_files, 3);
    assert_eq!(b.scene.fog_dist, 0x1644);
    assert_eq!(b.scene.back_color, [1, 2, 3]);
    assert_eq!(b.scene.sky_color, [10, 20, 30]);
    assert_eq!(b.obj_defs.len(), 1);

    let def = b.obj_def(0xCAFE).unwrap();
    assert_eq!(def.parent_id, None);
    assert_eq!(def.kind, 6000);
    assert!(def.anim.is_none() && def.skin_mesh.is_none() && def.bones.is_none());
    let mesh = def.mesh().unwrap();
    assert_eq!(mesh.positions, [[0, 0, 0], [100, 0, 0], [0, -100, 0]]);
    assert_eq!(mesh.colors.len(), 3);
    assert_eq!(
        mesh.faces,
        [MeshFace {
            verts: [0, 1, 2],
            uv: [[1, 2], [3, 4], [5, 6]],
            clut: 0x7F40,
            tpage: 0x18,
            first: false,
        }]
    );
    assert_eq!(def.tris.as_ref().unwrap()[0].top_bits, 3);

    // Herencia: un hijo sin triángulos ni escala los toma del padre, y siempre sus vértices.
    let mut parent = def.clone();
    parent.id = 1;
    parent.scale = [0x10000; 3];
    let mut child = def.clone();
    child.id = 2;
    child.parent_id = Some(1);
    child.tris = None;
    child.verts = vec![[7, 7, 7, 0]];
    child.scale = [0; 3];
    child.kind = -1;
    let mut defs = vec![child, parent.clone()];
    super::objdef::inherit(&mut defs);
    assert_eq!(defs[0].tris, parent.tris);
    assert_eq!(defs[0].verts, parent.verts);
    assert_eq!(defs[0].scale, [0x10000; 3]);
    assert_eq!(defs[0].kind, parent.kind);

    let mt = b.msg_table.unwrap();
    assert_eq!(mt.count, 2);
    assert_eq!(mt.scripts.len(), 2);
    let sc = mt.scripts[0].as_ref().unwrap();
    assert_eq!(sc.handlers, [(0, 8)]);
    assert_eq!(&sc.bytes[sc.body_offset()..], [0xAA, 0xBB, 0xCC, 0xDD]);
    assert!(mt.scripts[1].is_none());

    assert_eq!(b.paths.len(), 1);
    assert_eq!(b.paths[0].key, 0x1234);
    assert_eq!(b.paths[0].points[0].pos, [7, 0, 0]);
    assert_eq!(b.property_sets.unwrap()[0].ents, [5, 7]);
    assert_eq!(b.points.unwrap().points[0].id, 42);

    let ents = b.entities.unwrap();
    let def = &ents.list[0].def;
    assert_eq!((def.kind, def.klass, def.pos[0]), (0x1111, 4, 500));
    let lists = def.script.as_ref().unwrap();
    assert!(lists.tags.is_empty());
    assert_eq!(
        lists.class,
        ClassExt::Pickup {
            offscreen: false,
            amount: 25,
            offscreen_frames: 0,
            kind: 0x2222,
            script: 0,
        }
    );
}

#[test]
fn datos_cortados() {
    let data = bsd();
    for len in [
        0,
        4,
        0x100,
        SECTOR + 0x10,
        SECTOR + 0x5A8,
        SECTOR + 0x6D0,
        data.len() - 1,
    ] {
        assert!(Bsd::parse(&data[..len]).is_err(), "cortado en 0x{len:X}");
    }
}

#[test]
fn desplazamientos_malos() {
    // Un hueso que no cae en una entrada de la tabla, y una cuenta negativa.
    let mut data = bsd();
    put32(&mut data, SECTOR + 0x5A8 + 0x9C, 3);
    assert!(Bsd::parse(&data).is_err());
    let mut data = bsd();
    put32(&mut data, SECTOR + 0x6CC, u32::MAX);
    assert!(Bsd::parse(&data).is_err());
}

/// Empaqueta cuaterniones de 12 bits por componente como los lee `Pose_Unpack`.
fn pack(qs: &[[i32; 4]]) -> Vec<u32> {
    let m = |v: i32| (v as u32) & 0xFFF;
    let mut out = Vec::new();
    for pair in qs.chunks(2) {
        let [w, x, y, z] = pair[0].map(m);
        let a = w << 20 | x << 4 | (z >> 4 & 0xF) << 16 | (z & 0xF);
        let mut b = y | (z >> 8) << 12;
        out.push(a);
        if let Some(q) = pair.get(1) {
            let [w2, x2, y2, z2] = q.map(m);
            b |= x2 << 20 | (z2 & 0xF) << 16;
            out.push(b);
            out.push(w2 << 4 | y2 << 16 | (z2 >> 8) << 28 | (z2 >> 4 & 0xF));
        } else {
            out.push(b);
        }
    }
    out
}

#[test]
fn cuaterniones_de_12_bits() {
    // Identidad: w = 0x800 no cabe en 12 bits con signo; el juego guarda 0x7FF (4094 al desempaquetar).
    assert_eq!(
        unpack_quats(&[0x7FF0_0000, 0], 1),
        [Quat {
            x: 0,
            y: 0,
            z: 0,
            w: 4094
        }]
    );
    let qs = [
        [2047, -2048, 1, -1],
        [-5, 300, -700, 0x5A5],
        [0, 0, -2048, -2048],
        [123, -456, 789, -1011],
        [1, 2, 3, 4],
    ];
    for n in 1..=qs.len() {
        let words = pack(&qs[..n]);
        assert_eq!(words.len(), packed_words(n));
        let got = unpack_quats(&words, n);
        let want: Vec<Quat> = qs[..n]
            .iter()
            .map(|&[w, x, y, z]| Quat {
                x: (x * 2) as i16,
                y: (y * 2) as i16,
                z: (z * 2) as i16,
                w: (w * 2) as i16,
            })
            .collect();
        assert_eq!(got, want, "{n} cuaterniones");
    }
    // Con palabras de menos no hay pánico: salen los que caben.
    assert_eq!(unpack_quats(&[1, 2], 4).len(), 1);
    assert!(unpack_quats(&[], 3).is_empty());
}

#[test]
fn posevec() {
    let w = (5u32 & 0x3FF) | ((-3i32 as u32) & 0x7FF) << 10 | ((-512i32 as u32) & 0x3FF) << 21;
    assert_eq!(
        PoseVec::from_word(w),
        PoseVec {
            x: 5,
            y: -3,
            z: -512
        }
    );
}

#[test]
fn sin_panico_con_datos_corruptos() {
    let data = bsd();
    for len in 0..data.len() {
        assert!(Bsd::parse(&data[..len]).is_err(), "cortado en 0x{len:X}");
    }
    for at in (0..data.len()).step_by(2) {
        for v in [0xFF, 0x80, 0x01] {
            let mut d = data.clone();
            d[at] = v;
            let _ = Bsd::parse(&d);
        }
    }
}
