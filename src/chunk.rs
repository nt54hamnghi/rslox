use crate::alloc::string::Str;
use crate::opcode::OpCode;
use crate::value::Value;

#[derive(Debug, Clone, Copy)]
#[cfg_attr(test, derive(PartialEq))]
struct LineStart {
    // offset of the instructions at the start of this line
    offset: usize,
    // the line number
    line: usize,
}

#[derive(Debug, Default)]
pub struct Chunk {
    code: Vec<u8>,
    consts: Vec<Value>,
    globals: Vec<Str>,
    lines: Vec<LineStart>,
}

impl Chunk {
    /// Creates an empty chunk with no instructions or constants.
    pub fn new() -> Chunk {
        Self::default()
    }

    pub fn code(&self) -> &[u8] {
        &self.code
    }

    pub fn code_mut(&mut self) -> &mut [u8] {
        &mut self.code
    }

    pub fn globals(&self) -> &[Str] {
        &self.globals
    }

    pub fn values(&self) -> &[Value] {
        &self.consts
    }

    /// Appends a byte and records the source line where it occurred.
    pub fn write_byte(&mut self, byte: u8, line: usize) {
        self.code.push(byte);

        if self.lines.last().is_some_and(|last| last.line == line) {
            return;
        }

        self.lines.push(LineStart {
            offset: self.code().len() - 1,
            line,
        });
    }

    /// Appends an opcode and records the source line where it occurred.
    pub fn write_opcode(&mut self, opcode: OpCode, line: usize) {
        self.write_byte(opcode as u8, line);
    }

    /// Adds a value to the constant table and writes an instruction to load it.
    ///
    /// If the value's index fits in 8 bits, it is encoded as a one-byte operand
    /// using `OP_CONST`. If it fits in 16 bits, it is encoded as a two-byte
    /// little-endian operand using `OP_CONST_16`.
    ///
    /// Records `line` for the opcode and all operand bytes.
    ///
    /// # Panics
    ///
    /// Panics if the index into the constant table does not fit in 16 bits.
    pub fn write_constant(&mut self, value: Value, line: usize) {
        let idx = self.add_constant(value);

        if let Ok(byte) = u8::try_from(idx) {
            self.write_opcode(OpCode::OP_CONST, line);
            self.write_byte(byte, line);
            return;
        }

        self.write_opcode(OpCode::OP_CONST_16, line);
        for byte in (idx as u16).to_le_bytes() {
            self.write_byte(byte, line);
        }
    }

    /// Adds a value to the constant table and returns its index.
    ///
    /// # Panics
    ///
    /// Panics if the table already contains 65,536 constants.
    pub fn add_constant(&mut self, value: Value) -> usize {
        assert!(self.consts.len() < 2usize.pow(16));
        self.consts.push(value);
        self.consts.len() - 1
    }

    /// Writes an `opcode` that refers to a global name
    ///
    /// Records `line` as the source line for the entire instruction.
    ///
    /// # Panics
    ///
    /// Panics if the name is new and the chunk already contains
    /// 256 distinct global names.
    pub fn write_global(&mut self, opcode: OpCode, name: Str, line: usize) {
        let idx = self.add_global_name(name);
        let byte = u8::try_from(idx).unwrap();
        self.write_opcode(opcode, line);
        self.write_byte(byte, line);
    }

    /// Adds a global name and returns its index.
    ///
    /// If the name already exists, returns its existing index.
    ///
    /// # Panics
    ///
    /// Panics if the name is new and the chunk already contains
    /// 256 distinct global names.
    pub fn add_global_name(&mut self, name: Str) -> usize {
        match self.globals.iter().position(|s| *s == name) {
            Some(idx) => idx,
            None => {
                assert!(self.globals.len() < 2usize.pow(8));
                self.globals.push(name);
                self.globals.len() - 1
            }
        }
    }

    /// Returns the source line associated with the byte at `offset` in the
    /// chunk's bytecode.
    ///
    /// # Panics
    ///
    /// Panics if `offset` is greater than or equal to the bytecode length.
    pub fn get_line(&self, offset: usize) -> usize {
        assert!(offset < self.code().len());

        let mut start = 0;
        let mut end = self.lines.len() - 1;
        loop {
            let mid = (end + start) / 2;
            if offset < self.lines[mid].offset {
                end = mid - 1;
            } else if mid == self.lines.len() - 1 || offset < self.lines[mid + 1].offset {
                return self.lines[mid].line;
            } else {
                start = mid + 1;
            }
        }
    }

    #[must_use]
    pub fn iter(&self) -> ChunkIterator<'_> {
        ChunkIterator::new(self)
    }
}

#[cfg(feature = "trace")]
impl Chunk {
    pub fn disasemble(&self, name: &str) {
        println!("=={name:^16}==");
        for (offset, opcode) in self.iter() {
            self.disasemble_instruction(offset, opcode);
        }
        println!("{}\n", "=".repeat(20));
    }

    pub fn disasemble_instruction(&self, offset: usize, opcode: OpCode) {
        print!("{offset:04} ");
        if offset > 0 && self.get_line(offset) == self.get_line(offset - 1) {
            print!("   | ");
        } else {
            print!("{:04} ", self.get_line(offset));
        }

        println!("{}", self.format_instruction(offset, opcode));
    }

    fn format_instruction(&self, offset: usize, opcode: OpCode) -> String {
        match opcode {
            OpCode::OP_GET_LOCAL | OpCode::OP_SET_LOCAL => todo!(),
            OpCode::OP_JUMP_IF_FALSE | OpCode::OP_JUMP => {
                let bytes = &self.code[offset + 1..=offset + 2];
                let distance = decode_u16_le(bytes);
                let target = offset + 3 + distance;
                format!("{:<18} {distance:>4} -> {target:04}", opcode.to_string())
            }
            OpCode::OP_GET_GLOBAL | OpCode::OP_DEF_GLOBAL | OpCode::OP_SET_GLOBAL => {
                let index = self.code[offset + 1] as usize;
                let name = self.globals[index];
                format!("{:<18} {index:>4} {name}", opcode.to_string())
            }
            OpCode::OP_CONST => {
                let index = self.code[offset + 1] as usize;
                let value = self.consts[index];
                format!("{:<18} {index:>4} {value:?}", opcode.to_string())
            }
            OpCode::OP_CONST_16 => {
                let bytes = &self.code[offset + 1..=offset + 2];
                let index = decode_u16_le(bytes);
                let value = self.consts[index];
                format!("{:<18} {index:>4} {value:?}", opcode.to_string())
            }
            OpCode::OP_NIL
            | OpCode::OP_TRUE
            | OpCode::OP_FALSE
            | OpCode::OP_POP
            | OpCode::OP_EQ
            | OpCode::OP_GT
            | OpCode::OP_LT
            | OpCode::OP_NE
            | OpCode::OP_GE
            | OpCode::OP_LE
            | OpCode::OP_ADD
            | OpCode::OP_SUB
            | OpCode::OP_MUL
            | OpCode::OP_DIV
            | OpCode::OP_NOT
            | OpCode::OP_NEG
            | OpCode::OP_ASSERT_BOOL
            | OpCode::OP_PRINT
            | OpCode::OP_RET => opcode.to_string(),
        }
    }
}

#[derive(Debug)]
pub struct ChunkIterator<'chunk> {
    chunk: &'chunk Chunk,
    offset: usize,
}

impl<'chunk> ChunkIterator<'chunk> {
    fn new(chunk: &'chunk Chunk) -> Self {
        Self { chunk, offset: 0 }
    }
}

impl<'chunk> Iterator for ChunkIterator<'chunk> {
    type Item = (usize, OpCode); // (offset, opcode)

    fn next(&mut self) -> Option<Self::Item> {
        let offset = self.offset;
        let code = &self.chunk.code;

        let byte = *code.get(offset)?;
        let Ok(opcode) = byte.try_into() else {
            eprintln!("unknown opcode {byte}");
            self.offset = offset + 1;
            return self.next();
        };

        match opcode {
            OpCode::OP_CONST
            | OpCode::OP_DEF_GLOBAL
            | OpCode::OP_GET_GLOBAL
            | OpCode::OP_SET_GLOBAL
            | OpCode::OP_GET_LOCAL
            | OpCode::OP_SET_LOCAL => {
                self.offset = offset + 2;
                Some((offset, opcode))
            }
            OpCode::OP_CONST_16 | OpCode::OP_JUMP_IF_FALSE | OpCode::OP_JUMP => {
                self.offset = offset + 3;
                Some((offset, opcode))
            }
            OpCode::OP_NIL
            | OpCode::OP_TRUE
            | OpCode::OP_FALSE
            | OpCode::OP_POP
            | OpCode::OP_EQ
            | OpCode::OP_GT
            | OpCode::OP_LT
            | OpCode::OP_NE
            | OpCode::OP_GE
            | OpCode::OP_LE
            | OpCode::OP_ADD
            | OpCode::OP_SUB
            | OpCode::OP_MUL
            | OpCode::OP_DIV
            | OpCode::OP_NOT
            | OpCode::OP_NEG
            | OpCode::OP_ASSERT_BOOL
            | OpCode::OP_PRINT
            | OpCode::OP_RET => {
                self.offset = offset + 1;
                Some((offset, opcode))
            }
        }
    }
}

/// Reads a 16-bit unsigned integer from two little-endian bytes.
///
/// # Panics
///
/// Panics if `bytes` does not contain exactly two bytes.
pub fn decode_u16_le(bytes: &[u8]) -> usize {
    let bytes = bytes.try_into().expect("bytes to have length of 2");
    u16::from_le_bytes(bytes) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloc::intern_str;

    use rstest::rstest;

    #[test]
    fn new_chunk_is_empty() {
        let chunk = Chunk::new();

        assert!(chunk.code.is_empty());
        assert!(chunk.consts.is_empty());
        assert!(chunk.lines.is_empty());
    }

    #[test]
    fn default_chunk_is_empty() {
        let chunk = Chunk::default();

        assert!(chunk.code.is_empty());
        assert!(chunk.consts.is_empty());
        assert!(chunk.lines.is_empty());
    }

    #[rstest]
    #[case(0, 1)]
    #[case(u8::MAX, 42)]
    fn write_byte_appends_a_byte_and_its_line(#[case] byte: u8, #[case] line: usize) {
        let mut chunk = Chunk::new();

        chunk.write_byte(byte, line);

        assert_eq!(chunk.code, [byte]);
        assert_eq!(chunk.lines, [LineStart { offset: 0, line }]);
    }

    #[test]
    fn write_byte_records_starts_of_consecutive_line_runs() {
        let mut chunk = Chunk::new();

        chunk.write_byte(0, 10);
        chunk.write_byte(1, 10);
        chunk.write_byte(2, 11);
        chunk.write_byte(3, 11);

        assert_eq!(chunk.code, [0, 1, 2, 3]);
        assert_eq!(
            chunk.lines,
            [
                LineStart {
                    offset: 0,
                    line: 10
                },
                LineStart {
                    offset: 2,
                    line: 11
                },
            ]
        );
    }

    #[rstest]
    #[case(0, 0)]
    #[case(1, 0)]
    #[case(2, 1)]
    #[case(3, 1)]
    #[case(4, 2)]
    fn get_line_returns_the_line_for_each_offset(#[case] offset: usize, #[case] expected: usize) {
        let mut chunk = Chunk::new();
        chunk.write_byte(0, 0);
        chunk.write_byte(1, 0);
        chunk.write_byte(2, 1);
        chunk.write_byte(3, 1);
        chunk.write_byte(4, 2);

        assert_eq!(chunk.get_line(offset), expected);
    }

    #[test]
    fn get_line_handles_decreasing_source_lines() {
        let mut chunk = Chunk::new();

        chunk.write_byte(0, 10);
        chunk.write_byte(1, 11);
        chunk.write_byte(2, 10);
        chunk.write_byte(3, 10);

        assert_eq!(chunk.get_line(0), 10);
        assert_eq!(chunk.get_line(1), 11);
        assert_eq!(chunk.get_line(2), 10);
        assert_eq!(chunk.get_line(3), 10);
    }

    #[rstest]
    #[case(OpCode::OP_CONST, 1)]
    #[case(OpCode::OP_RET, 42)]
    fn write_opcode_appends_an_opcode_and_its_line(#[case] opcode: OpCode, #[case] line: usize) {
        let mut chunk = Chunk::new();

        chunk.write_opcode(opcode, line);

        assert_eq!(chunk.code, [opcode as u8]);
        assert_eq!(chunk.lines, [LineStart { offset: 0, line }]);
    }

    #[test]
    fn add_constant_returns_its_index() {
        let mut chunk = Chunk::new();

        assert_eq!(chunk.add_constant(1.5.into()), 0);
        assert_eq!(chunk.add_constant((-2.0).into()), 1);
        assert_eq!(chunk.consts, [1.5, -2.0].map(Value::from));
    }

    #[test]
    fn write_constant_adds_the_value_and_its_instruction() {
        let mut chunk = Chunk::new();
        chunk.write_constant(8.5.into(), 0);

        assert_eq!(chunk.code, [OpCode::OP_CONST as u8, 0]);
        assert_eq!(chunk.consts, [Value::from(8.5)]);
        assert_eq!(chunk.lines, [LineStart { offset: 0, line: 0 }]);
    }

    #[rstest]
    #[case(255, OpCode::OP_CONST, vec![0xff])]
    #[case(256, OpCode::OP_CONST_16, vec![0x00, 0x01])]
    #[case(0x01_02, OpCode::OP_CONST_16, vec![0x02, 0x01])]
    #[case(0xff_ff, OpCode::OP_CONST_16, vec![0xff, 0xff])]
    fn write_constant_encodes_the_index(
        #[case] index: usize,
        #[case] opcode: OpCode,
        #[case] operands: Vec<u8>,
    ) {
        let mut chunk = Chunk::new();
        chunk.consts.resize(index, 0.0.into());

        chunk.write_constant(8.5.into(), 42);

        assert_eq!(chunk.consts.len(), index + 1);
        assert_eq!(chunk.consts[index], 8.5.into());

        let mut expected = vec![opcode as u8];
        expected.extend(operands);
        assert_eq!(chunk.code, expected);
        assert_eq!(
            chunk.lines,
            [LineStart {
                offset: 0,
                line: 42
            }]
        );
    }

    #[test]
    #[should_panic(expected = "assertion failed: self.consts.len() < 2usize.pow(16)")]
    fn write_constant_rejects_an_index_larger_than_16_bits() {
        let mut chunk = Chunk::new();
        chunk.consts.resize(0x01_00_00, 0.0.into());

        chunk.write_constant(8.5.into(), 42);
    }

    #[test]
    fn iterator_is_empty_for_an_empty_chunk() {
        let chunk = Chunk::new();

        assert!(chunk.iter().next().is_none());
    }

    #[test]
    fn iterator_decodes_constant_instruction() {
        let mut chunk = Chunk::new();
        chunk.write_constant(1.5.into(), 0);
        let items: Vec<(usize, OpCode)> = chunk.iter().collect();

        assert_eq!(items.len(), 1);
        let (offset, opcode) = items[0];
        assert_eq!(offset, 0);
        assert_eq!(opcode, OpCode::OP_CONST);
    }

    #[rstest]
    #[case::constant(OpCode::OP_CONST_16)]
    #[case::jump_if_false(OpCode::OP_JUMP_IF_FALSE)]
    #[case::jump(OpCode::OP_JUMP)]
    fn iterator_skips_two_byte_operands(#[case] opcode: OpCode) {
        let mut chunk = Chunk::new();
        chunk.write_opcode(opcode, 0);
        chunk.write_byte(0, 0);
        chunk.write_byte(1, 0);
        chunk.write_opcode(OpCode::OP_RET, 0);
        let items: Vec<(usize, OpCode)> = chunk.iter().collect();

        assert_eq!(items, [(0, opcode), (3, OpCode::OP_RET)]);
    }

    #[test]
    fn iterator_decodes_return_instruction() {
        let mut chunk = Chunk::new();
        chunk.write_opcode(OpCode::OP_RET, 0);
        let items: Vec<(usize, OpCode)> = chunk.iter().collect();

        assert_eq!(items.len(), 1);
        let (offset, opcode) = items[0];
        assert_eq!(offset, 0);
        assert_eq!(opcode, OpCode::OP_RET);
    }

    #[rstest::rstest]
    #[case::nil(OpCode::OP_NIL)]
    #[case::true_literal(OpCode::OP_TRUE)]
    #[case::false_literal(OpCode::OP_FALSE)]
    #[case::pop(OpCode::OP_POP)]
    #[case::equal(OpCode::OP_EQ)]
    #[case::greater(OpCode::OP_GT)]
    #[case::less(OpCode::OP_LT)]
    #[case::not_equal(OpCode::OP_NE)]
    #[case::greater_equal(OpCode::OP_GE)]
    #[case::less_equal(OpCode::OP_LE)]
    #[case::logical_not(OpCode::OP_NOT)]
    #[case::assert_bool(OpCode::OP_ASSERT_BOOL)]
    fn iterator_decodes_simple_opcode(#[case] opcode: OpCode) {
        let mut chunk = Chunk::new();
        chunk.write_opcode(opcode, 1);
        chunk.write_opcode(OpCode::OP_RET, 1);

        let items: Vec<_> = chunk.iter().collect();

        assert_eq!(items, [(0, opcode), (1, OpCode::OP_RET)]);
    }

    #[test]
    fn iterator_skips_unknown_opcodes() {
        let mut chunk = Chunk::new();
        chunk.write_byte(u8::MAX, 10);
        chunk.write_opcode(OpCode::OP_RET, 11);

        let items: Vec<(usize, OpCode)> = chunk.iter().collect();

        assert_eq!(items.len(), 1);
        let (offset, opcode) = items[0];
        assert_eq!(offset, 1);
        assert_eq!(opcode, OpCode::OP_RET);
    }

    #[test]
    fn add_global_name_returns_its_index() {
        let mut chunk = Chunk::new();
        let x = intern_str("x");
        let y = intern_str("y");

        assert_eq!(chunk.add_global_name(x), 0);
        assert_eq!(chunk.add_global_name(y), 1);
        assert_eq!(chunk.globals(), &[x, y]);
    }

    #[test]
    fn add_global_name_reuses_the_existing_index_without_adding_a_duplicate() {
        let mut chunk = Chunk::new();
        let x = intern_str("x");
        let y = intern_str("y");
        chunk.add_global_name(x);
        chunk.add_global_name(y);

        assert_eq!(chunk.add_global_name(x), 0);
        assert_eq!(chunk.globals(), &[x, y]);
    }

    #[rstest]
    #[case::define_first(OpCode::OP_DEF_GLOBAL, 0)]
    #[case::define_last(OpCode::OP_DEF_GLOBAL, 255)]
    #[case::get_first(OpCode::OP_GET_GLOBAL, 0)]
    #[case::get_last(OpCode::OP_GET_GLOBAL, 255)]
    #[case::set_first(OpCode::OP_SET_GLOBAL, 0)]
    #[case::set_last(OpCode::OP_SET_GLOBAL, 255)]
    fn write_global_encodes_the_index(#[case] opcode: OpCode, #[case] index: u8) {
        let mut chunk = Chunk::new();
        for i in 0..index {
            chunk.add_global_name(intern_str(format!("x{i}")));
        }
        let name = intern_str("answer");

        chunk.write_global(opcode, name, 1);

        assert_eq!(chunk.code(), &[opcode as u8, index]);
        assert_eq!(chunk.globals()[index as usize], name);
    }

    #[rstest]
    #[case::define(OpCode::OP_DEF_GLOBAL)]
    #[case::get(OpCode::OP_GET_GLOBAL)]
    #[case::set(OpCode::OP_SET_GLOBAL)]
    fn write_global_records_the_line_for_both_bytes(#[case] opcode: OpCode) {
        let mut chunk = Chunk::new();
        chunk.write_global(opcode, intern_str("x"), 42);

        assert_eq!(chunk.get_line(0), 42);
        assert_eq!(chunk.get_line(1), 42);
    }

    #[test]
    fn write_global_reuses_the_existing_index_when_the_table_is_full() {
        let mut chunk = Chunk::new();
        for i in 0..256 {
            chunk.add_global_name(intern_str(format!("x{i}")));
        }

        chunk.write_global(OpCode::OP_DEF_GLOBAL, intern_str("x42"), 1);

        assert_eq!(chunk.code(), &[OpCode::OP_DEF_GLOBAL as u8, 42]);
        assert_eq!(chunk.globals().len(), 256);
    }

    #[test]
    #[should_panic(expected = "assertion failed: self.globals.len() < 2usize.pow(8)")]
    fn write_global_rejects_an_index_larger_than_8_bits() {
        let mut chunk = Chunk::new();
        for i in 0..256 {
            chunk.add_global_name(intern_str(format!("x{i}")));
        }

        chunk.write_global(OpCode::OP_DEF_GLOBAL, intern_str("y"), 1);
    }

    #[rstest]
    #[case::define_global(OpCode::OP_DEF_GLOBAL)]
    #[case::get_global(OpCode::OP_GET_GLOBAL)]
    #[case::set_global(OpCode::OP_SET_GLOBAL)]
    #[case::get_local(OpCode::OP_GET_LOCAL)]
    #[case::set_local(OpCode::OP_SET_LOCAL)]
    fn iterator_skips_the_variable_operand(#[case] opcode: OpCode) {
        let mut chunk = Chunk::new();
        chunk.write_opcode(opcode, 1);
        chunk.write_byte(0, 1);
        chunk.write_opcode(OpCode::OP_RET, 2);

        let items: Vec<_> = chunk.iter().collect();

        assert_eq!(items, [(0, opcode), (2, OpCode::OP_RET)]);
    }

    #[cfg(feature = "trace")]
    #[rstest]
    #[case::define(OpCode::OP_DEF_GLOBAL, "OP_DEF_GLOBAL")]
    #[case::get(OpCode::OP_GET_GLOBAL, "OP_GET_GLOBAL")]
    #[case::set(OpCode::OP_SET_GLOBAL, "OP_SET_GLOBAL")]
    fn disassembly_shows_the_global_index_and_name(#[case] opcode: OpCode, #[case] expected: &str) {
        let mut chunk = Chunk::new();
        chunk.add_global_name(intern_str("x"));
        chunk.write_global(opcode, intern_str("answer"), 1);

        let instruction = chunk.format_instruction(0, opcode);
        let fields: Vec<_> = instruction.split_whitespace().collect();

        assert_eq!(fields, [expected, "1", "answer"]);
    }

    #[cfg(feature = "trace")]
    #[rstest]
    #[case::short(OpCode::OP_CONST, 1, ["OP_CONST", "1", "number(42.0)"])]
    #[case::long(OpCode::OP_CONST_16, 256, ["OP_CONST_16", "256", "number(42.0)"])]
    fn disassembly_shows_the_constant_index_and_value(
        #[case] opcode: OpCode,
        #[case] index: usize,
        #[case] expected: [&str; 3],
    ) {
        let mut chunk = Chunk::new();
        chunk.consts.resize(index, Value::nil);
        chunk.write_constant(42.0.into(), 1);

        let instruction = chunk.format_instruction(0, opcode);
        let fields: Vec<_> = instruction.split_whitespace().collect();

        assert_eq!(fields, expected);
    }

    #[cfg(feature = "trace")]
    #[rstest]
    #[case::nil(OpCode::OP_NIL)]
    #[case::true_literal(OpCode::OP_TRUE)]
    #[case::false_literal(OpCode::OP_FALSE)]
    #[case::pop(OpCode::OP_POP)]
    #[case::equal(OpCode::OP_EQ)]
    #[case::not_equal(OpCode::OP_NE)]
    #[case::greater(OpCode::OP_GT)]
    #[case::greater_equal(OpCode::OP_GE)]
    #[case::less(OpCode::OP_LT)]
    #[case::less_equal(OpCode::OP_LE)]
    #[case::add(OpCode::OP_ADD)]
    #[case::subtract(OpCode::OP_SUB)]
    #[case::multiply(OpCode::OP_MUL)]
    #[case::divide(OpCode::OP_DIV)]
    #[case::logical_not(OpCode::OP_NOT)]
    #[case::negate(OpCode::OP_NEG)]
    #[case::assert_bool(OpCode::OP_ASSERT_BOOL)]
    #[case::return_stmt(OpCode::OP_RET)]
    #[case::print(OpCode::OP_PRINT)]
    fn disassembly_shows_only_the_opcode_for_simple_instructions(#[case] opcode: OpCode) {
        let mut chunk = Chunk::new();
        chunk.write_opcode(opcode, 1);

        let instruction = chunk.format_instruction(0, opcode);

        assert_eq!(instruction, opcode.to_string());
    }

    #[cfg(feature = "trace")]
    #[rstest]
    #[case::conditional(OpCode::OP_JUMP_IF_FALSE, "OP_JUMP_IF_FALSE")]
    #[case::unconditional(OpCode::OP_JUMP, "OP_JUMP")]
    fn disassembly_shows_the_jump_distance_and_target(
        #[case] opcode: OpCode,
        #[case] expected: &str,
    ) {
        let mut chunk = Chunk::new();
        chunk.write_opcode(OpCode::OP_TRUE, 1);
        chunk.write_opcode(opcode, 1);
        chunk.write_byte(0x02, 1);
        chunk.write_byte(0x01, 1);

        let instruction = chunk.format_instruction(1, opcode);
        let fields: Vec<_> = instruction.split_whitespace().collect();

        assert_eq!(fields, [expected, "258", "->", "0262"]);
    }
}
