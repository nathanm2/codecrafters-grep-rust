use std::env;
use std::io;
use std::process;
use std::process::ExitCode;
use thiserror::Error;

enum RegexElem {
    Literal(char),
    DigitClass,
    AlphaNumericClass,
}

impl RegexElem {
    fn is_match(&self, ch: char) -> bool {
        match self {
            RegexElem::Literal(c) => ch == *c,
            RegexElem::DigitClass => ch.is_ascii_digit(),
            RegexElem::AlphaNumericClass => ch.is_ascii_alphanumeric() || ch == '_',
        }
    }
}

#[derive(Error, Debug)]
enum RegexError {
    #[error("Trailing backslash")]
    TrailingBackslash,
}

type RegexResult<X> = Result<X, RegexError>;

fn parse_pattern(pattern: &str) -> RegexResult<Vec<RegexElem>> {
    let mut result = Vec::new();
    let mut escape = false;
    for (_idx, ch) in pattern.chars().enumerate() {
        if escape {
            escape = false;
            result.push(match ch {
                'd' => RegexElem::DigitClass,
                'w' => RegexElem::AlphaNumericClass,
                '\\' => RegexElem::Literal('\\'),
                x => RegexElem::Literal(x),
            });
        } else {
            match ch {
                '\\' => {
                    escape = true;
                }
                x => {
                    result.push(RegexElem::Literal(x));
                }
            }
        }
    }

    if escape {
        return Err(RegexError::TrailingBackslash);
    }

    Ok(result)
}

fn match_pattern(input_line: &str, pattern_line: &str) -> RegexResult<bool> {
    let pattern = parse_pattern(pattern_line)?;
    let input: Vec<char> = input_line.chars().collect();

    for base in 0..=input.len() - pattern.len() {
        if pattern
            .iter()
            .enumerate()
            .all(|(i, elem)| elem.is_match(input[base + i]))
        {
            return Ok(true);
        }
    }

    Ok(false)
}

fn main() -> Result<ExitCode, RegexError> {
    if env::args().nth(1).unwrap() != "-E" {
        println!("Expected first argument to be '-E'");
        process::exit(1);
    }

    let pattern = env::args().nth(2).unwrap();
    let mut input_line = String::new();

    io::stdin().read_line(&mut input_line).unwrap();

    let code = if match_pattern(&input_line, &pattern)? {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    };
    Ok(code)
}
