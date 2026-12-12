/*
 * Manejadores propios de UBSan (modo NATIVO_MODO=ubsan, tools/nativo/UBSAN.md): clang no trae para
 * i686-pc-windows-msvc la biblioteca de UBSan, y no hace falta. Con -fsanitize-recover=all el código instrumentado
 * llama a __ubsan_handle_<caso>(datos, ...) y sigue; cada manejador pasa al arnés (src/ubsan.rs) el caso, el sitio
 * (archivo, línea, columna: lo primero de `datos`) y un valor que ayuda a clasificarlo. En los otros modos no se
 * llaman nunca.
 */

typedef struct {
    const char *archivo;
    unsigned int linea;
    unsigned int columna;
} SitioUb;

typedef struct {
    SitioUb sitio;
    void *tipo;
    unsigned char log_alineacion;
    unsigned char clase;
} DesajusteUb;

extern void nat_ubsan(const char *caso, const char *archivo, unsigned int linea, unsigned int col, unsigned int valor);

#define SITIO(d) ((const SitioUb *) (d))
#define MANEJADOR(nombre)                                                                                              \
    void __ubsan_handle_##nombre(void *datos, ...) {                                                                   \
        nat_ubsan(#nombre, SITIO(datos)->archivo, SITIO(datos)->linea, SITIO(datos)->columna, 0);                      \
    }

/* Puntero nulo, mal alineado o a un objeto más pequeño que el acceso (object-size): el valor es el puntero. */
void __ubsan_handle_type_mismatch_v1(void *datos, unsigned int ptr) {
    const DesajusteUb *d = (const DesajusteUb *) datos;

    unsigned int alin = 1u << d->log_alineacion;
    const char *caso = ptr == 0                       ? "type_mismatch_null"
                       : d->log_alineacion && (ptr & (alin - 1)) ? "type_mismatch_alineacion"
                                                                 : "type_mismatch_tamano";

    nat_ubsan(caso, d->sitio.archivo, d->sitio.linea, d->sitio.columna, ptr);
}

MANEJADOR(add_overflow)
MANEJADOR(sub_overflow)
MANEJADOR(mul_overflow)
MANEJADOR(negate_overflow)
MANEJADOR(divrem_overflow)
MANEJADOR(shift_out_of_bounds)
MANEJADOR(out_of_bounds)
MANEJADOR(alignment_assumption)
MANEJADOR(builtin_unreachable)
MANEJADOR(missing_return)
MANEJADOR(vla_bound_not_positive)
MANEJADOR(float_cast_overflow)
MANEJADOR(load_invalid_value)
MANEJADOR(invalid_builtin)
MANEJADOR(function_type_mismatch)
MANEJADOR(implicit_conversion)
MANEJADOR(nonnull_arg)
MANEJADOR(nonnull_return_v1)
MANEJADOR(nullability_arg)
MANEJADOR(nullability_return_v1)
MANEJADOR(pointer_overflow)
