//! Differential boundary checks for the forked `lungo-runtime` 64-bit `Obj` and inline `i128`
//! MPZ integer primitives against an independent arbitrary-precision `BigInt` reference.
#[cfg(any(test, target_arch = "wasm32"))]
pub fn self_test() -> bool {
    use lungo::__num_bigint::BigInt;
    use lungo::__runtime as rt;
    use num_integer::Integer;
    use num_traits::{Signed, Zero};

    fn parse_big(s: &str) -> BigInt {
        s.parse::<BigInt>().expect("valid decimal test literal")
    }
    fn nat_expected_scalar(v: &BigInt) -> bool {
        !v.is_negative() && *v <= BigInt::from(rt::LEAN_MAX_SMALL_NAT)
    }
    fn int_expected_scalar(v: &BigInt) -> bool {
        *v >= BigInt::from(rt::LEAN_MIN_SMALL_INT) && *v <= BigInt::from(rt::LEAN_MAX_SMALL_INT)
    }
    fn ediv_ref(n: &BigInt, d: &BigInt) -> BigInt {
        if d.is_zero() {
            return BigInt::zero();
        }
        let (q, r) = n.div_rem(d);
        if r.is_negative() { if d.is_positive() { q - 1 } else { q + 1 } } else { q }
    }
    fn emod_ref(n: &BigInt, d: &BigInt) -> BigInt {
        if d.is_zero() {
            return n.clone();
        }
        let r = n % d;
        if r.is_negative() { if d.is_positive() { r + d } else { r - d } } else { r }
    }

    unsafe {
        let cases = [
            "0",
            "1",
            "2",
            "31",
            "1073741823",
            "1073741824",
            "2147483647",
            "2147483648",
            "4294967295",
            "4294967296",
            "5555555555",    // arbitrary 33-bit odd divisor
            "10000000000",   // 10^10 (cellVolume)
            "10000000001",   // > 2^32 odd divisor
            "1099511627776", // 2^40 (exact power of 2 > 2^32)
            "2200000000000", // 2.2e12 (liquidBulkModulus)
            "9223372041149743105", // 0x8000_0001_0000_0001 (exercises s == 0 in divlu)
            "4611686018427387903", // 2^62 - 1 (LEAN_MAX_SMALL_INT)
            "4611686018427387904", // 2^62
            "9223372036854775807", // 2^63 - 1 (LEAN_MAX_SMALL_NAT)
            "9223372036854775808", // 2^63
            "18446744073709551615",
            "18446744073709551616",
            "170141183460469231731687303715884105727", // i128::MAX
            "170141183460469231731687303715884105728", // i128::MAX + 1
            "340282366920938463463374607431768211455", // u128::MAX
            "10000000000000000000000000000000000000000",
        ];

        for left in cases {
            let a = rt::nat::lean_cstr_to_nat(left);
            let ba = parse_big(left);
            if a.is_scalar() != nat_expected_scalar(&ba) || rt::nat::nat_to_bigint(a) != ba {
                rt::lean_dec(a);
                return false;
            }
            for right in cases {
                let b = rt::nat::lean_cstr_to_nat(right);
                let bb = parse_big(right);
                let checks: [(rt::Obj, BigInt); 5] = [
                    (rt::intrinsics::lean_nat_add(a, b), &ba + &bb),
                    (rt::intrinsics::lean_nat_sub(a, b), if ba < bb { BigInt::zero() } else { &ba - &bb }),
                    (rt::intrinsics::lean_nat_mul(a, b), &ba * &bb),
                    (rt::intrinsics::lean_nat_div(a, b), if bb.is_zero() { BigInt::zero() } else { &ba / &bb }),
                    (rt::intrinsics::lean_nat_mod(a, b), if bb.is_zero() { ba.clone() } else { &ba % &bb }),
                ];
                for (actual, expected) in checks {
                    let ok = actual.is_scalar() == nat_expected_scalar(&expected)
                        && rt::nat::nat_to_bigint(actual) == expected;
                    rt::lean_dec(actual);
                    if !ok {
                        rt::lean_dec(a);
                        rt::lean_dec(b);
                        return false;
                    }
                }
                if rt::intrinsics::lean_nat_dec_lt(a, b) != (ba < bb) as u8
                    || rt::intrinsics::lean_nat_dec_le(a, b) != (ba <= bb) as u8
                    || rt::intrinsics::lean_nat_dec_eq(a, b) != (ba == bb) as u8
                {
                    rt::lean_dec(a);
                    rt::lean_dec(b);
                    return false;
                }
                rt::lean_dec(b);
            }
            rt::lean_dec(a);
        }

        let mut signed: Vec<String> = cases.iter().map(|s| s.to_string()).collect();
        signed.extend(cases.iter().filter(|s| **s != "0").map(|s| format!("-{s}")));
        for left in &signed {
            let a = rt::int::lean_cstr_to_int(left);
            let ba = parse_big(left);
            if a.is_scalar() != int_expected_scalar(&ba) || rt::int::int_to_bigint(a) != ba {
                rt::lean_dec(a);
                return false;
            }
            let actual_abs = rt::intrinsics::lean_nat_abs(a);
            let exp_abs = ba.abs();
            let ok_abs = actual_abs.is_scalar() == nat_expected_scalar(&exp_abs)
                && rt::nat::nat_to_bigint(actual_abs) == exp_abs;
            rt::lean_dec(actual_abs);
            if !ok_abs {
                rt::lean_dec(a);
                return false;
            }
            let actual_neg = rt::intrinsics::lean_int_neg(a);
            let exp_neg = -&ba;
            let ok_neg = actual_neg.is_scalar() == int_expected_scalar(&exp_neg)
                && rt::int::int_to_bigint(actual_neg) == exp_neg;
            rt::lean_dec(actual_neg);
            if !ok_neg {
                rt::lean_dec(a);
                return false;
            }
            if rt::intrinsics::lean_int_dec_nonneg(a) != (!ba.is_negative()) as u8 {
                rt::lean_dec(a);
                return false;
            }
            if !ba.is_negative() {
                rt::lean_inc(a);
                let as_nat = rt::int::lean_int_to_nat(a);
                let ok_nat = as_nat.is_scalar() == nat_expected_scalar(&ba)
                    && rt::nat::nat_to_bigint(as_nat) == ba;
                rt::lean_dec(as_nat);
                if !ok_nat {
                    rt::lean_dec(a);
                    return false;
                }
            }
            for right in &signed {
                let b = rt::int::lean_cstr_to_int(right);
                let bb = parse_big(right);
                let checks: [(rt::Obj, BigInt); 7] = [
                    (rt::intrinsics::lean_int_add(a, b), &ba + &bb),
                    (rt::intrinsics::lean_int_sub(a, b), &ba - &bb),
                    (rt::intrinsics::lean_int_mul(a, b), &ba * &bb),
                    (rt::intrinsics::lean_int_div(a, b), if bb.is_zero() { BigInt::zero() } else { &ba / &bb }),
                    (rt::intrinsics::lean_int_mod(a, b), if bb.is_zero() { ba.clone() } else { &ba % &bb }),
                    (rt::intrinsics::lean_int_ediv(a, b), ediv_ref(&ba, &bb)),
                    (rt::intrinsics::lean_int_emod(a, b), emod_ref(&ba, &bb)),
                ];
                for (actual, expected) in checks {
                    let ok = actual.is_scalar() == int_expected_scalar(&expected)
                        && rt::int::int_to_bigint(actual) == expected;
                    rt::lean_dec(actual);
                    if !ok {
                        rt::lean_dec(a);
                        rt::lean_dec(b);
                        return false;
                    }
                }
                if rt::intrinsics::lean_int_dec_lt(a, b) != (ba < bb) as u8
                    || rt::intrinsics::lean_int_dec_le(a, b) != (ba <= bb) as u8
                    || rt::intrinsics::lean_int_dec_eq(a, b) != (ba == bb) as u8
                {
                    rt::lean_dec(a);
                    rt::lean_dec(b);
                    return false;
                }
                rt::lean_dec(b);
            }
            rt::lean_dec(a);
        }
    }
    true
}
