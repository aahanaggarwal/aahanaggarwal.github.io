//! Integers, ported from `lean.h` and the `Int` section of `runtime/object.cpp`.
//!
//! An `Int` is a 63-bit signed tagged scalar when it lies in
//! `[LEAN_MIN_SMALL_INT, LEAN_MAX_SMALL_INT]` (`[-2^62, 2^62 - 1]`) and a big-number (MPZ) object
//! otherwise. Non-negative small integers use the exact bit pattern `((n as u64) << 1) | 1` as
//! `Nat`, so `Int.ofNat` / `Int.toNat` are zero-cost in `[0, 2^62 - 1]`. Negative small integers
//! have bit 63 set and decode via arithmetic right shift `(o.raw_bits() as i64) >> 1`.

use crate::nat::{div_rem_u128_fast, lean_nat_succ, nat_from_bigint, nat_from_u128};
use crate::object::*;
use num_bigint::{BigInt, Sign};
use num_integer::Integer;
use num_traits::{ToPrimitive, Zero};
use std::cmp::Ordering as CmpOrdering;

/// The value of an `Int` scalar as `i64` (exact for all 63-bit signed scalars).
#[inline(always)]
pub fn lean_scalar_to_int64(a: Obj) -> i64 {
    (a.raw_bits() as i64) >> 1
}

/// The value of an `Int` scalar truncated to C `int` (for small `i32` ranges).
#[inline(always)]
pub fn lean_scalar_to_int(a: Obj) -> i32 {
    lean_scalar_to_int64(a) as i32
}

#[inline(always)]
pub fn lean_int64_to_int(n: i64) -> Obj {
    if ((n << 1) >> 1) == n { lean_box_i64(n) } else { alloc_mpz_i128(n as i128) }
}

#[inline(always)]
pub fn lean_int_to_int(n: i32) -> Obj {
    lean_box_i64(n as i64)
}

/// Converts an `i128` to a canonical `Int`.
#[inline(always)]
pub fn int_from_i128(n: i128) -> Obj {
    if n >= LEAN_MIN_SMALL_INT as i128 && n <= LEAN_MAX_SMALL_INT as i128 {
        lean_box_i64(n as i64)
    } else {
        alloc_mpz_i128(n)
    }
}

/// Converts a big integer to a canonical `Int`.
#[inline]
pub fn int_from_bigint(v: BigInt) -> Obj {
    match v.to_i64() {
        Some(n) if ((n << 1) >> 1) == n => lean_box_i64(n),
        _ => alloc_mpz(v),
    }
}

/// The value of the `Int` `o` (borrowed).
pub unsafe fn int_to_bigint(o: Obj) -> BigInt {
    if o.is_scalar() { BigInt::from(lean_scalar_to_int64(o)) } else { unsafe { mpz_to_bigint(o) } }
}

#[inline(always)]
unsafe fn int_as_i128(o: Obj) -> Option<i128> {
    if o.is_scalar() { Some(lean_scalar_to_int64(o) as i128) } else { unsafe { mpz_as_i128(o) } }
}

/// Parses a decimal integer numeral into a canonical `Int`.
pub fn lean_cstr_to_int(s: &str) -> Obj {
    if let Ok(n) = s.parse::<i128>() {
        return int_from_i128(n);
    }
    let v: BigInt = s.parse().unwrap_or_else(|_| lean_internal_panic(&format!("invalid Int literal {s:?}")));
    int_from_bigint(v)
}

/// Converts an owned, non-negative big `Int` to a `Nat`.
pub unsafe fn lean_big_int_to_nat(a: Obj) -> Obj {
    unsafe {
        if mpz_is_negative(a) {
            lean_internal_panic("negative Int converted to Nat");
        }
        if let Some(v) = mpz_as_i128(a)
            && v <= LEAN_MAX_SMALL_NAT as i128
        {
            lean_dec_ref(a);
            return lean_box_u64(v as u64);
        }
        // Values >= 2^63 are already canonical big Nats; transfer ownership directly.
        a
    }
}

/// Converts an owned, non-negative `Int` to a `Nat`.
#[inline(always)]
pub unsafe fn lean_int_to_nat(a: Obj) -> Obj {
    if a.is_scalar() {
        if (a.raw_bits() as i64) < 0 {
            lean_internal_panic("negative Int converted to Nat");
        }
        a
    } else {
        unsafe { lean_big_int_to_nat(a) }
    }
}

#[inline]
unsafe fn big(o: Obj) -> BigInt {
    unsafe { int_to_bigint(o) }
}

fn tdiv(n: &BigInt, d: &BigInt) -> BigInt {
    n / d
}

fn tmod(n: &BigInt, d: &BigInt) -> BigInt {
    n % d
}

/// Euclidean-style division as `mpz::ediv`: truncate, then adjust when the remainder is negative.
fn ediv(n: &BigInt, d: &BigInt) -> BigInt {
    let (q, r) = n.div_rem(d);
    if r.sign() == Sign::Minus { if d.sign() == Sign::Plus { q - 1 } else { q + 1 } } else { q }
}

fn emod(n: &BigInt, d: &BigInt) -> BigInt {
    let r = n % d;
    if r.sign() == Sign::Minus { if d.sign() == Sign::Plus { r + d } else { r - d } } else { r }
}

/// Fast signed truncating `(q, r)` for `i128` using `div_rem_u128_fast` (returns `None` on overflow or `d == 0`).
#[inline(always)]
fn tdiv_rem_i128_fast(x: i128, y: i128) -> Option<(i128, i128)> {
    if y == 0 || (x == i128::MIN && y == -1) {
        return None;
    }
    let (uq, ur) = div_rem_u128_fast(x.unsigned_abs(), y.unsigned_abs());
    let q = if (x < 0) != (y < 0) { -(uq as i128) } else { uq as i128 };
    let r = if x < 0 { -(ur as i128) } else { ur as i128 };
    Some((q, r))
}

#[inline(never)]
unsafe fn int_add_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if a1 == lean_box_u64(0) {
            lean_inc_ref(a2);
            return a2;
        }
        if a2 == lean_box_u64(0) {
            lean_inc_ref(a1);
            return a1;
        }
        if let (Some(x), Some(y)) = (int_as_i128(a1), int_as_i128(a2))
            && let Some(r) = x.checked_add(y)
        {
            return int_from_i128(r);
        }
        int_from_bigint(big(a1) + big(a2))
    }
}

#[inline(never)]
unsafe fn int_sub_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if a2 == lean_box_u64(0) {
            lean_inc_ref(a1);
            return a1;
        }
        if let (Some(x), Some(y)) = (int_as_i128(a1), int_as_i128(a2))
            && let Some(r) = x.checked_sub(y)
        {
            return int_from_i128(r);
        }
        int_from_bigint(big(a1) - big(a2))
    }
}

#[inline(never)]
fn int_mul_scalar_wide(v1: i64, v2: i64) -> Obj {
    if v1 == 0 || v2 == 0 {
        return lean_box_u64(0);
    }
    int_from_i128((v1 as i128) * (v2 as i128))
}

#[inline(never)]
unsafe fn int_mul_slow(a1: Obj, a2: Obj) -> Obj {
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
        if let (Some(x), Some(y)) = (int_as_i128(a1), int_as_i128(a2))
            && let Some(r) = x.checked_mul(y)
        {
            return int_from_i128(r);
        }
        int_from_bigint(big(a1) * big(a2))
    }
}

#[inline(never)]
unsafe fn int_div_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if a1 == lean_box_u64(0) || a2 == lean_box_u64(0) {
            return lean_box_u64(0);
        }
        if a2 == lean_box_u64(1) {
            lean_inc_ref(a1);
            return a1;
        }
        if let (Some(x), Some(y)) = (int_as_i128(a1), int_as_i128(a2))
            && let Some((q, _)) = tdiv_rem_i128_fast(x, y)
        {
            return int_from_i128(q);
        }
        let d = big(a2);
        if d.is_zero() { lean_box_u64(0) } else { int_from_bigint(tdiv(&big(a1), &d)) }
    }
}

#[inline(never)]
unsafe fn int_mod_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if a2 == lean_box_u64(0) {
            lean_inc(a1);
            return a1;
        }
        if a1 == lean_box_u64(0) || a2 == lean_box_u64(1) {
            return lean_box_u64(0);
        }
        if let (Some(x), Some(y)) = (int_as_i128(a1), int_as_i128(a2))
            && let Some((_, r)) = tdiv_rem_i128_fast(x, y)
        {
            return int_from_i128(r);
        }
        let d = big(a2);
        if d.is_zero() {
            lean_inc(a1);
            a1
        } else {
            int_from_bigint(tmod(&big(a1), &d))
        }
    }
}

#[inline(never)]
unsafe fn int_ediv_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if a1 == lean_box_u64(0) || a2 == lean_box_u64(0) {
            return lean_box_u64(0);
        }
        if a2 == lean_box_u64(1) {
            lean_inc_ref(a1);
            return a1;
        }
        if let (Some(x), Some(y)) = (int_as_i128(a1), int_as_i128(a2))
            && let Some((mut q, r)) = tdiv_rem_i128_fast(x, y)
        {
            if r < 0 {
                let adj = if y > 0 { q.checked_sub(1) } else { q.checked_add(1) };
                if let Some(q2) = adj {
                    q = q2;
                } else {
                    return int_from_bigint(ediv(&BigInt::from(x), &BigInt::from(y)));
                }
            }
            return int_from_i128(q);
        }
        let d = big(a2);
        if d.is_zero() { lean_box_u64(0) } else { int_from_bigint(ediv(&big(a1), &d)) }
    }
}

#[inline(never)]
unsafe fn int_emod_slow(a1: Obj, a2: Obj) -> Obj {
    unsafe {
        if a2 == lean_box_u64(0) {
            lean_inc(a1);
            return a1;
        }
        if a1 == lean_box_u64(0) || a2 == lean_box_u64(1) {
            return lean_box_u64(0);
        }
        if let (Some(x), Some(y)) = (int_as_i128(a1), int_as_i128(a2))
            && let Some((_, mut r)) = tdiv_rem_i128_fast(x, y)
        {
            if r < 0 {
                let adj = if y > 0 { r.checked_add(y) } else { r.checked_sub(y) };
                if let Some(r2) = adj {
                    r = r2;
                } else {
                    return int_from_bigint(emod(&BigInt::from(x), &BigInt::from(y)));
                }
            }
            return int_from_i128(r);
        }
        let d = big(a2);
        if d.is_zero() {
            lean_inc(a1);
            a1
        } else {
            int_from_bigint(emod(&big(a1), &d))
        }
    }
}

#[inline(never)]
unsafe fn int_neg_big(a: Obj) -> Obj {
    unsafe {
        if let Some(v) = mpz_as_i128(a)
            && let Some(neg) = v.checked_neg()
        {
            return int_from_i128(neg);
        }
        int_from_bigint(-mpz_to_bigint(a))
    }
}

#[inline(never)]
unsafe fn nat_abs_big(a: Obj) -> Obj {
    unsafe {
        if !mpz_is_negative(a) {
            if let Some(v) = mpz_as_i128(a)
                && v <= LEAN_MAX_SMALL_NAT as i128
            {
                return lean_box_u64(v as u64);
            }
            lean_inc_ref(a);
            return a;
        }
        if let Some(v) = mpz_as_i128(a) {
            return nat_from_u128(v.unsigned_abs());
        }
        nat_from_bigint(-mpz_big_ref(a))
    }
}

#[inline(never)]
unsafe fn int_neg_succ_big(a: Obj) -> Obj {
    unsafe {
        let s = lean_nat_succ(a);
        lean_dec(a);
        let i = externs::lean_nat_to_int(s);
        let r = externs::lean_int_neg(i);
        lean_dec(i);
        r
    }
}

pub mod externs {
    use super::*;

    crate::lean_externs_inline_always! {
        fn lean_nat_to_int(a: obj) -> obj {
            if a.is_scalar() {
                let v = lean_unbox_u64(a);
                if v <= LEAN_MAX_SMALL_INT as u64 { a } else { alloc_mpz_i128(v as i128) }
            } else {
                a
            }
        }

        fn lean_nat_abs(i: b_obj) -> obj {
            if i.is_scalar() {
                lean_box_u64(lean_scalar_to_int64(i).unsigned_abs())
            } else {
                nat_abs_big(i)
            }
        }

        fn lean_int_neg(a: b_obj) -> obj {
            if a.is_scalar() {
                lean_int64_to_int(-lean_scalar_to_int64(a))
            } else {
                int_neg_big(a)
            }
        }

        fn lean_int_neg_succ_of_nat(a: obj) -> obj {
            if a.is_scalar() {
                let n = lean_unbox_u64(a);
                if n < (1u64 << 62) {
                    lean_box_i64(-(n as i64) - 1)
                } else {
                    alloc_mpz_i128(-(n as i128) - 1)
                }
            } else {
                int_neg_succ_big(a)
            }
        }

        fn lean_int_add(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                lean_int64_to_int(lean_scalar_to_int64(a1) + lean_scalar_to_int64(a2))
            } else {
                int_add_slow(a1, a2)
            }
        }

        fn lean_int_sub(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                lean_int64_to_int(lean_scalar_to_int64(a1) - lean_scalar_to_int64(a2))
            } else {
                int_sub_slow(a1, a2)
            }
        }

        fn lean_int_mul(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                let (v1, v2) = (lean_scalar_to_int64(a1), lean_scalar_to_int64(a2));
                if v1.unsigned_abs().leading_zeros() + v2.unsigned_abs().leading_zeros() >= 66 {
                    lean_box_i64(v1 * v2)
                } else {
                    int_mul_scalar_wide(v1, v2)
                }
            } else {
                int_mul_slow(a1, a2)
            }
        }

        fn lean_int_div(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                let (v1, v2) = (lean_scalar_to_int64(a1), lean_scalar_to_int64(a2));
                if v2 == 0 { lean_box_u64(0) } else { lean_int64_to_int(v1 / v2) }
            } else {
                int_div_slow(a1, a2)
            }
        }

        fn lean_int_div_exact(a1: b_obj, a2: b_obj) -> obj {
            // `Int.divExact` assumes the divisor divides the dividend; truncating division then
            // computes the exact quotient.
            lean_int_div(a1, a2)
        }

        fn lean_int_mod(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                let (v1, v2) = (lean_scalar_to_int64(a1), lean_scalar_to_int64(a2));
                if v2 == 0 { a1 } else { lean_int64_to_int(v1 % v2) }
            } else {
                int_mod_slow(a1, a2)
            }
        }

        fn lean_int_ediv(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                let (n, d) = (lean_scalar_to_int64(a1), lean_scalar_to_int64(a2));
                if d == 0 {
                    lean_box_u64(0)
                } else {
                    let mut q = n / d;
                    if n % d < 0 {
                        q = if d > 0 { q - 1 } else { q + 1 };
                    }
                    lean_int64_to_int(q)
                }
            } else {
                int_ediv_slow(a1, a2)
            }
        }

        fn lean_int_emod(a1: b_obj, a2: b_obj) -> obj {
            if a1.is_scalar() && a2.is_scalar() {
                let (n, d) = (lean_scalar_to_int64(a1), lean_scalar_to_int64(a2));
                if d == 0 {
                    a1
                } else {
                    let mut r = n % d;
                    if r < 0 {
                        r = if d > 0 { r + d } else { r - d };
                    }
                    lean_int64_to_int(r)
                }
            } else {
                int_emod_slow(a1, a2)
            }
        }

        fn lean_int_dec_eq(a1: b_obj, a2: b_obj) -> u8 {
            if a1 == a2 {
                1
            } else if a1.is_scalar() || a2.is_scalar() {
                // Canonical representation: a scalar never equals a big number.
                0
            } else {
                mpz_eq(a1, a2) as u8
            }
        }

        fn lean_int_dec_le(a1: b_obj, a2: b_obj) -> u8 {
            if a1.is_scalar() && a2.is_scalar() {
                ((a1.raw_bits() as i64) <= (a2.raw_bits() as i64)) as u8
            } else if a1.is_scalar() {
                mpz_is_positive(a2) as u8
            } else if a2.is_scalar() {
                mpz_is_negative(a1) as u8
            } else {
                (mpz_cmp(a1, a2) != CmpOrdering::Greater) as u8
            }
        }

        fn lean_int_dec_lt(a1: b_obj, a2: b_obj) -> u8 {
            if a1.is_scalar() && a2.is_scalar() {
                ((a1.raw_bits() as i64) < (a2.raw_bits() as i64)) as u8
            } else if a1.is_scalar() {
                mpz_is_positive(a2) as u8
            } else if a2.is_scalar() {
                mpz_is_negative(a1) as u8
            } else {
                (mpz_cmp(a1, a2) == CmpOrdering::Less) as u8
            }
        }

        fn lean_int_dec_nonneg(a: b_obj) -> u8 {
            if a.is_scalar() {
                ((a.raw_bits() as i64) >= 0) as u8
            } else {
                (!mpz_is_negative(a)) as u8
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::externs::*;
    use super::*;

    fn int(s: &str) -> Obj {
        lean_cstr_to_int(s)
    }

    fn show(o: Obj) -> String {
        unsafe { int_to_bigint(o).to_string() }
    }

    /// TEST0175: small range boundaries are canonical
    #[test]
    fn test0175_small_range_boundaries_are_canonical() {
        let max_s = LEAN_MAX_SMALL_INT.to_string();
        let max_plus_1 = (LEAN_MAX_SMALL_INT as i128 + 1).to_string();
        let min_s = LEAN_MIN_SMALL_INT.to_string();
        let min_minus_1 = (LEAN_MIN_SMALL_INT as i128 - 1).to_string();
        assert!(int(&max_s).is_scalar());
        assert!(!int(&max_plus_1).is_scalar());
        assert!(int(&min_s).is_scalar());
        assert!(!int(&min_minus_1).is_scalar());
        unsafe {
            let r = lean_int_sub(int(&max_plus_1), lean_box(1));
            assert!(r.is_scalar());
            assert_eq!(show(r), max_s);
            let n = lean_int_neg(int(&min_s));
            assert!(!n.is_scalar());
            assert_eq!(show(n), max_plus_1);
            // Non-negative small integers share the `Nat` scalar representation.
            assert_eq!(int("5"), lean_box(5));
            assert_eq!(lean_int_dec_eq(int("-1"), int("-1")), 1);
        }
    }

    /// TEST0176: division conventions match lean
    #[test]
    fn test0176_division_conventions_match_lean() {
        // Expected values from Lean 4.34.1: `Int.div` rounds toward zero (T-division),
        // `Int.emod`/`Int.ediv` (the `/` and `%` instances) are Euclidean, `x / 0 = 0`,
        // `x % 0 = x`.
        let cases: &[(&str, &str, &str, &str, &str, &str)] = &[
            // n, d, tdiv, tmod, ediv, emod
            ("7", "2", "3", "1", "3", "1"),
            ("-7", "2", "-3", "-1", "-4", "1"),
            ("7", "-2", "-3", "1", "-3", "1"),
            ("-7", "-2", "3", "-1", "4", "1"),
            ("-7", "0", "0", "-7", "0", "-7"),
            ("-100000000000000000000", "3", "-33333333333333333333", "-1", "-33333333333333333334", "2"),
            ("100000000000000000000", "-7", "-14285714285714285714", "2", "-14285714285714285714", "2"),
            ("-2147483648", "-1", "2147483648", "0", "2147483648", "0"),
            ("-4611686018427387904", "-1", "4611686018427387904", "0", "4611686018427387904", "0"),
        ];
        for (n, d, q, r, eq, er) in cases {
            unsafe {
                assert_eq!(show(lean_int_div(int(n), int(d))), *q, "{n}.div {d}");
                assert_eq!(show(lean_int_mod(int(n), int(d))), *r, "{n}.mod {d}");
                assert_eq!(show(lean_int_ediv(int(n), int(d))), *eq, "{n} / {d}");
                assert_eq!(show(lean_int_emod(int(n), int(d))), *er, "{n} % {d}");
            }
        }
    }

    /// TEST0177: conversions
    #[test]
    fn test0177_conversions() {
        unsafe {
            assert_eq!(show(lean_int_neg_succ_of_nat(lean_box(4))), "-5");
            assert_eq!(show(lean_nat_abs(int("-100000000000000000000"))), "100000000000000000000");
            assert_eq!(show(lean_nat_abs(int("-3"))), "3");
            let big_nat = lean_box_u64((1u64 << 62) + 5);
            let as_int = lean_nat_to_int(big_nat);
            assert!(!as_int.is_scalar());
            assert_eq!(show(as_int), ((1u64 << 62) + 5).to_string());
            assert_eq!(lean_int_dec_nonneg(int("-1")), 0);
            assert_eq!(lean_int_dec_lt(int("-100000000000000000000"), int("-1")), 1);
        }
    }
}
