use std::iter::{FusedIterator, Peekable};
use std::str::CharIndices;

use crate::errors::located;
use crate::token::{Token, TokenKind};

#[derive(Debug)]
pub struct Scanner<'src> {
    source: &'src str,
    chars: Peekable<CharIndices<'src>>,
    /// The current byte offset in the source.
    offset: usize,
    /// The current line number, starting at 1.
    line: usize,
}

impl<'src> Iterator for Scanner<'src> {
    type Item = color_eyre::Result<Token<'src>>;

    fn next(&mut self) -> Option<Self::Item> {
        let (offset, c) = self.chars.next()?;
        self.offset = offset;

        let token = match c {
            '(' => self.make_token(TokenKind::LEFT_PAREN),
            ')' => self.make_token(TokenKind::RIGHT_PAREN),
            '{' => self.make_token(TokenKind::LEFT_BRACE),
            '}' => self.make_token(TokenKind::RIGHT_BRACE),
            '.' => self.make_token(TokenKind::DOT),
            ',' => self.make_token(TokenKind::COMMA),
            ';' => self.make_token(TokenKind::SEMICOLON),
            '+' => self.make_token(TokenKind::PLUS),
            '-' => self.make_token(TokenKind::MINUS),
            '*' => self.make_token(TokenKind::STAR),
            '|' => {
                let Some(_) = self.next_char_eq('|') else {
                    let err = located!("expected '||' for logical OR, found '|'", self.line);
                    return Some(Err(err.into()));
                };
                self.make_token_len(TokenKind::OR, 2)
            }
            '&' => {
                let Some(_) = self.next_char_eq('&') else {
                    let err = located!("expected '&&' for logical AND, found '&'", self.line);
                    return Some(Err(err.into()));
                };
                self.make_token_len(TokenKind::AND, 2)
            }
            '/' => match self.next_char_eq('/') {
                Some(_) => {
                    self.skip_chars_while(|c| c != '\n');
                    return self.next();
                }
                None => self.make_token(TokenKind::SLASH),
            },
            '!' => match self.next_char_eq('=') {
                Some(_) => self.make_token_len(TokenKind::BANG_EQUAL, 2),
                None => self.make_token(TokenKind::BANG),
            },
            '=' => match self.next_char_eq('=') {
                Some(_) => self.make_token_len(TokenKind::EQUAL_EQUAL, 2),
                None => self.make_token(TokenKind::EQUAL),
            },
            '>' => match self.next_char_eq('=') {
                Some(_) => self.make_token_len(TokenKind::GREATER_EQUAL, 2),
                None => self.make_token(TokenKind::GREATER),
            },
            '<' => match self.next_char_eq('=') {
                Some(_) => self.make_token_len(TokenKind::LESS_EQUAL, 2),
                None => self.make_token(TokenKind::LESS),
            },
            ' ' | '\r' | '\t' => return self.next(),
            '\n' => {
                self.line += 1;
                return self.next();
            }
            '"' => return Some(self.string()),
            '0'..='9' => self.number(),
            '_' | 'a'..='z' | 'A'..='Z' => self.ident(),
            _ => {
                let err = located!("unexpected character '{c}'", self.line);
                return Some(Err(err.into()));
            }
        };

        Some(Ok(token))
    }
}

impl<'src> FusedIterator for Scanner<'src> {}

impl<'src> Scanner<'src> {
    pub fn new(source: &'src str) -> Scanner<'src> {
        Self {
            source,
            chars: source.char_indices().peekable(),
            offset: 0,
            line: 1,
        }
    }

    pub fn line(&self) -> usize {
        self.line
    }

    /// Consumes and returns the next character if it matches `pred`.
    fn next_char_if(&mut self, pred: impl FnOnce(char) -> bool) -> Option<(usize, char)> {
        self.chars.next_if(|(_, c)| pred(*c))
    }

    /// Consumes and returns the next character if it equals `expected`.
    fn next_char_eq(&mut self, expected: char) -> Option<(usize, char)> {
        self.next_char_if(|c| c == expected)
    }

    /// Consumes consecutive characters maching `pred` and returns the last one consumed.
    fn skip_chars_while(&mut self, pred: impl Fn(char) -> bool) -> Option<(usize, char)> {
        let mut last = None;
        loop {
            let Some(item) = self.next_char_if(&pred) else {
                break last;
            };
            last = Some(item);
        }
    }

    /// Peeks two characters ahead without consuming either character.
    fn peek_next_char(&mut self) -> Option<(usize, char)> {
        let mut clone = self.chars.clone();
        clone.next()?;
        clone.next()
    }
    /// Creates a token of the given kind spanning one byte from the current offset.
    fn make_token(&self, kind: TokenKind) -> Token<'src> {
        self.make_token_len(kind, 1)
    }

    /// Creates a token of the given kind spanning `len` bytes from the current offset.
    fn make_token_len(&self, kind: TokenKind, len: usize) -> Token<'src> {
        self.make_token_to(kind, self.offset + len)
    }

    /// Creates a token of the given kind from the current offset up to `offset`.
    fn make_token_to(&self, kind: TokenKind, to: usize) -> Token<'src> {
        let lexeme = &self.source[self.offset..to];
        Token::new(lexeme, kind, self.line)
    }

    fn string(&mut self) -> color_eyre::Result<Token<'src>> {
        while let Some((_, c)) = self.next_char_if(|c| c != '"') {
            if c == '\n' {
                self.line += 1;
            }
        }
        let (offset, _) = self
            .next_char_eq('"')
            .ok_or(located!("unterminated string", self.line))?;
        let token = self.make_token_to(TokenKind::STRING, offset + 1);
        Ok(token)
    }

    fn number(&mut self) -> Token<'src> {
        let mut last = self.skip_chars_while(|c| c.is_ascii_digit());
        if let Some((_, '.')) = self.chars.peek()
            && let Some((_, n)) = self.peek_next_char()
            && n.is_ascii_digit()
        {
            // comsume the '.'
            self.chars.next();
            last = self.skip_chars_while(|c| c.is_ascii_digit());
        }
        let offset = last.map(|i| i.0).unwrap_or(self.offset);
        self.make_token_to(TokenKind::NUMBER, offset + 1)
    }

    fn ident(&mut self) -> Token<'src> {
        let last = self.skip_chars_while(|c| c == '_' || c.is_ascii_alphanumeric());
        let offset = last.map(|i| i.0).unwrap_or(self.offset);
        let kind = match &self.source[self.offset..offset + 1] {
            "class" => TokenKind::CLASS,
            "else" => TokenKind::ELSE,
            "false" => TokenKind::FALSE,
            "for" => TokenKind::FOR,
            "fun" => TokenKind::FUN,
            "if" => TokenKind::IF,
            "nil" => TokenKind::NIL,
            "print" => TokenKind::PRINT,
            "return" => TokenKind::RETURN,
            "super" => TokenKind::SUPER,
            "this" => TokenKind::THIS,
            "true" => TokenKind::TRUE,
            "var" => TokenKind::VAR,
            "while" => TokenKind::WHILE,
            _ => TokenKind::IDENTIFIER,
        };
        self.make_token_to(kind, offset + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::errors::{StringError, assert_located};
    use rstest::rstest;

    #[rstest]
    #[case::empty("")]
    #[case::nonempty("+")]
    fn scanner_next_stays_exhausted(#[case] source: &str) {
        let mut scanner = Scanner::new(source);

        for _ in source.chars() {
            assert!(scanner.next().is_some());
        }

        assert!(scanner.next().is_none());
        assert!(scanner.next().is_none());
    }

    #[test]
    fn scanner_next_returns_unexpected_character_error() {
        let mut scanner = Scanner::new("@");
        let err = scanner.next().unwrap().unwrap_err();
        assert_located::<StringError>(err, 1, "unexpected character '@'");
        assert!(scanner.next().is_none());
    }

    #[rstest]
    #[case::left_paren("(", TokenKind::LEFT_PAREN)]
    #[case::right_paren(")", TokenKind::RIGHT_PAREN)]
    #[case::left_brace("{", TokenKind::LEFT_BRACE)]
    #[case::right_brace("}", TokenKind::RIGHT_BRACE)]
    #[case::dot(".", TokenKind::DOT)]
    #[case::comma(",", TokenKind::COMMA)]
    #[case::semicolon(";", TokenKind::SEMICOLON)]
    #[case::plus("+", TokenKind::PLUS)]
    #[case::minus("-", TokenKind::MINUS)]
    #[case::star("*", TokenKind::STAR)]
    #[case::slash("/", TokenKind::SLASH)]
    fn scanner_next_returns_single_character_token(#[case] source: &str, #[case] kind: TokenKind) {
        let mut scanner = Scanner::new(source);
        let token = scanner.next().unwrap().unwrap();
        assert!(scanner.next().is_none());

        assert_eq!(token, Token::new(source, kind, 1));
    }

    #[rstest]
    #[case::and("&&", TokenKind::AND)]
    #[case::or("||", TokenKind::OR)]
    #[case::bang("!", TokenKind::BANG)]
    #[case::bang_equal("!=", TokenKind::BANG_EQUAL)]
    #[case::equal("=", TokenKind::EQUAL)]
    #[case::equal_equal("==", TokenKind::EQUAL_EQUAL)]
    #[case::greater(">", TokenKind::GREATER)]
    #[case::greater_equal(">=", TokenKind::GREATER_EQUAL)]
    #[case::less("<", TokenKind::LESS)]
    #[case::less_equal("<=", TokenKind::LESS_EQUAL)]
    fn scanner_next_returns_one_or_two_character_token(
        #[case] source: &str,
        #[case] kind: TokenKind,
    ) {
        let mut scanner = Scanner::new(source);
        let token = scanner.next().unwrap().unwrap();
        assert!(scanner.next().is_none());

        assert_eq!(token, Token::new(source, kind, 1));
    }

    #[rstest]
    #[case::spaces("  +", 1)]
    #[case::tab("\t+", 1)]
    #[case::carriage_return("\r+", 1)]
    #[case::newline("\n+", 2)]
    #[case::multiple_newlines("\n\n+", 3)]
    #[case::mixed_white_space(" \t\r\n+", 2)]
    #[case::trailing_white_space("+ \t\n", 1)]
    fn scanner_next_skips_white_space(#[case] source: &str, #[case] line: usize) {
        let mut scanner = Scanner::new(source);
        let token = scanner.next().unwrap().unwrap();
        assert!(scanner.next().is_none());

        assert_eq!(token, Token::new("+", TokenKind::PLUS, line));
    }

    #[test]
    fn scanner_next_skips_white_space_between_tokens() {
        let source = "+ \n-";
        let mut scanner = Scanner::new(source);
        let first = scanner.next().unwrap().unwrap();
        let second = scanner.next().unwrap().unwrap();
        assert!(scanner.next().is_none());

        assert_eq!(first, Token::new("+", TokenKind::PLUS, 1));
        assert_eq!(second, Token::new("-", TokenKind::MINUS, 2));
    }

    #[test]
    fn scanner_next_returns_none_for_only_white_space() {
        let mut scanner = Scanner::new(" \t\r\n");

        assert!(scanner.next().is_none());
    }

    #[rstest]
    #[case::empty_comment("//\n+", &[Token::new("+", TokenKind::PLUS, 2)])]
    #[case::comment_text("//a\n+", &[Token::new("+", TokenKind::PLUS, 2)])]
    #[case::operators_in_comment("//+!=\n-", &[Token::new("-", TokenKind::MINUS, 2)])]
    #[case::consecutive_comments("//a\n//b\n+", &[Token::new("+", TokenKind::PLUS, 3)])]
    #[case::comment_between_tokens("+//text\n-", &[Token::new("+", TokenKind::PLUS, 1), Token::new("-", TokenKind::MINUS, 2)])]
    #[case::white_space_around_comment(" \t//text\n +", &[Token::new("+", TokenKind::PLUS, 2)])]
    #[case::trailing_comment("+//text", &[Token::new("+", TokenKind::PLUS, 1)])]
    fn scanner_next_skips_comments(#[case] source: &str, #[case] expected: &[Token<'_>]) {
        let mut scanner = Scanner::new(source);

        for &token in expected {
            assert!(matches!(scanner.next(), Some(Ok(actual)) if actual == token));
        }

        assert!(scanner.next().is_none());
    }

    #[rstest]
    #[case::empty_comment("//")]
    #[case::comment_text("//text")]
    fn scanner_next_returns_none_for_comment_at_eof(#[case] source: &str) {
        let mut scanner = Scanner::new(source);

        assert!(scanner.next().is_none());
    }

    #[rstest]
    #[case::empty("\"\"", "\"\"")]
    #[case::text("\"hello\"", "\"hello\"")]
    #[case::white_space_inside("\"hello world\"", "\"hello world\"")]
    #[case::operators_inside("\"+ != // text\"", "\"+ != // text\"")]
    #[case::unicode("\"café 🦀\"", "\"café 🦀\"")]
    #[case::leading_white_space("  \"hello\"", "\"hello\"")]
    fn scanner_next_returns_string(#[case] source: &str, #[case] lexeme: &str) {
        let mut scanner = Scanner::new(source);
        let token = scanner.next().unwrap().unwrap();
        assert!(scanner.next().is_none());

        assert_eq!(token, Token::new(lexeme, TokenKind::STRING, 1));
    }

    #[rstest]
    #[case::one_newline("\"a\nb\"", 2, "\"a\nb\"")]
    #[case::multiple_newlines("\"a\nb\nc\"", 3, "\"a\nb\nc\"")]
    #[case::newline_before("\n\"a\nb\"", 3, "\"a\nb\"")]
    #[case::newline_after("\"a\nb\"\n", 2, "\"a\nb\"")]
    fn scanner_next_tracks_lines_in_string(
        #[case] source: &str,
        #[case] line: usize,
        #[case] lexeme: &str,
    ) {
        let mut scanner = Scanner::new(source);
        let token = scanner.next().unwrap().unwrap();
        assert!(scanner.next().is_none());

        assert_eq!(token, Token::new(lexeme, TokenKind::STRING, line));
    }

    #[rstest]
    #[case::opening_quote("\"", 1)]
    #[case::text("\"hello", 1)]
    #[case::multiline("\"hello\nworld", 2)]
    fn scanner_next_returns_unterminated_string_error(#[case] source: &str, #[case] line: usize) {
        let mut scanner = Scanner::new(source);

        let err = scanner.next().unwrap().unwrap_err();
        assert_located::<StringError>(err, line, "unterminated string");
        assert!(scanner.next().is_none());
    }

    #[rstest]
    #[case::zero("0", 1, "0")]
    #[case::nine("9", 1, "9")]
    #[case::multiple_digits("1234567890", 1, "1234567890")]
    #[case::leading_zeros("007", 1, "007")]
    #[case::leading_space(" 42", 1, "42")]
    #[case::leading_space_with_single_digit(" 5", 1, "5")]
    #[case::leading_spaces("  42", 1, "42")]
    #[case::leading_newline("\n42", 2, "42")]
    #[case::trailing_space("42 ", 1, "42")]
    #[case::trailing_spaces("42  ", 1, "42")]
    #[case::trailing_newline("42\n", 1, "42")]
    fn scanner_next_returns_number(
        #[case] source: &str,
        #[case] line: usize,
        #[case] lexeme: &str,
    ) {
        let mut scanner = Scanner::new(source);
        let token = scanner.next().unwrap().unwrap();
        assert!(scanner.next().is_none());

        assert_eq!(token, Token::new(lexeme, TokenKind::NUMBER, line));
    }

    #[rstest]
    #[case::zero("0.0", 1, "0.0")]
    #[case::leading_zeros("00123.45", 1, "00123.45")]
    #[case::leading_space(" 42.5", 1, "42.5")]
    #[case::leading_spaces("  42.5", 1, "42.5")]
    #[case::leading_newline("\n42.5", 2, "42.5")]
    #[case::trailing_zeros("12.3400", 1, "12.3400")]
    #[case::trailing_space("42.5 ", 1, "42.5")]
    #[case::trailing_spaces("42.5  ", 1, "42.5")]
    #[case::trailing_newline("42.5\n", 1, "42.5")]
    fn scanner_next_returns_floating_point_number(
        #[case] source: &str,
        #[case] line: usize,
        #[case] lexeme: &str,
    ) {
        let mut scanner = Scanner::new(source);
        let token = scanner.next().unwrap().unwrap();
        assert!(scanner.next().is_none());

        assert_eq!(token, Token::new(lexeme, TokenKind::NUMBER, line));
    }

    #[rstest]
    #[case::class("class", TokenKind::CLASS)]
    #[case::else_keyword("else", TokenKind::ELSE)]
    #[case::false_keyword("false", TokenKind::FALSE)]
    #[case::for_keyword("for", TokenKind::FOR)]
    #[case::fun("fun", TokenKind::FUN)]
    #[case::if_keyword("if", TokenKind::IF)]
    #[case::nil("nil", TokenKind::NIL)]
    #[case::print("print", TokenKind::PRINT)]
    #[case::return_keyword("return", TokenKind::RETURN)]
    #[case::super_keyword("super", TokenKind::SUPER)]
    #[case::this("this", TokenKind::THIS)]
    #[case::true_keyword("true", TokenKind::TRUE)]
    #[case::var("var", TokenKind::VAR)]
    #[case::while_keyword("while", TokenKind::WHILE)]
    fn scanner_next_returns_keyword(#[case] source: &str, #[case] kind: TokenKind) {
        let mut scanner = Scanner::new(source);
        let token = scanner.next().unwrap().unwrap();
        assert!(scanner.next().is_none());

        assert_eq!(token, Token::new(source, kind, 1));
    }

    #[rstest]
    #[case::single_letter("a", 1, "a")]
    #[case::lowercase("hello", 1, "hello")]
    #[case::and("and", 1, "and")]
    #[case::or("or", 1, "or")]
    #[case::uppercase("HELLO", 1, "HELLO")]
    #[case::mixed_case("helloWorld", 1, "helloWorld")]
    #[case::with_digits("hello123", 1, "hello123")]
    #[case::underscore("_", 1, "_")]
    #[case::leading_underscore("_hello", 1, "_hello")]
    #[case::internal_underscore("hello_world", 1, "hello_world")]
    #[case::trailing_underscore("hello_", 1, "hello_")]
    #[case::keyword_prefix("className", 1, "className")]
    #[case::uppercase_keyword("CLASS", 1, "CLASS")]
    #[case::leading_space(" hello", 1, "hello")]
    #[case::leading_spaces("  hello", 1, "hello")]
    #[case::leading_newline("\nhello", 2, "hello")]
    #[case::trailing_space("hello ", 1, "hello")]
    #[case::trailing_spaces("hello  ", 1, "hello")]
    #[case::trailing_newline("hello\n", 1, "hello")]
    fn scanner_next_returns_identifier(
        #[case] source: &str,
        #[case] line: usize,
        #[case] lexeme: &str,
    ) {
        let mut scanner = Scanner::new(source);
        let token = scanner.next().unwrap().unwrap();
        assert!(scanner.next().is_none());

        assert_eq!(token, Token::new(lexeme, TokenKind::IDENTIFIER, line));
    }

    #[rstest]
    #[case::and("\n&", "expected '&&' for logical AND, found '&'")]
    #[case::or("\n|", "expected '||' for logical OR, found '|'")]
    fn scanner_next_reports_incomplete_logical_operator(
        #[case] source: &str,
        #[case] expected: &str,
    ) {
        let mut scanner = Scanner::new(source);
        let err = scanner.next().unwrap().unwrap_err();
        assert_located::<StringError>(err, 2, expected);
        assert!(scanner.next().is_none());
    }
}
