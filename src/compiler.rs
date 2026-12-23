use std::iter::Peekable;

use crate::alloc;
use crate::ast::Ast;
use crate::chunk::Chunk;
use crate::errors::located;
use crate::opcode::OpCode;
use crate::scanner::Scanner;
use crate::token::{Token, TokenKind};
use crate::value::Value;

pub fn compile(ast: &Ast, chunk: &mut Chunk) -> color_eyre::Result<()> {
    let mut compiler = Compiler::new(ast, chunk);
    compiler.compile()
}

#[derive(Debug)]
struct Compiler<'ast, 'chunk> {
    ast: &'ast Ast,
    chunk: &'chunk mut Chunk,
}

impl<'ast, 'chunk> Compiler<'ast, 'chunk> {
    fn new(ast: &'ast Ast, chunk: &'chunk mut Chunk) -> Self {
        Self { ast, chunk }
    }

    fn compile(&mut self) -> color_eyre::Result<()> {
        self.expr()
    }

    fn expr(&mut self) -> color_eyre::Result<()> {
        todo!()
    }

    //     fn emit_byte(&mut self, byte: u8) {
    //         debug_assert_ne!(self.line, 0);
    //         self.chunk.write_byte(byte, self.line);
    //     }
    //
    //     fn emit_opcode(&mut self, opcode: OpCode) {
    //         self.emit_byte(opcode as u8);
    //     }
    //
    //     fn emit_constant(&mut self, value: Value) {
    //         debug_assert_ne!(self.line, 0);
    //         self.chunk.write_constant(value, self.line);
    //     }
}
