/*
 * Ganchos de -finstrument-functions (registro de llamadas y vectores, src/llamadas.rs) y el trampolín de vuelta de
 * los vectores. Este archivo es del arnés: se compila sin -finstrument-functions.
 *
 * Al entrar en una función del juego, su prólogo ya ha montado el marco (-fno-omit-frame-pointer): el ebp de la
 * función es el ebp guardado por este gancho (__builtin_frame_address(1)); en marco[1] está su dirección de vuelta y
 * desde marco[2], sus argumentos (cdecl). Para ver lo que devuelve, el arnés cambia marco[1] por nat_trampolin, que
 * llama a nat_vuelta con eax y edx y salta a la dirección de vuelta original que esta le da.
 */

extern void nat_entra(void *fn, void *sitio, unsigned int *marco);
extern unsigned int nat_vuelta(unsigned int eax, unsigned int edx);

void __cyg_profile_func_enter(void *fn, void *sitio) {
    nat_entra(fn, sitio, (unsigned int *) __builtin_frame_address(1));
}

void __cyg_profile_func_exit(void *fn, void *sitio) {
    (void) fn;
    (void) sitio;
}

__attribute__((naked)) void nat_trampolin(void) {
    __asm__ volatile(
        "pushl %eax\n\t"
        "pushl %edx\n\t"
        "pushl %edx\n\t"
        "pushl %eax\n\t"
        "calll _nat_vuelta\n\t"
        "addl $8, %esp\n\t"
        "movl %eax, %ecx\n\t"
        "popl %edx\n\t"
        "popl %eax\n\t"
        "jmpl *%ecx\n\t");
}
