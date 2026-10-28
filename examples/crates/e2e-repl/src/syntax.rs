//! The object-shaped input grammar (`docs/specs/e2e-apps.md`, A11): `use`, `/` built-ins,
//! calls, methods, fields and JSON literals whose members may be expressions.
//!
//! A `winnow`-style parser reads a statement into an [`Expr`] tree. Nothing after parsing re-reads
//! text. Input that ends inside a string, a bracket or after a trailing `\` is
//! [`Parsed::Unfinished`]: the terminal continues the line and a script joins the next one.

use winnow::error::{ErrMode, ModalResult, Needed};

use crate::line::{
    Input, Json, Part, Path, Template, cut, expected, label, message, more, number, require,
    string,
};
use crate::output::CommandError;

/// What reading a statement's text gave.
#[derive(Debug, PartialEq)]
pub(crate) enum Parsed {
    /// A blank line or a comment.
    Nothing,
    /// The text ends inside a string, a bracket or after a trailing `\`.
    Unfinished,
    Statement(Statement),
}

/// One statement, with its source text for messages.
#[derive(Debug, PartialEq)]
pub(crate) struct Statement {
    pub(crate) kind: Kind,
    pub(crate) source: String,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Kind {
    /// `use fava::Scope` or `use fava::{Scope, Fava}`.
    Use { path: Vec<String>, items: Vec<String> },
    /// `/name operands`.
    Builtin(Builtin),
    /// `[ $name = ] expr`.
    Expr {
        binding: Option<String>,
        expr: Expr,
    },
}

/// A built-in and its operands; `None` is an operand the line left out.
#[derive(Debug, PartialEq)]
pub(crate) enum Builtin {
    Expect(Option<Comparison>),
    Inspect(Option<Expr>),
    Help(Option<HelpTarget>),
}

/// `left == right` or `left != right`.
#[derive(Debug, PartialEq)]
pub(crate) struct Comparison {
    pub(crate) left: Expr,
    pub(crate) equal: bool,
    pub(crate) right: Expr,
}

/// What `/help` is asked about.
#[derive(Debug, PartialEq)]
pub(crate) enum HelpTarget {
    Path(Vec<String>),
    Value(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Expr {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    String(Template),
    Array(Vec<Expr>),
    Object(Vec<(Template, Expr)>),
    /// `$name`.
    Var(String),
    /// `Path::function(args)`.
    Call { path: Vec<String>, args: Vec<Expr> },
    /// `receiver.name(args)`.
    Method {
        receiver: Box<Expr>,
        name: String,
        args: Vec<Expr>,
    },
    /// `receiver.name` or `receiver.0`.
    Field { receiver: Box<Expr>, name: String },
}

/// Reads one statement.
pub(crate) fn parse(text: &str) -> Result<Parsed, CommandError> {
    let mut rest = text;
    match statement(&mut rest) {
        Ok(None) => Ok(Parsed::Nothing),
        Ok(Some(kind)) => Ok(Parsed::Statement(Statement {
            kind,
            source: text.trim().to_owned(),
        })),
        Err(ErrMode::Incomplete(_)) => Ok(Parsed::Unfinished),
        Err(ErrMode::Backtrack(error) | ErrMode::Cut(error)) => {
            Err(CommandError::new(message(&error, rest)))
        }
    }
}

/// Whether the text ends inside a construct the next line finishes.
pub(crate) fn unfinished(text: &str) -> bool {
    matches!(parse(text), Ok(Parsed::Unfinished))
}

fn incomplete<T>() -> ModalResult<T> {
    Err(ErrMode::Incomplete(Needed::Unknown))
}

/// Spaces, tabs and `\` line breaks; inside a bracket, line breaks too. A `\` that ends the input
/// is unfinished.
fn gap(input: &mut Input<'_>, nested: bool) -> ModalResult<()> {
    loop {
        let rest: &str = input;
        if let Some(after) = rest.strip_prefix([' ', '\t']) {
            *input = after;
        } else if let Some(after) = nested.then(|| rest.strip_prefix(['\n', '\r'])).flatten() {
            *input = after;
        } else if let Some(after) = rest.strip_prefix('\\') {
            if after.is_empty() {
                return incomplete();
            }
            match after
                .strip_prefix("\r\n")
                .or_else(|| after.strip_prefix('\n'))
            {
                Some(after) => *input = after,
                None => return Ok(()),
            }
        } else {
            return Ok(());
        }
    }
}

/// Input ran out where more is needed: unfinished inside a bracket, an error outside.
fn needs(input: Input<'_>, nested: bool, what: &'static str) -> ModalResult<()> {
    if nested && input.is_empty() {
        incomplete()
    } else {
        cut(what)
    }
}

fn is_name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn name<'i>(input: &mut Input<'i>) -> ModalResult<&'i str> {
    let rest: &'i str = input;
    if !rest.starts_with(is_name_start) {
        return expected("a name");
    }
    let end = rest.find(|c| !is_name_char(c)).unwrap_or(rest.len());
    *input = &rest[end..];
    Ok(&rest[..end])
}

/// `path = name { "::" name }`
fn path(input: &mut Input<'_>) -> ModalResult<Vec<String>> {
    let mut path = vec![name(input)?.to_owned()];
    while let Some(after) = input.strip_prefix("::") {
        *input = after;
        path.push(require(name(input), "a name after `::`")?.to_owned());
    }
    Ok(path)
}

fn statement(input: &mut Input<'_>) -> ModalResult<Option<Kind>> {
    gap(input, false)?;
    if input.is_empty() || input.starts_with('#') {
        *input = "";
        return Ok(None);
    }
    let kind = if input.starts_with('/') {
        builtin(input)?
    } else if let Some(rest) = input
        .strip_prefix("use")
        .filter(|rest| rest.starts_with([' ', '\t', '\\']))
    {
        *input = rest;
        use_statement(input)?
    } else {
        let binding = binding(input)?;
        let expr = require(expr(input, false), "an expression")?;
        Kind::Expr { binding, expr }
    };
    gap(input, false)?;
    if !input.is_empty() {
        return cut("the end of the statement");
    }
    Ok(Some(kind))
}

/// Reads a prompt's answer as one expression (A13). An answer does not continue.
pub(crate) fn parse_expression(text: &str) -> Result<Expr, CommandError> {
    let mut rest = text;
    let result = (|| {
        gap(&mut rest, false)?;
        let value = expr(&mut rest, false)?;
        gap(&mut rest, false)?;
        if rest.is_empty() {
            Ok(value)
        } else {
            cut("the end of the answer")
        }
    })();
    match result {
        Ok(value) => Ok(value),
        Err(ErrMode::Incomplete(_)) => Err(CommandError::new("the answer ends inside a string or bracket")),
        Err(ErrMode::Backtrack(error) | ErrMode::Cut(error)) => {
            Err(CommandError::new(message(&error, rest)))
        }
    }
}

/// `binding = "$" name "="`, when the statement starts with one.
fn binding(input: &mut Input<'_>) -> ModalResult<Option<String>> {
    let mut probe = *input;
    if probe.strip_prefix('$').is_none() {
        return Ok(None);
    }
    probe = &probe[1..];
    let Ok(bound) = name(&mut probe) else {
        return Ok(None);
    };
    gap(&mut probe, false)?;
    let Some(after) = probe.strip_prefix('=').filter(|rest| !rest.starts_with('=')) else {
        return Ok(None);
    };
    if bound == "env" || bound == "fava" {
        return label("`$env` and `$fava` cannot be bound");
    }
    *input = after;
    gap(input, false)?;
    Ok(Some(bound.to_owned()))
}

/// `use = "use" ws path [ "::" "{" name { "," name } [ "," ] "}" ]`
fn use_statement(input: &mut Input<'_>) -> ModalResult<Kind> {
    gap(input, false)?;
    let mut path = vec![require(name(input), "a module path")?.to_owned()];
    while let Some(after) = input.strip_prefix("::") {
        *input = after;
        if let Some(after) = input.strip_prefix('{') {
            *input = after;
            let mut items = Vec::new();
            loop {
                gap(input, true)?;
                if input.is_empty() {
                    return incomplete();
                }
                if let Some(after) = input.strip_prefix('}') {
                    *input = after;
                    break;
                }
                items.push(require(name(input), "a name")?.to_owned());
                gap(input, true)?;
                if let Some(after) = input.strip_prefix(',') {
                    *input = after;
                } else if !input.starts_with('}') {
                    needs(input, true, "`,` or `}`")?;
                }
            }
            return Ok(Kind::Use { path, items });
        }
        path.push(require(name(input), "a name after `::`")?.to_owned());
    }
    Ok(Kind::Use {
        path,
        items: Vec::new(),
    })
}

/// `builtin = "/" name [ ws operands ]`
fn builtin(input: &mut Input<'_>) -> ModalResult<Kind> {
    *input = &input[1..];
    let command = require(name(input), "a built-in name")?;
    gap(input, false)?;
    let built = match command {
        "expect" => Builtin::Expect(comparison(input)?),
        "inspect" => Builtin::Inspect(if input.is_empty() {
            None
        } else {
            Some(require(expr(input, false), "an expression")?)
        }),
        "help" => Builtin::Help(if input.is_empty() {
            None
        } else if input.starts_with('$') {
            Some(HelpTarget::Value(expr(input, false)?))
        } else {
            Some(HelpTarget::Path(require(path(input), "a path or a `$` value")?))
        }),
        _ => return label("unknown built-in; `/help` lists them"),
    };
    Ok(Kind::Builtin(built))
}

/// `expr ( "==" / "!=" ) expr`, or nothing when the line has no operand.
fn comparison(input: &mut Input<'_>) -> ModalResult<Option<Comparison>> {
    if input.is_empty() {
        return Ok(None);
    }
    let left = require(expr(input, false), "an expression")?;
    gap(input, false)?;
    let equal = if let Some(after) = input.strip_prefix("==") {
        *input = after;
        true
    } else if let Some(after) = input.strip_prefix("!=") {
        *input = after;
        false
    } else {
        return cut("`==` or `!=`");
    };
    gap(input, false)?;
    let right = require(expr(input, false), "an expression")?;
    Ok(Some(Comparison { left, equal, right }))
}

/// `expr = primary { "." ( name "(" [ args ] ")" / field ) }`
pub(crate) fn expr(input: &mut Input<'_>, nested: bool) -> ModalResult<Expr> {
    let mut value = primary(input, nested)?;
    loop {
        let mut probe = *input;
        gap(&mut probe, nested)?;
        let Some(after) = probe.strip_prefix('.') else {
            return Ok(value);
        };
        // A number such as `1.5` is lexed whole, so a `.` here starts a member.
        *input = after;
        let member = if input.starts_with(|c: char| c.is_ascii_digit()) {
            let end = input
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(input.len());
            let digits = &input[..end];
            *input = &input[end..];
            digits
        } else {
            require(name(input), "a method or field name after `.`")?
        };
        let mut probe = *input;
        gap(&mut probe, nested)?;
        if !member.starts_with(|c: char| c.is_ascii_digit()) && probe.starts_with('(') {
            *input = &probe[1..];
            let args = arguments(input)?;
            value = Expr::Method {
                receiver: Box::new(value),
                name: member.to_owned(),
                args,
            };
        } else {
            value = Expr::Field {
                receiver: Box::new(value),
                name: member.to_owned(),
            };
        }
    }
}

/// Arguments after an opening `(`, through the closing `)`.
fn arguments(input: &mut Input<'_>) -> ModalResult<Vec<Expr>> {
    let mut args = Vec::new();
    loop {
        gap(input, true)?;
        if input.is_empty() {
            return incomplete();
        }
        if let Some(after) = input.strip_prefix(')') {
            *input = after;
            return Ok(args);
        }
        args.push(require(expr(input, true), "an argument")?);
        gap(input, true)?;
        if let Some(after) = input.strip_prefix(',') {
            *input = after;
        } else if !input.starts_with(')') {
            needs(input, true, "`,` or `)`")?;
        }
    }
}

fn keyword(input: &mut Input<'_>, word: &str) -> bool {
    match input.strip_prefix(word) {
        Some(rest) if !rest.starts_with(is_name_char) && !rest.starts_with("::") => {
            // `true(` would be a call of a function named `true`.
            if rest.trim_start_matches([' ', '\t']).starts_with('(') {
                return false;
            }
            *input = rest;
            true
        }
        _ => false,
    }
}

fn primary(input: &mut Input<'_>, nested: bool) -> ModalResult<Expr> {
    let Some(first) = input.chars().next() else {
        return needs(input, nested, "an expression").map(|()| Expr::Null);
    };
    match first {
        '$' => {
            *input = &input[1..];
            Ok(Expr::Var(
                require(name(input), "a variable name after `$`")?.to_owned(),
            ))
        }
        '"' => Ok(Expr::String(string(input)?)),
        '[' => array(input),
        '{' => object(input),
        '-' | '0'..='9' => match number(input, nested)? {
            Json::Number(number) => Ok(Expr::Number(number)),
            _ => unreachable!("`number` reads a number"),
        },
        c if is_name_start(c) => {
            if keyword(input, "true") {
                return Ok(Expr::Bool(true));
            }
            if keyword(input, "false") {
                return Ok(Expr::Bool(false));
            }
            if keyword(input, "null") {
                return Ok(Expr::Null);
            }
            let path = path(input)?;
            let mut probe = *input;
            gap(&mut probe, nested)?;
            let Some(after) = probe.strip_prefix('(') else {
                return if probe.is_empty() && nested {
                    incomplete()
                } else {
                    label("a name is called with `(`; bare words are written as quoted text")
                };
            };
            *input = after;
            Ok(Expr::Call {
                path,
                args: arguments(input)?,
            })
        }
        _ => cut("an expression"),
    }
}

/// `array = "[" [ expr { "," expr } [ "," ] ] "]"`
fn array(input: &mut Input<'_>) -> ModalResult<Expr> {
    *input = &input[1..];
    let mut items = Vec::new();
    loop {
        gap(input, true)?;
        if input.is_empty() {
            return incomplete();
        }
        if let Some(after) = input.strip_prefix(']') {
            *input = after;
            return Ok(Expr::Array(items));
        }
        items.push(require(expr(input, true), "a value")?);
        gap(input, true)?;
        if let Some(after) = input.strip_prefix(',') {
            *input = after;
        } else if !input.starts_with(']') {
            needs(input, true, "`,` or `]`")?;
        }
    }
}

/// `object = "{" [ member { "," member } [ "," ] ] "}"`, `member = string ":" expr`
fn object(input: &mut Input<'_>) -> ModalResult<Expr> {
    *input = &input[1..];
    let mut members = Vec::new();
    loop {
        gap(input, true)?;
        if input.is_empty() {
            return incomplete();
        }
        if let Some(after) = input.strip_prefix('}') {
            *input = after;
            return Ok(Expr::Object(members));
        }
        if !input.starts_with('"') {
            return cut("a string key");
        }
        let key = string(input)?;
        gap(input, true)?;
        if let Some(after) = input.strip_prefix(':') {
            *input = after;
        } else {
            return more(input, "`:`");
        }
        gap(input, true)?;
        members.push((key, require(expr(input, true), "a value")?));
        gap(input, true)?;
        if let Some(after) = input.strip_prefix(',') {
            *input = after;
        } else if !input.starts_with('}') {
            needs(input, true, "`,` or `}`")?;
        }
    }
}

/// The template's parts, for callers that resolve `${name.field}`.
pub(crate) fn parts(template: &Template) -> &[Part] {
    &template.0
}

/// Reads `text` as one `$name.field` reference, whole.
pub(crate) fn reference(text: &str) -> Option<Path> {
    crate::line::reference(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(text: &str) -> Kind {
        match parse(text).unwrap() {
            Parsed::Statement(statement) => statement.kind,
            other => panic!("not a statement: {other:?}"),
        }
    }

    fn expression(text: &str) -> Expr {
        match kind(text) {
            Kind::Expr { expr, .. } => expr,
            other => panic!("not an expression: {other:?}"),
        }
    }

    fn text(value: &str) -> Template {
        Template(vec![Part::Text(value.to_owned())])
    }

    #[test]
    fn a_path_call_chains_methods_and_fields() {
        assert_eq!(
            expression("EventBuilder::new().kind(1).content(\"hi\")"),
            Expr::Method {
                receiver: Box::new(Expr::Method {
                    receiver: Box::new(Expr::Call {
                        path: vec!["EventBuilder".into(), "new".into()],
                        args: vec![]
                    }),
                    name: "kind".into(),
                    args: vec![Expr::Number(1.into())]
                }),
                name: "content".into(),
                args: vec![Expr::String(text("hi"))]
            }
        );
        assert_eq!(
            expression("$e.tags.0.1"),
            Expr::Field {
                receiver: Box::new(Expr::Field {
                    receiver: Box::new(Expr::Field {
                        receiver: Box::new(Expr::Var("e".into())),
                        name: "tags".into()
                    }),
                    name: "0".into()
                }),
                name: "1".into()
            }
        );
    }

    #[test]
    fn a_binding_names_a_variable_and_not_env_or_fava() {
        let Kind::Expr { binding, .. } = kind("$a = $b") else {
            panic!()
        };
        assert_eq!(binding.as_deref(), Some("a"));
        assert!(parse("$env = $a").is_err());
        assert!(parse("$fava = $a").is_err());
        assert!(parse("$a == $b").is_err());
    }

    #[test]
    fn literals_may_hold_expressions() {
        let Expr::Array(items) = expression("[$a, 1, \"x\", null, true, {\"k\": $b}]") else {
            panic!()
        };
        assert_eq!(items.len(), 6);
        assert_eq!(items[3], Expr::Null);
        assert_eq!(items[4], Expr::Bool(true));
        assert!(matches!(items[5], Expr::Object(_)));
    }

    #[test]
    fn use_names_a_path_or_a_set() {
        assert_eq!(
            kind("use fava::Scope"),
            Kind::Use {
                path: vec!["fava".into(), "Scope".into()],
                items: vec![]
            }
        );
        assert_eq!(
            kind("use fava::{Scope, Fava,}"),
            Kind::Use {
                path: vec!["fava".into()],
                items: vec!["Scope".into(), "Fava".into()]
            }
        );
        assert!(unfinished("use fava::{Scope,"));
        assert!(matches!(
            expression("user_name_call()"),
            Expr::Call { .. }
        ));
    }

    #[test]
    fn built_ins_take_comparisons_and_expressions() {
        let Kind::Builtin(Builtin::Expect(Some(comparison))) = kind("/expect $a.b != \"x\"") else {
            panic!()
        };
        assert!(!comparison.equal);
        assert!(matches!(kind("/inspect $a"), Kind::Builtin(Builtin::Inspect(Some(_)))));
        assert!(matches!(kind("/help fava::Scope"), Kind::Builtin(Builtin::Help(Some(HelpTarget::Path(_))))));
        assert!(matches!(kind("/help $a"), Kind::Builtin(Builtin::Help(Some(HelpTarget::Value(_))))));
        assert!(matches!(kind("/expect"), Kind::Builtin(Builtin::Expect(None))));
        assert!(parse("/expect $a").is_err());
        assert!(parse("/nope").is_err());
    }

    #[test]
    fn bare_words_are_errors() {
        assert!(parse("hello").is_err());
        assert!(parse("$a = hello").is_err());
        assert!(parse("Scope::new").is_err());
    }

    #[test]
    fn unclosed_constructs_are_unfinished() {
        for input in [
            "$a = EventBuilder::from({",
            "$a = [1,",
            "$a = f(1,",
            "$a = \"open",
            "$a = $b.c(\n",
            "$a = $b \\",
            "$a = {\"k\":",
        ] {
            assert!(unfinished(input), "{input}");
        }
        for input in ["$a = $b.", "$a = 1 2", "$a = )"] {
            assert!(!unfinished(input) && parse(input).is_err(), "{input}");
        }
    }

    #[test]
    fn a_chain_breaks_lines_only_inside_brackets_or_after_a_backslash() {
        assert!(parse("$a = $b\n.c()").is_err());
        assert!(parse("$a = $b \\\n  .c()").is_ok());
        assert!(parse("$a = f(\n  $b\n    .c()\n)").is_ok());
    }

    #[test]
    fn comments_and_blank_lines_do_nothing() {
        for input in ["", "   ", "# a comment \"{", "  # x"] {
            assert_eq!(parse(input).unwrap(), Parsed::Nothing);
        }
    }

    #[test]
    fn a_multi_line_call_is_one_statement() {
        let input = "$draft = EventBuilder::from({\n  \"content\": \"hello world\",\n  \"created_at\": 10000\n})";
        assert!(matches!(
            kind(input),
            Kind::Expr {
                binding: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn strings_interpolate_references() {
        let Expr::String(template) = expression("\"hi ${a.npub}\\n\"") else {
            panic!()
        };
        assert_eq!(parts(&template).len(), 3);
    }
}
