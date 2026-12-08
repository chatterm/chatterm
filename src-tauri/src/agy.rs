use crate::agent_config::AgentConfig;
use regex::Regex;
use std::sync::OnceLock;

pub const EXIT_HINT: &str = "Resume with -c (or command below):";

/// agy prints this pair of lines as it returns control to the shell.
pub fn resume_command(rows: &[String]) -> Option<String> {
    static COMMAND: OnceLock<Regex> = OnceLock::new();
    let command = COMMAND.get_or_init(|| {
        Regex::new(r"^agy --conversation=[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}$")
            .unwrap()
    });
    rows.windows(2).rev().take(4).find_map(|pair| {
        let line = pair[1].trim_end();
        (pair[0] == EXIT_HINT && command.is_match(line)).then(|| line.to_owned())
    })
}

/// A completed reply sits above the boxed composer. Its contents (including a
/// multiline draft) and the model/status footer must never become the preview.
pub fn reply_preview(rows: &[String], cfg: &AgentConfig, was_thinking: bool) -> Option<String> {
    let (footer, body) = rows.split_last()?;
    if !footer.trim_start().starts_with("? for shortcuts") {
        return None;
    }
    let is_rule = |row: &String| row.starts_with("───") && row.chars().all(|c| c == '─');
    let (bottom, body) = body.split_last()?;
    if !is_rule(bottom) {
        return None;
    }
    let top = body.iter().rposition(is_rule)?;
    if !body.get(top + 1)?.trim_start().starts_with('>') {
        return None;
    }
    let transcript = &body[..top];
    let line = transcript.last()?.trim();
    // On a long reply the submitted prompt can scroll off screen.
    if !was_thinking && !transcript.iter().any(|r| r.trim_start().starts_with("> ")) {
        return None;
    }
    if line.is_empty() || cfg.is_chrome(line) {
        return None;
    }
    Some(line.chars().take(120).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{agent_config, vscreen::VScreen};

    #[test]
    fn split_banner_and_composer_redraws() {
        let mut screen = VScreen::new();
        screen.feed("\x1b[?2026h    ▄▀▀▄      \x1b[1mAntigra".as_bytes());
        assert!(screen.synchronized_output());
        screen.feed(b"vity CLI 1.5.25\x1b[m\r\n  Gemini API key\r\n\x1b[?2026l");
        assert!(!screen.synchronized_output());
        let cfg = agent_config::detect_agent_from_rows(&screen.rows()).unwrap();
        assert_eq!(cfg.id, "agy");
        screen.feed("─────\r\n>\r\n─────\r\n? for shortcuts   Gemini 3.1 Pro".as_bytes());
        assert_eq!(reply_preview(&screen.rows(), cfg, false), None);

        screen.feed(
            "\x1b[H\x1b[2J> say hello\r\n⣷  Generating...\r\n─────\r\n>\r\n─────\r\nesc to cancel"
                .as_bytes(),
        );
        assert_eq!(
            cfg.detect_state_from_screen(&screen.rows()),
            Some("thinking")
        );
        assert_eq!(reply_preview(&screen.rows(), cfg, true), None);

        screen.feed("\x1b[2;1H\x1b[K  第一行\r\n  最后一行🙂\r\n─────\r\n> draft\r\nwrapped input\r\n─────\r\n? for shortcuts".as_bytes());
        assert_eq!(cfg.detect_state_from_screen(&screen.rows()), Some("idle"));
        assert_eq!(
            reply_preview(&screen.rows(), cfg, true).as_deref(),
            Some("最后一行🙂")
        );

        screen.feed("\x1b[H\x1b[2JRun this command?\r\n> 1. Yes, run command\r\n  4. No, cancel\r\nesc to cancel".as_bytes());
        assert_eq!(cfg.detect_state_from_screen(&screen.rows()), Some("asking"));
        assert_eq!(reply_preview(&screen.rows(), cfg, false), None);
        assert!(agent_config::detect_agent_from_rows(&[
            "I run agy and Antigravity CLI 1.5.25".into()
        ])
        .is_none());
    }

    #[test]
    fn resume_only_from_the_cli_exit_hint() {
        let command = "agy --conversation=12345678-1234-1234-1234-123456789abc";
        let mut rows = vec![
            "Resume with -c (or command below):".into(),
            command.into(),
            "$ ".into(),
        ];
        assert_eq!(resume_command(&rows).as_deref(), Some(command));
        rows[1].push_str(" && echo extra");
        assert!(resume_command(&rows).is_none());
    }
}
