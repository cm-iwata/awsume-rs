use std::io::IsTerminal;

const HEADER: &str = "\x1b[1m"; // bold
const CONTENT: &str = "\x1b[36m"; // cyan
const WARNING: &str = "\x1b[33m"; // yellow
const RESET: &str = "\x1b[0m";

/// Colors that set file contents apart from the messages of this command.
#[derive(Clone, Copy)]
pub struct Style {
    enabled: bool,
}

impl Style {
    /// Colors are used only on a terminal, and never when `NO_COLOR` is set.
    pub fn for_stdout() -> Self {
        let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
        Self {
            enabled: std::io::stdout().is_terminal() && !no_color,
        }
    }

    pub fn header(self, text: &str) -> String {
        self.paint(HEADER, text)
    }

    pub fn content(self, text: &str) -> String {
        self.paint(CONTENT, text)
    }

    pub fn warning(self, text: &str) -> String {
        self.paint(WARNING, text)
    }

    /// Colors each line separately, so that the color never leaks past a line.
    fn paint(self, color: &str, text: &str) -> String {
        if !self.enabled {
            return text.to_string();
        }
        text.split_inclusive('\n')
            .map(|line| match line.strip_suffix('\n') {
                Some("") => "\n".to_string(),
                Some(line) => format!("{color}{line}{RESET}\n"),
                None => format!("{color}{line}{RESET}"),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_each_line() {
        let style = Style { enabled: true };
        assert_eq!(
            style.content("a\n\nb\n"),
            "\x1b[36ma\x1b[0m\n\n\x1b[36mb\x1b[0m\n"
        );
    }

    #[test]
    fn disabled_style_keeps_text() {
        assert_eq!(Style { enabled: false }.content("a\nb"), "a\nb");
    }
}
