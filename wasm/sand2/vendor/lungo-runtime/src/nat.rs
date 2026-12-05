//! Natural numbers, ported from `lean.h` and the `Nat` section of `runtime/object.cpp`.
//!
//! A `Nat` is a 63-bit tagged scalar when it is at most [`LEAN_MAX_SMALL_NAT`] (`2^63 - 1`) and a
//! big-number (MPZ) object otherwise. Values up to `i128::MAX` use an inline `MPZ_KIND_I128`
//! object with no secondary heap allocation. Every function returns canonical values: results
//! that fit the small range are always scalars.

use crate::object::*;
use num_bigint::{BigInt, BigUint, Sign};
use num_integer::Integer;
use num_traits::{ToPrimitive, Zero};
use std::cmp::Ordering as CmpOrdering;

/// Converts a `u64` to a canonical `Nat`.
#[inline(always)]
pub fn nat_from_u64(n: u64) -> Obj {
    if n <= LEAN_MAX_SMALL_NAT { lean_box_u64(n) } else { alloc_mpz_i128(n as i128) }
}

/// Converts a `u128` to a canonical `Nat`.
#[inline(always)]
pub fn nat_from_u128(n: u128) -> Obj {
    if n <= LEAN_MAX_SMALL_NAT as u128 {
        lean_box_u64(n as u64)
    } else if n <= i128::MAX as u128 {
        alloc_mpz_i128(n as i128)
    } else {
        alloc_mpz(BigInt::from(n))
    }
}

/// Converts a non-negative big integer to a canonical `Nat`.
#[inline]
pub fn nat_from_bigint(v: BigInt) -> Obj {
    if v.sign() == Sign::Minus {
        lean_internal_panic("negative value converted to Nat");
    }
    match v.to_u64() {
        Some(n) if n <= LEAN_MAX_SMALL_NAT => lean_box_u64(n),
        _ => alloc_mpz(v),
    }
}

/// Converts an arbitrary-precision natural number to a canonical `Nat`.
#[inline]
pub fn nat_from_biguint(v: BigUint) -> Obj {
    nat_from_bigint(BigInt::from(v))
}

/// The value of the `Nat` `o` (borrowed).
pub unsafe fn nat_to_bigint(o: Obj) -> BigInt {
    if o.is_scalar() { BigInt::from(lean_unbox_u64(o)) } else { unsafe { mpz_to_bigint(o) } }
}

/// The value of the `Nat` `o` (borrowed).
pub unsafe fn nat_to_biguint(o: Obj) -> BigUint {
    unsafe { nat_to_bigint(o).to_biguint().unwrap_or_else(|| lean_internal_panic("Nat object holds a negative value")) }
}

#[inline(always)]
unsafe fn nat_as_u128(o: Obj) -> Option<u128> {
    if o.is_scalar() {
        Some(lean_unbox_u64(o) as u128)
    } else {
        unsafe { mpz_as_i128(o).map(|v| v as u128) }
    }
}

#[inline(always)]
pub fn lean_usize_to_nat(n: usize) -> Obj {
    nat_from_u64(n as u64)
}

#[inline(always)]
pub fn lean_unsigned_to_nat(n: u32) -> Obj {
    lean_box_u64(n as u64)
}

#[inline(always)]
pub fn lean_uint64_to_nat(n: u64) -> Obj {
    nat_from_u64(n)
}

/// Parses a decimal numeral (as produced for Lean `Nat` literals) into a canonical `Nat`.
pub fn lean_cstr_to_nat(s: &str) -> Obj {
    if let Ok(n) = s.parse::<u128>() {
        return nat_from_u128(n);
    }
    let v: BigUint = s.parse().unwrap_or_else(|_| lean_internal_panic(&format!("invalid Nat literal {s:?}")));
    nat_from_biguint(v)
}

/// `n + 1` for a borrowed `Nat`.
#[inline]
pub unsafe fn lean_nat_succ(a: Obj) -> Obj {
    if a.is_scalar() {
        nat_from_u64(lean_unbox_u64(a) + 1)
    } else if let Some(v) = unsafe { mpz_as_i128(a) }
        && let Some(next) = (v as u128).checked_add(1)
    {
        nat_from_u128(next)
    } else {
        unsafe { nat_from_bigint(mpz_to_bigint(a) + 1u32) }
    }
}

#[inline]
unsafe fn big(o: Obj) -> BigInt {
    unsafe { nat_to_bigint(o) }
}

/// Converts a borrowed `Nat` to an exponent that must fit in 32 bits, as the C runtime does.
unsafe fn small_exponent(a: Obj, what: &str) -> u32 {
    if !a.is_scalar() || lean_unbox_u64(a) > u32::MAX as u64 {
        lean_internal_panic(&format!("{what} exponent is too big"));
    }
    lean_unbox_u64(a) as u32
}

/// `⌊log₂ v⌋`, or zero when `v` is zero, as GMP's `mpz_sizeinbase(v, 2) - 1`.
fn big_log2(v: &BigInt) -> u64 {
    if v.sign() != Sign::Plus { 0 } else { v.bits() - 1 }
}

/// Exact `(x / d, x % d)` for `x: u128` and `d: u64` with `1 <= d <= u32::MAX` using 2-3 native
/// 64-bit divisions instead of 128-bit software division (`u128_div_rem`).
#[inline(always)]
fn div_rem_u128_by_u32(x: u128, d: u64) -> (u128, u64) {
    let hi = (x >> 64) as u64;
    let lo = x as u64;
    let (q_hi, r1) = if hi < d { (0u64, hi) } else { (hi / d, hi % d) };
    let mid = (r1 << 32) | (lo >> 32);
    let q_mid = mid / d;
    let r2 = mid % d;
    let bot = (r2 << 32) | (lo & 0xFFFF_FFFF);
    let q_bot = bot / d;
    let rem = bot % d;
    let q = ((q_hi as u128) << 64) | ((q_mid as u128) << 32) | (q_bot as u128);
    (q, rem)
}

/// Exact `(q, r)` for `(hi * 2^64 + lo) / d` where `hi < d` and `d > u32::MAX` (Hacker's Delight
/// `divlu`: 2 native 64-bit divisions using 32-bit half-limbs).
#[inline(always)]
fn div_rem_u128_by_u64_small_hi(hi: u64, lo: u64, d: u64) -> (u64, u64) {
    const B: u64 = 1u64 << 32;
    const MASK: u64 = 0xFFFF_FFFF;
    let s = d.leading_zeros();
    let dn = d << s;
    let dn1 = dn >> 32;
    let dn0 = dn & MASK;
    let un32 = if s == 0 { hi } else { (hi << s) | (lo >> (64 - s)) };
    let un10 = lo << s;
    let un1 = un10 >> 32;
    let un0 = un10 & MASK;

    let mut q1 = un32 / dn1;
    let mut rhat = un32 - q1 * dn1;
    while q1 >= B || q1 * dn0 > (rhat << 32) + un1 {
        q1 -= 1;
        rhat += dn1;
        if rhat >= B {
            break;
        }
    }
    let un21 = un32.wrapping_mul(B).wrapping_add(un1).wrapping_sub(q1.wrapping_mul(dn));

    let mut q0 = un21 / dn1;
    let mut rhat = un21 - q0 * dn1;
    while q0 >= B || q0 * dn0 > (rhat << 32) + un0 {
        q0 -= 1;
        rhat += dn1;
        if rhat >= B {
            break;
        }
    }
    let rem = un21.wrapping_mul(B).wrapping_add(un0).wrapping_sub(q0.wrapping_mul(dn)) >> s;
    ((q1 << 32) | q0, rem)
}

/// Exact `(x / y, x % y)` for non-zero `y`, exploiting native 64-bit division for ALL `y <= u64::MAX`.
#[inline(always)]
pub(crate) fn div_rem_u128_fast(x: u128, y: u128) -> (u128, u128) {
    if x <= u64::MAX as u128 {
        if y <= u64::MAX as u128 {
            let (a, b) = (x as u64, y as u64);
            return ((a / b) as u128, (a % b) as u128);
        }
        return (0, x);
    }
    if y <= u64::MAX as u128 {
        let d = y as u64;
        if d <= u32::MAX as u64 {
            let (q, r) = div_rem_u128_by_u32(x, d);
            return (q, r as u128);
        }
        let hi = (x >> 64) as u64;
        let lo = x as u64;
        let (q_hi, rem_hi) = if hi < d { (0u64, hi) } else { (hi / d, hi % d) };
        let (q_lo, rem) = div_rem_u128_by_u64_small_hi(rem_hi, lo, d);
        return (((q_hi as u128) << 64) | (q_lo as u128), rem as u128);
    }
    (x / y, x % y)
}

#[inline(never)]
unsafe fn nat_add_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if a1 == lean_box_u64(0) {
            lean_inc_ref(a2);
            return a2;
        }
        if a2 == lean_box_u64(0) {
            lean_inc_ref(a1);
            return a1;
        }
        if let (Some(x), Some(y)) = (nat_as_u128(a1), nat_as_u128(a2))
            && let Some(sum) = x.checked_add(y)
        {
            return nat_from_u128(sum);
        }
        nat_from_bigint(big(a1) + big(a2))
    }
}

#[inline(never)]
unsafe fn nat_sub_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if a1.is_scalar() {
            return lean_box_u64(0);
        }
        if a2 == lean_box_u64(0) {
            lean_inc_ref(a1);
            return a1;
        }
        if let (Some(x), Some(y)) = (nat_as_u128(a1), nat_as_u128(a2)) {
            return nat_from_u128(x.saturating_sub(y));
        }
        let (b1, b2) = (big(a1), big(a2));
        if b1 < b2 { lean_box_u64(0) } else { nat_from_bigint(b1 - b2) }
    }
}

#[inline(never)]
fn nat_mul_scalar_wide(n1: u64, n2: u64) -> Obj {
    if n1 == 0 || n2 == 0 {
        return lean_box_u64(0);
    }
    if (n1 | n2) <= u32::MAX as u64 {
        return nat_from_u64(n1 * n2);
    }
    let prod = (n1 as u128) * (n2 as u128);
    if prod <= LEAN_MAX_SMALL_NAT as u128 {
        lean_box_u64(prod as u64)
    } else {
        alloc_mpz_i128(prod as i128)
    }
}

#[inline(never)]
unsafe fn nat_mul_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if a1 == lean_box_u64(0) || a2 == lean_box_u64(0) {
            return lean_box_u64(0);
        }
        if a1 == lean_box_u64(1) {
            lean_inc_ref(a2);
            return a2;
        }
        if a2 == lean_box_u64(1) {
            lean_inc_ref(a1);
            return a1;
        }
        if let (Some(x), Some(y)) = (nat_as_u128(a1), nat_as_u128(a2))
            && let Some(prod) = x.checked_mul(y)
        {
            return nat_from_u128(prod);
        }
        nat_from_bigint(big(a1) * big(a2))
    }
}

#[inline(never)]
unsafe fn nat_div_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if a1.is_scalar() || a2 == lean_box_u64(0) {
            return lean_box_u64(0);
        }
        if a2 == lean_box_u64(1) {
            lean_inc_ref(a1);
            return a1;
        }
        if let (Some(x), Some(y)) = (nat_as_u128(a1), nat_as_u128(a2)) {
            return nat_from_u128(div_rem_u128_fast(x, y).0);
        }
        let b2 = big(a2);
        if b2.is_zero() { lean_box_u64(0) } else { nat_from_bigint(big(a1) / b2) }
    }
}

#[inline(never)]
unsafe fn nat_mod_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if a1.is_scalar() {
            return a1;
        }
        if a2 == lean_box_u64(0) {
            lean_inc_ref(a1);
            return a1;
        }
        if a2 == lean_box_u64(1) {
            return lean_box_u64(0);
        }
        if let (Some(x), Some(y)) = (nat_as_u128(a1), nat_as_u128(a2)) {
            return nat_from_u128(div_rem_u128_fast(x, y).1);
        }
        let b2 = big(a2);
        if b2.is_zero() {
            lean_inc(a1);
            a1
        } else {
            nat_from_bigint(big(a1) % b2)
        }
    }
}

#[inline(never)]
unsafe fn nat_land_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if let (Some(x), Some(y)) = (nat_as_u128(a1), nat_as_u128(a2)) {
            return nat_from_u128(x & y);
        }
        nat_from_bigint(big(a1) & big(a2))
    }
}

#[inline(never)]
unsafe fn nat_lor_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if let (Some(x), Some(y)) = (nat_as_u128(a1), nat_as_u128(a2)) {
            return nat_from_u128(x | y);
        }
        nat_from_bigint(big(a1) | big(a2))
    }
}

#[inline(never)]
unsafe fn nat_lxor_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if let (Some(x), Some(y)) = (nat_as_u128(a1), nat_as_u128(a2)) {
            return nat_from_u128(x ^ y);
        }
        nat_from_bigint(big(a1) ^ big(a2))
    }
}

#[inline(never)]
unsafe fn nat_shiftl_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if a1 == lean_box_u64(0) {
            return lean_box_u64(0);
        }
        let k = small_exponent(a2, "Nat.shiftl");
        if a1.is_scalar() && k < 64 {
            let n1 = lean_unbox_u64(a1) as u128;
            return nat_from_u128(n1 << k);
        }
        nat_from_bigint(big(a1) << k)
    }
}

#[inline(never)]
unsafe fn nat_shiftr_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if !a2.is_scalar() {
            return lean_box_u64(0);
        }
        let s = lean_unbox_u64(a2);
        if let Some(x) = nat_as_u128(a1) {
            return if s < 128 { nat_from_u128(x >> s) } else { lean_box_u64(0) };
        }
        let a = big(a1);
        if s > u32::MAX as u64 {
            if big_log2(&a) >= s {
                lean_internal_panic("Nat.shiftr exponent is too big");
            }
            return lean_box_u64(0);
        }
        nat_from_bigint(a >> (s as usize))
    }
}

#[inline(never)]
unsafe fn nat_gcd_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if let (Some(x), Some(y)) = (nat_as_u128(a1), nat_as_u128(a2)) {
            return nat_from_u128(x.gcd(&y));
        }
        nat_from_bigint(big(a1).gcd(&big(a2)))
    }
}

pub mod externs {
    use super::*;

    crate::lean_externs_inline_always! {
        fn lean_nat_add(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                nat_from_u64(lean_unbox_u64(a1) + lean_unbox_u64(a2))
            } else {
                nat_add_slow(a1, a2)
            }
        }

        fn lean_nat_sub(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                lean_box_u64(lean_unbox_u64(a1).saturating_sub(lean_unbox_u64(a2)))
            } else {
                nat_sub_slow(a1, a2)
            }
        }

        fn lean_nat_mul(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                let n1 = lean_unbox_u64(a1);
                let n2 = lean_unbox_u64(a2);
                if n1.leading_zeros() + n2.leading_zeros() >= 65 {
                    lean_box_u64(n1 * n2)
                } else {
                    nat_mul_scalar_wide(n1, n2)
                }
            } else {
                nat_mul_slow(a1, a2)
            }
        }

        fn lean_nat_div(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                let n2 = lean_unbox_u64(a2);
                lean_box_u64(if n2 == 0 { 0 } else { lean_unbox_u64(a1) / n2 })
            } else {
                nat_div_slow(a1, a2)
            }
        }

        fn lean_nat_div_exact(a1: b_obj, a2: b_obj) -> obj {
            // `Nat.divExact` assumes `a2 ∣ a1`; truncating division computes the exact quotient.
            lean_nat_div(a1, a2)
        }

        fn lean_nat_mod(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                let (n1, n2) = (lean_unbox_u64(a1), lean_unbox_u64(a2));
                if n2 == 0 { a1 } else { lean_box_u64(n1 % n2) }
            } else {
                nat_mod_slow(a1, a2)
            }
        }

        fn lean_nat_dec_eq(a1: b_obj, a2: b_obj) -> u8 {
            if a1 == a2 {
                1
            } else if a1.is_scalar() || a2.is_scalar() {
                // Canonical representation: a scalar never equals a big number.
                0
            } else {
                mpz_eq(a1, a2) as u8
            }
        }

        fn lean_nat_dec_le(a1: b_obj, a2: b_obj) -> u8 {
            if a1.is_scalar() && a2.is_scalar() {
                (a1.raw_bits() <= a2.raw_bits()) as u8
            } else if a1.is_scalar() {
                1
            } else if a2.is_scalar() {
                0
            } else {
                (mpz_cmp(a1, a2) != CmpOrdering::Greater) as u8
            }
        }

        fn lean_nat_dec_lt(a1: b_obj, a2: b_obj) -> u8 {
            if a1.is_scalar() && a2.is_scalar() {
                (a1.raw_bits() < a2.raw_bits()) as u8
            } else if a1.is_scalar() {
                1
            } else if a2.is_scalar() {
                0
            } else {
                (mpz_cmp(a1, a2) == CmpOrdering::Less) as u8
            }
        }

        fn lean_nat_land(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                lean_box_u64(lean_unbox_u64(a1) & lean_unbox_u64(a2))
            } else {
                nat_land_slow(a1, a2)
            }
        }

        fn lean_nat_lor(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                lean_box_u64(lean_unbox_u64(a1) | lean_unbox_u64(a2))
            } else {
                nat_lor_slow(a1, a2)
            }
        }

        fn lean_nat_lxor(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                lean_box_u64(lean_unbox_u64(a1) ^ lean_unbox_u64(a2))
            } else {
                nat_lxor_slow(a1, a2)
            }
        }

        fn lean_nat_shiftl(a1: b_obj, a2: b_obj) -> obj {
            nat_shiftl_slow(a1, a2)
        }

        fn lean_nat_shiftr(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                let (s1, s2) = (lean_unbox_u64(a1), lean_unbox_u64(a2));
                lean_box_u64(if s2 < 64 { s1 >> s2 } else { 0 })
            } else {
                nat_shiftr_slow(a1, a2)
            }
        }

        fn lean_nat_pow(a1: b_obj, a2: b_obj) -> obj {
            let k = small_exponent(a2, "Nat.pow");
            nat_from_bigint(num_traits::pow::Pow::pow(big(a1), k))
        }

        fn lean_nat_gcd(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                lean_box_u64(lean_unbox_u64(a1).gcd(&lean_unbox_u64(a2)))
            } else {
                nat_gcd_slow(a1, a2)
            }
        }

        fn lean_nat_log2(a: b_obj) -> obj {
            if a.is_scalar() {
                let n = lean_unbox_u64(a);
                lean_box_u64(if n == 0 { 0 } else { (63 - n.leading_zeros()) as u64 })
            } else {
                lean_box_u64(mpz_log2(a))
            }
        }

        fn lean_nat_pred(a: b_obj) -> obj {
            lean_nat_sub(a, lean_box_u64(1))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::externs::*;
    use super::*;

    fn nat(s: &str) -> Obj {
        lean_cstr_to_nat(s)
    }

    fn show(o: Obj) -> String {
        unsafe { nat_to_biguint(o).to_string() }
    }

    const MAX_SMALL: &str = "9223372036854775807";
    const MAX_SMALL_PLUS_1: &str = "9223372036854775808";

    /// TEST0192: small big boundary is canonical
    #[test]
    fn test0192_small_big_boundary_is_canonical() {
        assert!(nat(MAX_SMALL).is_scalar());
        assert!(!nat(MAX_SMALL_PLUS_1).is_scalar());
        unsafe {
            let s = lean_nat_add(nat(MAX_SMALL), lean_box(1));
            assert!(!s.is_scalar());
            assert_eq!(show(s), MAX_SMALL_PLUS_1);
            let d = lean_nat_sub(s, lean_box(1));
            assert!(d.is_scalar(), "a big result in the small range must become a scalar");
            assert_eq!(show(d), MAX_SMALL);
            assert_eq!(lean_nat_dec_eq(s, nat(MAX_SMALL_PLUS_1)), 1);
            assert_eq!(lean_nat_dec_lt(nat(MAX_SMALL), s), 1);
        }
    }

    /// TEST0193: arithmetic matches lean
    #[test]
    fn test0193_arithmetic_matches_lean() {
        // Expected values computed with Lean 4.34.1 (`#eval`).
        unsafe {
            assert_eq!(show(lean_nat_sub(lean_box(3), lean_box(5))), "0");
            assert_eq!(show(lean_nat_div(lean_box(7), lean_box(0))), "0");
            assert_eq!(show(lean_nat_mod(lean_box(7), lean_box(0))), "7");
            assert_eq!(show(lean_nat_mod(nat("100000000000000000000"), lean_box(0))), "100000000000000000000");
            assert_eq!(show(lean_nat_div(nat("100000000000000000000"), lean_box(0))), "0");
            assert_eq!(show(lean_nat_mul(nat("4294967296"), nat("4294967296"))), "18446744073709551616");
            assert_eq!(show(lean_nat_pow(lean_box(2), lean_box(100))), "1267650600228229401496703205376");
            assert_eq!(show(lean_nat_shiftl(lean_box(1), lean_box(70))), "1180591620717411303424");
            assert_eq!(show(lean_nat_shiftr(nat("1180591620717411303424"), lean_box(69))), "2");
            assert_eq!(show(lean_nat_shiftr(lean_box(5), lean_box(200))), "0");
            assert_eq!(show(lean_nat_log2(lean_box(0))), "0");
            assert_eq!(show(lean_nat_log2(nat("1180591620717411303424"))), "70");
            assert_eq!(show(lean_nat_gcd(nat("18446744073709551616"), lean_box(12))), "4");
            assert_eq!(show(lean_nat_lxor(nat("18446744073709551615"), lean_box(1))), "18446744073709551614");
            assert_eq!(show(lean_nat_land(nat("18446744073709551617"), lean_box(3))), "1");
            assert_eq!(show(lean_nat_pred(lean_box(0))), "0");
        }
    }
}
