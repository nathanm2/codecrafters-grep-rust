use argh::FromArgs;
use std::io;
use std::process;
use std::process::ExitCode;
use thiserror::Error;

#[derive(Debug)]
#[allow(dead_code)]
struct RegexSpan {
    elem: RegexElem,
    pos: usize,
    span: usize,
}

impl RegexSpan {
    fn is_match(&self, ch: char) -> bool {
        self.elem.is_match(ch)
    }
}

#[derive(Debug)]
enum RegexElem {
    Literal(char),
    Escape(char),
    DigitClass,
    AlphaNumericClass,
    Group {
        positive: bool,
        elems: Vec<RegexSpan>,
    },
}

impl RegexElem {
    fn is_match(&self, ch: char) -> bool {
        match self {
            RegexElem::Literal(c) => ch == *c,
            RegexElem::Escape(c) => ch == *c,
            RegexElem::DigitClass => ch.is_ascii_digit(),
            RegexElem::AlphaNumericClass => ch.is_ascii_alphanumeric() || ch == '_',
            RegexElem::Group { positive, elems } => {
                !(elems.iter().any(|x| x.is_match(ch)) ^ positive)
            }
        }
    }
}

#[derive(Error, Debug)]
enum RegexError {
    #[error("trailing backslash")]
    TrailingBackslash,
    #[error(r"unmatched ( or \( at {0})")]
    UnmatchedGroup(usize),
}

type RegexResult<X> = Result<X, RegexError>;

struct RegexParser {
    elems: Vec<RegexSpan>,
    group_pos: Option<usize>,
}

impl RegexParser {
    fn new() -> Self {
        RegexParser {
            elems: Vec::new(),
            group_pos: None,
        }
    }

    fn start_group(&mut self) -> RegexResult<()> {
        if let Some(offset) = self.group_pos {
            Err(RegexError::UnmatchedGroup(offset))
        } else {
            self.group_pos = Some(self.elems.len());
            Ok(())
        }
    }

    fn finish_group(&mut self, elem: RegexSpan) -> RegexResult<()> {
        if let Some(pos) = self.group_pos {
            let span = elem.pos - pos;
            let mut group_elems = self.elems.split_off(pos);
            let mut positive = true;
            if group_elems.len() > 0 && matches!(group_elems[0].elem, RegexElem::Literal('^')) {
                positive = false;
                group_elems.swap_remove(0);
            }
            self.elems.push(RegexSpan {
                elem: RegexElem::Group {
                    positive,
                    elems: group_elems,
                },
                pos,
                span,
            });
            self.group_pos = None;
        } else {
            self.elems.push(elem);
        }
        Ok(())
    }

    fn process(&mut self, elem: RegexSpan) -> RegexResult<()> {
        match &elem.elem {
            RegexElem::Literal('[') => self.start_group()?,
            RegexElem::Literal(']') => self.finish_group(elem)?,
            _ => self.elems.push(elem),
        }
        Ok(())
    }

    fn finish(self) -> RegexResult<Vec<RegexSpan>> {
        Ok(self.elems)
    }

    fn parse(pattern: &str) -> RegexResult<Vec<RegexSpan>> {
        let mut parser = RegexParser::new();
        let mut escape = false;

        for (pos, ch) in pattern.chars().enumerate() {
            let span = if escape {
                escape = false;
                let elem = match ch {
                    'd' => RegexElem::DigitClass,
                    'w' => RegexElem::AlphaNumericClass,
                    x => RegexElem::Escape(x),
                };
                RegexSpan {
                    elem,
                    pos: pos - 1,
                    span: 2,
                }
            } else {
                let elem = match ch {
                    '\\' => {
                        escape = true;
                        continue;
                    }
                    x => RegexElem::Literal(x),
                };
                RegexSpan { elem, pos, span: 1 }
            };

            parser.process(span)?;
        }

        if escape {
            return Err(RegexError::TrailingBackslash);
        }

        parser.finish()
    }
}

fn match_pattern(input_line: &str, pattern: &Vec<RegexSpan>) -> RegexResult<bool> {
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

/// Print lines that match patterns
#[derive(FromArgs)]
#[argh(help_triggers("-h", "--help"))]
struct GrepArgs {
    /// interpret PATTERNS as extended regular expressions.
    #[argh(switch, short = 'E')]
    extended_regex: bool,

    /// debug PATTERNS parsing
    #[argh(switch, short = 'D')]
    debug_parse: bool,

    /// search pattern
    #[argh(positional)]
    patterns: Vec<String>,
}

fn main() -> Result<ExitCode, RegexError> {
    let args: GrepArgs = argh::from_env();

    if !args.extended_regex {
        println!("Expected first argument to be '-E'");
        process::exit(1);
    }

    if args.patterns.len() == 0 {
        println!("Missing pattern");
        process::exit(1);
    }

    let pattern = RegexParser::parse(&args.patterns[0])?;

    if args.debug_parse {
        println!("{:?}", pattern);
    }

    let mut input_line = String::new();
    io::stdin().read_line(&mut input_line).unwrap();

    let code = if match_pattern(&input_line, &pattern)? {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    };
    Ok(code)
}
