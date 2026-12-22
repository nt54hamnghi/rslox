use std::iter::Peekable;

use crate::alloc;
use crate::chunk::Chunk;
use crate::errors::located;
use crate::opcode::OpCode;
use crate::scanner::Scanner;
use crate::token::{Token, TokenKind};
use crate::value::Value;

pub fn compile(source: &str, chunk: &mut Chunk) -> color_eyre::Result<()> {
    Parser::parse(source, chunk)
}

#[derive(Debug)]
struct Parser<'src, 'chunk> {
    scanner: Peekable<Scanner<'src>>,
    chunk: &'chunk mut Chunk,
    line: usize,
}

impl<'src, 'chunk> Parser<'src, 'chunk> {
    fn parse(source: &'src str, chunk: &'chunk mut Chunk) -> color_eyre::Result<()> {
        let scanner = Scanner::new(source).peekable();
        let mut parser = Self {
            scanner,
            chunk,
            line: 1,
        };
        parser.expr(0)?;
        parser.emit_opcode(OpCode::OP_RETURN);
        Ok(())
    }

    fn expr(&mut self, min_bp: u8) -> color_eyre::Result<()> {
        let Some(token) = self.next().transpose()? else {
            return Ok(());
        };

        // parsing lhs
        match token.kind() {
            TokenKind::NUMBER => self.number(token),
            TokenKind::STRING => self.string(token),
            TokenKind::NIL => self.emit_opcode(OpCode::OP_NIL),
            TokenKind::TRUE => self.emit_opcode(OpCode::OP_TRUE),
            TokenKind::FALSE => self.emit_opcode(OpCode::OP_FALSE),
            TokenKind::LEFT_PAREN => self.grouping()?,
            _ => {
                if let Some(rule) = token.prefix_rule() {
                    let rbp = rule.prec as u8;
                    self.expr(rbp)?;
                    self.emit_opcode(rule.opcode.0);
                }
            }
        };

        loop {
            let Some(token) = self.peek() else {
                break;
            };

            if let Some(Rule { opcode, prec }) = token?.infix_rule() {
                let (lbp, rbp) = match prec {
                    Precedence::EQUALITY
                    | Precedence::COMPARISON
                    | Precedence::TERM
                    | Precedence::FACTOR => (prec as u8, prec as u8 + 1),
                    _ => unreachable!(),
                };

                if lbp < min_bp {
                    break;
                }

                // consumed the operator token
                let _ = self.next().unwrap();
                self.expr(rbp)?;

                match opcode {
                    (first, None) => self.emit_opcode(first),
                    (first, Some(second)) => {
                        self.emit_opcode(first);
                        self.emit_opcode(second);
                    }
                };

                continue;
            }

            break;
        }

        Ok(())
    }

    fn grouping(&mut self) -> color_eyre::Result<()> {
        self.expr(0)?;
        self.consume(TokenKind::RIGHT_PAREN)?;
        Ok(())
    }

    fn number(&mut self, token: Token) {
        debug_assert_eq!(token.kind(), TokenKind::NUMBER);

        let lexeme = token.lexeme();
        // the scanner produces NUMBER tokens only for valid numeric literals
        let number = lexeme.parse::<f64>().unwrap();
        self.emit_constant(number.into());
    }

    fn string(&mut self, token: Token) {
        debug_assert_eq!(token.kind(), TokenKind::STRING);

        let lexeme = token.lexeme();
        let string = alloc::heap::alloc_str(&lexeme[1..lexeme.len() - 1]);
        self.emit_constant(string.into());
    }

    fn emit_byte(&mut self, byte: u8) {
        debug_assert_ne!(self.line, 0);
        self.chunk.write_byte(byte, self.line);
    }

    fn emit_opcode(&mut self, opcode: OpCode) {
        self.emit_byte(opcode as u8);
    }

    fn emit_constant(&mut self, value: Value) {
        debug_assert_ne!(self.line, 0);
        self.chunk.write_constant(value, self.line);
    }

    /// Advances the scanner and returns the next token, updating the
    /// current line on success.
    fn next(&mut self) -> Option<color_eyre::Result<Token<'src>>> {
        let result = self.scanner.next()?;
        if let Ok(token) = &result {
            self.line = token.line()
        }
        Some(result)
    }

    /// Returns the next token without advancing the scanner, consuming
    /// any scanner error to propagate it.
    fn peek(&mut self) -> Option<color_eyre::Result<Token<'src>>> {
        let result = match self.scanner.peek()? {
            Ok(token) => Ok(*token),
            Err(_) => Err(self.scanner.next().unwrap().unwrap_err()),
        };
        Some(result)
    }

    /// Advances the scanner and returns the next token if it satisfies the
    /// predicate, updating the current line on success.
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

    /// Advances the scanner and returns the next token if it matches the
    /// given kind, updating the current line on success.
    ///
    /// Scanner errors are consumed and propagated.
    fn next_match(&mut self, kind: TokenKind) -> Option<color_eyre::Result<Token<'src>>> {
        self.next_if(|token| token.kind() == kind)
    }

    /// Advances the scanner if the next token matches the expected kind,
    /// updating the current line on success.
    ///
    /// Returns an error if the token does not match or the end of input
    /// is reached. Scanner errors are consumed and propagated.
    fn consume(&mut self, expected: TokenKind) -> color_eyre::Result<()> {
        let token = self
            .peek()
            .transpose()?
            .ok_or_else(|| located!("expected {expected}, found end of input", self.line))?;

        let actual = token.kind();
        if actual != expected {
            return Err(
                located!("expected {expected}, found {actual}", token.line())
                    .at(token.lexeme())
                    .into(),
            );
        }

        self.next().unwrap()?;
        Ok(())
    }
}

impl<'src> Token<'src> {
    fn prefix_rule(&self) -> Option<Rule> {
        match self.kind() {
            TokenKind::MINUS => Some(Rule {
                opcode: (OpCode::OP_NEGATE, None),
                prec: Precedence::UNARY,
            }),
            TokenKind::BANG => Some(Rule {
                opcode: (OpCode::OP_NOT, None),
                prec: Precedence::UNARY,
            }),
            _ => None,
        }
    }

    fn infix_rule(&self) -> Option<Rule> {
        match self.kind() {
            TokenKind::EQUAL_EQUAL => Some(Rule {
                opcode: (OpCode::OP_EQUAL, None),
                prec: Precedence::EQUALITY,
            }),
            TokenKind::BANG_EQUAL => Some(Rule {
                opcode: (OpCode::OP_EQUAL, Some(OpCode::OP_NOT)),
                prec: Precedence::EQUALITY,
            }),
            TokenKind::GREATER => Some(Rule {
                opcode: (OpCode::OP_GREATER, None),
                prec: Precedence::COMPARISON,
            }),
            TokenKind::GREATER_EQUAL => Some(Rule {
                opcode: (OpCode::OP_LESS, Some(OpCode::OP_NOT)),
                prec: Precedence::COMPARISON,
            }),
            TokenKind::LESS => Some(Rule {
                opcode: (OpCode::OP_LESS, None),
                prec: Precedence::COMPARISON,
            }),
            TokenKind::LESS_EQUAL => Some(Rule {
                opcode: (OpCode::OP_GREATER, Some(OpCode::OP_NOT)),
                prec: Precedence::COMPARISON,
            }),
            TokenKind::PLUS => Some(Rule {
                opcode: (OpCode::OP_ADD, None),
                prec: Precedence::TERM,
            }),
            TokenKind::MINUS => Some(Rule {
                opcode: (OpCode::OP_SUBTRACT, None),
                prec: Precedence::TERM,
            }),
            TokenKind::SLASH => Some(Rule {
                opcode: (OpCode::OP_DIVIDE, None),
                prec: Precedence::FACTOR,
            }),
            TokenKind::STAR => Some(Rule {
                opcode: (OpCode::OP_MULTIPLY, None),
                prec: Precedence::FACTOR,
            }),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rule {
    opcode: (OpCode, Option<OpCode>),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::{StringError, assert_located};

    use rstest::rstest;

    #[rstest]
    #[case::missing_paren("(\n42", 2, "expected ), found end of input")]
    #[case::wrong_token("(42;", 1, "expected ), found ;")]
    #[case::scanner_error("\n@", 2, "unexpected character '@'")]
    #[case::lookahead_error("42\n@", 2, "unexpected character '@'")]
    fn parse_reports_located_errors(#[case] source: &str, #[case] line: usize, #[case] msg: &str) {
        let mut chunk = Chunk::new();
        let err = Parser::parse(source, &mut chunk).unwrap_err();
        assert_located::<StringError>(err, line, msg);
    }

    #[test]
    fn parse_empty_source_succeeds() {
        let mut chunk = Chunk::new();
        let result = Parser::parse("", &mut chunk);

        assert!(result.is_ok());
        assert_eq!(chunk.code(), &[OpCode::OP_RETURN as u8]);
        assert!(chunk.values().is_empty());
    }

    #[test]
    fn parse_single_number_emits_constant() {
        let mut chunk = Chunk::new();
        let result = Parser::parse("42", &mut chunk);

        assert!(result.is_ok());
        assert_eq!(
            chunk.code(),
            &[OpCode::OP_CONSTANT as u8, 0, OpCode::OP_RETURN as u8]
        );
        assert_eq!(chunk.values(), &[Value::from(42.0)]);
    }

    #[test]
    fn parse_unary_minus_emits_negate() {
        let mut chunk = Chunk::new();
        let result = Parser::parse("-42", &mut chunk);

        assert!(result.is_ok());
        assert_eq!(
            chunk.code(),
            &[
                OpCode::OP_CONSTANT as u8,
                0,
                OpCode::OP_NEGATE as u8,
                OpCode::OP_RETURN as u8,
            ]
        );
        assert_eq!(chunk.values(), &[Value::from(42.0)]);
    }

    #[rstest]
    #[case::nil("!nil", &[OpCode::OP_NIL, OpCode::OP_NOT])]
    #[case::true_boolean("!true", &[OpCode::OP_TRUE, OpCode::OP_NOT])]
    #[case::false_boolean("!false", &[OpCode::OP_FALSE, OpCode::OP_NOT])]
    #[case::grouped("!(true)", &[OpCode::OP_TRUE, OpCode::OP_NOT])]
    #[case::nested("!!true", &[OpCode::OP_TRUE, OpCode::OP_NOT, OpCode::OP_NOT])]
    #[case::mixed("!true == false", &[OpCode::OP_TRUE, OpCode::OP_NOT, OpCode::OP_FALSE, OpCode::OP_EQUAL])]
    #[case::grouped_mixed("!(true == false)", &[OpCode::OP_TRUE, OpCode::OP_FALSE, OpCode::OP_EQUAL, OpCode::OP_NOT])]
    fn parse_logical_not_emits_opcodes(#[case] source: &str, #[case] opcodes: &[OpCode]) {
        let mut chunk = Chunk::new();
        Parser::parse(source, &mut chunk).unwrap();

        let mut expected: Vec<u8> = opcodes.iter().map(|opcode| *opcode as u8).collect();
        expected.push(OpCode::OP_RETURN as u8);

        assert_eq!(chunk.code(), expected);
        assert!(chunk.values().is_empty());
    }

    #[rstest]
    #[case::before_add("-8 + 2", OpCode::OP_ADD)]
    #[case::before_sub("-8 - 2", OpCode::OP_SUBTRACT)]
    #[case::before_mul("-8 * 2", OpCode::OP_MULTIPLY)]
    #[case::before_div("-8 / 2", OpCode::OP_DIVIDE)]
    fn parse_unary_operator_precedence(#[case] source: &str, #[case] binary_op: OpCode) {
        let mut chunk = Chunk::new();
        let result = Parser::parse(source, &mut chunk);

        assert!(result.is_ok());
        assert_eq!(
            chunk.code(),
            &[
                OpCode::OP_CONSTANT as u8,
                0,
                OpCode::OP_NEGATE as u8,
                OpCode::OP_CONSTANT as u8,
                1,
                binary_op as u8,
                OpCode::OP_RETURN as u8,
            ]
        );
        assert_eq!(chunk.values(), &[8.0, 2.0].map(Value::from));
    }

    #[rstest]
    #[case::add("8 + 2", &[OpCode::OP_ADD])]
    #[case::sub("8 - 2", &[OpCode::OP_SUBTRACT])]
    #[case::mul("8 * 2", &[OpCode::OP_MULTIPLY])]
    #[case::div("8 / 2", &[OpCode::OP_DIVIDE])]
    #[case::equal("8 == 2", &[OpCode::OP_EQUAL])]
    #[case::not_equal("8 != 2", &[OpCode::OP_EQUAL, OpCode::OP_NOT])]
    #[case::greater("8 > 2", &[OpCode::OP_GREATER])]
    #[case::greater_equal("8 >= 2", &[OpCode::OP_LESS, OpCode::OP_NOT])]
    #[case::less("8 < 2", &[OpCode::OP_LESS])]
    #[case::less_equal("8 <= 2", &[OpCode::OP_GREATER, OpCode::OP_NOT])]
    fn parse_binary_operation_emits_constants_and_operator(
        #[case] source: &str,
        #[case] opcodes: &[OpCode],
    ) {
        let mut chunk = Chunk::new();
        let result = Parser::parse(source, &mut chunk);

        assert!(result.is_ok());
        let mut expected = vec![OpCode::OP_CONSTANT as u8, 0, OpCode::OP_CONSTANT as u8, 1];
        expected.extend(opcodes.iter().map(|opcode| *opcode as u8));
        expected.push(OpCode::OP_RETURN as u8);
        assert_eq!(chunk.code(), expected);
        assert_eq!(chunk.values(), &[8.0, 2.0].map(Value::from));
    }

    #[rstest]
    #[case::mul_before_add("1 + 2 * 3", OpCode::OP_MULTIPLY, OpCode::OP_ADD)]
    #[case::div_before_add("1 + 2 / 3", OpCode::OP_DIVIDE, OpCode::OP_ADD)]
    #[case::mul_before_sub("1 - 2 * 3", OpCode::OP_MULTIPLY, OpCode::OP_SUBTRACT)]
    #[case::div_before_sub("1 - 2 / 3", OpCode::OP_DIVIDE, OpCode::OP_SUBTRACT)]
    #[case::add_before_less("1 < 2 + 3", OpCode::OP_ADD, OpCode::OP_LESS)]
    #[case::sub_before_greater("1 > 2 - 3", OpCode::OP_SUBTRACT, OpCode::OP_GREATER)]
    #[case::less_before_equal("1 == 2 < 3", OpCode::OP_LESS, OpCode::OP_EQUAL)]
    #[case::greater_before_equal("1 == 2 > 3", OpCode::OP_GREATER, OpCode::OP_EQUAL)]
    fn parse_operator_precedence(
        #[case] source: &str,
        #[case] higher_prec: OpCode,
        #[case] lower_prec: OpCode,
    ) {
        let mut chunk = Chunk::new();
        let result = Parser::parse(source, &mut chunk);

        assert!(result.is_ok());
        assert_eq!(
            chunk.code(),
            &[
                OpCode::OP_CONSTANT as u8,
                0,
                OpCode::OP_CONSTANT as u8,
                1,
                OpCode::OP_CONSTANT as u8,
                2,
                higher_prec as u8,
                lower_prec as u8,
                OpCode::OP_RETURN as u8,
            ]
        );
        assert_eq!(chunk.values(), &[1.0, 2.0, 3.0].map(Value::from));
    }

    #[rstest]
    #[case::add("8 + 4 + 2", OpCode::OP_ADD, OpCode::OP_ADD)]
    #[case::sub("8 - 4 - 2", OpCode::OP_SUBTRACT, OpCode::OP_SUBTRACT)]
    #[case::mul("8 * 4 * 2", OpCode::OP_MULTIPLY, OpCode::OP_MULTIPLY)]
    #[case::div("8 / 4 / 2", OpCode::OP_DIVIDE, OpCode::OP_DIVIDE)]
    #[case::add_then_sub("8 + 4 - 2", OpCode::OP_ADD, OpCode::OP_SUBTRACT)]
    #[case::sub_then_add("8 - 4 + 2", OpCode::OP_SUBTRACT, OpCode::OP_ADD)]
    #[case::mul_then_div("8 * 4 / 2", OpCode::OP_MULTIPLY, OpCode::OP_DIVIDE)]
    #[case::div_then_mul("8 / 4 * 2", OpCode::OP_DIVIDE, OpCode::OP_MULTIPLY)]
    #[case::equal("8 == 4 == 2", OpCode::OP_EQUAL, OpCode::OP_EQUAL)]
    #[case::less("8 < 4 < 2", OpCode::OP_LESS, OpCode::OP_LESS)]
    #[case::greater("8 > 4 > 2", OpCode::OP_GREATER, OpCode::OP_GREATER)]
    #[case::less_then_greater("8 < 4 > 2", OpCode::OP_LESS, OpCode::OP_GREATER)]
    #[case::comparison_before_equal("8 < 4 == 2", OpCode::OP_LESS, OpCode::OP_EQUAL)]
    #[case::add_before_comparison("8 + 4 < 2", OpCode::OP_ADD, OpCode::OP_LESS)]
    fn parse_operator_associativity(
        #[case] source: &str,
        #[case] first_op: OpCode,
        #[case] second_op: OpCode,
    ) {
        let mut chunk = Chunk::new();
        let result = Parser::parse(source, &mut chunk);

        assert!(result.is_ok());
        assert_eq!(
            chunk.code(),
            &[
                OpCode::OP_CONSTANT as u8,
                0,
                OpCode::OP_CONSTANT as u8,
                1,
                first_op as u8,
                OpCode::OP_CONSTANT as u8,
                2,
                second_op as u8,
                OpCode::OP_RETURN as u8,
            ]
        );
        assert_eq!(chunk.values(), &[8.0, 4.0, 2.0].map(Value::from));
    }

    #[rstest]
    #[case::single_number("(8)", &[OpCode::OP_CONSTANT as u8, 0, OpCode::OP_RETURN as u8], &[8.0])]
    #[case::nested_group("((8))", &[OpCode::OP_CONSTANT as u8, 0, OpCode::OP_RETURN as u8], &[8.0])]
    #[case::precedence(
                    "(8 + 4) * 2",
                    &[OpCode::OP_CONSTANT as u8, 0, OpCode::OP_CONSTANT as u8, 1,
                      OpCode::OP_ADD as u8, OpCode::OP_CONSTANT as u8, 2, OpCode::OP_MULTIPLY as u8,
                      OpCode::OP_RETURN as u8],
                    &[8.0, 4.0, 2.0],
                )]
    #[case::associativity(
                    "8 - (4 - 2)",
                    &[OpCode::OP_CONSTANT as u8, 0, OpCode::OP_CONSTANT as u8, 1,
                      OpCode::OP_CONSTANT as u8, 2, OpCode::OP_SUBTRACT as u8, OpCode::OP_SUBTRACT as u8,
                      OpCode::OP_RETURN as u8],
                    &[8.0, 4.0, 2.0],
                )]
    #[case::unary(
                    "-(8 + 4)",
                    &[OpCode::OP_CONSTANT as u8, 0, OpCode::OP_CONSTANT as u8, 1,
                      OpCode::OP_ADD as u8, OpCode::OP_NEGATE as u8, OpCode::OP_RETURN as u8],
                    &[8.0, 4.0],
                )]
    fn parse_grouped_expression(
        #[case] source: &str,
        #[case] expected_code: &[u8],
        #[case] expected_values: &[f64],
    ) {
        let mut chunk = Chunk::new();
        let result = Parser::parse(source, &mut chunk);

        assert!(result.is_ok());
        assert_eq!(chunk.code(), expected_code);
        let expected_values: Vec<Value> =
            expected_values.iter().copied().map(Value::from).collect();
        assert_eq!(chunk.values(), expected_values);
    }

    #[rstest]
    #[case::minus("-", TokenKind::MINUS, OpCode::OP_NEGATE, Precedence::UNARY)]
    #[case::bang("!", TokenKind::BANG, OpCode::OP_NOT, Precedence::UNARY)]
    fn token_prefix_rule_returns_opcode_and_precedence(
        #[case] lexeme: &str,
        #[case] kind: TokenKind,
        #[case] opcode: OpCode,
        #[case] precedence: Precedence,
    ) {
        let token = Token::new(lexeme, kind, 1);

        assert_eq!(
            token.prefix_rule(),
            Some(Rule {
                opcode: (opcode, None),
                prec: precedence,
            })
        );
    }

    #[rstest]
    #[case::equal("==", TokenKind::EQUAL_EQUAL, (OpCode::OP_EQUAL, None), Precedence::EQUALITY)]
    #[case::not_equal("!=", TokenKind::BANG_EQUAL, (OpCode::OP_EQUAL, Some(OpCode::OP_NOT)), Precedence::EQUALITY)]
    #[case::greater(">", TokenKind::GREATER, (OpCode::OP_GREATER, None), Precedence::COMPARISON)]
    #[case::greater_equal(">=", TokenKind::GREATER_EQUAL, (OpCode::OP_LESS, Some(OpCode::OP_NOT)), Precedence::COMPARISON)]
    #[case::less("<", TokenKind::LESS, (OpCode::OP_LESS, None), Precedence::COMPARISON)]
    #[case::less_equal("<=", TokenKind::LESS_EQUAL, (OpCode::OP_GREATER, Some(OpCode::OP_NOT)), Precedence::COMPARISON)]
    #[case::plus("+", TokenKind::PLUS, (OpCode::OP_ADD, None), Precedence::TERM)]
    #[case::minus("-", TokenKind::MINUS, (OpCode::OP_SUBTRACT, None), Precedence::TERM)]
    #[case::slash("/", TokenKind::SLASH, (OpCode::OP_DIVIDE, None), Precedence::FACTOR)]
    #[case::star("*", TokenKind::STAR, (OpCode::OP_MULTIPLY, None), Precedence::FACTOR)]
    fn token_infix_rule_returns_opcode_and_precedence(
        #[case] lexeme: &str,
        #[case] kind: TokenKind,
        #[case] opcode: (OpCode, Option<OpCode>),
        #[case] precedence: Precedence,
    ) {
        let token = Token::new(lexeme, kind, 1);

        assert_eq!(
            token.infix_rule(),
            Some(Rule {
                opcode,
                prec: precedence,
            })
        );
    }

    impl<'src, 'chunk> Parser<'src, 'chunk> {
        fn new(source: &'src str, chunk: &'chunk mut Chunk) -> Self {
            Self {
                scanner: Scanner::new(source).peekable(),
                chunk,
                line: 1,
            }
        }
    }

    #[test]
    fn next_consumes_token_and_updates_line() {
        let mut chunk = Chunk::new();
        let mut parser = Parser::new("\n+", &mut chunk);
        let plus = Token::new("+", TokenKind::PLUS, 2);

        assert_eq!(parser.next().unwrap().unwrap(), plus);
        assert_eq!(parser.line, 2);
        assert!(parser.next().is_none());
    }

    #[test]
    fn peek_leaves_token_and_line_unchanged() {
        let mut chunk = Chunk::new();
        let mut parser = Parser::new("\n+", &mut chunk);
        let plus = Token::new("+", TokenKind::PLUS, 2);

        assert_eq!(parser.peek().unwrap().unwrap(), plus);
        assert_eq!(parser.line, 1);
        assert_eq!(parser.next().unwrap().unwrap(), plus);
    }

    #[test]
    fn next_if_consumes_matching_token_and_updates_line() {
        let mut chunk = Chunk::new();
        let mut parser = Parser::new("\n+", &mut chunk);

        let token = parser.next_if(|t| t.lexeme() == "+").unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
        assert_eq!(parser.line, 2);
        assert!(parser.next().is_none());
    }

    #[test]
    fn next_if_leaves_token_and_line_unchanged_on_mismatch() {
        let mut chunk = Chunk::new();
        let mut parser = Parser::new("\n+", &mut chunk);

        assert!(parser.next_if(|t| t.lexeme() == "-").is_none());
        assert_eq!(parser.line, 1);
        let token = parser.next().unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
    }

    #[test]
    fn next_if_returns_none_at_eof() {
        let mut chunk = Chunk::new();
        let mut parser = Parser::new("", &mut chunk);

        assert!(parser.next_if(|t| t.lexeme() == "+").is_none());
    }

    #[test]
    fn next_if_consumes_and_propagates_scanner_error() {
        let mut chunk = Chunk::new();
        let mut parser = Parser::new("\n@", &mut chunk);

        let err = parser.next_if(|t| t.lexeme() == "+").unwrap().unwrap_err();
        assert_located::<StringError>(err, 2, "unexpected character '@'");
        assert_eq!(parser.line, 1);
        assert!(parser.next().is_none());
    }

    #[test]
    fn next_match_consumes_matching_token_and_updates_line() {
        let mut chunk = Chunk::new();
        let mut parser = Parser::new("\n+", &mut chunk);

        let token = parser.next_match(TokenKind::PLUS).unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
        assert_eq!(parser.line, 2);
        assert!(parser.next().is_none());
    }

    #[test]
    fn next_match_leaves_token_and_line_unchanged_on_mismatch() {
        let mut chunk = Chunk::new();
        let mut parser = Parser::new("\n+", &mut chunk);

        assert!(parser.next_match(TokenKind::MINUS).is_none());
        assert_eq!(parser.line, 1);
        let token = parser.next().unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
    }

    #[test]
    fn next_match_returns_none_at_eof() {
        let mut chunk = Chunk::new();
        let mut parser = Parser::new("", &mut chunk);

        assert!(parser.next_match(TokenKind::PLUS).is_none());
    }

    #[test]
    fn next_match_consumes_and_propagates_scanner_error() {
        let mut chunk = Chunk::new();
        let mut parser = Parser::new("\n@", &mut chunk);

        let err = parser.next_match(TokenKind::PLUS).unwrap().unwrap_err();
        assert_located::<StringError>(err, 2, "unexpected character '@'");
        assert_eq!(parser.line, 1);
        assert!(parser.next().is_none());
    }

    #[test]
    fn consume_advances_one_token_and_updates_line_on_match() {
        let mut chunk = Chunk::new();
        let mut parser = Parser::new("\n+-", &mut chunk);

        parser.consume(TokenKind::PLUS).unwrap();
        assert_eq!(parser.line, 2);
        let token = parser.next().unwrap().unwrap();
        assert_eq!(token, Token::new("-", TokenKind::MINUS, 2));
    }

    #[test]
    fn consume_leaves_token_and_line_unchanged_on_mismatch() {
        let mut chunk = Chunk::new();
        let mut parser = Parser::new("\n+", &mut chunk);

        let err = parser.consume(TokenKind::MINUS).unwrap_err();
        assert_located::<StringError>(err, 2, "expected -, found +");
        assert_eq!(parser.line, 1);
        let token = parser.next().unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
    }

    #[test]
    fn consume_reports_eof_on_current_line() {
        let mut chunk = Chunk::new();
        let mut parser = Parser::new("\n+", &mut chunk);
        parser.next().unwrap().unwrap();

        let err = parser.consume(TokenKind::NUMBER).unwrap_err();
        assert_located::<StringError>(err, 2, "expected number, found end of input");
    }

    #[test]
    fn consume_consumes_and_propagates_scanner_error() {
        let mut chunk = Chunk::new();
        let mut parser = Parser::new("\n@+", &mut chunk);

        let err = parser.consume(TokenKind::PLUS).unwrap_err();
        assert_located::<StringError>(err, 2, "unexpected character '@'");
        assert_eq!(parser.line, 1);
        let token = parser.next().unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
    }
}
