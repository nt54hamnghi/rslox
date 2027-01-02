use std::collections::HashMap;

use crate::alloc::heap::Heap;
use crate::alloc::stack::Stack;
use crate::alloc::string::Str;
use crate::chunk::{Chunk, decode_u16_le};
use crate::compiler::compile;
use crate::errors::{Error, LocationContext, located};
use crate::opcode::OpCode;
use crate::parser::parse;
use crate::value::Value;

pub struct VM {
    chunk: Chunk,
    // instruction pointer to the next instruction to execute
    ip: usize,
    stack: Stack<Value, 1024>,
    heap: Heap,
    globals: HashMap<Str, Value>,
}

impl VM {
    pub fn new() -> VM {
        VM {
            chunk: Chunk::new(),
            ip: 0,
            stack: Stack::new(),
            heap: Heap::new(),
            globals: HashMap::new(),
        }
    }

    pub fn interpret(&mut self, source: &str) -> Result<(), Error> {
        let ast = parse(source).map_err(Error::Compile)?;
        if ast.is_empty() {
            return Ok(());
        }
        compile(&ast, &mut self.chunk).map_err(Error::Compile)?;
        self.run()
    }

    /// Returns the byte at the instruction pointer, then advances the pointer.
    ///
    /// # Panics
    ///
    /// Panics if the instruction pointer is outside the bytecode.
    fn read_byte(&mut self) -> u8 {
        let byte = self.chunk.code()[self.ip];
        self.ip += 1;
        byte
    }

    /// Reads a little-endian unsigned 16-bit integer at the instruction pointer,
    /// returning it as a `usize` and advancing the pointer by two bytes.
    ///
    /// # Panics
    ///
    /// Panics if fewer than two bytes remain at the instruction pointer.
    fn read_u16(&mut self) -> usize {
        decode_u16_le(&[self.read_byte(), self.read_byte()])
    }

    /// Returns the global name whose index is the byte at the instruction
    /// pointer, then advances the pointer by one byte.
    fn read_global(&mut self) -> Str {
        let idx = self.read_byte() as usize;
        self.chunk.globals()[idx]
    }

    /// Returns the constant value whose index is the byte at the instruction
    /// pointer, then advances the pointer.
    fn read_constant(&mut self) -> Value {
        let idx = self.read_byte() as usize;
        self.chunk.values()[idx]
    }

    /// Reads a little-endian constant index and advances the instruction pointer by two bytes.
    fn read_constant_16(&mut self) -> Value {
        let idx = self.read_u16();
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
                self.reset();
                Error::Runtime(e)
            })?;

            if self.ip >= self.chunk.code().len() {
                break Ok(());
            }
        }
    }

    fn reset(&mut self) {
        self.chunk = Chunk::new();
        self.stack.clear();
        self.ip = 0;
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
            OpCode::OP_CONST_16 => {
                let constant = self.read_constant_16();
                self.stack.push(constant)?;
            }
            OpCode::OP_POP => {
                self.stack.pop().unwrap();
            }
            OpCode::OP_GET_LOCAL => {
                let slot = self.read_byte() as usize;
                let value = self.stack[slot];
                self.stack.push(value)?;
            }
            OpCode::OP_SET_LOCAL => {
                let slot = self.read_byte() as usize;
                self.stack[slot] = *self.stack.peek(0).unwrap();
            }
            OpCode::OP_GET_GLOBAL => {
                let name = self.read_global();
                let Some(value) = self.globals.get(&name) else {
                    return Err(self.error(format!("undefined variable '{name}'")));
                };
                self.stack.push(*value)?;
            }
            OpCode::OP_SET_GLOBAL => {
                let name = self.read_global();
                let Some(value) = self.globals.get_mut(&name) else {
                    return Err(self.error(format!("undefined variable '{name}'")));
                };
                *value = *self.stack.peek(0).unwrap();
            }
            OpCode::OP_DEF_GLOBAL => {
                let name = self.read_global();
                self.globals.insert(name, *self.stack.peek(0).unwrap());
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
                let value = (!value).map_err(|err| err.on(self.line()))?;
                self.stack.push(value).unwrap();
            }
            OpCode::OP_NEG => {
                let value = self.stack.pop().unwrap();
                let value = (-value).map_err(|err| err.on(self.line()))?;
                self.stack.push(value).unwrap();
            }
            OpCode::OP_PRINT => {
                let value = self.stack.pop().unwrap();
                println!("{}", value);
            }
            OpCode::OP_ASSERT_BOOL => {
                let value = self.stack.peek(0).unwrap();
                let Value::boolean(cond) = value else {
                    let found = value.type_name();
                    return Err(self.error(format!("expected boolean condition, found {found}")));
                };
            }
            OpCode::OP_JUMP_IF_FALSE => {
                let jump = self.read_u16();
                let value = self.stack.peek(0).unwrap();
                let Value::boolean(cond) = value else {
                    let found = value.type_name();
                    return Err(self.error(format!("expected boolean condition, found {found}")));
                };
                if !cond {
                    self.ip += jump;
                }
            }
            OpCode::OP_JUMP => {
                let jump = self.read_u16();
                self.ip += jump;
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

    fn error(&mut self, msg: impl Into<String>) -> color_eyre::Report {
        located!(msg.into(), self.line()).into()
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
    use crate::alloc::intern_str;
    use crate::errors::{StringError, assert_located};
    use crate::value::Error as ValueError;

    use rstest::rstest;

    #[rstest]
    #[case(0, 42)]
    #[case(1, 0)]
    #[case(2, 255)]
    fn read_byte_advances_position(#[case] position: usize, #[case] expected: u8) {
        let mut vm = VM::new();
        for byte in [42, 0, 255] {
            vm.chunk.write_byte(byte, 1);
        }
        vm.ip = position;

        assert_eq!(vm.read_byte(), expected);
        assert_eq!(vm.ip, position + 1);
    }

    #[rstest]
    #[case(0, 1.5)]
    #[case(1, -2.0)]
    fn read_constant_returns_value(#[case] index: u8, #[case] expected: f64) {
        let mut vm = VM::new();
        vm.chunk.add_constant((1.5).into());
        vm.chunk.add_constant((-2.0).into());
        vm.chunk.write_byte(index, 1);

        assert_eq!(vm.read_constant(), expected.into());
        assert_eq!(vm.ip, 1);
    }

    #[rstest]
    #[case::first_wide_index(256, [0x00, 0x01])]
    #[case::both_bytes_set(0x01_02, [0x02, 0x01])]
    #[case::largest_index(0xff_ff, [0xff, 0xff])]
    fn read_constant_16_returns_value(#[case] index: usize, #[case] bytes: [u8; 2]) {
        let mut vm = VM::new();
        for _ in 0..index {
            vm.chunk.add_constant(Value::nil);
        }
        vm.chunk.add_constant(1.5.into());
        for byte in bytes {
            vm.chunk.write_byte(byte, 1);
        }

        assert_eq!(vm.read_constant_16(), 1.5.into());
        assert_eq!(vm.ip, 2);
    }

    #[rstest]
    #[case::nil(OpCode::OP_NIL, Value::nil)]
    #[case::true_literal(OpCode::OP_TRUE, true.into())]
    #[case::false_literal(OpCode::OP_FALSE, false.into())]
    fn op_literal_pushes_value(#[case] opcode: OpCode, #[case] expected: Value) {
        let mut vm = VM::new();
        vm.chunk.write_opcode(opcode, 1);
        vm.run().unwrap();

        assert_eq!(vm.stack.as_slice(), &[expected]);
    }

    #[rstest]
    #[case(Value::nil)]
    #[case(true.into())]
    #[case(false.into())]
    #[case(42.5.into())]
    fn op_constant_pushes_constant(#[case] value: Value) {
        let mut vm = VM::new();
        vm.chunk.write_constant(value, 1);

        vm.run().unwrap();

        assert_eq!(vm.stack.as_slice(), &[value]);
    }

    #[test]
    fn op_constant_16_pushes_constant() {
        let mut vm = VM::new();
        for _ in 0..256 {
            vm.chunk.add_constant(Value::nil);
        }

        vm.chunk.write_constant(true.into(), 1);

        vm.run().unwrap();

        assert_eq!(vm.stack.as_slice(), &[Value::from(true)]);
    }

    #[rstest]
    #[case::add(OpCode::OP_ADD, 10.0)]
    #[case::subtract(OpCode::OP_SUB, 6.0)]
    #[case::multiply(OpCode::OP_MUL, 16.0)]
    #[case::divide(OpCode::OP_DIV, 4.0)]
    fn op_binary_pushes_result(#[case] opcode: OpCode, #[case] expected: f64) {
        let mut vm = VM::new();
        vm.chunk.write_opcode(opcode, 1);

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
        let mut vm = VM::new();
        vm.chunk.write_opcode(opcode, 1);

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
        let mut vm = VM::new();
        vm.chunk.write_opcode(opcode, 1);

        vm.stack.push(left.into()).unwrap();
        vm.stack.push(right.into()).unwrap();
        vm.run().unwrap();

        assert_eq!(vm.stack.as_slice(), &[expected.into()]);
    }

    #[rstest]
    #[case::false_boolean(false.into(), true)]
    #[case::true_boolean(true.into(), false)]
    fn op_not_inverts_booleans(#[case] operand: Value, #[case] expected: bool) {
        let mut vm = VM::new();
        vm.chunk.write_opcode(OpCode::OP_NOT, 1);

        vm.stack.push(operand).unwrap();
        vm.run().unwrap();

        assert_eq!(vm.stack.as_slice(), &[expected.into()]);
    }

    #[rstest]
    #[case(8.0, -8.0)]
    #[case(-8.0, 8.0)]
    #[case(0.0, -0.0)]
    fn op_negate_pushes_result(#[case] operand: f64, #[case] expected: f64) {
        let mut vm = VM::new();
        vm.chunk.write_opcode(OpCode::OP_NEG, 1);

        vm.stack.push(operand.into()).unwrap();

        vm.run().unwrap();
        assert_eq!(vm.stack.as_slice(), &[Value::from(expected)]);
    }

    #[track_caller]
    fn unary_error(opcode: OpCode, operand: Value) -> color_eyre::Report {
        let mut vm = VM::new();
        vm.chunk.write_opcode(opcode, 3);

        // Leave a value below the operand to check that the error clears the stack.
        vm.stack.push(Value::nil).unwrap();
        vm.stack.push(operand).unwrap();

        let Error::Runtime(err) = vm.run().unwrap_err() else {
            panic!("expected a runtime error");
        };
        assert!(vm.stack.is_empty());
        err
    }

    #[rstest]
    #[case::nil(Value::nil)]
    #[case::true_boolean(true.into())]
    #[case::false_boolean(false.into())]
    #[case::string(Value::string(intern_str("42")))]
    fn op_negate_rejects_non_numbers(#[case] operand: Value) {
        let err = unary_error(OpCode::OP_NEG, operand);
        let expected = ValueError::InvalidNeg {
            operand: operand.type_name(),
        };
        assert_located::<ValueError>(err, 3, &expected.to_string());
    }

    #[track_caller]
    fn binary_error(opcode: OpCode, left: Value, right: Value) -> color_eyre::Report {
        let mut vm = VM::new();
        vm.chunk.write_opcode(opcode, 1);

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
        let mut vm = VM::new();
        vm.chunk.write_opcode(OpCode::OP_EQ, 1);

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
        let mut vm = VM::new();
        vm.chunk.write_opcode(opcode, 1);

        vm.stack.push(1.0.into()).unwrap();
        vm.stack.push(2.0.into()).unwrap();
        vm.run().unwrap();

        assert_eq!(vm.stack.as_slice(), &[1.0.into()]);
    }

    #[test]
    fn op_add_concatenates_strings() {
        let mut vm = VM::new();
        vm.chunk.write_opcode(OpCode::OP_ADD, 1);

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

    #[test]
    fn read_global_returns_the_indexed_name_and_advances_ip() {
        let mut vm = VM::new();
        vm.chunk.add_global_name(intern_str("x"));
        vm.chunk.add_global_name(intern_str("y"));
        vm.chunk.write_byte(1, 1);

        assert_eq!(vm.read_global(), intern_str("y"));
        assert_eq!(vm.ip, 1);
    }

    #[test]
    fn op_def_global_pops_and_stores_the_top_value() {
        let mut vm = VM::new();
        let name = intern_str("answer");
        vm.chunk.write_global(OpCode::OP_DEF_GLOBAL, name, 1);
        vm.stack.push(1.0.into()).unwrap();
        vm.stack.push(42.0.into()).unwrap();

        vm.run().unwrap();

        assert_eq!(vm.globals[&name], Value::number(42.0));
        assert_eq!(vm.stack.as_slice(), &[1.0.into()]);
    }

    #[test]
    fn op_def_global_replaces_an_existing_value() {
        let mut vm = VM::new();
        let name = intern_str("x");
        vm.globals.insert(name, 1.0.into());
        vm.chunk.write_global(OpCode::OP_DEF_GLOBAL, name, 1);
        vm.stack.push(2.0.into()).unwrap();

        vm.run().unwrap();

        assert_eq!(vm.globals[&name], Value::number(2.0));
    }

    #[test]
    fn op_get_global_pushes_the_value() {
        let mut vm = VM::new();
        let name = intern_str("answer");
        vm.globals.insert(name, 42.0.into());
        vm.chunk.write_global(OpCode::OP_GET_GLOBAL, name, 1);

        vm.run().unwrap();

        assert_eq!(vm.stack.as_slice(), &[Value::number(42.0)]);
        assert_eq!(vm.globals[&name], Value::number(42.0));
    }

    #[rstest]
    #[case::get(OpCode::OP_GET_GLOBAL)]
    #[case::set(OpCode::OP_SET_GLOBAL)]
    fn global_access_reports_undefined_variable(#[case] opcode: OpCode) {
        let mut vm = VM::new();
        let name = intern_str("x");
        vm.chunk.write_global(opcode, name, 3);
        if opcode == OpCode::OP_SET_GLOBAL {
            vm.stack.push(42.0.into()).unwrap();
        }

        let Error::Runtime(err) = vm.run().unwrap_err() else {
            panic!("expected a runtime error");
        };
        assert_located::<StringError>(err, 3, "undefined variable 'x'");
        assert!(!vm.globals.contains_key(&name));
    }

    #[test]
    fn uninitialized_global_defaults_to_nil() {
        let mut vm = VM::new();
        vm.interpret("var x; var y = x;").unwrap();

        assert_eq!(vm.globals[&intern_str("y")], Value::nil);
    }

    #[test]
    fn reads_use_the_latest_global_value() {
        let mut vm = VM::new();
        vm.interpret("var x = 1; var x = 2; var y = x;").unwrap();

        assert_eq!(vm.globals[&intern_str("y")], Value::number(2.0));
    }

    #[rstest]
    #[case::self_initializer("var x = x;")]
    #[case::assignment("x = 42;")]
    #[case::and_rhs("true && x;")]
    #[case::or_rhs("false || x;")]
    fn interpret_reports_undefined_global(#[case] source: &str) {
        let mut vm = VM::new();
        let Error::Runtime(err) = vm.interpret(source).unwrap_err() else {
            panic!("expected a runtime error");
        };

        assert_located::<StringError>(err, 1, "undefined variable 'x'");
        assert!(!vm.globals.contains_key(&intern_str("x")));
    }

    #[test]
    fn redeclaration_initializer_reads_the_previous_value() {
        let mut vm = VM::new();
        vm.interpret("var x = 1; var x = x + 1;").unwrap();

        assert_eq!(vm.globals[&intern_str("x")], Value::number(2.0));
    }

    #[test]
    fn globals_persist_across_interpret_calls() {
        let mut vm = VM::new();
        vm.interpret("var x = 1;").unwrap();
        vm.interpret("var y = x + 1;").unwrap();

        assert_eq!(vm.globals[&intern_str("x")], Value::number(1.0));
        assert_eq!(vm.globals[&intern_str("y")], Value::number(2.0));

        vm.interpret("x = 42;").unwrap();
        vm.interpret("var y = x;").unwrap();

        assert_eq!(vm.globals[&intern_str("x")], Value::number(42.0));
        assert_eq!(vm.globals[&intern_str("y")], Value::number(42.0));
    }

    #[test]
    fn interpret_accepts_empty_input() {
        let mut vm = VM::new();
        vm.interpret("").unwrap();
    }

    #[test]
    fn interpret_runs_the_next_input_after_a_runtime_error() {
        let mut vm = VM::new();
        let err = vm.interpret("-true;").unwrap_err();
        assert!(matches!(err, Error::Runtime(_)));

        vm.interpret("var x = 42;").unwrap();

        assert_eq!(vm.globals[&intern_str("x")], Value::number(42.0));
    }

    #[test]
    fn op_set_global_updates_the_value_and_keeps_it_on_the_stack() {
        let mut vm = VM::new();
        let name = intern_str("x");
        vm.globals.insert(name, 1.0.into());
        vm.chunk.write_global(OpCode::OP_SET_GLOBAL, name, 1);
        vm.stack.push(42.0.into()).unwrap();

        vm.run().unwrap();

        assert_eq!(vm.globals[&name], Value::number(42.0));
        assert_eq!(vm.stack.as_slice(), &[Value::number(42.0)]);
    }

    #[test]
    fn assignment_returns_the_assigned_value() {
        let mut vm = VM::new();
        vm.interpret("var x = 1; var y = x = 42;").unwrap();

        assert_eq!(vm.globals[&intern_str("x")], Value::number(42.0));
        assert_eq!(vm.globals[&intern_str("y")], Value::number(42.0));
    }

    #[test]
    fn op_get_local_pushes_the_value() {
        let mut vm = VM::new();
        vm.chunk.write_byte(0, 1);
        vm.stack.push(10.0.into()).unwrap();
        vm.stack.push(20.0.into()).unwrap();

        vm.dispatch(OpCode::OP_GET_LOCAL).unwrap();

        assert_eq!(
            vm.stack.as_slice(),
            &[10.0.into(), 20.0.into(), 10.0.into()]
        );
    }

    #[test]
    fn op_set_local_updates_the_value_and_keeps_it_on_the_stack() {
        let mut vm = VM::new();
        vm.chunk.write_byte(0, 1);
        vm.stack.push(10.0.into()).unwrap();
        vm.stack.push(20.0.into()).unwrap();
        vm.stack.push(30.0.into()).unwrap();

        vm.dispatch(OpCode::OP_SET_LOCAL).unwrap();

        assert_eq!(
            vm.stack.as_slice(),
            &[30.0.into(), 20.0.into(), 30.0.into()]
        );
    }

    #[test]
    fn op_get_local_reports_stack_overflow() {
        let mut vm = VM::new();
        vm.chunk.write_byte(0, 1);
        for i in 0..1024 {
            vm.stack.push((i as f64).into()).unwrap();
        }
        let before = vm.stack.as_slice().to_vec();

        let err = vm.dispatch(OpCode::OP_GET_LOCAL).unwrap_err();

        assert!(err.is::<crate::alloc::stack::StackOverflow>());
        assert_eq!(vm.stack.as_slice(), before);
    }

    #[test]
    #[cfg_attr(
        feature = "trace",
        ignore = "local instruction formatting is unimplemented"
    )]
    fn local_assignment_leaves_the_shadowed_global_unchanged() {
        let mut vm = VM::new();
        vm.interpret("var a = 1; { var a = 2; a = 3; }").unwrap();

        assert_eq!(vm.globals[&intern_str("a")], Value::number(1.0));
        assert!(vm.stack.is_empty());
    }

    #[rstest]
    #[case::false_literal(false.into(), 260)]
    #[case::true_literal(true.into(), 2)]
    fn op_jump_if_false_jumps_only_for_false(#[case] cond: Value, #[case] ip: usize) {
        let mut vm = VM::new();
        // Calling dispatch directly starts ip at the operand. These bytes encode
        // 258 in little-endian order, so ip advances to 2 or jumps to 2 + 258.
        vm.chunk.write_byte(0x02, 1);
        vm.chunk.write_byte(0x01, 1);
        vm.stack.push(cond).unwrap();

        vm.dispatch(OpCode::OP_JUMP_IF_FALSE).unwrap();

        assert_eq!(vm.ip, ip);
        assert_eq!(vm.stack.as_slice(), &[cond]);
    }

    #[test]
    fn op_jump_advances_from_the_end_of_the_operand() {
        let mut vm = VM::new();
        vm.chunk.write_byte(0x02, 1);
        vm.chunk.write_byte(0x01, 1);
        vm.stack.push(true.into()).unwrap();

        vm.dispatch(OpCode::OP_JUMP).unwrap();

        assert_eq!(vm.ip, 260);
        assert_eq!(vm.stack.as_slice(), &[Value::from(true)]);
    }

    #[test]
    #[cfg_attr(
        feature = "trace",
        ignore = "local instruction formatting is unimplemented"
    )]
    fn if_without_else_discards_the_false_condition() {
        let mut vm = VM::new();
        vm.interpret("var result; if false {} { var x = 42; result = x; }")
            .unwrap();

        assert_eq!(vm.globals[&intern_str("result")], Value::number(42.0));
        assert!(vm.stack.is_empty());
    }

    #[rstest]
    #[case::then_branch("true", 11.0)]
    #[case::else_branch("false", 12.0)]
    fn if_executes_only_the_selected_branch(#[case] cond: &str, #[case] expected: f64) {
        let mut vm = VM::new();
        let source =
            format!("var x = 0; if {cond} {{ x = x + 1; }} else {{ x = x + 2; }} x = x + 10;");
        vm.interpret(&source).unwrap();

        assert_eq!(vm.globals[&intern_str("x")], Value::number(expected));
        assert!(vm.stack.is_empty());
    }

    #[test]
    fn nested_if_jumps_to_the_inner_else() {
        let mut vm = VM::new();
        let source = "var x = 0;
            if true {
                if false { x = 1; } else { x = 2; }
            } else { x = 3; }";
        vm.interpret(source).unwrap();

        assert_eq!(vm.globals[&intern_str("x")], Value::number(2.0));
        assert!(vm.stack.is_empty());
    }

    #[rstest]
    #[case::and_left("false && true", false.into())]
    #[case::and_right("true && false", false.into())]
    #[case::or_left("true || false", true.into())]
    #[case::or_right("false || true", true.into())]
    #[case::nested("false || true && true", true.into())]
    fn logical_expression_returns_the_selected_operand(
        #[case] expr: &str,
        #[case] expected: Value,
    ) {
        let mut vm = VM::new();
        vm.interpret(&format!("var result = {expr};")).unwrap();

        assert_eq!(vm.globals[&intern_str("result")], expected);
        assert!(vm.stack.is_empty());
    }

    #[rstest]
    #[case::and("false && undefined;")]
    #[case::or("true || undefined;")]
    #[case::nested("true || false && undefined;")]
    fn logical_expression_skips_the_right_operand(#[case] source: &str) {
        let mut vm = VM::new();
        vm.interpret(source).unwrap();

        assert!(vm.stack.is_empty());
    }

    #[rstest]
    #[case::nil(Value::nil)]
    #[case::number(0.0.into())]
    #[case::string(Value::string(intern_str("true")))]
    fn op_not_rejects_non_booleans(#[case] operand: Value) {
        let err = unary_error(OpCode::OP_NOT, operand);
        let expected = ValueError::InvalidNot {
            operand: operand.type_name(),
        };
        assert_located::<ValueError>(err, 3, &expected.to_string());
    }

    #[rstest]
    #[case::nil("if nil {}", 1, "nil")]
    #[case::zero("if 0 {}", 1, "number")]
    #[case::string("if \"true\" {}", 1, "string")]
    #[case::multiline("if\n42 {}", 1, "number")]
    #[case::and("nil\n&& undefined;", 2, "nil")]
    #[case::or("0\n|| undefined;", 2, "number")]
    fn interpret_rejects_non_boolean_conditions(
        #[case] source: &str,
        #[case] line: usize,
        #[case] found: &str,
    ) {
        let mut vm = VM::new();
        let Error::Runtime(err) = vm.interpret(source).unwrap_err() else {
            panic!("expected a runtime error");
        };

        let expected = format!("expected boolean condition, found {found}");
        assert_located::<StringError>(err, line, &expected);
        assert!(vm.stack.is_empty());
    }

    #[rstest]
    #[case::and_number("true && 42;", 1, "number")]
    #[case::or_number("false || 42;", 1, "number")]
    #[case::and_nil("true\n&&\nnil;", 2, "nil")]
    #[case::or_string("false\n||\n\"true\";", 2, "string")]
    fn logical_expression_rejects_non_boolean_right_operand(
        #[case] source: &str,
        #[case] line: usize,
        #[case] found: &str,
    ) {
        let mut vm = VM::new();
        let Error::Runtime(err) = vm.interpret(source).unwrap_err() else {
            panic!("expected a runtime error");
        };

        let expected = format!("expected boolean condition, found {found}");
        assert_located::<StringError>(err, line, &expected);
        assert!(vm.stack.is_empty());
    }
}
