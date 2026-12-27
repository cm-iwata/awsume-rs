//! Pure functions that edit the text of a shell startup file.

use std::ops::Range;

use anyhow::{Result, bail};

pub const BLOCK_BEGIN: &str = "# >>> awsume-rs >>>";
pub const BLOCK_END: &str = "# <<< awsume-rs <<<";

/// Replaces the managed block in `content`, or appends it if there is none.
pub fn upsert_block(content: &str, block: &str) -> Result<String> {
    if let Some(range) = find_block(content)? {
        let mut updated = content.to_string();
        updated.replace_range(range, block);
        return Ok(updated);
    }
    let separator = match content {
        "" => "",
        c if c.ends_with('\n') => "\n",
        _ => "\n\n",
    };
    Ok(format!("{content}{separator}{block}"))
}

pub fn has_block(content: &str) -> Result<bool> {
    Ok(find_block(content)?.is_some())
}

/// Finds hand-written awsume-rs settings outside the managed block, as
/// (1-based line number, line) pairs.
pub fn manual_settings(content: &str) -> Result<Vec<(usize, &str)>> {
    let block = find_block(content)?.unwrap_or(0..0);
    Ok(lines_with_offset(content)
        .enumerate()
        .filter(|(_, (offset, line))| !block.contains(offset) && is_manual_setting(line))
        .map(|(index, (_, line))| (index + 1, line.trim_end()))
        .collect())
}

fn is_manual_setting(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("alias awsume-rs=")
        || ((line.starts_with("source ") || line.starts_with(". "))
            && (line.contains("awsume.bash") || line.contains("awsume.zsh")))
}

/// Byte range of the managed block, including its final newline.
fn find_block(content: &str) -> Result<Option<Range<usize>>> {
    let positions = |marker: &str| -> Vec<Range<usize>> {
        lines_with_offset(content)
            .filter(|(_, line)| line.trim_end() == marker)
            .map(|(offset, line)| offset..offset + line.len())
            .collect()
    };
    match (&positions(BLOCK_BEGIN)[..], &positions(BLOCK_END)[..]) {
        ([], []) => Ok(None),
        ([begin], [end]) if begin.start < end.start => Ok(Some(begin.start..end.end)),
        _ => bail!(
            "the awsume-rs block is broken: expected one \"{BLOCK_BEGIN}\" line \
             followed by one \"{BLOCK_END}\" line; fix or remove them and try again"
        ),
    }
}

fn lines_with_offset(content: &str) -> impl Iterator<Item = (usize, &str)> {
    content.split_inclusive('\n').scan(0, |offset, line| {
        let start = *offset;
        *offset += line.len();
        Some((start, line))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = "# >>> awsume-rs >>>\nsource /old/awsume.bash\n# <<< awsume-rs <<<\n";
    const NEW: &str = "# >>> awsume-rs >>>\nsource /new/awsume.bash\n# <<< awsume-rs <<<\n";

    #[test]
    fn appends_block() {
        assert_eq!(upsert_block("", NEW).unwrap(), NEW);
        assert_eq!(upsert_block("a\n", NEW).unwrap(), format!("a\n\n{NEW}"));
        assert_eq!(upsert_block("a", NEW).unwrap(), format!("a\n\n{NEW}"));
    }

    #[test]
    fn replaces_block_in_place() {
        let updated = upsert_block(&format!("a\n{OLD}b\n"), NEW).unwrap();
        assert_eq!(updated, format!("a\n{NEW}b\n"));
        assert_eq!(upsert_block(&updated, NEW).unwrap(), updated);
    }

    #[test]
    fn rejects_broken_block() {
        for content in [
            format!("{BLOCK_BEGIN}\n"),
            format!("{BLOCK_END}\n"),
            format!("{BLOCK_END}\n{BLOCK_BEGIN}\n"),
            format!("{OLD}{OLD}"),
        ] {
            assert!(upsert_block(&content, NEW).is_err(), "content: {content:?}");
        }
    }

    #[test]
    fn finds_manual_settings_outside_block() {
        let content = format!(
            "#source /x/awsume.bash\n  . /x/awsume.bash\n{OLD}alias awsume-rs=\"source x\"\nalias awsume=y\nsource /x/awsume.zsh\n"
        );
        assert_eq!(
            manual_settings(&content).unwrap(),
            [
                (2, "  . /x/awsume.bash"),
                (6, "alias awsume-rs=\"source x\""),
                (8, "source /x/awsume.zsh"),
            ]
        );
    }
}
