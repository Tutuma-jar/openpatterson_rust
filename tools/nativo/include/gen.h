/*
 * Tablas que genera build/generador.rs desde clang: la disposición de cada estructura (campo, desplazamiento, tipo), las
 * globales y las funciones de cada unidad. Las lee el arnés (src/tablas.rs) para el volcado y los vectores.
 * Todos los campos son `int` (salvo cadenas y punteros) para que el espejo en Rust sea trivial.
 */
#ifndef NATIVO_GEN_H
#define NATIVO_GEN_H

/* Base de un campo. */
#define NAT_VOID 0
#define NAT_S8 1
#define NAT_U8 2
#define NAT_S16 3
#define NAT_U16 4
#define NAT_S32 5
#define NAT_U32 6
#define NAT_S64 7
#define NAT_U64 8
#define NAT_F32 9
#define NAT_F64 10
#define NAT_PTR 11
#define NAT_FNPTR 12
#define NAT_REG 13

typedef struct {
    const char *ruta; /* nombre del campo, con los de sus estructuras anidadas: pos.x */
    int off;          /* desplazamiento en bytes */
    int bit, bits;    /* campo de bits: primer bit desde off y ancho (0: no lo es) */
    int base;         /* NAT_* del elemento */
    int sub;          /* NAT_REG: índice en nat_tipos */
    int apunta;       /* NAT_PTR: índice en nat_tipos de lo apuntado, o -1 */
    int d1, d2;       /* dimensiones de la tabla (0: no es tabla) */
    int tam;          /* tamaño de un elemento */
    int alias;        /* miembro de una unión que no es el primero */
} NatCampo;

typedef struct {
    const char *nombre;
    int tam;
    const NatCampo *campos;
    int num;
    int es_union;
} NatTipo;

typedef struct {
    const char *nombre;
    const void *dir;
    int base, sub, apunta;
    int cuenta; /* elementos (1 si no es tabla) */
    int d2;
    int tam; /* de un elemento */
} NatGlobal;

typedef struct {
    const char *nombre;
    void *fn;
    const char *donde; /* archivo:línea en el decomp (y " static") */
    const char *firma; /* "ret arg:tipo ...": v, s8..u64, f32, f64, p, p.Estructura, fp, r.Estructura.tam */
} NatFnUnidad;

typedef struct {
    const NatFnUnidad *fns;
    const char *unidad;
} NatUnidad;

typedef struct {
    const char *nombre;
    unsigned int dir;
} NatSimbolo;

#endif /* NATIVO_GEN_H */
