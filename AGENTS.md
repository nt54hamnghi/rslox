# Writing tests

1. Read the surrounding tests before writing any test code.
2. Extend an existing test whenever it covers the same behavior. Add `rstest` cases or update the test body.
3. Add a new test only when no existing test can cover the behavior. Append it at the end of the tests module.
4. Match the naming conventions and body style of similar tests, including setup, variable names, and assertions.
5. Prioritize simplicity and readability. Each test should make sense on its own. Repeat a few lines of setup when that makes the behavior easier to see.
6. Name each test after one observable behavior. Keep the name concise and accurate for every case. Leave implicit details out of the name. For example, `op_get_global_pushes_the_value` is enough even when the test also checks that the global remains defined.
7. Use the narrowest relevant method when that keeps the test simple. If calling it directly requires a lot of setup, use the next convenient entry point.
8. Keep setup short. Extract a test-only helper when it makes the test easier to read. Bind results and expected values to local variables before a long assertion.
9. Use `rstest` with descriptive case names when the cases exercise the same behavior. Split tests when the reason for the assertion changes. Similar setup alone is a poor reason to combine tests.
10. Assert the result the caller cares about. Parser tests check AST structure and source lines. Compiler tests check emitted bytecode. Avoid depending on private error wrappers or temporary `todo!()` branches.

## Examples from src/parser.rs

### Test a single behavior directly

Call `sync()` and inspect the next token. This shows exactly where recovery stopped.

```rust
#[test]
fn sync_consumes_through_first_semicolon() {
    let mut parser = Parser::new("* 42; 1;");
    let errors = parser.sync();

    assert!(errors.is_empty());
    let token = parser.next().unwrap().unwrap();
    assert_eq!(token, Token::new("1", TokenKind::NUMBER, 1));
}
```

### Parameterize cases with the same expectation

Both cases check that the program reports a scanner error at its original line.

```rust
#[rstest]
#[case::at_start("@", 1)]
#[case::after_valid_stmt("42;\n@", 2)]
fn program_reports_scanner_errors(#[case] source: &str, #[case] line: usize) {
    let err = Parser::new(source).program().unwrap_err();
    let expected = located!("unexpected character '@'", line);

    assert_eq!(err.to_string(), expected.to_string());
}
```

### Keep distinct behaviors separate

These tests share an assertion. The first checks that parsing resumes after a syntax error. The second checks that errors found during synchronization reach the caller. Keeping both expected errors beside each input makes each test easy to verify.

```rust
#[test]
fn program_recovers_from_syntax_errors() {
    let err = Parser::new("var x = ;\n1 + * 2;").program().unwrap_err();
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
```
