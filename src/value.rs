use std::fmt::Display;
use std::ops;

use crate::alloc::string::Str;

type TypeName = &'static str;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unable to convert {value} to {target}")]
    InvalidConversion { value: String, target: TypeName },

    #[error("cannot add {lhs} and {rhs}")]
    InvalidAdd { lhs: TypeName, rhs: TypeName },

    #[error("cannot subtract {rhs} from {lhs}")]
    InvalidSub { lhs: TypeName, rhs: TypeName },

    #[error("cannot multiply {lhs} by {rhs}")]
    InvalidMul { lhs: TypeName, rhs: TypeName },

    #[error("cannot divide {lhs} by {rhs}")]
    InvalidDiv { lhs: TypeName, rhs: TypeName },

    #[error("cannot compare {lhs} and {rhs}")]
    InvalidCmp { lhs: TypeName, rhs: TypeName },

    #[error("expected boolean after '!', found {operand}")]
    InvalidNot { operand: TypeName },

    #[error("expected number after '-', found {operand}")]
    InvalidNeg { operand: TypeName },

    #[error("division by zero")]
    DivByZero,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(non_camel_case_types)]
pub enum Value {
    nil,
    boolean(bool),
    number(f64),
    string(Str),
}

impl Value {
    pub(crate) fn type_name(&self) -> TypeName {
        match self {
            Self::nil => "nil",
            Self::boolean(_) => "boolean",
            Self::number(_) => "number",
            Self::string(_) => "string",
        }
    }
}

impl Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::nil => write!(f, "nil"),
            Self::boolean(value) => write!(f, "{value}"),
            Self::number(value) => write!(f, "{value}"),
            Self::string(value) => write!(f, "\"{value}\""),
        }
    }
}

impl PartialOrd for Value {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        match (self, other) {
            (Self::number(l), Self::number(r)) => l.partial_cmp(r),
            _ if self == other => Some(std::cmp::Ordering::Equal),
            _ => None,
        }
    }
}

impl ops::Sub for Value {
    type Output = Result<Self, Error>;

    fn sub(self, rhs: Self) -> Self::Output {
        match (self, rhs) {
            (Self::number(l), Self::number(r)) => Ok((l - r).into()),
            (l, r) => Err(Error::InvalidSub {
                lhs: l.type_name(),
                rhs: r.type_name(),
            }),
        }
    }
}

impl ops::Mul for Value {
    type Output = Result<Self, Error>;

    fn mul(self, rhs: Self) -> Self::Output {
        match (self, rhs) {
            (Self::number(l), Self::number(r)) => Ok((l * r).into()),
            (l, r) => Err(Error::InvalidMul {
                lhs: l.type_name(),
                rhs: r.type_name(),
            }),
        }
    }
}

impl ops::Div for Value {
    type Output = Result<Self, Error>;

    fn div(self, rhs: Self) -> Self::Output {
        match (self, rhs) {
            (Self::number(_), Self::number(0.0)) => Err(Error::DivByZero),
            (Self::number(l), Self::number(r)) => Ok((l / r).into()),
            (l, r) => Err(Error::InvalidDiv {
                lhs: l.type_name(),
                rhs: r.type_name(),
            }),
        }
    }
}

impl ops::Not for Value {
    type Output = Result<Self, Error>;

    fn not(self) -> Self::Output {
        match self {
            Self::boolean(value) => Ok(Self::boolean(!value)),
            value => Err(Error::InvalidNot {
                operand: value.type_name(),
            }),
        }
    }
}

impl ops::Neg for Value {
    type Output = Result<Self, Error>;

    fn neg(self) -> Self::Output {
        match self {
            Self::number(value) => Ok(Self::number(-value)),
            value => Err(Error::InvalidNeg {
                operand: value.type_name(),
            }),
        }
    }
}

macro_rules! impl_convert {
    ($ty:ty, $variant:ident) => {
        impl From<$ty> for Value {
            fn from(value: $ty) -> Self {
                Self::$variant(value)
            }
        }

        impl TryFrom<Value> for $ty {
            type Error = Error;

            fn try_from(value: Value) -> Result<Self, Self::Error> {
                match value {
                    Value::$variant(value) => Ok(value),
                    value => Err(Error::InvalidConversion {
                        value: value.to_string(),
                        target: stringify!($variant),
                    }),
                }
            }
        }
    };
}

impl_convert!(bool, boolean);
impl_convert!(f64, number);
impl_convert!(Str, string);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloc::intern_str;

    use rstest::rstest;

    #[rstest]
    #[case::nil(Value::nil, "nil")]
    #[case::true_boolean(Value::boolean(true), "true")]
    #[case::false_boolean(Value::boolean(false), "false")]
    #[case::whole_number(Value::number(42.0), "42")]
    #[case::fraction(Value::number(-1.5), "-1.5")]
    #[case::string(Value::string(intern_str("42")), "\"42\"")]
    #[case::empty_string(Value::string(intern_str("")), "\"\"")]
    fn display(#[case] value: Value, #[case] expected: &str) {
        assert_eq!(value.to_string(), expected);
    }

    #[rstest]
    #[case::nil(Value::nil, "nil")]
    #[case::boolean(Value::boolean(true), "boolean")]
    #[case::number(Value::number(42.0), "number")]
    #[case::string(Value::string(intern_str("lox")), "string")]
    fn type_name(#[case] value: Value, #[case] expected: &str) {
        assert_eq!(value.type_name(), expected);
    }

    #[track_caller]
    fn assert_invalid_conversion(err: Error, input: Value, expected_target: &str) {
        let Error::InvalidConversion { value, target } = err else {
            panic!();
        };
        assert_eq!(value, input.to_string());
        assert_eq!(target, expected_target);
    }

    #[rstest]
    #[case::nil(Value::nil)]
    #[case::number(Value::number(1.0))]
    #[case::string(Value::string(intern_str("true")))]
    fn bool_rejects_non_booleans(#[case] input: Value) {
        let err = bool::try_from(input).unwrap_err();
        assert_invalid_conversion(err, input, "boolean");
    }

    #[rstest]
    #[case::nil(Value::nil)]
    #[case::boolean(Value::boolean(true))]
    #[case::string(Value::string(intern_str("42")))]
    fn f64_rejects_non_numbers(#[case] input: Value) {
        let err = f64::try_from(input).unwrap_err();
        assert_invalid_conversion(err, input, "number");
    }

    #[rstest]
    #[case::nil(Value::nil)]
    #[case::boolean(Value::boolean(false))]
    #[case::number(Value::number(42.0))]
    fn str_rejects_non_strings(#[case] input: Value) {
        let err = Str::try_from(input).unwrap_err();
        assert_invalid_conversion(err, input, "string");
    }

    #[rstest]
    #[case::less(1.0, 2.0)]
    #[case::equal(2.0, 2.0)]
    #[case::greater(3.0, 2.0)]
    #[case::nan_left(f64::NAN, 2.0)]
    #[case::nan_right(2.0, f64::NAN)]
    fn numbers_follow_f64_ordering(#[case] lhs: f64, #[case] rhs: f64) {
        let (lv, rv) = (Value::number(lhs), Value::number(rhs));
        assert_eq!(lv.partial_cmp(&rv), lhs.partial_cmp(&rhs));
    }

    #[rstest]
    #[case::nil(Value::nil)]
    #[case::boolean_true(Value::boolean(true))]
    #[case::boolean_false(Value::boolean(false))]
    #[case::string(Value::string(intern_str("lox")))]
    fn equal_non_numbers_compare_equal(#[case] value: Value) {
        assert_eq!(value.partial_cmp(&value), Some(std::cmp::Ordering::Equal));
    }

    #[rstest]
    #[case::mixed(Value::number(1.0), Value::boolean(true))]
    #[case::booleans(Value::boolean(false), Value::boolean(true))]
    #[case::strings(Value::string(intern_str("a")), Value::string(intern_str("b")))]
    fn incomparable_values(#[case] lhs: Value, #[case] rhs: Value) {
        assert_eq!(lhs.partial_cmp(&rhs), None);
        assert_eq!(rhs.partial_cmp(&lhs), None);
    }

    #[rstest]
    #[case::neg(-Value::number(8.0), -8.0)]
    #[case::neg_negative(-Value::number(-2.5), 2.5)]
    #[case::sub(Value::number(2.0) - Value::number(8.0), -6.0)]
    #[case::mul(Value::number(-2.0) * Value::number(8.0), -16.0)]
    #[case::div(Value::number(2.0) / Value::number(8.0), 0.25)]
    fn arithmetic_on_numbers(#[case] result: Result<Value, Error>, #[case] expected: f64) {
        assert_eq!(result.unwrap(), Value::number(expected));
    }

    #[rstest]
    #[case::positive_zero(0.0)]
    #[case::negative_zero(-0.0)]
    fn div_by_zero(#[case] divisor: f64) {
        let result = Value::number(1.0) / Value::number(divisor);
        assert!(matches!(result, Err(Error::DivByZero)));
    }

    #[rstest]
    #[case::both_non_numbers(Value::string(intern_str("a")), Value::string(intern_str("b")))]
    #[case::nil(Value::nil, Value::number(1.0))]
    #[case::boolean(Value::boolean(false), Value::number(1.0))]
    #[case::string(Value::string(intern_str("a")), Value::number(1.0))]
    fn sub_rejects_non_numbers(#[case] lhs: Value, #[case] rhs: Value) {
        let err = (lhs - rhs).unwrap_err();
        let Error::InvalidSub { lhs: l, rhs: r } = err else {
            panic!("expected InvalidSub, got {err:?}");
        };
        assert_eq!(l, lhs.type_name());
        assert_eq!(r, rhs.type_name());
    }

    #[rstest]
    #[case::both_non_numbers(Value::string(intern_str("a")), Value::string(intern_str("b")))]
    #[case::nil(Value::nil, Value::number(1.0))]
    #[case::boolean(Value::boolean(false), Value::number(1.0))]
    #[case::string(Value::string(intern_str("a")), Value::number(1.0))]
    fn mul_rejects_non_numbers(#[case] lhs: Value, #[case] rhs: Value) {
        let err = (lhs * rhs).unwrap_err();
        let Error::InvalidMul { lhs: l, rhs: r } = err else {
            panic!("expected InvalidMul, got {err:?}");
        };
        assert_eq!(l, lhs.type_name());
        assert_eq!(r, rhs.type_name());
    }

    #[rstest]
    #[case::both_non_numbers(Value::string(intern_str("a")), Value::string(intern_str("b")))]
    #[case::nil(Value::nil, Value::number(1.0))]
    #[case::boolean(Value::boolean(false), Value::number(1.0))]
    #[case::string(Value::string(intern_str("a")), Value::number(1.0))]
    fn div_rejects_non_numbers(#[case] lhs: Value, #[case] rhs: Value) {
        let err = (lhs / rhs).unwrap_err();
        let Error::InvalidDiv { lhs: l, rhs: r } = err else {
            panic!("expected InvalidDiv, got {err:?}");
        };
        assert_eq!(l, lhs.type_name());
        assert_eq!(r, rhs.type_name());
    }

    #[rstest]
    #[case::true_boolean(true, false)]
    #[case::false_boolean(false, true)]
    fn not_inverts_booleans(#[case] input: bool, #[case] expected: bool) {
        assert_eq!((!Value::boolean(input)).unwrap(), Value::boolean(expected));
    }

    #[rstest]
    #[case::nil(Value::nil)]
    #[case::number(Value::number(0.0))]
    #[case::string(Value::string(intern_str("true")))]
    fn not_rejects_non_booleans(#[case] input: Value) {
        let err = (!input).unwrap_err();
        let Error::InvalidNot { operand } = err else {
            panic!("expected InvalidNot, got {err:?}");
        };
        assert_eq!(operand, input.type_name());
    }

    #[rstest]
    #[case::nil(Value::nil)]
    #[case::boolean(Value::boolean(false))]
    #[case::string(Value::string(intern_str("42")))]
    fn neg_rejects_non_numbers(#[case] input: Value) {
        let err = (-input).unwrap_err();
        let Error::InvalidNeg { operand } = err else {
            panic!("expected InvalidNeg, got {err:?}");
        };
        assert_eq!(operand, input.type_name());
    }
}
