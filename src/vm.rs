use crate::alloc::heap::Heap;
use crate::alloc::stack::Stack;
use crate::chunk::{Chunk, decode_u24_le};
use crate::compiler::compile;
use crate::errors::{Error, LocationContext, located};
use crate::opcode::OpCode;
use crate::parser::parse;
use crate::value::Value;

pub struct VM<'chunk> {
    chunk: &'chunk Chunk,
    // instruction pointer to the next instruction to execute
    ip: usize,
    stack: Stack<Value, 1024>,
    heap: Heap,
}

impl<'chunk> VM<'chunk> {
    pub fn new(chunk: &'chunk Chunk) -> VM<'chunk> {
        VM {
            chunk,
            ip: 0,
            stack: Stack::new(),
            heap: Heap::new(),
        }
    }

    pub fn interpret(source: &str) -> Result<(), Error> {
        let mut chunk = Chunk::new();
        let ast = parse(source).map_err(Error::Compile)?;
        compile(&ast, &mut chunk).map_err(Error::Compile)?;
        let mut vm = VM::new(&chunk);
        vm.run()
    }

    /// Returns the byte at the instruction pointer, then advances the pointer.
    fn read_byte(&mut self) -> u8 {
        let byte = self.chunk.code()[self.ip];
        self.ip += 1;
        byte
    }

    /// Returns the constant value whose index is the byte at the instruction
    /// pointer, then advances the pointer.
    fn read_constant(&mut self) -> Value {
        self.chunk.values()[self.read_byte() as usize]
    }

    /// Returns the constant value whose index is represented by three bytes
    /// starting at the instruction pointer, then advances the pointer pass
    /// the three bytes.
    fn read_constant_24(&mut self) -> Value {
        let mut bytes = [0u8; 3];
        for b in &mut bytes {
            *b = self.read_byte();
        }
        let idx = decode_u24_le(&bytes);
        self.chunk.values()[idx]
    }

    fn run(&mut self) -> Result<(), Error> {
        loop {
            let byte = self.read_byte();
            let opcode = OpCode::try_from(byte).expect("a valid opcode");

            #[cfg(feature = "trace")]
            {
                // `self.read_byte` advances ip by 1, so ip is after the opcode.
                self.chunk.disasemble_instruction(self.ip - 1, opcode);
                self.debug_stack();
            }

            self.dispatch(opcode).map_err(|e| {
                self.stack.clear();
                Error::Runtime(e)
            })?;

            if self.ip >= self.chunk.code().len() {
                break Ok(());
            }
        }
    }

    fn dispatch(&mut self, opcode: OpCode) -> color_eyre::Result<()> {
        macro_rules! cmp_op {
            ($op:tt) => {{
                let (l, r) = self.pop_operands();

                if l.partial_cmp(&r).is_none() {
                    let err = crate::value::Error::InvalidCmp {
                        lhs: l.type_name(),
                        rhs: r.type_name(),
                    };
                    return Err(err.on(self.line()).into());
                }

                self.stack.push((l $op r).into())?;
            }};
        }

        macro_rules! bin_op {
            ($op:tt) => {{
                let (l, r) = self.pop_operands();
                let v = (l $op r).map_err(|err| err.on(self.line()))?;
                self.stack.push(v)?;
            }};
        }

        match opcode {
            OpCode::OP_NIL => self.stack.push(Value::nil)?,
            OpCode::OP_TRUE => self.stack.push(true.into())?,
            OpCode::OP_FALSE => self.stack.push(false.into())?,
            OpCode::OP_CONST => {
                let constant = self.read_constant();
                self.stack.push(constant)?;
            }
            OpCode::OP_CONST_24 => {
                let constant = self.read_constant_24();
                self.stack.push(constant)?;
            }
            OpCode::OP_POP => {
                self.stack.pop().unwrap();
            }
            OpCode::OP_EQ => {
                let (l, r) = self.pop_operands();
                let v = l == r;
                self.stack.push(v.into())?;
            }
            OpCode::OP_NE => {
                let (l, r) = self.pop_operands();
                let v = l != r;
                self.stack.push(v.into())?;
            }
            OpCode::OP_GT => cmp_op!(>),
            OpCode::OP_LT => cmp_op!(<),
            OpCode::OP_GE => cmp_op!(>=),
            OpCode::OP_LE => cmp_op!(<=),
            OpCode::OP_ADD => {
                let v = match self.pop_operands() {
                    (Value::number(l), Value::number(r)) => (l + r).into(),
                    (Value::string(l), Value::string(r)) => {
                        self.heap.alloc_str(format!("{l}{r}")).into()
                    }
                    (l, r) => {
                        let err = crate::value::Error::InvalidAdd {
                            lhs: l.type_name(),
                            rhs: r.type_name(),
                        }
                        .on(self.line())
                        .into();
                        return Err(err);
                    }
                };
                self.stack.push(v)?;
            }
            OpCode::OP_SUB => bin_op!(-),
            OpCode::OP_MUL => bin_op!(*),
            OpCode::OP_DIV => bin_op!(/),
            OpCode::OP_NOT => {
                let value = self.stack.pop().unwrap();
                self.stack.push(value.is_falsey().into()).unwrap();
            }
            OpCode::OP_NEG => {
                let Value::number(n) = self.stack.pop().unwrap() else {
                    return Err(self.error("operand must be a number"));
                };
                self.stack.push((-n).into()).unwrap();
            }
            OpCode::OP_PRINT => {
                let value = self.stack.pop().unwrap();
                println!("{}", value);
            }
            OpCode::OP_RET => todo!(),
        };

        Ok(())
    }

    /// Pops two binary operands, returning them in `(left, right)` order.
    /// The right operand is popped first because it is on top of the stack.
    ///
    /// # Panics
    ///
    /// Panics if the stack contains fewer than two values. The compiler is
    /// expected to ensure that both operands are present.
    fn pop_operands(&mut self) -> (Value, Value) {
        let r = self.stack.pop().unwrap();
        let l = self.stack.pop().unwrap();
        (l, r)
    }

    fn line(&mut self) -> usize {
        self.chunk.get_line(self.ip - 1)
    }

    fn error(&mut self, msg: &str) -> color_eyre::Report {
        located!(msg, self.line()).into()
    }

    #[cfg(feature = "trace")]
    fn debug_stack(&self) {
        print!("{:10}", "");
        for v in self.stack.as_slice() {
            print!("[ {v} ]");
        }
        println!();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::{StringError, assert_located};
    use crate::value::Error as ValueError;

    use rstest::rstest;

    #[rstest]
    #[case(0, 42)]
    #[case(1, 0)]
    #[case(2, 255)]
    fn read_byte_advances_position(#[case] position: usize, #[case] expected: u8) {
        let mut chunk = Chunk::new();
        for byte in [42, 0, 255] {
            chunk.write_byte(byte, 1);
        }
        let mut vm = VM::new(&chunk);
        vm.ip = position;

        assert_eq!(vm.read_byte(), expected);
        assert_eq!(vm.ip, position + 1);
    }

    #[rstest]
    #[case(0, 1.5)]
    #[case(1, -2.0)]
    fn read_constant_returns_value(#[case] index: u8, #[case] expected: f64) {
        let mut chunk = Chunk::new();
        chunk.add_constant((1.5).into());
        chunk.add_constant((-2.0).into());
        chunk.write_byte(index, 1);
        let mut vm = VM::new(&chunk);

        assert_eq!(vm.read_constant(), expected.into());
        assert_eq!(vm.ip, 1);
    }

    #[rstest]
    #[case(0, 1.5)]
    #[case(1, -2.0)]
    fn read_constant_24_returns_value(#[case] index: u8, #[case] expected: f64) {
        let mut chunk = Chunk::new();
        chunk.add_constant((1.5).into());
        chunk.add_constant((-2.0).into());
        chunk.write_byte(index, 1);
        chunk.write_byte(0, 1);
        chunk.write_byte(0, 1);
        let mut vm = VM::new(&chunk);

        assert_eq!(vm.read_constant_24(), expected.into());
        assert_eq!(vm.ip, 3);
    }

    #[rstest]
    #[case::nil(OpCode::OP_NIL, Value::nil)]
    #[case::true_literal(OpCode::OP_TRUE, true.into())]
    #[case::false_literal(OpCode::OP_FALSE, false.into())]
    fn op_literal_pushes_value(#[case] opcode: OpCode, #[case] expected: Value) {
        let mut chunk = Chunk::new();
        chunk.write_opcode(opcode, 1);

        let mut vm = VM::new(&chunk);
        vm.run().unwrap();

        assert_eq!(vm.stack.as_slice(), &[expected]);
    }

    #[rstest]
    #[case(Value::nil)]
    #[case(true.into())]
    #[case(false.into())]
    #[case(42.5.into())]
    fn op_constant_pushes_constant(#[case] value: Value) {
        let mut chunk = Chunk::new();
        chunk.write_constant(value, 1);

        let mut vm = VM::new(&chunk);
        vm.run().unwrap();

        assert_eq!(vm.stack.as_slice(), &[value]);
    }

    #[test]
    fn op_constant_24_pushes_constant() {
        let mut chunk = Chunk::new();
        for _ in 0..256 {
            chunk.add_constant(Value::nil);
        }

        chunk.write_constant(true.into(), 1);

        let mut vm = VM::new(&chunk);
        vm.run().unwrap();

        assert_eq!(vm.stack.as_slice(), &[Value::from(true)]);
    }

    #[rstest]
    #[case::add(OpCode::OP_ADD, 10.0)]
    #[case::subtract(OpCode::OP_SUB, 6.0)]
    #[case::multiply(OpCode::OP_MUL, 16.0)]
    #[case::divide(OpCode::OP_DIV, 4.0)]
    fn op_binary_pushes_result(#[case] opcode: OpCode, #[case] expected: f64) {
        let mut chunk = Chunk::new();
        chunk.write_opcode(opcode, 1);

        let mut vm = VM::new(&chunk);
        vm.stack.push(8.0.into()).unwrap();
        vm.stack.push(2.0.into()).unwrap();
        vm.run().unwrap();

        assert_eq!(vm.stack.as_slice(), &[Value::from(expected)]);
    }

    #[rstest]
    #[case::nil(Value::nil, Value::nil, true)]
    #[case::true_boolean(true.into(), true.into(), true)]
    #[case::false_boolean(false.into(), false.into(), true)]
    #[case::different_booleans(true.into(), false.into(), false)]
    #[case::equal_numbers(2.0.into(), 2.0.into(), true)]
    #[case::different_numbers(2.0.into(), 8.0.into(), false)]
    #[case::signed_zero(0.0.into(), (-0.0).into(), true)]
    #[case::nil_and_false(Value::nil, false.into(), false)]
    #[case::nil_and_number(Value::nil, 0.0.into(), false)]
    #[case::boolean_and_number(true.into(), 1.0.into(), false)]
    fn op_equality_pushes_boolean(
        #[values(OpCode::OP_EQ, OpCode::OP_NE)] opcode: OpCode,
        #[case] left: Value,
        #[case] right: Value,
        #[case] equal: bool,
    ) {
        let mut chunk = Chunk::new();
        chunk.write_opcode(opcode, 1);

        let mut vm = VM::new(&chunk);
        vm.stack.push(left).unwrap();
        vm.stack.push(right).unwrap();
        vm.run().unwrap();

        let expected = if opcode == OpCode::OP_EQ {
            equal
        } else {
            !equal
        };
        assert_eq!(vm.stack.as_slice(), &[expected.into()]);
    }

    #[rstest]
    #[case::greater_true(OpCode::OP_GT, 8.0, 2.0, true)]
    #[case::greater_false(OpCode::OP_GT, 2.0, 8.0, false)]
    #[case::greater_equal(OpCode::OP_GT, 2.0, 2.0, false)]
    #[case::less_true(OpCode::OP_LT, 2.0, 8.0, true)]
    #[case::less_false(OpCode::OP_LT, 8.0, 2.0, false)]
    #[case::less_equal(OpCode::OP_LT, 2.0, 2.0, false)]
    #[case::ge_greater(OpCode::OP_GE, 8.0, 2.0, true)]
    #[case::ge_equal(OpCode::OP_GE, 2.0, 2.0, true)]
    #[case::ge_less(OpCode::OP_GE, 2.0, 8.0, false)]
    #[case::le_greater(OpCode::OP_LE, 8.0, 2.0, false)]
    #[case::le_equal(OpCode::OP_LE, 2.0, 2.0, true)]
    #[case::le_less(OpCode::OP_LE, 2.0, 8.0, true)]
    fn op_comparison_pushes_boolean(
        #[case] opcode: OpCode,
        #[case] left: f64,
        #[case] right: f64,
        #[case] expected: bool,
    ) {
        let mut chunk = Chunk::new();
        chunk.write_opcode(opcode, 1);

        let mut vm = VM::new(&chunk);
        vm.stack.push(left.into()).unwrap();
        vm.stack.push(right.into()).unwrap();
        vm.run().unwrap();

        assert_eq!(vm.stack.as_slice(), &[expected.into()]);
    }

    #[rstest]
    #[case::nil(Value::nil, true)]
    #[case::false_boolean(false.into(), true)]
    #[case::true_boolean(true.into(), false)]
    #[case::zero(0.0.into(), false)]
    #[case::negative((-1.0).into(), false)]
    #[case::positive(1.0.into(), false)]
    fn op_not_negates_truthiness(#[case] operand: Value, #[case] expected: bool) {
        let mut chunk = Chunk::new();
        chunk.write_opcode(OpCode::OP_NOT, 1);

        let mut vm = VM::new(&chunk);
        vm.stack.push(operand).unwrap();
        vm.run().unwrap();

        assert_eq!(vm.stack.as_slice(), &[expected.into()]);
    }

    #[rstest]
    #[case(8.0, -8.0)]
    #[case(-8.0, 8.0)]
    #[case(0.0, -0.0)]
    fn op_negate_pushes_result(#[case] operand: f64, #[case] expected: f64) {
        let mut chunk = Chunk::new();
        chunk.write_opcode(OpCode::OP_NEG, 1);

        let mut vm = VM::new(&chunk);
        vm.stack.push(operand.into()).unwrap();

        vm.run().unwrap();
        assert_eq!(vm.stack.as_slice(), &[Value::from(expected)]);
    }

    #[rstest]
    #[case(Value::nil)]
    #[case(true.into())]
    #[case(false.into())]
    fn op_negate_rejects_non_number(#[case] operand: Value) {
        let mut chunk = Chunk::new();
        chunk.write_opcode(OpCode::OP_NEG, 1);

        let mut vm = VM::new(&chunk);
        // keep a value below the operand to ensure that
        // the stack is actually cleared after an error,
        // rather than merely emptied when the operand is popped.
        vm.stack.push(Value::nil).unwrap();
        vm.stack.push(operand).unwrap();

        let Error::Runtime(err) = vm.run().unwrap_err() else {
            panic!("expected a runtime error");
        };
        assert_located::<StringError>(err, 1, "operand must be a number");

        assert!(vm.stack.is_empty());
    }

    #[track_caller]
    fn binary_error(opcode: OpCode, left: Value, right: Value) -> color_eyre::Report {
        let mut chunk = Chunk::new();
        chunk.write_opcode(opcode, 1);

        let mut vm = VM::new(&chunk);
        // Leave a value below the operands to check that the error clears the stack.
        vm.stack.push(Value::nil).unwrap();
        vm.stack.push(left).unwrap();
        vm.stack.push(right).unwrap();

        let Error::Runtime(err) = vm.run().unwrap_err() else {
            panic!("expected a runtime error");
        };
        assert!(vm.stack.is_empty());
        err
    }

    #[rstest]
    #[case(Value::nil, 2.0.into())]
    #[case(true.into(), 2.0.into())]
    #[case(8.0.into(), Value::nil)]
    #[case(8.0.into(), false.into())]
    #[case(true.into(), false.into())]
    fn op_add_rejects_invalid_operands(#[case] left: Value, #[case] right: Value) {
        let err = binary_error(OpCode::OP_ADD, left, right);
        let expected = ValueError::InvalidAdd {
            lhs: left.type_name(),
            rhs: right.type_name(),
        };
        assert_located::<ValueError>(err, 1, &expected.to_string());
    }

    #[rstest]
    #[case(Value::nil, 2.0.into())]
    #[case(true.into(), 2.0.into())]
    #[case(8.0.into(), Value::nil)]
    #[case(8.0.into(), false.into())]
    #[case(true.into(), false.into())]
    #[case::nan_left(f64::NAN.into(), 2.0.into())]
    #[case::nan_right(2.0.into(), f64::NAN.into())]
    fn op_comparison_rejects_incomparable_values(
        #[values(OpCode::OP_GT, OpCode::OP_LT, OpCode::OP_GE, OpCode::OP_LE)] opcode: OpCode,
        #[case] left: Value,
        #[case] right: Value,
    ) {
        let err = binary_error(opcode, left, right);
        let expected = ValueError::InvalidCmp {
            lhs: left.type_name(),
            rhs: right.type_name(),
        };
        assert_located::<ValueError>(err, 1, &expected.to_string());
    }

    #[rstest]
    #[case(Value::nil, 2.0.into())]
    #[case(true.into(), 2.0.into())]
    #[case(8.0.into(), Value::nil)]
    #[case(8.0.into(), false.into())]
    #[case(true.into(), false.into())]
    fn op_arithmetic_rejects_non_numbers(
        #[values(OpCode::OP_SUB, OpCode::OP_MUL, OpCode::OP_DIV)] opcode: OpCode,
        #[case] left: Value,
        #[case] right: Value,
    ) {
        let err = binary_error(opcode, left, right);
        let lhs = left.type_name();
        let rhs = right.type_name();
        let expected = match opcode {
            OpCode::OP_SUB => ValueError::InvalidSub { lhs, rhs },
            OpCode::OP_MUL => ValueError::InvalidMul { lhs, rhs },
            OpCode::OP_DIV => ValueError::InvalidDiv { lhs, rhs },
            _ => unreachable!(),
        };
        assert_located::<ValueError>(err, 1, &expected.to_string());
    }

    #[rstest]
    #[case::equal("lox", "lox", true)]
    #[case::diff("lox", "rust", false)]
    fn op_equal_compares_strings(#[case] left: &str, #[case] right: &str, #[case] expected: bool) {
        let mut chunk = Chunk::new();
        chunk.write_opcode(OpCode::OP_EQ, 1);

        let mut vm = VM::new(&chunk);
        let left = vm.heap.alloc_str(left.to_string()).into();
        let right = vm.heap.alloc_str(right.to_string()).into();
        vm.stack.push(left).unwrap();
        vm.stack.push(right).unwrap();
        vm.run().unwrap();

        assert_eq!(vm.stack.as_slice(), &[expected.into()]);
    }

    #[rstest]
    #[case::pop(OpCode::OP_POP)]
    #[case::print(OpCode::OP_PRINT)]
    fn pops_the_top_value(#[case] opcode: OpCode) {
        let mut chunk = Chunk::new();
        chunk.write_opcode(opcode, 1);

        let mut vm = VM::new(&chunk);
        vm.stack.push(1.0.into()).unwrap();
        vm.stack.push(2.0.into()).unwrap();
        vm.run().unwrap();

        assert_eq!(vm.stack.as_slice(), &[1.0.into()]);
    }

    #[test]
    fn op_add_concatenates_strings() {
        let mut chunk = Chunk::new();
        chunk.write_opcode(OpCode::OP_ADD, 1);

        let mut vm = VM::new(&chunk);
        let left = vm.heap.alloc_str("left".to_string()).into();
        let right = vm.heap.alloc_str("-right".to_string()).into();
        vm.stack.push(left).unwrap();
        vm.stack.push(right).unwrap();
        vm.run().unwrap();

        let [Value::string(string)] = vm.stack.as_slice() else {
            panic!("expected one heap-allocated string on the stack");
        };
        assert_eq!(string.as_str(), "left-right");
    }
}
