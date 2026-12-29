//! Elementary floating-point functions.
//!
//! The standard library takes these functions from the system's math library, so their last digit
//! may differ between platforms. Under `portable_math` (and `no_std`) they come from [`libm`], which
//! gives the same result everywhere.
//!
//! Functions that IEEE 754 rounds exactly (e.g. `sqrt`, `floor`) are not in here as they do not differ.

/// Elementary functions of a floating-point number type.
pub trait FloatMath: Sized {
    fn sin(self) -> Self;
    fn cos(self) -> Self;
    fn tan(self) -> Self;
    fn sinh(self) -> Self;
    fn cosh(self) -> Self;
    fn tanh(self) -> Self;
    fn asin(self) -> Self;
    fn acos(self) -> Self;
    fn atan(self) -> Self;
    fn atan2(self, x: Self) -> Self;
    fn asinh(self) -> Self;
    fn acosh(self) -> Self;
    fn atanh(self) -> Self;
    fn hypot(self, y: Self) -> Self;
    fn exp(self) -> Self;
    fn ln(self) -> Self;
    fn log(self, base: Self) -> Self;
    fn log10(self) -> Self;
    fn pow(self, y: Self) -> Self;
    fn pow_int(self, y: i32) -> Self;
}

#[cfg(not(any(feature = "no_std", feature = "portable_math")))]
macro_rules! impl_float_math {
    ($typ:ident { $($name:ident ( $($arg:ident),* ) => $func:ident),* $(,)? }) => {
        impl FloatMath for $typ {
            $(
                #[inline(always)]
                fn $name(self, $($arg: Self),*) -> Self { <$typ>::$func(self, $($arg),*) }
            )*
            #[inline(always)]
            fn log(self, base: Self) -> Self { <$typ>::log(self, base) }
            #[inline(always)]
            fn pow_int(self, y: i32) -> Self { <$typ>::powi(self, y) }
        }
    };
}

#[cfg(any(feature = "no_std", feature = "portable_math"))]
macro_rules! impl_float_math {
    ($typ:ident { $($name:ident ( $($arg:ident),* ) => $func:ident),* $(,)? }) => {
        impl FloatMath for $typ {
            $(
                #[inline(always)]
                fn $name(self, $($arg: Self),*) -> Self { libm::$func(self, $($arg),*) }
            )*
            #[inline(always)]
            fn log(self, base: Self) -> Self { FloatMath::ln(self) / FloatMath::ln(base) }
            #[inline(always)]
            fn pow_int(self, y: i32) -> Self {
                let base = if y < 0 { 1.0 / self } else { self };
                num_traits::pow(base, y.unsigned_abs() as usize)
            }
        }
    };
}

#[cfg(not(any(feature = "no_std", feature = "portable_math")))]
impl_float_math!(f32 {
    sin() => sin, cos() => cos, tan() => tan, sinh() => sinh,
    cosh() => cosh, tanh() => tanh, asin() => asin, acos() => acos,
    atan() => atan, atan2(x) => atan2, asinh() => asinh, acosh() => acosh,
    atanh() => atanh, hypot(y) => hypot, exp() => exp, ln() => ln,
    log10() => log10, pow(y) => powf,
});

#[cfg(not(any(feature = "no_std", feature = "portable_math")))]
impl_float_math!(f64 {
    sin() => sin, cos() => cos, tan() => tan, sinh() => sinh,
    cosh() => cosh, tanh() => tanh, asin() => asin, acos() => acos,
    atan() => atan, atan2(x) => atan2, asinh() => asinh, acosh() => acosh,
    atanh() => atanh, hypot(y) => hypot, exp() => exp, ln() => ln,
    log10() => log10, pow(y) => powf,
});

#[cfg(any(feature = "no_std", feature = "portable_math"))]
impl_float_math!(f32 {
    sin() => sinf, cos() => cosf, tan() => tanf, sinh() => sinhf,
    cosh() => coshf, tanh() => tanhf, asin() => asinf, acos() => acosf,
    atan() => atanf, atan2(x) => atan2f, asinh() => asinhf, acosh() => acoshf,
    atanh() => atanhf, hypot(y) => hypotf, exp() => expf, ln() => logf,
    log10() => log10f, pow(y) => powf,
});

#[cfg(any(feature = "no_std", feature = "portable_math"))]
impl_float_math!(f64 {
    sin() => sin, cos() => cos, tan() => tan, sinh() => sinh,
    cosh() => cosh, tanh() => tanh, asin() => asin, acos() => acos,
    atan() => atan, atan2(x) => atan2, asinh() => asinh, acosh() => acosh,
    atanh() => atanh, hypot(y) => hypot, exp() => exp, ln() => log,
    log10() => log10, pow(y) => pow,
});
