#ifndef NATIVO_GTE_H
#define NATIVO_GTE_H

/*
 * Las macros gte_* del decomp (include/gte.h) como llamadas al GTE en software del arnés (src/gte.rs).
 *
 * En el decomp cada macro es una sentencia `__asm__` con instrucciones fijas de MIPS: mtc2/ctc2 (a un registro de
 * datos o de control), mfc2/cfc2 (desde ellos), lwc2/swc2 (memoria <-> registro de datos), lw/lh/lhu a un registro
 * temporal y `cop2 0x...` (una orden). Aquí cada instrucción es una llamada, en el mismo orden:
 *   mtc2 r, $n   -> nat_gte_mtc2(n, r)        mfc2 r, $n -> r = nat_gte_mfc2(n)
 *   ctc2 r, $n   -> nat_gte_ctc2(n, r)        cfc2 r, $n -> r = nat_gte_cfc2(n)
 *   lwc2 $n, o(p) -> nat_gte_mtc2(n, LW(p,o)) swc2 $n, o(p) -> SW(p,o) = nat_gte_mfc2(n)
 *   cop2 imm     -> nat_gte_cop2(imm)
 * Los `nop` de espera no hacen falta: el GTE en software no tiene latencia.
 */

typedef struct {
    s16 m[3][3];
    s32 t[3];
} MATRIX;

typedef struct {
    s32 vx;
    s32 vy;
    s32 vz;
    s32 pad;
} VECTOR;

typedef struct {
    s16 vx;
    s16 vy;
    s16 vz;
    s16 pad;
} SVECTOR;

typedef struct {
    u8 r;
    u8 g;
    u8 b;
    u8 cd;
} CVECTOR;

#define GTE_FLAG_ERROR 0x80000000
#define GTE_FLAG_IR1   0x1000000
#define GTE_FLAG_IR2   0x800000
#define GTE_FLAG_IR3   0x400000
#define GTE_FLAG_SZ    0x40000
#define GTE_FLAG_DIV   0x20000
#define GTE_FLAG_SX    0x4000
#define GTE_FLAG_SY    0x2000
#define GTE_FLAG_ANY   0x7FFD8000

void nat_gte_mtc2(u32 reg, u32 value);
u32 nat_gte_mfc2(u32 reg);
void nat_gte_ctc2(u32 reg, u32 value);
u32 nat_gte_cfc2(u32 reg);
void nat_gte_cop2(u32 op);

/* Memoria como la ve el asm: palabra, media palabra con y sin signo. */
#define NAT_W(p, o) (*(u32 *) ((u8 *) (p) + (o)))
#define NAT_H(p, o) (*(s16 *) ((u8 *) (p) + (o)))
#define NAT_HU(p, o) (*(u16 *) ((u8 *) (p) + (o)))

#define gte_SetRotMatrix(r0) do { \
    nat_gte_ctc2(0, NAT_W(r0, 0)); nat_gte_ctc2(1, NAT_W(r0, 4)); \
    nat_gte_ctc2(2, NAT_W(r0, 8)); nat_gte_ctc2(3, NAT_W(r0, 12)); nat_gte_ctc2(4, NAT_W(r0, 16)); } while (0)
#define gte_SetTransMatrix(r0) do { \
    nat_gte_ctc2(5, NAT_W(r0, 20)); nat_gte_ctc2(6, NAT_W(r0, 24)); nat_gte_ctc2(7, NAT_W(r0, 28)); } while (0)
#define gte_SetTransVector(r0) do { \
    nat_gte_ctc2(5, NAT_W(r0, 0)); nat_gte_ctc2(6, NAT_W(r0, 4)); nat_gte_ctc2(7, NAT_W(r0, 8)); } while (0)
#define gte_ldv0(r0) do { nat_gte_mtc2(0, NAT_W(r0, 0)); nat_gte_mtc2(1, NAT_W(r0, 4)); } while (0)
#define gte_rtv0() nat_gte_cop2(0x0486012)
#define gte_rt() nat_gte_cop2(0x0480012)
#define gte_stlvnl(r0) do { \
    NAT_W(r0, 0) = nat_gte_mfc2(25); NAT_W(r0, 4) = nat_gte_mfc2(26); NAT_W(r0, 8) = nat_gte_mfc2(27); } while (0)
#define gte_lddp(r0) nat_gte_mtc2(8, (u32) (r0))
#define gte_ldsv(r0) do { \
    nat_gte_mtc2(9, NAT_HU(r0, 0)); nat_gte_mtc2(10, NAT_HU(r0, 2)); nat_gte_mtc2(11, NAT_HU(r0, 4)); } while (0)
#define gte_gpf12() nat_gte_cop2(0x0198003D)
#define gte_stsv(r0) do { \
    u32 nat_a_ = nat_gte_mfc2(9), nat_b_ = nat_gte_mfc2(10), nat_c_ = nat_gte_mfc2(11); \
    NAT_HU(r0, 0) = (u16) nat_a_; NAT_HU(r0, 2) = (u16) nat_b_; NAT_HU(r0, 4) = (u16) nat_c_; } while (0)
#define gte_stsv_mac(r0) do { \
    u32 nat_a_ = nat_gte_mfc2(25), nat_b_ = nat_gte_mfc2(26), nat_c_ = nat_gte_mfc2(27); \
    NAT_HU(r0, 0) = (u16) nat_a_; NAT_HU(r0, 2) = (u16) nat_b_; NAT_HU(r0, 4) = (u16) nat_c_; } while (0)
#define gte_stflg(r0) (NAT_W(r0, 0) = nat_gte_cfc2(31))
#define gte_getflg(r0) ((r0) = nat_gte_cfc2(31))
#define gte_ldsxy3(r0, r1, r2) do { \
    nat_gte_mtc2(12, NAT_W(r0, 0)); nat_gte_mtc2(13, NAT_W(r1, 0)); nat_gte_mtc2(14, NAT_W(r2, 0)); } while (0)
#define gte_nclip() nat_gte_cop2(0x1400006)
#define gte_ldsz3(r0, r1, r2) do { \
    nat_gte_mtc2(17, (u32) (r0)); nat_gte_mtc2(18, (u32) (r1)); nat_gte_mtc2(19, (u32) (r2)); } while (0)
#define gte_ldsxy3_r(r0, r1, r2) do { \
    nat_gte_mtc2(12, (u32) (r0)); nat_gte_mtc2(14, (u32) (r2)); nat_gte_mtc2(13, (u32) (r1)); } while (0)
#define gte_avsz3() nat_gte_cop2(0x158002D)
#define gte_dpct() nat_gte_cop2(0x0F8002A)
#define gte_getotz(r0) ((r0) = nat_gte_mfc2(7))
#define gte_getmac0(r0) ((r0) = nat_gte_mfc2(24))
#define gte_stsxy3_gt3(r0) do { \
    NAT_W(r0, 8) = nat_gte_mfc2(12); NAT_W(r0, 0x14) = nat_gte_mfc2(13); NAT_W(r0, 0x20) = nat_gte_mfc2(14); } while (0)
#define gte_ldrgb3c(r0, r1, r2) do { \
    nat_gte_mtc2(20, NAT_W(r0, 0)); nat_gte_mtc2(21, NAT_W(r1, 0)); nat_gte_mtc2(22, NAT_W(r2, 0)); \
    nat_gte_mtc2(6, NAT_W(r2, 0)); } while (0)
#define gte_strgb3_gt3(r0) do { \
    NAT_W(r0, 4) = nat_gte_mfc2(20); NAT_W(r0, 0x10) = nat_gte_mfc2(21); NAT_W(r0, 0x1C) = nat_gte_mfc2(22); } while (0)
#define gte_stopz(r0) (NAT_W(r0, 0) = nat_gte_mfc2(24))
#define gte_stdp(r0) (NAT_W(r0, 0) = nat_gte_mfc2(8))
#define gte_stotz(r0) (NAT_W(r0, 0) = nat_gte_mfc2(7))
#define gte_ncct() nat_gte_cop2(0x118043F)
#define gte_strgb3(r0, r1, r2) do { \
    NAT_W(r0, 0) = nat_gte_mfc2(20); NAT_W(r1, 0) = nat_gte_mfc2(21); NAT_W(r2, 0) = nat_gte_mfc2(22); } while (0)
#define gte_ldrgb(r0) nat_gte_mtc2(6, NAT_W(r0, 0))
#define gte_stsxy3_m(r0, r1, r2) do { \
    *(u32 *) &(r0) = nat_gte_mfc2(12); *(u32 *) &(r1) = nat_gte_mfc2(13); *(u32 *) &(r2) = nat_gte_mfc2(14); } while (0)
#define gte_ldopv1SV(r0) do { \
    nat_gte_ctc2(0, (u32) (s32) NAT_H(r0, 0)); nat_gte_ctc2(2, (u32) (s32) NAT_H(r0, 2)); \
    nat_gte_ctc2(4, (u32) (s32) NAT_H(r0, 4)); } while (0)
#define gte_ldopv2SV(r0) do { \
    nat_gte_mtc2(9, (u32) (s32) NAT_H(r0, 0)); nat_gte_mtc2(10, (u32) (s32) NAT_H(r0, 2)); \
    nat_gte_mtc2(11, (u32) (s32) NAT_H(r0, 4)); } while (0)
#define gte_op12() nat_gte_cop2(0x178000C)
#define gte_rtps() nat_gte_cop2(0x0180001)
#define gte_stsxy(r0) (NAT_W(r0, 0) = nat_gte_mfc2(14))
#define gte_rtpt() nat_gte_cop2(0x0280030)
#define gte_stsxy3(r0, r1, r2) do { \
    NAT_W(r0, 0) = nat_gte_mfc2(12); NAT_W(r1, 0) = nat_gte_mfc2(13); NAT_W(r2, 0) = nat_gte_mfc2(14); } while (0)
#define gte_ldlvl(r0) do { \
    nat_gte_mtc2(9, NAT_W(r0, 0)); nat_gte_mtc2(10, NAT_W(r0, 4)); nat_gte_mtc2(11, NAT_W(r0, 8)); } while (0)
#define gte_sqr0() nat_gte_cop2(0x0A00428)
#define gte_ldsvrtrow0(r0) do { nat_gte_ctc2(0, NAT_W(r0, 0)); nat_gte_ctc2(1, NAT_W(r0, 4)); } while (0)
#define gte_rtir_sf0() nat_gte_cop2(0x041E012)
#define gte_ldv3(r0, r1, r2) do { \
    nat_gte_mtc2(0, NAT_W(r0, 0)); nat_gte_mtc2(1, NAT_W(r0, 4)); nat_gte_mtc2(2, NAT_W(r1, 0)); \
    nat_gte_mtc2(3, NAT_W(r1, 4)); nat_gte_mtc2(4, NAT_W(r2, 0)); nat_gte_mtc2(5, NAT_W(r2, 4)); } while (0)
#define gte_SetGeomScreen(r0) nat_gte_ctc2(26, (u32) (r0))
#define gte_stsz(r0) (NAT_W(r0, 0) = nat_gte_mfc2(19))
#define gte_ldir(a, b, c) do { \
    nat_gte_mtc2(9, (u32) (a)); nat_gte_mtc2(10, (u32) (b)); nat_gte_mtc2(11, (u32) (c)); } while (0)
#define gte_stmac(a, b, c) do { (a) = nat_gte_mfc2(25); (b) = nat_gte_mfc2(26); (c) = nat_gte_mfc2(27); } while (0)
#define gte_mfc2(r0, n) ((r0) = nat_gte_mfc2(n))
#define gte_nop() ((void) 0)
#define gte_rtv0_n() nat_gte_cop2(0x0486012)
#define gte_cfc2(r0, n) ((r0) = nat_gte_cfc2(n))
#define gte_ctc2(r0, n) nat_gte_ctc2(n, (u32) (r0))
#define gte_mfc2_nop(r0, n) ((r0) = nat_gte_mfc2(n))
#define gte_getflg_n(r0) ((r0) = nat_gte_cfc2(31))
#define gte_getsz3(a, b, c) do { (a) = nat_gte_mfc2(17); (b) = nat_gte_mfc2(18); (c) = nat_gte_mfc2(19); } while (0)
#define gte_stsxy3_at(r0, o0, o1, o2) do { \
    NAT_W(r0, o0) = nat_gte_mfc2(12); NAT_W(r0, o1) = nat_gte_mfc2(13); NAT_W(r0, o2) = nat_gte_mfc2(14); } while (0)
#define gte_sqr_r(a, b, c) do { \
    nat_gte_mtc2(9, (u32) (a)); nat_gte_mtc2(10, (u32) (b)); nat_gte_mtc2(11, (u32) (c)); \
    nat_gte_cop2(0x0A00428); } while (0)
#define gte_sqr_r2(a, b) do { \
    nat_gte_mtc2(9, (u32) (a)); nat_gte_mtc2(10, (u32) (a)); nat_gte_mtc2(11, (u32) (b)); \
    nat_gte_cop2(0x0A00428); } while (0)
#define gte_ldv0_r(xy, z) do { nat_gte_mtc2(0, (u32) (xy)); nat_gte_mtc2(1, (u32) (z)); } while (0)
#define gte_ldv0_xy(xy) do { nat_gte_mtc2(0, (u32) (xy)); nat_gte_mtc2(1, 0); } while (0)
#define gte_dotrow0(row, v) do { \
    nat_gte_ctc2(0, NAT_W(row, 0)); nat_gte_ctc2(1, NAT_W(row, 4)); \
    nat_gte_mtc2(9, NAT_HU(v, 0)); nat_gte_mtc2(10, NAT_HU(v, 2)); nat_gte_mtc2(11, NAT_HU(v, 4)); \
    nat_gte_cop2(0x041E012); } while (0)
#define gte_dotsv(v) do { \
    nat_gte_mtc2(9, NAT_HU(v, 0)); nat_gte_mtc2(10, NAT_HU(v, 2)); nat_gte_mtc2(11, NAT_HU(v, 4)); \
    nat_gte_cop2(0x041E012); } while (0)
#define gte_dotrows02(a, b, v) do { \
    nat_gte_ctc2(0, NAT_W(a, 0)); nat_gte_ctc2(1, NAT_W(a, 4)); \
    nat_gte_ctc2(3, NAT_W(b, 0)); nat_gte_ctc2(4, NAT_W(b, 4)); \
    nat_gte_mtc2(9, NAT_HU(v, 0)); nat_gte_mtc2(10, NAT_HU(v, 2)); nat_gte_mtc2(11, NAT_HU(v, 4)); \
    nat_gte_cop2(0x041E012); } while (0)
#define gte_ldsvrtrow2(r0) do { nat_gte_ctc2(3, NAT_W(r0, 0)); nat_gte_ctc2(4, NAT_W(r0, 4)); } while (0)
#define gte_SetBackColor(r, g, b) do { \
    nat_gte_ctc2(13, (u32) (r) << 4); nat_gte_ctc2(14, (u32) (g) << 4); nat_gte_ctc2(15, (u32) (b) << 4); } while (0)
#define gte_SetFarColor(r, g, b) do { \
    nat_gte_ctc2(21, (u32) (r) << 4); nat_gte_ctc2(22, (u32) (g) << 4); nat_gte_ctc2(23, (u32) (b) << 4); } while (0)
#define gte_ctc2_n(r0, n) nat_gte_ctc2(n, (u32) (r0))
#define gte_ctc2_2(r0, n, m) do { nat_gte_ctc2(n, (u32) (r0)); nat_gte_ctc2(m, (u32) (r0)); } while (0)
#define gte_lddp_n(r0) nat_gte_mtc2(8, (u32) (r0))

#endif /* NATIVO_GTE_H */
