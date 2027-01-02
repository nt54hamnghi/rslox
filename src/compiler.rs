use color_eyre::eyre::bail;

use crate::alloc::stack::Stack;
use crate::alloc::string::Str;
use crate::ast::expr::{AssignExpr, BinaryExpr, Expr, ExprKind, Op};
use crate::ast::stmt::{Block, IfStmt, Stmt, StmtKind, VarStmt};
use crate::ast::{Ast, NodeId};
use crate::chunk::Chunk;
use crate::errors::located;
use crate::opcode::OpCode;
use crate::value::Value;

pub fn compile(ast: &Ast, chunk: &mut Chunk) -> color_eyre::Result<()> {
    let mut compiler = Compiler::new(ast, chunk);
    compiler.compile()
}

#[derive(Debug, Clone, Copy)]
struct Local {
    /// Name of the local variable
    name: Str,
    /// AST node ID of the local variable's declaration
    decl_id: NodeId,
    /// Scope depth at which the variable was declared
    decl_depth: usize,
    /// Whether the initializer has finished compiling
    is_defined: bool,
}

impl Local {
    fn new(id: NodeId, var: &VarStmt, depth: usize) -> Self {
        Self {
            name: var.name,
            decl_id: id,
            decl_depth: depth,
            is_defined: false,
        }
    }
}

/// A pending jump, identified by the offset of its first operand byte.
///
/// Intentionally neither `Copy` nor `Clone`. [`Compiler::patch_jump`] consumes
/// the jump to prevent accidentally patching the same instruction twice.
struct Jump(usize);

#[derive(Debug)]
struct Compiler<'ast, 'chunk> {
    ast: &'ast Ast,
    chunk: &'chunk mut Chunk,
    /// All in-scope local variables
    locals: Stack<Local, 256>,
    /// Number of blocks currently enclosing the code being compiled.
    /// It increments when entering a block and decrements when leaving one.
    scope_depth: usize,
}

impl<'ast, 'chunk> Compiler<'ast, 'chunk> {
    fn new(ast: &'ast Ast, chunk: &'chunk mut Chunk) -> Self {
        Self {
            ast,
            chunk,
            locals: Stack::new(),
            scope_depth: 0,
        }
    }

    fn compile(&mut self) -> color_eyre::Result<()> {
        for s in self.ast.body() {
            self.stmt(s)?;
        }
        Ok(())
    }

    fn stmt(&mut self, stmt: &Stmt) -> color_eyre::Result<()> {
        match stmt.kind() {
            StmtKind::Print(_) => self.print_stmt(stmt),
            StmtKind::Expr(_) => self.expr_stmt(stmt),
            StmtKind::VarDecl(_) => self.var_decl(stmt),
            StmtKind::Block(block) => self.block(block),
            StmtKind::If(_) => self.if_stmt(stmt),
        }
    }

    fn print_stmt(&mut self, stmt: &Stmt) -> color_eyre::Result<()> {
        let (id, expr) = stmt.expect_print();
        self.expr(expr)?;
        let line = self.line(id);
        self.emit_opcode(OpCode::OP_PRINT, line);
        Ok(())
    }

    fn expr_stmt(&mut self, stmt: &Stmt) -> color_eyre::Result<()> {
        let (id, expr) = stmt.expect_expr();
        self.expr(expr)?;
        let line = self.line(id);
        self.emit_opcode(OpCode::OP_POP, line);
        Ok(())
    }

    fn var_decl(&mut self, stmt: &Stmt) -> color_eyre::Result<()> {
        let (id, var) = stmt.expect_var();

        self.declare(id, var)?;
        match &var.init {
            Some(expr) => self.expr(expr)?,
            None => self.emit_opcode(OpCode::OP_NIL, self.line(id)),
        };
        self.define(id, var);

        Ok(())
    }

    fn declare(&mut self, id: NodeId, var: &VarStmt) -> color_eyre::Result<()> {
        // Globals are implicitly declared when OP_DEFINE_GLOBAL adds
        // their names and initializer values to the globals table.
        if self.scope_depth == 0 {
            return Ok(());
        }

        for local in self.locals.iter() {
            if local.decl_depth != self.scope_depth {
                break;
            }
            if local.name == var.name {
                bail!(
                    located!("variable already declared in this scope", self.line(id))
                        .at(var.name.to_string())
                );
            }
        }

        let local = Local::new(id, var, self.scope_depth);
        self.locals.push(local).map_err(|_| {
            located!("too many local variables (maximum 256)", self.line(id))
                .at(var.name.to_string())
        })?;
        Ok(())
    }

    fn define(&mut self, id: NodeId, var: &VarStmt) {
        // The locals stack simulates the VM stack at compile time.
        // Evaluating the initializer leaves its value in the stack slot
        // assigned to the local at declaration, implicitly defining it.
        if self.scope_depth > 0 {
            let local = self.locals.as_mut_slice().last_mut().unwrap();
            local.is_defined = true;
            return;
        }
        self.emit_def_global(var.name, self.line(id));
    }

    fn block(&mut self, block: &Block) -> color_eyre::Result<()> {
        self.enter_block();
        let result = block.body().iter().try_for_each(|s| self.stmt(s));
        self.exit_block();

        result
    }

    fn enter_block(&mut self) {
        self.scope_depth += 1;
    }

    fn exit_block(&mut self) {
        self.scope_depth -= 1;
        while let Some(local) = self.locals.pop_if(|l| l.decl_depth > self.scope_depth) {
            let line = self.ast.line(local.decl_id);
            self.emit_opcode(OpCode::OP_POP, line);
        }
    }

    fn if_stmt(&mut self, stmt: &Stmt) -> color_eyre::Result<()> {
        let (
            id,
            IfStmt {
                cond,
                then_block,
                else_block,
            },
        ) = stmt.expect_if();
        let line = self.line(id);

        self.expr(&cond)?;

        let else_jump = self.emit_jump(OpCode::OP_JUMP_IF_FALSE, line);
        self.emit_opcode(OpCode::OP_POP, line);
        self.block(then_block)?;
        let end_jump = self.emit_jump(OpCode::OP_JUMP, line);
        self.patch_jump(else_jump);

        self.emit_opcode(OpCode::OP_POP, line);
        if let Some(else_block) = else_block {
            self.block(else_block)?;
        }
        self.patch_jump(end_jump);

        Ok(())
    }

    fn expr(&mut self, expr: &Expr) -> color_eyre::Result<()> {
        match expr.kind() {
            ExprKind::Literal(_) => self.literal(expr),
            ExprKind::Var(_) => self.var(expr)?,
            ExprKind::Assign(_) => self.assign(expr)?,
            ExprKind::Grouping(_) => self.grouping(expr)?,
            ExprKind::Unary(_) => self.unary(expr)?,
            ExprKind::Binary(_) => self.binary(expr)?,
        }
        Ok(())
    }

    fn literal(&mut self, expr: &Expr) {
        let (id, value) = expr.expect_literal();
        let line = self.line(id);

        match value {
            Value::nil => self.emit_opcode(OpCode::OP_NIL, line),
            Value::boolean(true) => self.emit_opcode(OpCode::OP_TRUE, line),
            Value::boolean(false) => self.emit_opcode(OpCode::OP_FALSE, line),
            _ => self.emit_constant(*value, line),
        };
    }

    fn var(&mut self, expr: &Expr) -> color_eyre::Result<()> {
        let (id, name) = expr.expect_var();
        let line = self.line(id);

        match self.resolve(name)? {
            Some(slot) => self.emit_instruction(OpCode::OP_GET_LOCAL, &[slot as u8], line),
            None => self.emit_get_global(name, line),
        }
        Ok(())
    }

    fn assign(&mut self, expr: &Expr) -> color_eyre::Result<()> {
        let (id, AssignExpr { name, value }) = expr.expect_assign();
        let line = self.line(id);

        self.expr(value)?;

        match self.resolve(*name)? {
            Some(slot) => self.emit_instruction(OpCode::OP_SET_LOCAL, &[slot as u8], line),
            None => self.emit_set_global(*name, line),
        }
        Ok(())
    }

    fn resolve(&self, name: Str) -> color_eyre::Result<Option<usize>> {
        let Some(slot) = self.locals.as_slice().iter().rposition(|l| l.name == name) else {
            return Ok(None);
        };

        let local = &self.locals[slot];
        if !local.is_defined {
            let line = self.line(local.decl_id);
            bail!(
                located!("cannot use a local variable in its own initializer", line)
                    .at(name.to_string())
            );
        }
        Ok(Some(slot))
    }

    fn grouping(&mut self, expr: &Expr) -> color_eyre::Result<()> {
        let (_, grp) = expr.expect_grouping();
        self.expr(&grp.expr)
    }

    fn unary(&mut self, expr: &Expr) -> color_eyre::Result<()> {
        let (id, unary) = expr.expect_unary();
        self.expr(&unary.operand)?;
        let opcode = unary.op.try_into().unwrap();
        let line = self.line(id);
        self.emit_opcode(opcode, line);
        Ok(())
    }

    fn binary(&mut self, expr: &Expr) -> color_eyre::Result<()> {
        let (id, BinaryExpr { left, op, right }) = expr.expect_binary();
        let line = self.line(id);
        self.expr(left)?;

        match op {
            Op::And => {
                let jump = self.emit_jump(OpCode::OP_JUMP_IF_FALSE, line);
                self.emit_opcode(OpCode::OP_POP, line);
                self.expr(right)?;
                self.emit_opcode(OpCode::OP_ASSERT_BOOL, line);
                self.patch_jump(jump);
            }
            Op::Or => {
                let else_jump = self.emit_jump(OpCode::OP_JUMP_IF_FALSE, line);
                let end_jump = self.emit_jump(OpCode::OP_JUMP, line);
                self.patch_jump(else_jump);
                self.emit_opcode(OpCode::OP_POP, line);
                self.expr(right)?;
                self.emit_opcode(OpCode::OP_ASSERT_BOOL, line);
                self.patch_jump(end_jump);
            }
            _ => {
                self.expr(right)?;
                let opcode = (*op).try_into().unwrap();
                self.emit_opcode(opcode, line);
            }
        };
        Ok(())
    }

    fn line(&self, id: NodeId) -> usize {
        self.ast.line(id)
    }

    fn emit_byte(&mut self, byte: u8, line: usize) {
        debug_assert_ne!(line, 0);
        self.chunk.write_byte(byte, line);
    }

    fn emit_bytes(&mut self, bytes: &[u8], line: usize) {
        debug_assert_ne!(line, 0);
        for byte in bytes {
            self.chunk.write_byte(*byte, line);
        }
    }

    fn emit_opcode(&mut self, opcode: OpCode, line: usize) {
        self.emit_byte(opcode as u8, line);
    }

    fn emit_instruction(&mut self, opcode: OpCode, operands: &[u8], line: usize) {
        self.emit_opcode(opcode, line);
        self.emit_bytes(operands, line);
    }

    fn emit_constant(&mut self, value: Value, line: usize) {
        debug_assert_ne!(line, 0);
        self.chunk.write_constant(value, line);
    }

    fn emit_def_global(&mut self, name: Str, line: usize) {
        debug_assert_ne!(line, 0);
        self.chunk.write_global(OpCode::OP_DEF_GLOBAL, name, line);
    }

    fn emit_get_global(&mut self, name: Str, line: usize) {
        debug_assert_ne!(line, 0);
        self.chunk.write_global(OpCode::OP_GET_GLOBAL, name, line);
    }

    fn emit_set_global(&mut self, name: Str, line: usize) {
        debug_assert_ne!(line, 0);
        self.chunk.write_global(OpCode::OP_SET_GLOBAL, name, line);
    }

    /// Emits a jump with a two-byte placeholder for the jump distance.
    ///
    /// Pass the returned [`Jump`] to [`Self::patch_jump`] once the target is known.
    fn emit_jump(&mut self, opcode: OpCode, line: usize) -> Jump {
        self.emit_instruction(opcode, &[0xff, 0xff], line);
        Jump(self.chunk.code().len() - 2)
    }

    /// Patches the pending jump to target the current end of the chunk.
    fn patch_jump(&mut self, Jump(offset): Jump) {
        let code = self.chunk.code_mut();
        // - 2 because the VM consumes both operand bytes before jumping.
        let distance = code.len() - offset - 2;
        let distance = u16::try_from(distance).expect("jump distance exceeds u16::MAX");
        code[offset..=offset + 1].copy_from_slice(&distance.to_le_bytes());
    }
}

impl TryFrom<Op> for OpCode {
    type Error = color_eyre::Report;

    fn try_from(op: Op) -> Result<Self, Self::Error> {
        let code = match op {
            Op::Add => Self::OP_ADD,
            Op::Sub => Self::OP_SUB,
            Op::Mul => Self::OP_MUL,
            Op::Div => Self::OP_DIV,
            Op::Neg => Self::OP_NEG,
            Op::Eq => Self::OP_EQ,
            Op::Ne => Self::OP_NE,
            Op::Gt => Self::OP_GT,
            Op::Ge => Self::OP_GE,
            Op::Lt => Self::OP_LT,
            Op::Le => Self::OP_LE,
            Op::Not => Self::OP_NOT,
            Op::And | Op::Or => unreachable!(),
            Op::Assign => bail!("assignment requires a target-specific opcode"),
        };

        Ok(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloc::intern_str;
    use crate::opcode::OpCode::*;
    use crate::parser::{parse, parse_expr};

    use rstest::rstest;

    impl Compiler<'_, '_> {
        fn compile_program(source: &str) -> Chunk {
            let ast = parse(source).unwrap();
            let mut chunk = Chunk::new();
            compile(&ast, &mut chunk).unwrap();
            chunk
        }

        fn compile_expr(source: &str) -> Chunk {
            let (expr, lines) = parse_expr(source).unwrap();
            let ast = Ast::new(Vec::new(), lines);
            let mut chunk = Chunk::new();
            let mut compiler = Compiler::new(&ast, &mut chunk);
            compiler.expr(&expr).unwrap();
            chunk
        }
    }

    #[rstest]
    #[case::nil("nil", OP_NIL)]
    #[case::true_boolean("true", OP_TRUE)]
    #[case::false_boolean("false", OP_FALSE)]
    fn compile_literal_as_single_opcode(#[case] source: &str, #[case] opcode: OpCode) {
        let chunk = Compiler::compile_expr(source);

        assert!(chunk.values().is_empty());
        assert_eq!(chunk.code(), &[opcode as u8]);
    }

    #[test]
    fn compile_logical_not() {
        let chunk = Compiler::compile_expr("!true");

        assert!(chunk.values().is_empty());
        assert_eq!(chunk.code(), &[OP_TRUE as u8, OP_NOT as u8]);
    }

    #[rstest]
    #[case::number("42", Value::number(42.0))]
    #[case::string("\"lox\"", Value::string(intern_str("lox")))]
    fn compile_literal_as_constant(#[case] source: &str, #[case] value: Value) {
        let chunk = Compiler::compile_expr(source);

        assert_eq!(chunk.values(), &[value]);
        assert_eq!(chunk.code(), &[OP_CONST as u8, 0]);
    }

    #[test]
    fn compile_negation() {
        let chunk = Compiler::compile_expr("-42");

        assert_eq!(chunk.values(), &[Value::number(42.0)]);
        assert_eq!(chunk.code(), &[OP_CONST as u8, 0, OP_NEG as u8]);
    }

    #[rstest]
    #[case::add("8 + 2", OP_ADD)]
    #[case::sub("8 - 2", OP_SUB)]
    #[case::mul("8 * 2", OP_MUL)]
    #[case::div("8 / 2", OP_DIV)]
    #[case::equal("8 == 2", OP_EQ)]
    #[case::not_equal("8 != 2", OP_NE)]
    #[case::greater("8 > 2", OP_GT)]
    #[case::greater_equal("8 >= 2", OP_GE)]
    #[case::less("8 < 2", OP_LT)]
    #[case::less_equal("8 <= 2", OP_LE)]
    fn compile_binary(#[case] source: &str, #[case] opcode: OpCode) {
        let chunk = Compiler::compile_expr(source);

        assert_eq!(chunk.values(), &[8.0, 2.0].map(Value::from));
        assert_eq!(
            chunk.code(),
            &[OP_CONST as u8, 0, OP_CONST as u8, 1, opcode as u8]
        );
    }

    #[test]
    fn compile_grouped_expression() {
        let chunk = Compiler::compile_expr("8 - (4 + 2)");

        assert_eq!(chunk.values(), &[8.0, 4.0, 2.0].map(Value::from));
        assert_eq!(
            chunk.code(),
            &[
                OP_CONST as u8,
                0,
                OP_CONST as u8,
                1,
                OP_CONST as u8,
                2,
                OP_ADD as u8,
                OP_SUB as u8,
            ]
        );
    }

    #[rstest]
    #[case::operator_on_second_line("8\n+ -2", 2)]
    #[case::operator_on_first_line("8 +\n-2", 1)]
    fn compile_preserves_expression_lines(#[case] source: &str, #[case] add_line: usize) {
        let chunk = Compiler::compile_expr(source);

        assert_eq!(chunk.get_line(0), 1); // 8
        assert_eq!(chunk.get_line(2), 2); // 2
        assert_eq!(chunk.get_line(4), 2); // -
        assert_eq!(chunk.get_line(5), add_line); // +
    }

    #[test]
    fn compile_print_stmt() {
        let ast = parse("print\n42;").unwrap();
        let mut chunk = Chunk::new();
        compile(&ast, &mut chunk).unwrap();

        assert_eq!(chunk.values(), &[Value::number(42.0)]);
        assert_eq!(chunk.code(), &[OP_CONST as u8, 0, OP_PRINT as u8]);
        assert_eq!(chunk.get_line(0), 2);
        assert_eq!(chunk.get_line(2), 1);
    }

    #[test]
    fn compile_expr_stmt() {
        let ast = parse("42\n;").unwrap();
        let mut chunk = Chunk::new();
        compile(&ast, &mut chunk).unwrap();

        assert_eq!(chunk.values(), &[Value::number(42.0)]);
        assert_eq!(chunk.code(), &[OP_CONST as u8, 0, OP_POP as u8]);
        assert_eq!(chunk.get_line(0), 1);
        assert_eq!(chunk.get_line(2), 2);
    }

    #[test]
    fn compile_var_stmt_without_initializer() {
        let ast = parse("var x;").unwrap();
        let mut chunk = Chunk::new();
        compile(&ast, &mut chunk).unwrap();

        assert_eq!(chunk.globals(), &[intern_str("x")]);
        assert_eq!(chunk.code(), &[OP_NIL as u8, OP_DEF_GLOBAL as u8, 0]);
    }

    #[test]
    fn compile_var_stmt_with_initializer() {
        let ast = parse("var answer = 42;").unwrap();
        let mut chunk = Chunk::new();
        compile(&ast, &mut chunk).unwrap();

        assert_eq!(chunk.values(), &[Value::number(42.0)]);
        assert_eq!(chunk.globals(), &[intern_str("answer")]);
        assert_eq!(chunk.code(), &[OP_CONST as u8, 0, OP_DEF_GLOBAL as u8, 0]);
    }

    #[test]
    fn compile_uses_the_correct_global_index_for_each_declaration() {
        let ast = parse("var x; var y;").unwrap();
        let mut chunk = Chunk::new();
        compile(&ast, &mut chunk).unwrap();

        let expected = [
            OP_NIL as u8,
            OP_DEF_GLOBAL as u8,
            0,
            OP_NIL as u8,
            OP_DEF_GLOBAL as u8,
            1,
        ];
        assert_eq!(chunk.globals(), &[intern_str("x"), intern_str("y")]);
        assert_eq!(chunk.code(), &expected);
    }

    #[test]
    fn compile_preserves_declaration_and_initializer_lines() {
        let ast = parse("var\nanswer =\n42;").unwrap();
        let mut chunk = Chunk::new();
        compile(&ast, &mut chunk).unwrap();

        assert_eq!(chunk.get_line(0), 3); // 42
        assert_eq!(chunk.get_line(2), 1); // var
    }

    #[rstest]
    #[case::define(OP_DEF_GLOBAL)]
    #[case::get(OP_GET_GLOBAL)]
    #[case::set(OP_SET_GLOBAL)]
    fn emit_global_uses_the_existing_index_and_source_line(#[case] opcode: OpCode) {
        let ast = Ast::new(Vec::new(), Default::default());
        let mut chunk = Chunk::new();
        chunk.add_global_name(intern_str("x"));
        chunk.add_global_name(intern_str("y"));
        let mut compiler = Compiler::new(&ast, &mut chunk);

        let name = intern_str("y");
        match opcode {
            OP_DEF_GLOBAL => compiler.emit_def_global(name, 42),
            OP_GET_GLOBAL => compiler.emit_get_global(name, 42),
            OP_SET_GLOBAL => compiler.emit_set_global(name, 42),
            _ => unreachable!(),
        }

        assert_eq!(chunk.code(), &[opcode as u8, 1]);
        assert_eq!(chunk.get_line(0), 42);
        assert_eq!(chunk.get_line(1), 42);
    }

    #[test]
    fn compile_variable() {
        let chunk = Compiler::compile_expr("answer");

        assert_eq!(chunk.globals(), &[intern_str("answer")]);
        assert_eq!(chunk.code(), &[OP_GET_GLOBAL as u8, 0]);
    }

    #[test]
    fn compile_preserves_the_variable_line() {
        let chunk = Compiler::compile_expr("\nanswer");

        assert_eq!(chunk.get_line(0), 2);
        assert_eq!(chunk.get_line(1), 2);
    }

    #[test]
    fn variable_read_reuses_the_declaration_index() {
        let ast = parse("var x; x;").unwrap();
        let mut chunk = Chunk::new();
        compile(&ast, &mut chunk).unwrap();

        let expected = [
            OP_NIL as u8,
            OP_DEF_GLOBAL as u8,
            0,
            OP_GET_GLOBAL as u8,
            0,
            OP_POP as u8,
        ];
        assert_eq!(chunk.globals(), &[intern_str("x")]);
        assert_eq!(chunk.code(), &expected);
    }

    #[test]
    fn compile_binary_with_variable_operands() {
        let chunk = Compiler::compile_expr("x + y");

        let expected = [OP_GET_GLOBAL as u8, 0, OP_GET_GLOBAL as u8, 1, OP_ADD as u8];
        assert_eq!(chunk.globals(), &[intern_str("x"), intern_str("y")]);
        assert_eq!(chunk.code(), &expected);
    }

    #[rstest]
    #[case::literal(
        "x = 42",
        &[intern_str("x")],
        &[Value::number(42.0)],
        &[OP_CONST as u8, 0, OP_SET_GLOBAL as u8, 0]
    )]
    #[case::variable(
        "x = y",
        &[intern_str("y"), intern_str("x")],
        &[],
        &[OP_GET_GLOBAL as u8, 0, OP_SET_GLOBAL as u8, 1]
    )]
    #[case::binary_expression(
        "x = y + 1",
        &[intern_str("y"), intern_str("x")],
        &[Value::number(1.0)],
        &[OP_GET_GLOBAL as u8, 0, OP_CONST as u8, 0, OP_ADD as u8, OP_SET_GLOBAL as u8, 1]
    )]
    #[case::read_modify_write(
        "x = x + 1",
        &[intern_str("x")],
        &[Value::number(1.0)],
        &[OP_GET_GLOBAL as u8, 0, OP_CONST as u8, 0, OP_ADD as u8, OP_SET_GLOBAL as u8, 0]
    )]
    #[case::nested_assignment(
        "x = (y = 42)",
        &[intern_str("y"), intern_str("x")],
        &[Value::number(42.0)],
        &[OP_CONST as u8, 0, OP_SET_GLOBAL as u8, 0, OP_SET_GLOBAL as u8, 1]
    )]
    fn compile_assignment(
        #[case] source: &str,
        #[case] globals: &[Str],
        #[case] values: &[Value],
        #[case] expected: &[u8],
    ) {
        let chunk = Compiler::compile_expr(source);

        assert_eq!(chunk.globals(), globals);
        assert_eq!(chunk.values(), values);
        assert_eq!(chunk.code(), expected);
    }

    #[rstest]
    #[case::global("x\n=\n42;", 0, 2, 3)]
    #[case::local("{ var a;\na\n=\na; }", 1, 3, 4)]
    fn compile_preserves_assignment_and_value_lines(
        #[case] source: &str,
        #[case] offset: usize,
        #[case] assign_line: usize,
        #[case] value_line: usize,
    ) {
        let chunk = Compiler::compile_program(source);

        assert_eq!(chunk.get_line(offset), value_line);
        assert_eq!(chunk.get_line(offset + 1), value_line);
        assert_eq!(chunk.get_line(offset + 2), assign_line);
        assert_eq!(chunk.get_line(offset + 3), assign_line);
    }

    #[test]
    fn local_reads_use_the_declared_slots() {
        let chunk = Compiler::compile_program("{ var a; var b; a; b; }");

        let expected = [
            OP_NIL as u8,
            OP_NIL as u8,
            OP_GET_LOCAL as u8,
            0,
            OP_POP as u8,
            OP_GET_LOCAL as u8,
            1,
            OP_POP as u8,
            OP_POP as u8,
            OP_POP as u8,
        ];
        assert!(chunk.globals().is_empty());
        assert_eq!(chunk.code(), &expected);
    }

    #[test]
    fn local_assignment_uses_the_declared_slot() {
        let chunk = Compiler::compile_program("{ var a; var b; b = 42; }");

        let expected = [
            OP_NIL as u8,
            OP_NIL as u8,
            OP_CONST as u8,
            0,
            OP_SET_LOCAL as u8,
            1,
            OP_POP as u8,
            OP_POP as u8,
            OP_POP as u8,
        ];
        assert_eq!(chunk.values(), &[Value::number(42.0)]);
        assert_eq!(chunk.code(), &expected);
    }

    #[test]
    fn inner_block_resolves_enclosing_locals() {
        let chunk = Compiler::compile_program("{ var a; { var b; a = b; } }");

        let expected = [
            OP_NIL as u8,
            OP_NIL as u8,
            OP_GET_LOCAL as u8,
            1,
            OP_SET_LOCAL as u8,
            0,
            OP_POP as u8,
            OP_POP as u8,
            OP_POP as u8,
        ];
        assert_eq!(chunk.code(), &expected);
    }

    #[test]
    fn local_reads_resolve_the_innermost_declaration() {
        let chunk = Compiler::compile_program("{ var a; { var a; a; } a; }");

        let expected = [
            OP_NIL as u8,
            OP_NIL as u8,
            OP_GET_LOCAL as u8,
            1,
            OP_POP as u8,
            OP_POP as u8,
            OP_GET_LOCAL as u8,
            0,
            OP_POP as u8,
            OP_POP as u8,
        ];
        assert_eq!(chunk.code(), &expected);
    }

    #[test]
    fn unresolved_names_in_a_block_use_globals() {
        let chunk = Compiler::compile_program("{ var a; x = a; a = x; }");

        let expected = [
            OP_NIL as u8,
            OP_GET_LOCAL as u8,
            0,
            OP_SET_GLOBAL as u8,
            0,
            OP_POP as u8,
            OP_GET_GLOBAL as u8,
            0,
            OP_SET_LOCAL as u8,
            0,
            OP_POP as u8,
            OP_POP as u8,
        ];
        assert_eq!(chunk.globals(), &[intern_str("x")]);
        assert_eq!(chunk.code(), &expected);
    }

    #[test]
    fn out_of_scope_names_resolve_to_globals() {
        let chunk = Compiler::compile_program("{ var a; } a;");

        let expected = [
            OP_NIL as u8,
            OP_POP as u8,
            OP_GET_GLOBAL as u8,
            0,
            OP_POP as u8,
        ];
        assert_eq!(chunk.globals(), &[intern_str("a")]);
        assert_eq!(chunk.code(), &expected);
    }

    #[test]
    fn local_read_accepts_the_largest_slot() {
        let mut source = String::from("{");
        for i in 0..256 {
            source.push_str(&format!("var a{i};"));
        }
        source.push_str("a255; }");
        let chunk = Compiler::compile_program(&source);

        let mut expected = vec![OP_NIL as u8; 256];
        expected.extend([OP_GET_LOCAL as u8, 255, OP_POP as u8]);
        expected.extend([OP_POP as u8; 256]);
        assert_eq!(chunk.code(), &expected);
    }

    #[rstest]
    #[case::adjacent("{ var a;\nvar a; }")]
    #[case::intervening_local("{ var a; var b;\nvar a; }")]
    fn compile_rejects_duplicate_locals_in_the_same_scope(#[case] source: &str) {
        let ast = parse(source).unwrap();
        let mut chunk = Chunk::new();
        let err = compile(&ast, &mut chunk).unwrap_err();
        let expected = located!("variable already declared in this scope", 2usize).at("a");

        assert_eq!(err.to_string(), expected.to_string());
    }

    #[test]
    fn compile_rejects_more_than_256_locals() {
        let mut source = String::from("{");
        for i in 0..256 {
            source.push_str(&format!("var a{i};"));
        }
        source.push_str("\nvar a256; }");
        let ast = parse(&source).unwrap();
        let mut chunk = Chunk::new();
        let err = compile(&ast, &mut chunk).unwrap_err();
        let expected = located!("too many local variables (maximum 256)", 2usize).at("a256");

        assert_eq!(err.to_string(), expected.to_string());
    }

    #[rstest]
    #[case::read("{ var a =\na; }", 1)]
    #[case::assignment("{ var a =\na = 1; }", 1)]
    #[case::nested_expression("{ var a = 1 +\n(-a); }", 1)]
    #[case::short_circuited_and("{ var a = false && a; }", 1)]
    #[case::short_circuited_or("{ var a = true || a; }", 1)]
    #[case::shadowed_local("{ var a = 1; {\nvar a =\na; } }", 2)]
    fn compile_rejects_local_use_in_its_own_initializer(#[case] source: &str, #[case] line: usize) {
        let ast = parse(source).unwrap();
        let mut chunk = Chunk::new();
        let err = compile(&ast, &mut chunk).unwrap_err();
        let expected = located!("cannot use a local variable in its own initializer", line).at("a");

        assert_eq!(err.to_string(), expected.to_string());
    }

    #[test]
    #[should_panic(expected = "jump distance exceeds u16::MAX")]
    fn patch_jump_rejects_distances_larger_than_16_bits() {
        let ast = parse("").unwrap();
        let mut chunk = Chunk::new();
        let mut compiler = Compiler::new(&ast, &mut chunk);
        let jump = compiler.emit_jump(OP_JUMP_IF_FALSE, 1);
        for _ in 0..=u16::MAX {
            compiler.emit_opcode(OP_NIL, 1);
        }

        compiler.patch_jump(jump);
    }

    #[rstest]
    #[case::empty(0, [0, 0])]
    #[case::high_byte(256, [0, 1])]
    #[case::both_bytes(0x0102, [2, 1])]
    #[case::maximum(65535, [0xff, 0xff])]
    fn patch_jump_encodes_the_distance_in_little_endian(
        #[case] distance: usize,
        #[case] bytes: [u8; 2],
    ) {
        let ast = parse("").unwrap();
        let mut chunk = Chunk::new();
        let mut compiler = Compiler::new(&ast, &mut chunk);
        let jump = compiler.emit_jump(OP_JUMP, 1);
        for _ in 0..distance {
            compiler.emit_opcode(OP_NIL, 1);
        }
        compiler.patch_jump(jump);

        let mut expected = vec![OP_JUMP as u8, bytes[0], bytes[1]];
        expected.extend(vec![OP_NIL as u8; distance]);
        assert_eq!(chunk.code(), expected);
    }

    #[test]
    fn compile_if_without_else() {
        let chunk = Compiler::compile_program("if true { 1; }");
        let expected = [
            OP_TRUE as u8,
            OP_JUMP_IF_FALSE as u8,
            7,
            0,
            OP_POP as u8,
            OP_CONST as u8,
            0,
            OP_POP as u8,
            OP_JUMP as u8,
            1,
            0,
            OP_POP as u8,
        ];

        assert_eq!(chunk.code(), &expected);
    }

    #[test]
    fn compile_if_with_else() {
        let chunk = Compiler::compile_program("if true { 1; } else { 2; }");
        let expected = [
            OP_TRUE as u8,
            OP_JUMP_IF_FALSE as u8,
            7,
            0,
            OP_POP as u8,
            OP_CONST as u8,
            0,
            OP_POP as u8,
            OP_JUMP as u8,
            4,
            0,
            OP_POP as u8,
            OP_CONST as u8,
            1,
            OP_POP as u8,
        ];

        assert_eq!(chunk.code(), &expected);
    }

    #[test]
    fn compile_preserves_if_statement_lines() {
        let chunk = Compiler::compile_program("if\ntrue\n{ 1; }\nelse\n{ 2; }");
        let lines: Vec<_> = (0..chunk.code().len()).map(|i| chunk.get_line(i)).collect();

        assert_eq!(lines, [2, 1, 1, 1, 1, 3, 3, 3, 1, 1, 1, 1, 5, 5, 5]);
    }

    #[test]
    fn compile_logical_and() {
        let chunk = Compiler::compile_expr("true && false");
        let expected = [
            OP_TRUE as u8,
            OP_JUMP_IF_FALSE as u8,
            3,
            0,
            OP_POP as u8,
            OP_FALSE as u8,
            OP_ASSERT_BOOL as u8,
        ];

        assert!(chunk.values().is_empty());
        assert_eq!(chunk.code(), &expected);
    }

    #[test]
    fn compile_logical_or() {
        let chunk = Compiler::compile_expr("true || false");
        let expected = [
            OP_TRUE as u8,
            OP_JUMP_IF_FALSE as u8,
            3,
            0,
            OP_JUMP as u8,
            3,
            0,
            OP_POP as u8,
            OP_FALSE as u8,
            OP_ASSERT_BOOL as u8,
        ];

        assert!(chunk.values().is_empty());
        assert_eq!(chunk.code(), &expected);
    }

    #[rstest]
    #[case::and("true\n&&\nfalse", &[1, 2, 2, 2, 2, 3, 2])]
    #[case::or("true\n||\nfalse", &[1, 2, 2, 2, 2, 2, 2, 2, 3, 2])]
    fn compile_preserves_logical_expression_lines(
        #[case] source: &str,
        #[case] expected: &[usize],
    ) {
        let chunk = Compiler::compile_expr(source);
        let lines: Vec<_> = (0..chunk.code().len()).map(|i| chunk.get_line(i)).collect();

        assert_eq!(lines, expected);
    }
}
