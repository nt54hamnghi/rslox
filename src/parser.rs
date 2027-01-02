use color_eyre::eyre::bail;

use crate::alloc;
use crate::ast::expr::{Expr, ExprKind, Op};
use crate::ast::stmt::{Block, Stmt};
use crate::ast::{Ast, SourceLines};
use crate::errors::{ErrorGroup, located};
use crate::scanner::Scanner;
use crate::token::{Token, TokenKind};
use crate::value::Value;

pub fn parse(source: &str) -> color_eyre::Result<Ast> {
    let parser = Parser::new(source);
    parser.program()
}

#[cfg(test)]
pub(crate) fn parse_expr(source: &str) -> color_eyre::Result<(Expr, SourceLines)> {
    let mut parser = Parser::new(source);
    let expr = parser.expr(0)?;
    Ok((expr, parser.lines))
}

#[derive(Debug)]
struct Parser<'src> {
    scanner: Scanner<'src>,
    lookahead: Option<Token<'src>>,
    lines: SourceLines,
}

impl<'src> Parser<'src> {
    fn new(source: &'src str) -> Self {
        Self {
            scanner: Scanner::new(source),
            lookahead: None,
            lines: SourceLines::default(),
        }
    }

    // program ::= declaration* EOF ;
    fn program(mut self) -> color_eyre::Result<Ast> {
        let mut body = Vec::new();
        let mut errors = ErrorGroup::new();

        while let Some(result) = self.peek() {
            if let Err(err) = result {
                errors.push(err);
                continue;
            }

            match self.decl() {
                Ok(stmt) => body.push(stmt),
                Err(grp) => errors.extend(grp),
            }
        }

        if !errors.is_empty() {
            return Err(errors.into_report());
        }

        Ok(Ast::new(body, self.lines))
    }

    // declaration ::= classDecl
    //               | funDecl
    //               | varDecl
    //               | statement ;
    fn decl(&mut self) -> Result<Stmt, ErrorGroup> {
        if let Some(token) = self.next_match(TokenKind::CLASS) {
            todo!()
        } else if let Some(token) = self.next_match(TokenKind::FUN) {
            todo!()
        } else if let Some(token) = self.next_match(TokenKind::VAR) {
            self.var_decl(token?).map_err(|err| self.recover(err))
        } else {
            self.stmt()
        }
    }

    /// Recovers from a parse error and returns it with any additional errors.
    ///
    /// Parser methods that return an [`ErrorGroup`] handle their own recovery.
    /// Callers can resume parsing without further recovery.
    fn recover(&mut self, err: color_eyre::Report) -> ErrorGroup {
        let mut errors = ErrorGroup::from(err);
        errors.extend(self.sync());
        errors
    }

    /// Advances to a point where parsing can resume and returns any errors
    /// encountered along the way.
    fn sync(&mut self) -> ErrorGroup {
        let mut errors = ErrorGroup::new();
        while let Some(result) = self.peek() {
            match result {
                Err(err) => errors.push(err),
                Ok(token) => match token.kind() {
                    TokenKind::CLASS
                    | TokenKind::FUN
                    | TokenKind::VAR
                    | TokenKind::FOR
                    | TokenKind::IF
                    | TokenKind::WHILE
                    | TokenKind::PRINT
                    | TokenKind::RETURN
                    | TokenKind::RIGHT_BRACE => break,
                    _ => {
                        self.next().unwrap();
                        if token.kind() == TokenKind::SEMICOLON {
                            break;
                        }
                    }
                },
            }
        }
        errors
    }

    // varDecl ::= "var" IDENTIFIER ( "=" expression )? ";" ;
    fn var_decl(&mut self, token: Token) -> color_eyre::Result<Stmt> {
        let ident = self.consume(TokenKind::IDENTIFIER)?;
        let name = alloc::intern_str(ident.lexeme());
        let init = self
            .next_match(TokenKind::EQUAL)
            .transpose()?
            .map(|_| self.expr(0))
            .transpose()?;
        self.consume(TokenKind::SEMICOLON)?;
        let stmt = self.record_stmt(Stmt::new_var_decl(name, init), token.line());
        Ok(stmt)
    }

    // statement ::= exprStmt
    //             | printStmt
    //             | returnStmt
    //             | forStmt
    //             | whileStmt
    //             | ifStmt
    //             | block ;
    fn stmt(&mut self) -> Result<Stmt, ErrorGroup> {
        if let Some(token) = self.next_match(TokenKind::PRINT) {
            self.print_stmt(token?).map_err(|err| self.recover(err))
        } else if let Some(token) = self.next_match(TokenKind::RETURN) {
            todo!()
        } else if let Some(token) = self.next_match(TokenKind::FOR) {
            todo!()
        } else if let Some(token) = self.next_match(TokenKind::WHILE) {
            todo!()
        } else if let Some(token) = self.next_match(TokenKind::IF) {
            self.if_stmt(token?)
        } else if let Some(token) = self.next_match(TokenKind::LEFT_BRACE) {
            let token = token?;
            let block = self.block()?;
            Ok(self.record_stmt(Stmt::new_block(block), token.line()))
        } else {
            self.expr_stmt().map_err(|err| self.recover(err))
        }
    }

    fn print_stmt(&mut self, token: Token) -> color_eyre::Result<Stmt> {
        let expr = self.expr(0)?;
        self.consume(TokenKind::SEMICOLON)?;
        let stmt = self.record_stmt(Stmt::new_print(expr), token.line());
        Ok(stmt)
    }

    fn expr_stmt(&mut self) -> color_eyre::Result<Stmt> {
        let expr = self.expr(0)?;
        let token = self.consume(TokenKind::SEMICOLON)?;
        let stmt = self.record_stmt(Stmt::new_expr(expr), token.line());
        Ok(stmt)
    }

    fn if_stmt(&mut self, keyword: Token) -> Result<Stmt, ErrorGroup> {
        let cond = self.expr(0)?;

        let brace = self.consume(TokenKind::LEFT_BRACE)?;
        let then_block = self.block()?;
        let then_block = self.record_block(then_block, brace.line());

        let else_block = if self.next_match(TokenKind::ELSE).transpose()?.is_some() {
            let brace = self.consume(TokenKind::LEFT_BRACE)?;
            let block = self.block()?;
            Some(self.record_block(block, brace.line()))
        } else {
            None
        };

        let stmt = Stmt::new_if(cond, then_block, else_block);
        Ok(self.record_stmt(stmt, keyword.line()))
    }

    fn block(&mut self) -> Result<Block, ErrorGroup> {
        let mut body = Vec::new();
        let mut errors = ErrorGroup::new();

        while let Some(result) = self.peek() {
            let next = match result {
                Ok(token) => token,
                Err(err) => {
                    errors.push(err);
                    continue;
                }
            };

            if next.kind() == TokenKind::RIGHT_BRACE {
                break;
            }

            match self.decl() {
                Ok(stmt) => body.push(stmt),
                Err(grp) => errors.extend(grp),
            }
        }

        if let Err(err) = self.consume(TokenKind::RIGHT_BRACE) {
            errors.push(err);
        }

        if !errors.is_empty() {
            return Err(errors);
        }

        Ok(Block::new(body))
    }

    fn expr(&mut self, min_bp: u8) -> color_eyre::Result<Expr> {
        let Some(token) = self.next().transpose()? else {
            bail!(located!(
                "expected expression, found end of input",
                self.scanner.line()
            ))
        };

        let mut lhs = match token.kind() {
            TokenKind::NUMBER => self.number(token),
            TokenKind::STRING => self.string(token),
            TokenKind::NIL => self.nil(token),
            TokenKind::TRUE | TokenKind::FALSE => self.boolean(token),
            TokenKind::IDENTIFIER => self.var(token),
            TokenKind::LEFT_PAREN => self.grouping(token)?,
            _ if let Some(rule) = token.prefix_rule() => {
                let expr = self.expr(rule.prec as u8)?;
                self.record_expr(Expr::new_unary(rule.op, expr), token.line())
            }
            kind => {
                self.lookahead = Some(token);
                bail!(located!("unexpected token {kind}", token.line()).at(token.lexeme()))
            }
        };

        loop {
            let Some(token) = self.peek() else {
                break;
            };

            if let Some(Rule { op, prec }) = token?.infix_rule() {
                let (lbp, rbp) = match prec {
                    Precedence::ASSIGNMENT => (prec as u8 + 1, prec as u8),
                    Precedence::EQUALITY
                    | Precedence::OR
                    | Precedence::AND
                    | Precedence::COMPARISON
                    | Precedence::TERM
                    | Precedence::FACTOR => (prec as u8, prec as u8 + 1),
                    _ => unreachable!(),
                };

                if lbp < min_bp {
                    break;
                }

                // consumed the operator token
                let token = self.next().unwrap().unwrap();
                let rhs = self.expr(rbp)?;

                let line = token.line();
                lhs = if op == Op::Assign {
                    let ExprKind::Var(name) = lhs.kind() else {
                        bail!(located!("invalid assignment target", line))
                    };
                    self.record_expr(Expr::new_assign(*name, rhs), line)
                } else {
                    self.record_expr(Expr::new_binary(op, lhs, rhs), line)
                };

                continue;
            }

            break;
        }

        Ok(lhs)
    }

    fn grouping(&mut self, token: Token) -> color_eyre::Result<Expr> {
        debug_assert_eq!(token.kind(), TokenKind::LEFT_PAREN);

        let expr = self.expr(0)?;
        self.consume(TokenKind::RIGHT_PAREN)?;
        Ok(self.record_expr(Expr::new_grouping(expr), token.line()))
    }

    fn var(&mut self, token: Token) -> Expr {
        debug_assert_eq!(token.kind(), TokenKind::IDENTIFIER);

        let name = alloc::intern_str(token.lexeme());
        self.record_expr(Expr::new_var(name), token.line())
    }

    fn nil(&mut self, token: Token) -> Expr {
        debug_assert_eq!(token.kind(), TokenKind::NIL);

        let expr = Expr::from(Value::nil);
        self.record_expr(expr, token.line())
    }

    fn boolean(&mut self, token: Token) -> Expr {
        let boolean = match token.kind() {
            TokenKind::TRUE => true,
            TokenKind::FALSE => false,
            _ => unreachable!(),
        };
        let expr = Expr::from(Value::from(boolean));
        self.record_expr(expr, token.line())
    }

    fn number(&mut self, token: Token) -> Expr {
        debug_assert_eq!(token.kind(), TokenKind::NUMBER);

        let lexeme = token.lexeme();
        let number = lexeme.parse::<f64>().unwrap();
        let expr = Expr::from(Value::from(number));
        self.record_expr(expr, token.line())
    }

    fn string(&mut self, token: Token) -> Expr {
        debug_assert_eq!(token.kind(), TokenKind::STRING);

        let lexeme = token.lexeme();
        let string = alloc::intern_str(&lexeme[1..lexeme.len() - 1]);
        let expr = Expr::from(Value::from(string));
        self.record_expr(expr, token.line())
    }

    fn record_expr(&mut self, expr: Expr, line: usize) -> Expr {
        self.lines.insert(expr.id(), line);
        expr
    }

    fn record_stmt(&mut self, stmt: Stmt, line: usize) -> Stmt {
        self.lines.insert(stmt.id(), line);
        stmt
    }

    fn record_block(&mut self, block: Block, line: usize) -> Block {
        self.lines.insert(block.id(), line);
        block
    }

    /// Consumes and returns the next token.
    fn next(&mut self) -> Option<color_eyre::Result<Token<'src>>> {
        self.lookahead
            .take()
            .map(Ok)
            .or_else(|| self.scanner.next())
    }

    /// Returns the next token without consuming it.
    ///
    /// Scanner errors are consumed and propagated.
    fn peek(&mut self) -> Option<color_eyre::Result<Token<'src>>> {
        if let Some(token) = self.lookahead {
            return Some(Ok(token));
        }

        let result = self.scanner.next()?;
        if let Ok(token) = &result {
            self.lookahead = Some(*token);
        }
        Some(result)
    }

    /// Consumes the next token if it satisfies the predicate.
    ///
    /// Scanner errors are consumed and propagated.
    fn next_if(
        &mut self,
        pred: impl FnOnce(Token<'src>) -> bool,
    ) -> Option<color_eyre::Result<Token<'src>>> {
        match self.peek()? {
            Ok(token) if pred(token) => self.next(),
            Ok(_) => None,
            Err(error) => Some(Err(error)),
        }
    }

    /// Consumes the next token if it matches the given kind.
    ///
    /// Scanner errors are consumed and propagated.
    fn next_match(&mut self, kind: TokenKind) -> Option<color_eyre::Result<Token<'src>>> {
        self.next_if(|token| token.kind() == kind)
    }

    /// Consumes the next token if it matches the expected kind.
    ///
    /// Returns an error if the token does not match or the end of input
    /// is reached. Scanner errors are consumed and propagated.
    fn consume(&mut self, expected: TokenKind) -> color_eyre::Result<Token<'src>> {
        let token = self.peek().transpose()?.ok_or_else(|| {
            located!(
                "expected {expected}, found end of input",
                self.scanner.line()
            )
        })?;

        let actual = token.kind();
        if actual != expected {
            return Err(
                located!("expected {expected}, found {actual}", token.line())
                    .at(token.lexeme())
                    .into(),
            );
        }

        self.next().unwrap()?;
        Ok(token)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rule {
    op: Op,
    prec: Precedence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
#[allow(unused)]
enum Precedence {
    NONE = 1,
    ASSIGNMENT = 3,
    OR = 5,
    AND = 7,
    EQUALITY = 9,
    COMPARISON = 11,
    TERM = 13,
    FACTOR = 15,
    UNARY = 17,
    CALL = 19,
    PRIMARY = 21,
}

impl<'src> Token<'src> {
    fn prefix_rule(&self) -> Option<Rule> {
        match self.kind() {
            TokenKind::MINUS => Some(Rule {
                op: Op::Neg,
                prec: Precedence::UNARY,
            }),
            TokenKind::BANG => Some(Rule {
                op: Op::Not,
                prec: Precedence::UNARY,
            }),
            _ => None,
        }
    }

    fn infix_rule(&self) -> Option<Rule> {
        match self.kind() {
            TokenKind::EQUAL => Some(Rule {
                op: Op::Assign,
                prec: Precedence::ASSIGNMENT,
            }),
            TokenKind::OR => Some(Rule {
                op: Op::Or,
                prec: Precedence::OR,
            }),
            TokenKind::AND => Some(Rule {
                op: Op::And,
                prec: Precedence::AND,
            }),
            TokenKind::EQUAL_EQUAL => Some(Rule {
                op: Op::Eq,
                prec: Precedence::EQUALITY,
            }),
            TokenKind::BANG_EQUAL => Some(Rule {
                op: Op::Ne,
                prec: Precedence::EQUALITY,
            }),
            TokenKind::GREATER => Some(Rule {
                op: Op::Gt,
                prec: Precedence::COMPARISON,
            }),
            TokenKind::GREATER_EQUAL => Some(Rule {
                op: Op::Ge,
                prec: Precedence::COMPARISON,
            }),
            TokenKind::LESS => Some(Rule {
                op: Op::Lt,
                prec: Precedence::COMPARISON,
            }),
            TokenKind::LESS_EQUAL => Some(Rule {
                op: Op::Le,
                prec: Precedence::COMPARISON,
            }),
            TokenKind::PLUS => Some(Rule {
                op: Op::Add,
                prec: Precedence::TERM,
            }),
            TokenKind::MINUS => Some(Rule {
                op: Op::Sub,
                prec: Precedence::TERM,
            }),
            TokenKind::SLASH => Some(Rule {
                op: Op::Div,
                prec: Precedence::FACTOR,
            }),
            TokenKind::STAR => Some(Rule {
                op: Op::Mul,
                prec: Precedence::FACTOR,
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloc::intern_str;
    use crate::ast::expr::ExprKind;
    use crate::errors::{StringError, assert_located};

    use rstest::rstest;

    fn literal(value: impl Into<Value>) -> Expr {
        Expr::new_literal(value.into())
    }

    #[rstest]
    #[case::minus("-", TokenKind::MINUS, Op::Neg, Precedence::UNARY)]
    #[case::bang("!", TokenKind::BANG, Op::Not, Precedence::UNARY)]
    fn token_prefix_rule_returns_op_and_precedence(
        #[case] lexeme: &str,
        #[case] kind: TokenKind,
        #[case] op: Op,
        #[case] precedence: Precedence,
    ) {
        let token = Token::new(lexeme, kind, 1);

        assert_eq!(
            token.prefix_rule(),
            Some(Rule {
                op,
                prec: precedence,
            })
        );
    }

    #[rstest]
    #[case::or("||", TokenKind::OR, Op::Or, Precedence::OR)]
    #[case::and("&&", TokenKind::AND, Op::And, Precedence::AND)]
    #[case::equal("==", TokenKind::EQUAL_EQUAL, Op::Eq, Precedence::EQUALITY)]
    #[case::not_equal("!=", TokenKind::BANG_EQUAL, Op::Ne, Precedence::EQUALITY)]
    #[case::greater(">", TokenKind::GREATER, Op::Gt, Precedence::COMPARISON)]
    #[case::greater_equal(">=", TokenKind::GREATER_EQUAL, Op::Ge, Precedence::COMPARISON)]
    #[case::less("<", TokenKind::LESS, Op::Lt, Precedence::COMPARISON)]
    #[case::less_equal("<=", TokenKind::LESS_EQUAL, Op::Le, Precedence::COMPARISON)]
    #[case::plus("+", TokenKind::PLUS, Op::Add, Precedence::TERM)]
    #[case::minus("-", TokenKind::MINUS, Op::Sub, Precedence::TERM)]
    #[case::slash("/", TokenKind::SLASH, Op::Div, Precedence::FACTOR)]
    #[case::star("*", TokenKind::STAR, Op::Mul, Precedence::FACTOR)]
    fn token_infix_rule_returns_op_and_precedence(
        #[case] lexeme: &str,
        #[case] kind: TokenKind,
        #[case] op: Op,
        #[case] precedence: Precedence,
    ) {
        let token = Token::new(lexeme, kind, 1);

        assert_eq!(
            token.infix_rule(),
            Some(Rule {
                op,
                prec: precedence,
            })
        );
    }

    #[rstest]
    #[case::missing_operand("42 +\n\n", 3, "expected expression, found end of input")]
    #[case::missing_and_operand("true &&\n", 2, "expected expression, found end of input")]
    #[case::missing_or_operand("false ||\n", 2, "expected expression, found end of input")]
    #[case::missing_paren("(\n42", 2, "expected ), found end of input")]
    #[case::trailing_comment("(42\n// comment\n", 3, "expected ), found end of input")]
    #[case::wrong_token("(42;", 1, "expected ), found ;")]
    #[case::lookahead_error("42\n@", 2, "unexpected character '@'")]
    fn expr_reports_located_errors(#[case] source: &str, #[case] line: usize, #[case] msg: &str) {
        let err = Parser::new(source).expr(0).unwrap_err();
        assert_located::<StringError>(err, line, msg);
    }

    #[rstest]
    #[case::number("\n42", 2)]
    #[case::variable("\nanswer", 2)]
    #[case::nil("\nnil", 2)]
    #[case::boolean("\ntrue", 2)]
    #[case::string("\n\"lox\"", 2)]
    #[case::multiline_string("\"a\nb\"", 2)]
    #[case::grouping("\n(\n42\n)", 2)]
    #[case::unary("\n-\n42", 2)]
    fn records_expression_line(#[case] source: &str, #[case] line: usize) {
        let mut parser = Parser::new(source);
        let expr = parser.expr(0).unwrap();

        assert_eq!(parser.lines[&expr.id()], line);
    }

    #[test]
    fn records_separate_lines_for_operator_and_operands() {
        let mut parser = Parser::new("1\n+\n2");
        let expr = parser.expr(0).unwrap();
        let (id, binary) = expr.expect_binary();

        assert_eq!(parser.lines[&binary.left.id()], 1);
        assert_eq!(parser.lines[&id], 2);
        assert_eq!(parser.lines[&binary.right.id()], 3);
    }

    #[rstest]
    #[case::number("42", literal(42.0))]
    #[case::decimal("42.5", literal(42.5))]
    #[case::nil("nil", literal(Value::nil))]
    #[case::true_boolean("true", literal(true))]
    #[case::false_boolean("false", literal(false))]
    #[case::string("\"lox\"", literal(intern_str("lox")))]
    #[case::empty_string("\"\"", literal(intern_str("")))]
    fn parse_literal(#[case] source: &str, #[case] expected: Expr) {
        let expr = Parser::new(source).expr(0).unwrap();
        assert_eq!(expr, expected);
    }

    #[rstest]
    #[case::minus("-42", Expr::new_unary(Op::Neg, literal(42.0)))]
    #[case::nil("!nil", Expr::new_unary(Op::Not, literal(Value::nil)))]
    #[case::true_boolean("!true", Expr::new_unary(Op::Not, literal(true)))]
    #[case::false_boolean("!false", Expr::new_unary(Op::Not, literal(false)))]
    #[case::grouped("!(true)", Expr::new_unary(Op::Not, Expr::new_grouping(literal(true))))]
    #[case::nested(
        "!!true",
        Expr::new_unary(Op::Not, Expr::new_unary(Op::Not, literal(true)))
    )]
    #[case::mixed(
        "!true == false",
        Expr::new_binary(Op::Eq, Expr::new_unary(Op::Not, literal(true)), literal(false))
    )]
    #[case::grouped_mixed(
        "!(true == false)",
        Expr::new_unary(
            Op::Not,
            Expr::new_grouping(Expr::new_binary(Op::Eq, literal(true), literal(false)))
        )
    )]
    fn parse_unary(#[case] source: &str, #[case] expected: Expr) {
        let expr = Parser::new(source).expr(0).unwrap();
        assert_eq!(expr, expected);
    }

    #[rstest]
    #[case::before_add("-8 + 2", Op::Add)]
    #[case::before_sub("-8 - 2", Op::Sub)]
    #[case::before_mul("-8 * 2", Op::Mul)]
    #[case::before_div("-8 / 2", Op::Div)]
    fn parse_unary_operator_precedence(#[case] source: &str, #[case] op: Op) {
        let expected = Expr::new_binary(op, Expr::new_unary(Op::Neg, literal(8.0)), literal(2.0));
        let expr = Parser::new(source).expr(0).unwrap();
        assert_eq!(expr, expected);
    }

    #[rstest]
    #[case::or("8 || 2", Op::Or)]
    #[case::and("8 && 2", Op::And)]
    #[case::add("8 + 2", Op::Add)]
    #[case::sub("8 - 2", Op::Sub)]
    #[case::mul("8 * 2", Op::Mul)]
    #[case::div("8 / 2", Op::Div)]
    #[case::equal("8 == 2", Op::Eq)]
    #[case::not_equal("8 != 2", Op::Ne)]
    #[case::greater("8 > 2", Op::Gt)]
    #[case::greater_equal("8 >= 2", Op::Ge)]
    #[case::less("8 < 2", Op::Lt)]
    #[case::less_equal("8 <= 2", Op::Le)]
    fn parse_binary_operation(#[case] source: &str, #[case] op: Op) {
        let expected = Expr::new_binary(op, literal(8.0), literal(2.0));
        let expr = Parser::new(source).expr(0).unwrap();
        assert_eq!(expr, expected);
    }

    #[rstest]
    #[case::and_before_or("1 || 2 && 3", Op::And, Op::Or)]
    #[case::equal_before_and("1 && 2 == 3", Op::Eq, Op::And)]
    #[case::mul_before_add("1 + 2 * 3", Op::Mul, Op::Add)]
    #[case::div_before_add("1 + 2 / 3", Op::Div, Op::Add)]
    #[case::mul_before_sub("1 - 2 * 3", Op::Mul, Op::Sub)]
    #[case::div_before_sub("1 - 2 / 3", Op::Div, Op::Sub)]
    #[case::add_before_less("1 < 2 + 3", Op::Add, Op::Lt)]
    #[case::sub_before_greater("1 > 2 - 3", Op::Sub, Op::Gt)]
    #[case::less_before_equal("1 == 2 < 3", Op::Lt, Op::Eq)]
    #[case::greater_before_equal("1 == 2 > 3", Op::Gt, Op::Eq)]
    fn parse_operator_precedence(
        #[case] source: &str,
        #[case] higher_prec: Op,
        #[case] lower_prec: Op,
    ) {
        let right = Expr::new_binary(higher_prec, literal(2.0), literal(3.0));
        let expected = Expr::new_binary(lower_prec, literal(1.0), right);
        let expr = Parser::new(source).expr(0).unwrap();
        assert_eq!(expr, expected);
    }

    #[rstest]
    #[case::or("8 || 4 || 2", Op::Or, Op::Or)]
    #[case::and("8 && 4 && 2", Op::And, Op::And)]
    #[case::and_before_or("8 && 4 || 2", Op::And, Op::Or)]
    #[case::equal_before_and("8 == 4 && 2", Op::Eq, Op::And)]
    #[case::add("8 + 4 + 2", Op::Add, Op::Add)]
    #[case::sub("8 - 4 - 2", Op::Sub, Op::Sub)]
    #[case::mul("8 * 4 * 2", Op::Mul, Op::Mul)]
    #[case::div("8 / 4 / 2", Op::Div, Op::Div)]
    #[case::add_then_sub("8 + 4 - 2", Op::Add, Op::Sub)]
    #[case::sub_then_add("8 - 4 + 2", Op::Sub, Op::Add)]
    #[case::mul_then_div("8 * 4 / 2", Op::Mul, Op::Div)]
    #[case::div_then_mul("8 / 4 * 2", Op::Div, Op::Mul)]
    #[case::equal("8 == 4 == 2", Op::Eq, Op::Eq)]
    #[case::less("8 < 4 < 2", Op::Lt, Op::Lt)]
    #[case::greater("8 > 4 > 2", Op::Gt, Op::Gt)]
    #[case::less_then_greater("8 < 4 > 2", Op::Lt, Op::Gt)]
    #[case::comparison_before_equal("8 < 4 == 2", Op::Lt, Op::Eq)]
    #[case::add_before_comparison("8 + 4 < 2", Op::Add, Op::Lt)]
    fn parse_operator_associativity(
        #[case] source: &str,
        #[case] first_op: Op,
        #[case] second_op: Op,
    ) {
        let left = Expr::new_binary(first_op, literal(8.0), literal(4.0));
        let expected = Expr::new_binary(second_op, left, literal(2.0));
        let expr = Parser::new(source).expr(0).unwrap();
        assert_eq!(expr, expected);
    }

    #[rstest]
    #[case::single_number("(8)", Expr::new_grouping(literal(8.0)))]
    #[case::nested_group("((8))", Expr::new_grouping(Expr::new_grouping(literal(8.0))))]
    #[case::precedence(
        "(8 + 4) * 2",
        Expr::new_binary(
            Op::Mul,
            Expr::new_grouping(Expr::new_binary(Op::Add, literal(8.0), literal(4.0))),
            literal(2.0)
        )
    )]
    #[case::associativity(
        "8 - (4 - 2)",
        Expr::new_binary(
            Op::Sub,
            literal(8.0),
            Expr::new_grouping(Expr::new_binary(Op::Sub, literal(4.0), literal(2.0)))
        )
    )]
    #[case::unary(
        "-(8 + 4)",
        Expr::new_unary(
            Op::Neg,
            Expr::new_grouping(Expr::new_binary(Op::Add, literal(8.0), literal(4.0)))
        )
    )]
    fn parse_grouped_expression(#[case] source: &str, #[case] expected: Expr) {
        let expr = Parser::new(source).expr(0).unwrap();
        assert_eq!(expr, expected);
    }

    #[test]
    fn next_consumes_token() {
        let mut parser = Parser::new("\n+");
        let plus = Token::new("+", TokenKind::PLUS, 2);

        assert_eq!(parser.next().unwrap().unwrap(), plus);
        assert!(parser.next().is_none());
    }

    #[test]
    fn peek_leaves_token_unchanged() {
        let mut parser = Parser::new("\n+");
        let plus = Token::new("+", TokenKind::PLUS, 2);

        assert_eq!(parser.peek().unwrap().unwrap(), plus);
        assert_eq!(parser.peek().unwrap().unwrap(), plus);
        assert_eq!(parser.next().unwrap().unwrap(), plus);
        assert!(parser.next().is_none());
    }

    #[test]
    fn next_if_consumes_matching_token() {
        let mut parser = Parser::new("\n+");

        let token = parser.next_if(|t| t.lexeme() == "+").unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
        assert!(parser.next().is_none());
    }

    #[test]
    fn next_if_leaves_token_unchanged_on_mismatch() {
        let mut parser = Parser::new("\n+");

        assert!(parser.next_if(|t| t.lexeme() == "-").is_none());
        let token = parser.next().unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
    }

    #[test]
    fn next_if_returns_none_at_eof() {
        let mut parser = Parser::new("");

        assert!(parser.next_if(|t| t.lexeme() == "+").is_none());
    }

    #[test]
    fn next_if_consumes_and_propagates_scanner_error() {
        let mut parser = Parser::new("\n@");

        let err = parser.next_if(|t| t.lexeme() == "+").unwrap().unwrap_err();
        assert_located::<StringError>(err, 2, "unexpected character '@'");
        assert!(parser.next().is_none());
    }

    #[test]
    fn next_match_consumes_matching_token() {
        let mut parser = Parser::new("\n+");

        let token = parser.next_match(TokenKind::PLUS).unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
        assert!(parser.next().is_none());
    }

    #[test]
    fn next_match_leaves_token_unchanged_on_mismatch() {
        let mut parser = Parser::new("\n+");

        assert!(parser.next_match(TokenKind::MINUS).is_none());
        let token = parser.next().unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
    }

    #[test]
    fn next_match_returns_none_at_eof() {
        let mut parser = Parser::new("");

        assert!(parser.next_match(TokenKind::PLUS).is_none());
    }

    #[test]
    fn next_match_consumes_and_propagates_scanner_error() {
        let mut parser = Parser::new("\n@");

        let err = parser.next_match(TokenKind::PLUS).unwrap().unwrap_err();
        assert_located::<StringError>(err, 2, "unexpected character '@'");
        assert!(parser.next().is_none());
    }

    #[test]
    fn consume_advances_one_token_on_match() {
        let mut parser = Parser::new("\n+-");

        parser.consume(TokenKind::PLUS).unwrap();
        let token = parser.next().unwrap().unwrap();
        assert_eq!(token, Token::new("-", TokenKind::MINUS, 2));
    }

    #[test]
    fn consume_leaves_token_unchanged_on_mismatch() {
        let mut parser = Parser::new("\n+");

        let err = parser.consume(TokenKind::MINUS).unwrap_err();
        assert_located::<StringError>(err, 2, "expected -, found +");
        let token = parser.next().unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
    }

    #[test]
    fn consume_reports_eof() {
        let mut parser = Parser::new("\n+");
        parser.next().unwrap().unwrap();

        let err = parser.consume(TokenKind::NUMBER).unwrap_err();
        assert_located::<StringError>(err, 2, "expected number, found end of input");
    }

    #[test]
    fn consume_consumes_and_propagates_scanner_error() {
        let mut parser = Parser::new("\n@+");

        let err = parser.consume(TokenKind::PLUS).unwrap_err();
        assert_located::<StringError>(err, 2, "unexpected character '@'");
        let token = parser.next().unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
    }

    #[test]
    fn parse_print_stmt() {
        let mut parser = Parser::new("print\n42;");
        let keyword = parser.consume(TokenKind::PRINT).unwrap();
        let stmt = parser.print_stmt(keyword).unwrap();
        let (id, expr) = stmt.expect_print();

        assert_eq!(expr, &literal(42.0));
        assert_eq!(parser.lines[&id], 1);
        assert_eq!(parser.lines[&expr.id()], 2);
    }

    #[test]
    fn parse_expr_stmt() {
        let mut parser = Parser::new("42\n;");
        let stmt = parser.expr_stmt().unwrap();
        let (id, expr) = stmt.expect_expr();

        assert_eq!(expr, &literal(42.0));
        assert_eq!(parser.lines[&id], 2);
        assert_eq!(parser.lines[&expr.id()], 1);
    }

    #[test]
    fn parse_var_decl_without_initializer() {
        let mut parser = Parser::new("var x;");

        let var = parser.consume(TokenKind::VAR).unwrap();
        let stmt = parser.var_decl(var).unwrap();
        let (_, var) = stmt.expect_var();

        assert_eq!(var.name, intern_str("x"));
        assert!(var.init.is_none());
    }

    #[rstest]
    #[case::literal("var\nanswer =\n42;", literal(42.0))]
    #[case::variable("var\nanswer =\nx;", Expr::new_var(intern_str("x")))]
    fn parse_var_decl_with_initializer(#[case] source: &str, #[case] expected: Expr) {
        let mut parser = Parser::new(source);

        let var = parser.consume(TokenKind::VAR).unwrap();
        let stmt = parser.var_decl(var).unwrap();

        let (id, var) = stmt.expect_var();
        let init = var.init.as_ref().unwrap();

        assert_eq!(var.name, intern_str("answer"));
        assert_eq!(init, &expected);
        assert_eq!(parser.lines[&id], 1);
        assert_eq!(parser.lines[&init.id()], 3);
    }

    #[rstest]
    #[case::missing_expr("print", "expected expression, found end of input")]
    #[case::missing_semicolon("print 42", "expected ;, found end of input")]
    #[case::missing_semicolon_between_stmts("42 print 1;", "expected ;, found print")]
    #[case::missing_identifier("var = 42;", "expected identifier, found =")]
    #[case::missing_initializer("var x = ;", "unexpected token ;")]
    #[case::missing_var_semicolon("var x = 42", "expected ;, found end of input")]
    #[case::missing_right_brace("{ 42;", "expected }, found end of input")]
    fn reports_syntax_errors(#[case] source: &str, #[case] msg: &str) {
        let errors = Parser::new(source).decl().unwrap_err();
        let mut errors = errors.into_iter();
        let err = errors.next().unwrap();
        assert_located::<StringError>(err, 1, msg);
        assert!(errors.next().is_none());
    }

    #[test]
    fn sync_consumes_through_first_semicolon() {
        let mut parser = Parser::new("* 42; 1;");
        let errors = parser.sync();

        assert!(errors.is_empty());
        let token = parser.next().unwrap().unwrap();
        assert_eq!(token, Token::new("1", TokenKind::NUMBER, 1));
    }

    #[rstest]
    #[case::class("* 42 class", TokenKind::CLASS)]
    #[case::fun("* 42 fun", TokenKind::FUN)]
    #[case::var("* 42 var", TokenKind::VAR)]
    #[case::for_loop("* 42 for", TokenKind::FOR)]
    #[case::if_stmt("* 42 if", TokenKind::IF)]
    #[case::while_loop("* 42 while", TokenKind::WHILE)]
    #[case::print("* 42 print", TokenKind::PRINT)]
    #[case::return_stmt("* 42 return", TokenKind::RETURN)]
    #[case::right_brace("* 42 }", TokenKind::RIGHT_BRACE)]
    fn sync_stops_before_boundary(#[case] source: &str, #[case] expected: TokenKind) {
        let mut parser = Parser::new(source);
        let errors = parser.sync();

        assert!(errors.is_empty());
        let token = parser.next().unwrap().unwrap();
        assert_eq!(token.kind(), expected);
    }

    #[test]
    fn sync_collects_scanner_errors_in_source_order() {
        let mut parser = Parser::new("@ 42\n#;");
        let mut errors = parser.sync().into_iter();

        assert_located::<StringError>(errors.next().unwrap(), 1, "unexpected character '@'");
        assert_located::<StringError>(errors.next().unwrap(), 2, "unexpected character '#'");
        assert!(errors.next().is_none());
    }

    #[test]
    fn sync_stops_at_eof_without_semicolon() {
        let mut parser = Parser::new("* 42");
        let errors = parser.sync();

        assert!(errors.is_empty());
        assert!(parser.next().is_none());
    }

    #[test]
    fn parse_empty_program() {
        let ast = Parser::new("").program().unwrap();
        assert!(ast.body().is_empty());
    }

    #[test]
    fn program_preserves_declaration_and_statement_order() {
        let ast = Parser::new("var x; 42; var y;").program().unwrap();
        let body = ast.body();
        assert_eq!(body.len(), 3);

        let (_, first) = body[0].expect_var();
        assert_eq!(first.name, intern_str("x"));

        let (_, second) = body[1].expect_expr();
        assert_eq!(second, &literal(42.0));

        let (_, third) = body[2].expect_var();
        assert_eq!(third.name, intern_str("y"));
    }

    #[rstest]
    #[case::at_start("@", 1)]
    #[case::after_valid_stmt("42;\n@", 2)]
    #[case::after_then_block("if true {}\n@", 2)]
    fn program_reports_scanner_errors(#[case] source: &str, #[case] line: usize) {
        let err = Parser::new(source).program().unwrap_err();
        let expected = located!("unexpected character '@'", line);

        assert_eq!(err.to_string(), expected.to_string());
    }

    #[rstest]
    #[case::after_declaration("var x = ;\n1 + * 2;")]
    #[case::after_block("{ var x = ; }\n1 + * 2;")]
    #[case::after_nested_block("{ { var x = ; }\n1 + * 2; }")]
    fn program_recovers_from_syntax_errors(#[case] source: &str) {
        let err = Parser::new(source).program().unwrap_err();
        let first = located!("unexpected token ;", 1usize).at(";");
        let second = located!("unexpected token *", 2usize).at("*");

        assert_eq!(err.to_string(), format!("{first}\n{second}"));
    }

    #[test]
    fn program_reports_scanner_errors_during_sync() {
        let err = Parser::new("* @;").program().unwrap_err();
        let first = located!("unexpected token *", 1usize).at("*");
        let second = located!("unexpected character '@'", 1usize);

        assert_eq!(err.to_string(), format!("{first}\n{second}"));
    }

    #[test]
    fn program_reports_errors_in_source_order() {
        let source = "@;\n42;\nvar x = ;\nvar y;\n#;";
        let err = Parser::new(source).program().unwrap_err();
        let first = located!("unexpected character '@'", 1usize);
        let second = located!("unexpected token ;", 1usize).at(";");
        let third = located!("unexpected token ;", 3usize).at(";");
        let fourth = located!("unexpected character '#'", 5usize);
        let fifth = located!("unexpected token ;", 5usize).at(";");
        let expected = format!("{first}\n{second}\n{third}\n{fourth}\n{fifth}");

        assert_eq!(err.to_string(), expected);
    }

    #[test]
    fn parse_variable() {
        let expr = Parser::new("answer").expr(0).unwrap();

        assert_eq!(expr, Expr::new_var(intern_str("answer")));
    }

    #[test]
    fn parse_binary_with_variable_operands() {
        let expr = Parser::new("x + y").expr(0).unwrap();
        let x = Expr::new_var(intern_str("x"));
        let y = Expr::new_var(intern_str("y"));

        assert_eq!(expr, Expr::new_binary(Op::Add, x, y));
    }

    #[test]
    fn parse_assignment() {
        let expr = Parser::new("x = 42").expr(0).unwrap();
        let expected = Expr::new_assign(intern_str("x"), literal(42.0));

        assert_eq!(expr, expected);
    }

    #[test]
    fn records_separate_lines_for_assignment_and_value() {
        let mut parser = Parser::new("x\n=\n42");
        let expr = parser.expr(0).unwrap();
        let (id, assign) = expr.expect_assign();

        assert_eq!(parser.lines[&id], 2);
        assert_eq!(parser.lines[&assign.value.id()], 3);
    }

    #[rstest]
    #[case::equal("x = a == b", Op::Eq)]
    #[case::or("x = a || b", Op::Or)]
    fn parse_assignment_precedence(#[case] source: &str, #[case] op: Op) {
        let expr = Parser::new(source).expr(0).unwrap();
        let a = Expr::new_var(intern_str("a"));
        let b = Expr::new_var(intern_str("b"));
        let expected = Expr::new_assign(intern_str("x"), Expr::new_binary(op, a, b));

        assert_eq!(expr, expected);
    }

    #[test]
    fn parse_assignment_associativity() {
        let expr = Parser::new("x = y = 42").expr(0).unwrap();
        let expected = Expr::new_assign(
            intern_str("x"),
            Expr::new_assign(intern_str("y"), literal(42.0)),
        );

        assert_eq!(expr, expected);
    }

    #[rstest]
    #[case::literal("42 = 1;", 1)]
    #[case::grouped_variable("(x) = 1;", 1)]
    #[case::binary_expression("x + y = 1;", 1)]
    #[case::logical_expression("x || y = 1;", 1)]
    #[case::multiline("42\n=\n1\n;", 2)]
    fn expr_reports_invalid_assignment_targets(#[case] source: &str, #[case] line: usize) {
        let err = Parser::new(source).expr(0).unwrap_err();

        assert_located::<StringError>(err, line, "invalid assignment target");
    }

    #[rstest]
    #[case::empty("{}", vec![])]
    #[case::mixed(
        "{ var x; print 42; 1; }",
        vec![
            Stmt::new_var_decl(intern_str("x"), None),
            Stmt::new_print(literal(42.0)),
            Stmt::new_expr(literal(1.0)),
        ]
    )]
    fn parse_block(#[case] source: &str, #[case] expected: Vec<Stmt>) {
        let mut parser = Parser::new(source);
        parser.consume(TokenKind::LEFT_BRACE).unwrap();
        let block = parser.block().unwrap();

        assert_eq!(block.body(), expected);
    }

    #[test]
    fn parse_nested_blocks() {
        let ast = Parser::new("{ { 1; } 2; } 3;").program().unwrap();
        let inner = Stmt::new_block(Block::new(vec![Stmt::new_expr(literal(1.0))]));
        let outer = Stmt::new_block(Block::new(vec![inner, Stmt::new_expr(literal(2.0))]));
        let expected = [outer, Stmt::new_expr(literal(3.0))];

        assert_eq!(ast.body(), expected);
    }

    #[test]
    fn block_records_source_lines() {
        let ast = Parser::new("{\n{\n42;\n}\n}").program().unwrap();
        let (outer_id, outer) = ast.body()[0].expect_block();
        let (inner_id, inner) = outer.body()[0].expect_block();

        assert_eq!(outer_id, outer.id());
        assert_eq!(inner_id, inner.id());
        assert_ne!(outer_id, inner_id);

        assert_eq!(ast.line(outer_id), 1);
        assert_eq!(ast.line(inner_id), 2);
        assert_eq!(ast.line(inner.body()[0].id()), 3);
    }

    #[test]
    fn block_reports_missing_right_brace_after_syntax_error() {
        let err = Parser::new("{ var x = ;").program().unwrap_err();
        let first = located!("unexpected token ;", 1usize).at(";");
        let second = located!("expected }}, found end of input", 1usize);

        assert_eq!(err.to_string(), format!("{first}\n{second}"));
    }

    #[test]
    fn block_continues_parsing_after_scanner_error() {
        let err = Parser::new("{ @ 1 + * 2; }").program().unwrap_err();
        let first = located!("unexpected character '@'", 1usize);
        let second = located!("unexpected token *", 1usize).at("*");

        assert_eq!(err.to_string(), format!("{first}\n{second}"));
    }

    #[rstest]
    #[case::empty("if true {}", literal(true), vec![], None)]
    #[case::with_else(
        "if (true) { 1; } else { 2; }",
        Expr::new_grouping(literal(true)),
        vec![Stmt::new_expr(literal(1.0))],
        Some(vec![Stmt::new_expr(literal(2.0))])
    )]
    #[case::comparison(
        "if a > b { print a; }",
        Expr::new_binary(Op::Gt, Expr::new_var(intern_str("a")), Expr::new_var(intern_str("b"))),
        vec![Stmt::new_print(Expr::new_var(intern_str("a")))],
        None
    )]
    fn parse_if_stmt(
        #[case] source: &str,
        #[case] cond: Expr,
        #[case] then_body: Vec<Stmt>,
        #[case] else_body: Option<Vec<Stmt>>,
    ) {
        let stmt = Parser::new(source).stmt().unwrap();
        let expected = Stmt::new_if(cond, Block::new(then_body), else_body.map(Block::new));

        assert_eq!(stmt, expected);
    }

    #[test]
    fn if_stmt_records_source_lines() {
        let ast = Parser::new("if\ntrue\n{}\nelse\n{}").program().unwrap();
        let (id, stmt) = ast.body()[0].expect_if();
        let else_block = stmt.else_block.as_ref().unwrap();

        assert_eq!(ast.line(id), 1);
        assert_eq!(ast.line(stmt.cond.id()), 2);
        assert_eq!(ast.line(stmt.then_block.id()), 3);
        assert_eq!(ast.line(else_block.id()), 5);
    }

    #[rstest]
    #[case::then_branch("if true print 1;", "print")]
    #[case::else_branch("if true {} else print 2;", "print")]
    #[case::else_if("if true {} else if false {}", "if")]
    fn if_stmt_requires_braced_branches(#[case] source: &str, #[case] token: &str) {
        let err = Parser::new(source).stmt().unwrap_err().into_report();
        let expected = located!("expected {{, found {token}", 1usize).at(token);

        assert_eq!(err.to_string(), expected.to_string());
    }

    #[test]
    fn if_stmt_requires_a_condition() {
        let err = Parser::new("if {}").stmt().unwrap_err().into_report();
        let expected = located!("unexpected token {{", 1usize).at("{");

        assert_eq!(err.to_string(), expected.to_string());
    }

    #[test]
    fn if_without_else_preserves_the_next_statement() {
        let ast = Parser::new("if true {} 42;").program().unwrap();
        let first = Stmt::new_if(literal(true), Block::new(vec![]), None);
        let expected = [first, Stmt::new_expr(literal(42.0))];

        assert_eq!(ast.body(), expected);
    }

    #[test]
    fn nested_ifs_keep_their_own_else_blocks() {
        let source = "if true { if false {} else { 1; } } else { 2; }";
        let stmt = Parser::new(source).stmt().unwrap();
        let (_, outer) = stmt.expect_if();
        let (_, inner) = outer.then_block.body()[0].expect_if();
        let inner_else = inner.else_block.as_ref().unwrap();
        let outer_else = outer.else_block.as_ref().unwrap();

        assert_eq!(inner_else.body(), &[Stmt::new_expr(literal(1.0))]);
        assert_eq!(outer_else.body(), &[Stmt::new_expr(literal(2.0))]);
    }
}
