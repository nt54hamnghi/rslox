use std::fmt::Display;

use crate::alloc::heap::string::Str;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unable to convert {value} to {target}")]
    InvalidConversion { value: Value, target: &'static str },

    #[error("{value} exceeds the range of {target}")]
    Overflow { value: String, target: &'static str },
}

#[derive(Debug, Clone, Copy)]
#[cfg_attr(test, derive(PartialEq))]
#[allow(non_camel_case_types)]
pub enum Value {
    nil,
    boolean(bool),
    number(f64),
    string(Str),
}

impl Value {
    pub fn is_falsey(&self) -> bool {
        matches!(self, Value::nil | Value::boolean(false))
    }
}

impl Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::nil => write!(f, "nil"),
            Value::boolean(value) => write!(f, "{value}"),
            Value::number(value) => write!(f, "{value}"),
            Value::string(value) => write!(f, "{value}"),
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
                        value,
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
    use rstest::rstest;

    use super::{Error, Str, Value};
    use crate::alloc::heap::alloc_str;

    #[rstest]
    #[case::nil(Value::nil)]
    #[case::false_boolean(Value::boolean(false))]
    fn is_falsey_for_nil_and_false(#[case] value: Value) {
        assert!(value.is_falsey());
    }

    #[rstest]
    #[case::true_boolean(Value::boolean(true))]
    #[case::zero(Value::number(0.0))]
    #[case::negative(Value::number(-1.0))]
    #[case::positive(Value::number(1.0))]
    fn is_not_falsey_for_true_and_numbers(#[case] value: Value) {
        assert!(!value.is_falsey());
    }

    #[track_caller]
    fn assert_invalid_conversion(err: Error, input: Value, expected_target: &str) {
        let Error::InvalidConversion { value, target } = err else {
            panic!();
        };
        assert_eq!(value, input);
        assert_eq!(target, expected_target);
    }

    #[rstest]
    #[case::nil(Value::nil)]
    #[case::number(Value::number(1.0))]
    #[case::string(Value::string(alloc_str("true")))]
    fn bool_rejects_non_booleans(#[case] input: Value) {
        let err = bool::try_from(input).unwrap_err();
        assert_invalid_conversion(err, input, "boolean");
    }

    #[rstest]
    #[case::nil(Value::nil)]
    #[case::boolean(Value::boolean(true))]
    #[case::string(Value::string(alloc_str("42")))]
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
}
