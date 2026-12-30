use std::io::{BufRead, Write};

use anyhow::{Result, bail};

/// Asks questions on `output` and reads the answers from `input`.
pub struct Prompt<R, W> {
    input: R,
    output: W,
}

impl<R: BufRead, W: Write> Prompt<R, W> {
    pub fn new(input: R, output: W) -> Self {
        Self { input, output }
    }

    /// Repeats the question until `parse` accepts the answer. An empty answer
    /// selects `default`.
    pub fn ask<T>(
        &mut self,
        question: &str,
        default: &str,
        parse: impl Fn(&str) -> Result<T>,
    ) -> Result<T> {
        loop {
            let answer = self.read_answer(&format!("{question} [{default}]: "))?;
            let answer = if answer.is_empty() { default } else { &answer };
            match parse(answer) {
                Ok(value) => return Ok(value),
                Err(err) => writeln!(self.output, "{err:#}")?,
            }
        }
    }

    /// Anything other than an explicit yes counts as a refusal.
    pub fn confirm(&mut self, question: &str) -> Result<bool> {
        let answer = self.read_answer(&format!("{question} [y/N]: "))?;
        Ok(matches!(answer.to_ascii_lowercase().as_str(), "y" | "yes"))
    }

    fn read_answer(&mut self, message: &str) -> Result<String> {
        write!(self.output, "{message}")?;
        self.output.flush()?;
        let mut line = String::new();
        if self.input.read_line(&mut line)? == 0 {
            writeln!(self.output)?;
            bail!("input ended before setup was confirmed; nothing was changed");
        }
        Ok(line.trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_answer_selects_default() {
        let mut prompt = Prompt::new(&b"\n"[..], Vec::new());
        let answer = prompt.ask("Q", "d", |s| Ok(s.to_string())).unwrap();
        assert_eq!(answer, "d");
    }

    #[test]
    fn confirm_requires_explicit_yes() {
        for (input, expected) in [
            ("y\n", true),
            ("YES\n", true),
            ("\n", false),
            ("n\n", false),
        ] {
            let mut prompt = Prompt::new(input.as_bytes(), Vec::new());
            assert_eq!(prompt.confirm("Q").unwrap(), expected, "input: {input:?}");
        }
    }

    #[test]
    fn end_of_input_is_an_error() {
        assert!(Prompt::new(&b""[..], Vec::new()).confirm("Q").is_err());
    }
}
