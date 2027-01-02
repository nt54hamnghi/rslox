use derive_more::{Display, TryFrom};

#[allow(non_camel_case_types)]
#[derive(Debug, PartialEq, Eq, Clone, Copy, Display, TryFrom)]
#[try_from(repr)]
#[repr(u8)]
pub enum OpCode {
    /// Load a constant using a 8-bit index.
    OP_CONST,
    /// Load a constant using a 16-bit index.
    OP_CONST_16,
    OP_NIL,
    OP_TRUE,
    OP_FALSE,
    OP_POP,
    OP_DEF_GLOBAL,
    OP_GET_GLOBAL,
    OP_SET_GLOBAL,
    OP_GET_LOCAL,
    OP_SET_LOCAL,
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
    /// Check that the top of the stack is a boolean without popping it.
    OP_ASSERT_BOOL,
    /// Jump by a 16-bit offset if the top of the stack is falsey.
    OP_JUMP_IF_FALSE,
    /// Jump forward unconditionally by a 16-bit offset.
    OP_JUMP,
    OP_RET,
    OP_PRINT,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opcode_round_trips_through_its_byte() {
        for byte in u8::MIN..=u8::MAX {
            let Ok(opcode) = OpCode::try_from(byte) else {
                continue;
            };
            assert_eq!(opcode as u8, byte);
            assert_eq!(opcode.to_string(), format!("{opcode:?}"));
        }
    }

    #[test]
    fn invalid_opcode_bytes_are_rejected() {
        assert!(OpCode::try_from(u8::MAX).is_err());
    }
}
