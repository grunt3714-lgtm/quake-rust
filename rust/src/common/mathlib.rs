//! Port of ref/mathlib.c: the vector and angle math.
//!
//! The C original compiled with the pinned flags is the specification,
//! and the parity check compares every output bit for bit, so the port
//! must reproduce not just the formulas but the float evaluation order
//! and the sharp edges documented on each function below.
//!
//! Rules that apply to every function here:
//! - float arithmetic is IEEE single precision; keep the C expression's
//!   order of operations exactly (no reassociation, no fused multiply-
//!   add, no "simplifications" of the C's explicit -1 multiplies);
//! - where the C computes in `double` (the sin/cos inputs, the
//!   FloorDivMod and Invert24To16 arithmetic, the anglemod multiply,
//!   DEG2RAD), compute in `f64` and round to `f32` only where the C
//!   rounds (assignment into a float);
//! - `f32::sin`/`f32::cos`/`f32::sqrt` and the `f64` transcendental
//!   calls resolve to the same libm the reference binary uses on the
//!   pinned platform (verified bit-identical, including sqrt's special
//!   cases and sincos-vs-separate-sin/cos), so they match; do not
//!   substitute polynomials.

/// Project `p` onto the plane with the given `normal`.
///
/// C, exactly:
/// ```c
/// inv_denom = 1.0F / DotProduct( normal, normal );
/// d = DotProduct( normal, p ) * inv_denom;
/// n[0] = normal[0] * inv_denom;
/// n[1] = normal[1] * inv_denom;
/// n[2] = normal[2] * inv_denom;
/// dst[0] = p[0] - d * n[0];
/// dst[1] = p[1] - d * n[1];
/// dst[2] = p[2] - d * n[2];
/// ```
/// DotProduct sums left to right; all arithmetic is f32 (note the
/// `1.0F /` is a float division, and `d * n[i]` is a separate multiply
/// from the subtract).
pub fn project_point_on_plane(p: &[f32; 3], normal: &[f32; 3]) -> [f32; 3] {
    todo!()
}

/// The unit vector perpendicular to `src`.
///
/// C, exactly: find `pos`, the axis with the smallest |component| of
/// `src` -- loop i = 0..3, `if (fabs(src[i]) < minelem) { pos = i;
/// minelem = fabs(src[i]); }` with `minelem` starting at 1.0F (strict
/// `<`, so ties keep the earlier axis, and NaN components never win
/// the comparison); `tempvec = (0,0,0)` with `tempvec[pos] = 1.0F`;
/// then ProjectPointOnPlane(dst, tempvec, src) and VectorNormalize(dst)
/// (the normalize result is discarded; dst is modified in place).
/// Returns dst.
pub fn perpendicular_vector(src: &[f32; 3]) -> [f32; 3] {
    todo!()
}

/// Rotate `point` around the axis `dir` by `degrees`.
///
/// C, exactly (mirror it line by line -- the matrix bookkeeping is the
/// whole function):
/// - `vf = dir` (a copy; `dir` itself is never modified);
/// - `PerpendicularVector(vr, dir)`;
/// - `CrossProduct(vr, vf, vup)`;
/// - build `m` column-wise: column 0 = vr (`m[0][0]=vr[0]`,
///   `m[1][0]=vr[1]`, `m[2][0]=vr[2]`), column 1 = vup, column 2 = vf;
/// - `im` = copy of `m`, then transpose it reading from `m`:
///   `im[0][1]=m[1][0]; im[0][2]=m[2][0]; im[1][0]=m[0][1];
///   im[1][2]=m[2][1]; im[2][0]=m[0][2]; im[2][1]=m[1][2];`
///   (the diagonal stays);
/// - `zrot` = zeros with `zrot[0][0]=zrot[1][1]=zrot[2][2]=1.0F`, then
///   `zrot[0][0]=cos(DEG2RAD(degrees)); zrot[0][1]=sin(DEG2RAD(degrees));
///   zrot[1][0]=-sin(DEG2RAD(degrees)); zrot[1][1]=cos(DEG2RAD(degrees));`
///   where `DEG2RAD(a)` is `(a * M_PI) / 180.0F` in DOUBLE (a promoted
///   to f64, M_PI the double 3.141592653589793..., division by exactly
///   180.0); cos/sin are the f64 libm calls, rounded to f32 only when
///   stored into zrot;
/// - `tmpmat = R_ConcatRotations(m, zrot)`; `rot = R_ConcatRotations(tmpmat, im)`;
/// - `dst[i] = rot[i][0]*point[0] + rot[i][1]*point[1] + rot[i][2]*point[2]`
///   (left-to-right f32 adds).
pub fn rotate_point_around_vector(
    dir: &[f32; 3],
    point: &[f32; 3],
    degrees: f32,
) -> [f32; 3] {
    todo!()
}

/// Wrap an angle into [0, 360).
///
/// C, exactly: `a = (360.0/65536) * ((int)(a*(65536/360.0)) & 65535);`
/// -- `65536/360.0` and `360.0/65536` are DOUBLE constants (182.0444...
/// and 0.0054931640625); `a*(65536/360.0)` is double, the `(int)` cast
/// truncates toward zero (the generator keeps the product inside 32
/// bits, so the cast is defined; NaN never reaches here), `& 65535`
/// operates on the two's-complement int, and the final multiply is
/// double, rounded to f32 on return.
pub fn anglemod(a: f32) -> f32 {
    todo!()
}

/// Which side(s) of a plane an AABB straddles.
///
/// C: `BoxOnPlaneSide(emins, emaxs, p)` -- a `switch (p->signbits)`
/// with eight explicit cases (0..7): each case writes `dist1` and
/// `dist2` as three products and two adds, choosing per axis between
/// `emins[i]` and `emaxs[i]` (the case table is the specification --
/// transcribe it case by case; the `#if 0` macro comment above it is
/// dead code describing an older version). Sums are left-to-right f32
/// adds. Then:
/// ```c
/// sides = 0;
/// if (dist1 >= p->dist)
///     sides = 1;
/// if (dist2 < p->dist)
///     sides |= 2;
/// ```
/// signbits 8..255 call BOPS_Error (Sys_Error) and are never generated.
pub fn box_on_plane_side(
    emins: &[f32; 3],
    emaxs: &[f32; 3],
    normal: &[f32; 3],
    dist: f32,
    signbits: u8,
) -> i32 {
    todo!()
}

/// Vectors for an entity angle: (forward, right, up).
///
/// C, exactly:
/// ```c
/// angle = angles[YAW] * (M_PI*2 / 360);   // double product, stored in a FLOAT local
/// sy = sin(angle);  cy = cos(angle);      // f64 sin/cos of the float, rounded to float
/// angle = angles[PITCH] * (M_PI*2 / 360);
/// sp = sin(angle);  cp = cos(angle);
/// angle = angles[ROLL] * (M_PI*2 / 360);
/// sr = sin(angle);  cr = cos(angle);
/// forward[0] = cp*cy;         forward[1] = cp*sy;         forward[2] = -sp;
/// right[0] = (-1*sr*sp*cy) + (-1*cr*(-sy));
/// right[1] = (-1*sr*sp*sy) + (-1*cr*cy);
/// right[2] = -1*sr*cp;
/// up[0] = (cr*sp*cy) + (-sr*(-sy));
/// up[1] = (cr*sp*sy) + (-sr*cy);
/// up[2] = cr*cp;
/// ```
/// YAW/PITCH/ROLL are PITCH=0, YAW=1, ROLL=2 (quakedef.h): the yaw
/// pair reads angles[1], the pitch pair angles[0], the roll pair
/// angles[2]. The `(M_PI*2 / 360)` constant is
/// the double (PI*2)/360 computed at compile time; the product with
/// the float angle is double and is ROUNDED TO FLOAT before sin/cos
/// (the C's `angle` local is a float). All the component arithmetic is
/// f32; mirror the `+-` expressions as written (keep the explicit -1
/// multiplies and unary minuses -- do not simplify).
pub fn angle_vectors(angles: &[f32; 3]) -> ([f32; 3], [f32; 3], [f32; 3]) {
    todo!()
}

/// 1 when the two vectors are component-wise equal, else 0.
///
/// C: `if (v1[i] != v2[i]) return 0;` -- `!=` on floats: NaN compares
/// unequal to everything (including itself), so a NaN component gives
/// 0; -0.0 == 0.0 gives 1. Rust f32 `!=` has the same semantics.
pub fn vector_compare(v1: &[f32; 3], v2: &[f32; 3]) -> i32 {
    todo!()
}

/// `vecc[i] = veca[i] + scale*vecb[i]` -- one f32 multiply then one
/// add per component (no FMA).
pub fn vector_ma(veca: &[f32; 3], scale: f32, vecb: &[f32; 3]) -> [f32; 3] {
    todo!()
}

/// Dot product: `v1[0]*v2[0] + v1[1]*v2[1] + v1[2]*v2[2]`, left-to-right
/// f32 adds (that is how the C compiles it without -ffast-math).
pub fn dot_product(v1: &[f32; 3], v2: &[f32; 3]) -> f32 {
    todo!()
}

/// `out[i] = veca[i] - vecb[i]` (f32).
pub fn vector_subtract(veca: &[f32; 3], vecb: &[f32; 3]) -> [f32; 3] {
    todo!()
}

/// `out[i] = veca[i] + vecb[i]` (f32).
pub fn vector_add(veca: &[f32; 3], vecb: &[f32; 3]) -> [f32; 3] {
    todo!()
}

/// `out = in` (component copy; bit-exact, so NaN payloads and both
/// zero signs carry over).
pub fn vector_copy(input: &[f32; 3]) -> [f32; 3] {
    todo!()
}

/// Cross product, in the C's exact component order:
/// `cross[0] = v1[1]*v2[2] - v1[2]*v2[1]`,
/// `cross[1] = v1[2]*v2[0] - v1[0]*v2[2]`,
/// `cross[2] = v1[0]*v2[1] - v1[1]*v2[0]` (f32).
pub fn cross_product(v1: &[f32; 3], v2: &[f32; 3]) -> [f32; 3] {
    todo!()
}

/// Length: `sqrt(v[0]*v[0] + v[1]*v[1] + v[2]*v[2])` -- sum the squares
/// left-to-right in f32, then square-root in f32. The C source says
/// `sqrt` but the reference binary computes it as single-precision
/// square root, which is bit-identical to glibc's sqrtf for every
/// input class (verified), so `f32::sqrt` matches.
pub fn length(v: &[f32; 3]) -> f32 {
    todo!()
}

/// Normalize `v`, returning (length, normalized vector).
///
/// C, exactly:
/// ```c
/// length = v[0]*v[0] + v[1]*v[1] + v[2]*v[2];   // left-to-right f32
/// length = sqrt(length);                        // f32 sqrt
/// if (length)                                   // truthy: only +-0.0 is falsy; NaN takes the divide path
/// {
///     ilength = 1/length;                       // float division (the 1 is an int converted to float)
///     v[0] *= ilength;  v[1] *= ilength;  v[2] *= ilength;
/// }
/// return length;                                // the ORIGINAL length
/// ```
pub fn vector_normalize(v: &[f32; 3]) -> (f32, [f32; 3]) {
    todo!()
}

/// Negate every component: `v[i] = -v[i]` (sign flip: -0.0 becomes
/// 0.0, NaN keeps its payload).
pub fn vector_inverse(v: &[f32; 3]) -> [f32; 3] {
    todo!()
}

/// `out[i] = in[i]*scale` (f32).
pub fn vector_scale(input: &[f32; 3], scale: f32) -> [f32; 3] {
    todo!()
}

/// Floor of log2: the index of the highest set bit.
///
/// C, exactly: `int answer = 0; while (val >>= 1) answer++; return
/// answer;` -- shift FIRST, then test; `>>` on i32 is an arithmetic
/// shift (same as C on this platform). Negative values loop forever in
/// the C (the shift never reaches 0) and are never generated.
pub fn q_log2(val: i32) -> i32 {
    todo!()
}

/// Matrix product of two 3x3 matrices: `out = in1 * in2`.
///
/// C, exactly: `out[i][j] = in1[i][0]*in2[0][j] + in1[i][1]*in2[1][j] +
/// in1[i][2]*in2[2][j]` -- left-to-right f32 adds. Row-major layout:
/// `m[i][j]` is 4*(3*i + j) bytes into the matrix arguments.
pub fn r_concat_rotations(in1: &[[f32; 3]; 3], in2: &[[f32; 3]; 3]) -> [[f32; 3]; 3] {
    todo!()
}

/// Matrix product of two 3x4 transforms: `out = in1 * in2`.
///
/// C, exactly: for j = 0..3 and each row i:
/// `out[i][j] = in1[i][0]*in2[0][j] + in1[i][1]*in2[1][j] + in1[i][2]*in2[2][j]`,
/// and for the last column (j = 3) a fourth term is added:
/// `... + in1[i][3]` -- left-to-right f32 adds, so the translation
/// column is ((t0 + t1) + t2) + in1[i][3]. Row-major layout:
/// `m[i][j]` is 4*(4*i + j) bytes.
pub fn r_concat_transforms(in1: &[[f32; 4]; 3], in2: &[[f32; 4]; 3]) -> [[f32; 4]; 3] {
    todo!()
}

/// Floor division and modulus of two doubles.
///
/// C, exactly:
/// ```c
/// if (numer >= 0.0) {
///     x = floor(numer / denom);
///     q = (int)x;
///     r = (int)floor(numer - (x * denom));
/// } else {
///     x = floor(-numer / denom);
///     q = -(int)x;
///     r = (int)floor(-numer - (x * denom));
///     if (r != 0) {
///         q--;
///         r = (int)denom - r;
///     }
/// }
/// ```
/// All arithmetic is f64 (`floor` is exact); the casts truncate toward
/// zero (the generator keeps quotients and remainders inside 32 bits);
/// `(int)denom` in the negative branch is the double converted to int.
/// Denominators <= 0 are a Sys_Error contract violation and never
/// generated.
pub fn floor_div_mod(numer: f64, denom: f64) -> (i32, i32) {
    todo!()
}

/// Greatest common divisor, Euclid with truncating remainder.
///
/// C, exactly: if `i1 > i2`: if `i2 == 0` return `i1`, else recurse
/// `(i2, i1 % i2)`; else: if `i1 == 0` return `i2`, else recurse
/// `(i1, i2 % i1)`. Rust `%` on i32 truncates toward zero like C, so
/// the recursion ports directly. Mixed signs can loop forever in the C
/// (e.g. GCD(-3, 2)) and are never generated.
pub fn greatest_common_divisor(i1: i32, i2: i32) -> i32 {
    todo!()
}

/// 24-bit lightmap value to 16-bit.
///
/// C, exactly:
/// ```c
/// if (val < 256)
///     return (0xFFFFFFFF);          // fixed16_t is int: that is -1
/// return (fixed16_t)(((double)0x10000 * (double)0x1000000 / (double)val) + 0.5);
/// ```
/// The two constants multiply exactly to 2^32 in f64; the division is
/// correctly-rounded f64; `+ 0.5` is f64; the cast truncates toward
/// zero (the result is inside 24 bits, so defined). `val < 256` is a
/// SIGNED comparison: negative values take the 0xFFFFFFFF branch.
pub fn invert24_to16(val: i32) -> i32 {
    todo!()
}