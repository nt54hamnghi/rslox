use std::fmt::Display;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token<'src> {
    lexeme: &'src str,
    kind: TokenKind,
    line: usize,
}

impl<'src> Token<'src> {
    /// Creates a token from its source lexeme, kind, and line number.
    pub fn new(lexeme: &'src str, kind: TokenKind, line: usize) -> Self {
        Self { lexeme, kind, line }
    }

    /// Returns the kind of this token.
    pub fn kind(&self) -> TokenKind {
        self.kind
    }

    /// Returns the line number where this token appears.
    pub fn line(&self) -> usize {
        self.line
    }

    /// Returns the source text for this token.
    pub fn lexeme(&self) -> &'src str {
        self.lexeme
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
#[allow(non_camel_case_types)]
pub enum TokenKind {
    // Single-character tokens.
    LEFT_PAREN,
    RIGHT_PAREN,
    LEFT_BRACE,
    RIGHT_BRACE,
    COMMA,
    DOT,
    MINUS,
    PLUS,
    SEMICOLON,
    SLASH,
    STAR,

    // One or two character tokens.
    AND,
    OR,
    BANG,
    BANG_EQUAL,
    EQUAL,
    EQUAL_EQUAL,
    GREATER,
    GREATER_EQUAL,
    LESS,
    LESS_EQUAL,

    // Literals.
    IDENTIFIER,
    STRING,
    NUMBER,

    // Keywords.
    CLASS,
    ELSE,
    FALSE,
    FOR,
    FUN,
    IF,
    NIL,
    PRINT,
    RETURN,
    SUPER,
    THIS,
    TRUE,
    VAR,
    WHILE,
}

impl Display for TokenKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::LEFT_PAREN => "(",
            Self::RIGHT_PAREN => ")",
            Self::LEFT_BRACE => "{",
            Self::RIGHT_BRACE => "}",
            Self::COMMA => ",",
            Self::DOT => ".",
            Self::MINUS => "-",
            Self::PLUS => "+",
            Self::SEMICOLON => ";",
            Self::SLASH => "/",
            Self::STAR => "*",
            Self::AND => "&&",
            Self::OR => "||",
            Self::BANG => "!",
            Self::BANG_EQUAL => "!=",
            Self::EQUAL => "=",
            Self::EQUAL_EQUAL => "==",
            Self::GREATER => ">",
            Self::GREATER_EQUAL => ">=",
            Self::LESS => "<",
            Self::LESS_EQUAL => "<=",
            Self::IDENTIFIER => "identifier",
            Self::STRING => "string",
            Self::NUMBER => "number",
            Self::CLASS => "class",
            Self::ELSE => "else",
            Self::FALSE => "false",
            Self::FOR => "for",
            Self::FUN => "fun",
            Self::IF => "if",
            Self::NIL => "nil",
            Self::PRINT => "print",
            Self::RETURN => "return",
            Self::SUPER => "super",
            Self::THIS => "this",
            Self::TRUE => "true",
            Self::VAR => "var",
            Self::WHILE => "while",
        })
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::{Token, TokenKind};

    #[rstest]
    #[case::ident("name", TokenKind::IDENTIFIER, 1)]
    #[case::left_paren("(", TokenKind::LEFT_PAREN, 2)]
    #[case::multibyte_lexeme("café 🦀", TokenKind::STRING, 3)]
    fn token_preserves_lexeme_kind_and_line(
        #[case] lexeme: &str,
        #[case] kind: TokenKind,
        #[case] line: usize,
    ) {
        let token = Token::new(lexeme, kind, line);

        assert_eq!(token.lexeme(), lexeme);
        assert_eq!(token.kind(), kind);
        assert_eq!(token.line(), line);
    }

    #[rstest]
    #[case::left_paren(TokenKind::LEFT_PAREN, "(")]
    #[case::right_paren(TokenKind::RIGHT_PAREN, ")")]
    #[case::left_brace(TokenKind::LEFT_BRACE, "{")]
    #[case::right_brace(TokenKind::RIGHT_BRACE, "}")]
    #[case::comma(TokenKind::COMMA, ",")]
    #[case::dot(TokenKind::DOT, ".")]
    #[case::minus(TokenKind::MINUS, "-")]
    #[case::plus(TokenKind::PLUS, "+")]
    #[case::semicolon(TokenKind::SEMICOLON, ";")]
    #[case::slash(TokenKind::SLASH, "/")]
    #[case::star(TokenKind::STAR, "*")]
    #[case::and(TokenKind::AND, "&&")]
    #[case::or(TokenKind::OR, "||")]
    #[case::bang(TokenKind::BANG, "!")]
    #[case::bang_equal(TokenKind::BANG_EQUAL, "!=")]
    #[case::equal(TokenKind::EQUAL, "=")]
    #[case::equal_equal(TokenKind::EQUAL_EQUAL, "==")]
    #[case::greater(TokenKind::GREATER, ">")]
    #[case::greater_equal(TokenKind::GREATER_EQUAL, ">=")]
    #[case::less(TokenKind::LESS, "<")]
    #[case::less_equal(TokenKind::LESS_EQUAL, "<=")]
    #[case::identifier(TokenKind::IDENTIFIER, "identifier")]
    #[case::string(TokenKind::STRING, "string")]
    #[case::number(TokenKind::NUMBER, "number")]
    #[case::class_keyword(TokenKind::CLASS, "class")]
    #[case::else_keyword(TokenKind::ELSE, "else")]
    #[case::false_keyword(TokenKind::FALSE, "false")]
    #[case::for_keyword(TokenKind::FOR, "for")]
    #[case::fun_keyword(TokenKind::FUN, "fun")]
    #[case::if_keyword(TokenKind::IF, "if")]
    #[case::nil_keyword(TokenKind::NIL, "nil")]
    #[case::print_keyword(TokenKind::PRINT, "print")]
    #[case::return_keyword(TokenKind::RETURN, "return")]
    #[case::super_keyword(TokenKind::SUPER, "super")]
    #[case::this_keyword(TokenKind::THIS, "this")]
    #[case::true_keyword(TokenKind::TRUE, "true")]
    #[case::var_keyword(TokenKind::VAR, "var")]
    #[case::while_keyword(TokenKind::WHILE, "while")]
    fn token_kind_displays_expected_text(#[case] kind: TokenKind, #[case] expected: &str) {
        assert_eq!(kind.to_string(), expected);
    }
}
