use std::fmt::Display;

use color_eyre::eyre::bail;

#[allow(non_camel_case_types)]
#[repr(u8)]
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum OpCode {
    /// Load a constant using a 8-bit index.
    OP_CONST,
    /// Load a constant using a 24-bit index.
    OP_CONST_24,
    OP_NIL,
    OP_TRUE,
    OP_FALSE,
    OP_POP,
    OP_EQ,
    OP_NE,
    OP_GT,
    OP_GE,
    OP_LT,
    OP_LE,
    OP_ADD,
    OP_SUB,
    OP_MUL,
    OP_DIV,
    OP_NOT,
    OP_NEG,
    OP_RET,
    OP_PRINT,
}

impl Display for OpCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            OpCode::OP_CONST => "OP_CONST",
            OpCode::OP_CONST_24 => "OP_CONST_24",
            OpCode::OP_NIL => "OP_NIL",
            OpCode::OP_TRUE => "OP_TRUE",
            OpCode::OP_FALSE => "OP_FALSE",
            OpCode::OP_POP => "OP_POP",
            OpCode::OP_EQ => "OP_EQ",
            OpCode::OP_NE => "OP_NE",
            OpCode::OP_GT => "OP_GT",
            OpCode::OP_GE => "OP_GE",
            OpCode::OP_LT => "OP_LT",
            OpCode::OP_LE => "OP_LE",
            OpCode::OP_ADD => "OP_ADD",
            OpCode::OP_SUB => "OP_SUB",
            OpCode::OP_MUL => "OP_MUL",
            OpCode::OP_DIV => "OP_DIV",
            OpCode::OP_NOT => "OP_NOT",
            OpCode::OP_NEG => "OP_NEG",
            OpCode::OP_RET => "OP_RET",
            OpCode::OP_PRINT => "OP_PRINT",
        };
        f.pad(s)
    }
}

impl TryFrom<u8> for OpCode {
    type Error = color_eyre::Report;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::OP_CONST),
            1 => Ok(Self::OP_CONST_24),
            2 => Ok(Self::OP_NIL),
            3 => Ok(Self::OP_TRUE),
            4 => Ok(Self::OP_FALSE),
            5 => Ok(Self::OP_POP),
            6 => Ok(Self::OP_EQ),
            7 => Ok(Self::OP_NE),
            8 => Ok(Self::OP_GT),
            9 => Ok(Self::OP_GE),
            10 => Ok(Self::OP_LT),
            11 => Ok(Self::OP_LE),
            12 => Ok(Self::OP_ADD),
            13 => Ok(Self::OP_SUB),
            14 => Ok(Self::OP_MUL),
            15 => Ok(Self::OP_DIV),
            16 => Ok(Self::OP_NOT),
            17 => Ok(Self::OP_NEG),
            18 => Ok(Self::OP_RET),
            19 => Ok(Self::OP_PRINT),
            _ => bail!("unknown opcode"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use rstest::rstest;

    #[rstest]
    #[case(OpCode::OP_CONST, 0, "OP_CONST")]
    #[case(OpCode::OP_CONST_24, 1, "OP_CONST_24")]
    #[case(OpCode::OP_NIL, 2, "OP_NIL")]
    #[case(OpCode::OP_TRUE, 3, "OP_TRUE")]
    #[case(OpCode::OP_FALSE, 4, "OP_FALSE")]
    #[case(OpCode::OP_POP, 5, "OP_POP")]
    #[case(OpCode::OP_EQ, 6, "OP_EQ")]
    #[case(OpCode::OP_NE, 7, "OP_NE")]
    #[case(OpCode::OP_GT, 8, "OP_GT")]
    #[case(OpCode::OP_GE, 9, "OP_GE")]
    #[case(OpCode::OP_LT, 10, "OP_LT")]
    #[case(OpCode::OP_LE, 11, "OP_LE")]
    #[case(OpCode::OP_ADD, 12, "OP_ADD")]
    #[case(OpCode::OP_SUB, 13, "OP_SUB")]
    #[case(OpCode::OP_MUL, 14, "OP_MUL")]
    #[case(OpCode::OP_DIV, 15, "OP_DIV")]
    #[case(OpCode::OP_NOT, 16, "OP_NOT")]
    #[case(OpCode::OP_NEG, 17, "OP_NEG")]
    #[case(OpCode::OP_RET, 18, "OP_RET")]
    #[case(OpCode::OP_PRINT, 19, "OP_PRINT")]
    fn opcode_has_the_expected_byte_and_display_name(
        #[case] opcode: OpCode,
        #[case] byte: u8,
        #[case] name: &str,
    ) {
        assert_eq!(opcode.to_string(), name);
        assert_eq!(opcode as u8, byte);
    }

    #[rstest]
    #[case(0, OpCode::OP_CONST)]
    #[case(1, OpCode::OP_CONST_24)]
    #[case(2, OpCode::OP_NIL)]
    #[case(3, OpCode::OP_TRUE)]
    #[case(4, OpCode::OP_FALSE)]
    #[case(5, OpCode::OP_POP)]
    #[case(6, OpCode::OP_EQ)]
    #[case(7, OpCode::OP_NE)]
    #[case(8, OpCode::OP_GT)]
    #[case(9, OpCode::OP_GE)]
    #[case(10, OpCode::OP_LT)]
    #[case(11, OpCode::OP_LE)]
    #[case(12, OpCode::OP_ADD)]
    #[case(13, OpCode::OP_SUB)]
    #[case(14, OpCode::OP_MUL)]
    #[case(15, OpCode::OP_DIV)]
    #[case(16, OpCode::OP_NOT)]
    #[case(17, OpCode::OP_NEG)]
    #[case(18, OpCode::OP_RET)]
    #[case(19, OpCode::OP_PRINT)]
    fn opcode_can_be_converted_from_its_byte(#[case] byte: u8, #[case] expected: OpCode) {
        assert_eq!(OpCode::try_from(byte).unwrap(), expected);
    }

    #[rstest]
    #[case(20)]
    #[case(u8::MAX)]
    fn invalid_opcode_bytes_are_rejected(#[case] byte: u8) {
        assert!(OpCode::try_from(byte).is_err());
    }
}
