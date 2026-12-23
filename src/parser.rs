use std::iter::Peekable;

use crate::alloc;
use crate::ast::Ast;
use crate::ast::expr::{Expr, Op};
use crate::errors::located;
use crate::scanner::Scanner;
use crate::token::{Token, TokenKind};
use crate::value::Value;

pub fn parse(source: &str) -> color_eyre::Result<Ast> {
    let mut parser = Parser::new(source);
    parser.parse()
}

#[derive(Debug)]
struct Parser<'src> {
    scanner: Peekable<Scanner<'src>>,
    line: usize,
}

impl<'src> Parser<'src> {
    fn new(source: &'src str) -> Self {
        Self {
            scanner: Scanner::new(source).peekable(),
            line: 1,
        }
    }

    fn parse(&mut self) -> color_eyre::Result<Ast> {
        self.expr(0)
    }

    fn expr(&mut self, min_bp: u8) -> color_eyre::Result<Expr> {
        let Some(token) = self.next().transpose()? else {
            return Err(located!("expected expression, found end of input", self.line).into());
        };

        let mut lhs = match token.kind() {
            TokenKind::NUMBER => self.number(token),
            TokenKind::STRING => self.string(token),
            TokenKind::NIL => Value::nil.into(),
            TokenKind::TRUE => Value::from(true).into(),
            TokenKind::FALSE => Value::from(false).into(),
            TokenKind::LEFT_PAREN => self.grouping()?,
            _ => {
                let Some(Rule { op, prec }) = token.prefix_rule() else {
                    let actual = token.kind();
                    return Err(
                        located!("expected expression, found {actual}", token.line())
                            .at(token.lexeme())
                            .into(),
                    );
                };
                let expr = self.expr(prec as u8)?;
                Expr::new_unary(op, expr)
            }
        };

        loop {
            let Some(token) = self.peek() else {
                break;
            };

            if let Some(Rule { op, prec }) = token?.infix_rule() {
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

                let rhs = self.expr(rbp)?;
                lhs = Expr::new_binary(op, lhs, rhs);

                continue;
            }

            break;
        }

        Ok(lhs)
    }

    fn grouping(&mut self) -> color_eyre::Result<Expr> {
        let expr = self.expr(0)?;
        self.consume(TokenKind::RIGHT_PAREN)?;
        Ok(Expr::new_grouping(expr))
    }

    fn number(&mut self, token: Token) -> Expr {
        debug_assert_eq!(token.kind(), TokenKind::NUMBER);

        let lexeme = token.lexeme();
        let number = lexeme.parse::<f64>().unwrap();
        Value::from(number).into()
    }

    fn string(&mut self, token: Token) -> Expr {
        debug_assert_eq!(token.kind(), TokenKind::STRING);

        let lexeme = token.lexeme();
        let string = alloc::heap::alloc_str(&lexeme[1..lexeme.len() - 1]);
        Value::from(string).into()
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
    use crate::errors::{StringError, assert_located};

    use rstest::rstest;

    // Each parse allocates fresh node IDs. Compare only the expression tree.
    impl PartialEq for Expr {
        fn eq(&self, other: &Self) -> bool {
            self.kind() == other.kind()
        }
    }

    fn literal(value: impl Into<Value>) -> Expr {
        Expr::new_literal(value.into())
    }

    #[rstest]
    #[case::number("42", literal(42.0))]
    #[case::decimal("42.5", literal(42.5))]
    #[case::nil("nil", literal(Value::nil))]
    #[case::true_boolean("true", literal(true))]
    #[case::false_boolean("false", literal(false))]
    #[case::string("\"lox\"", literal(alloc::heap::alloc_str("lox")))]
    #[case::empty_string("\"\"", literal(alloc::heap::alloc_str("")))]
    fn parse_literal(#[case] source: &str, #[case] expected: Expr) {
        assert_eq!(Parser::new(source).parse().unwrap(), expected);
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
        assert_eq!(Parser::new(source).parse().unwrap(), expected);
    }

    #[rstest]
    #[case::before_add("-8 + 2", Op::Add)]
    #[case::before_sub("-8 - 2", Op::Sub)]
    #[case::before_mul("-8 * 2", Op::Mul)]
    #[case::before_div("-8 / 2", Op::Div)]
    fn parse_unary_operator_precedence(#[case] source: &str, #[case] op: Op) {
        let expected = Expr::new_binary(op, Expr::new_unary(Op::Neg, literal(8.0)), literal(2.0));
        assert_eq!(Parser::new(source).parse().unwrap(), expected);
    }

    #[rstest]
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
        assert_eq!(Parser::new(source).parse().unwrap(), expected);
    }

    #[rstest]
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
        assert_eq!(Parser::new(source).parse().unwrap(), expected);
    }

    #[rstest]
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
        assert_eq!(Parser::new(source).parse().unwrap(), expected);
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
        assert_eq!(Parser::new(source).parse().unwrap(), expected);
    }

    #[rstest]
    #[case::empty_source("", 1, "expected expression, found end of input")]
    #[case::missing_paren("(\n42", 2, "expected ), found end of input")]
    #[case::wrong_token("(42;", 1, "expected ), found ;")]
    #[case::scanner_error("\n@", 2, "unexpected character '@'")]
    #[case::lookahead_error("42\n@", 2, "unexpected character '@'")]
    fn parse_reports_located_errors(#[case] source: &str, #[case] line: usize, #[case] msg: &str) {
        let err = Parser::new(source).parse().unwrap_err();
        assert_located::<StringError>(err, line, msg);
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

    #[test]
    fn next_consumes_token_and_updates_line() {
        let mut parser = Parser::new("\n+");
        let plus = Token::new("+", TokenKind::PLUS, 2);

        assert_eq!(parser.next().unwrap().unwrap(), plus);
        assert_eq!(parser.line, 2);
        assert!(parser.next().is_none());
    }

    #[test]
    fn peek_leaves_token_and_line_unchanged() {
        let mut parser = Parser::new("\n+");
        let plus = Token::new("+", TokenKind::PLUS, 2);

        assert_eq!(parser.peek().unwrap().unwrap(), plus);
        assert_eq!(parser.line, 1);
        assert_eq!(parser.next().unwrap().unwrap(), plus);
    }

    #[test]
    fn next_if_consumes_matching_token_and_updates_line() {
        let mut parser = Parser::new("\n+");

        let token = parser.next_if(|t| t.lexeme() == "+").unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
        assert_eq!(parser.line, 2);
        assert!(parser.next().is_none());
    }

    #[test]
    fn next_if_leaves_token_and_line_unchanged_on_mismatch() {
        let mut parser = Parser::new("\n+");

        assert!(parser.next_if(|t| t.lexeme() == "-").is_none());
        assert_eq!(parser.line, 1);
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
        assert_eq!(parser.line, 1);
        assert!(parser.next().is_none());
    }

    #[test]
    fn next_match_consumes_matching_token_and_updates_line() {
        let mut parser = Parser::new("\n+");

        let token = parser.next_match(TokenKind::PLUS).unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
        assert_eq!(parser.line, 2);
        assert!(parser.next().is_none());
    }

    #[test]
    fn next_match_leaves_token_and_line_unchanged_on_mismatch() {
        let mut parser = Parser::new("\n+");

        assert!(parser.next_match(TokenKind::MINUS).is_none());
        assert_eq!(parser.line, 1);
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
        assert_eq!(parser.line, 1);
        assert!(parser.next().is_none());
    }

    #[test]
    fn consume_advances_one_token_and_updates_line_on_match() {
        let mut parser = Parser::new("\n+-");

        parser.consume(TokenKind::PLUS).unwrap();
        assert_eq!(parser.line, 2);
        let token = parser.next().unwrap().unwrap();
        assert_eq!(token, Token::new("-", TokenKind::MINUS, 2));
    }

    #[test]
    fn consume_leaves_token_and_line_unchanged_on_mismatch() {
        let mut parser = Parser::new("\n+");

        let err = parser.consume(TokenKind::MINUS).unwrap_err();
        assert_located::<StringError>(err, 2, "expected -, found +");
        assert_eq!(parser.line, 1);
        let token = parser.next().unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
    }

    #[test]
    fn consume_reports_eof_on_current_line() {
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
        assert_eq!(parser.line, 1);
        let token = parser.next().unwrap().unwrap();
        assert_eq!(token, Token::new("+", TokenKind::PLUS, 2));
    }
}
