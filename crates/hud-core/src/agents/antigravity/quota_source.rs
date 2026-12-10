//! Where an Antigravity quota reading came from, and whether it still
//! stands.
//!
//! Three sources are read today, and they are not the same thing:
//!
//! | source | what it is | how long it stands |
//! | --- | --- | --- |
//! | `LanguageServer` | a live loopback RPC to a running language server | as long as it was read |
//! | `StatusLine` | a report the CLI's status line wrote to disk | 5 minutes |
//! | `CliUsage` | `agy -p /usage --output-format json` | as long as it was read |
//!
//! A reading whose source is not known is **not** a reading: it is shown as
//! unknown and counted as nothing.
use super::statusline::STALE_AFTER_SECONDS;
use crate::agents::types::{AccountQuotaView, QuotaStatus};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaEngine {
    #[default]
    StatusLine,
    LanguageServer,
    CliUsage,
}

/// The provider `parse_service_account` writes.
pub const LANGUAGE_SERVER: &str = "antigravity";
/// The provider `statusline::parse_report` writes.
pub const STATUS_LINE: &str = "antigravity_cli";
/// The provider `cli::parse_cli_usage` writes.
pub const CLI_USAGE: &str = "antigravity_cli_usage";

/// Where a reading came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A live loopback RPC to a running Antigravity language server.
    LanguageServer,
    /// A status-line report the CLI wrote to disk.
    StatusLine,
    /// `agy -p /usage --output-format json`.
    CliUsage,
    /// Nobody can say. Not a reading.
    Unknown,
}

impl Source {
    /// The source as the person is shown it.
    pub fn label(self) -> &'static str {
        match self {
            Source::LanguageServer => "Antigravity's local language server",
            Source::StatusLine => "Antigravity CLI's status line",
            Source::CliUsage => "Antigravity CLI's /usage",
            Source::Unknown => "an unknown source",
        }
    }

    /// Whether a reading from this source can be shown as a reading at all.
    pub fn known(self) -> bool {
        self != Source::Unknown
    }
}

/// The source a view came from, by the provider it was built with. A
/// provider that is none of the three is unknown, not the nearest one.
pub fn source_of(view: &AccountQuotaView) -> Source {
    match view.provider.as_str() {
        LANGUAGE_SERVER => Source::LanguageServer,
        STATUS_LINE => Source::StatusLine,
        CLI_USAGE => Source::CliUsage,
        _ => Source::Unknown,
    }
}

/// A reading with its source and its age.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Labelled {
    pub source: Source,
    /// The reading is older than its source stands for.
    pub stale: bool,
    /// Whether it can be shown as a reading.
    pub usable: bool,
    /// What the person is told.
    pub words: String,
}

/// Labels `view` as of `now_ms`. A status-line report older than
/// [`STALE_AFTER_SECONDS`] is stale, and a stale reading is not usable.
pub fn label(view: &AccountQuotaView, now_ms: i64) -> Labelled {
    let source = source_of(view);
    let age_ms = now_ms.saturating_sub(view.updated_at_ms);
    let stale = source == Source::StatusLine
        && (age_ms > STALE_AFTER_SECONDS * 1000
            || view.windows.iter().any(|window| window.resets_at_ms.is_some_and(|reset| reset <= now_ms)));
    let empty = view.windows.is_empty();
    let usable = source.known() && !stale && !empty && view.status != QuotaStatus::Unavailable;
    let words = if !source.known() {
        "Where this Antigravity quota reading came from is not known, so it is not counted.".to_owned()
    } else if stale {
        format!(
            "From {}, read {} minutes ago: out of date.",
            source.label(),
            age_ms / 60_000
        )
    } else if empty || view.status == QuotaStatus::Unavailable {
        format!("{} reports no quota percentage.", source.label())
    } else {
        format!("From {}, read just now.", source.label())
    };
    Labelled { source, stale, usable, words }
}

/// Labels `view` and writes what was found into its note, so that whoever
/// shows it cannot show a reading without its source.
pub fn marked(mut view: AccountQuotaView, now_ms: i64) -> AccountQuotaView {
    let labelled = label(&view, now_ms);
    if labelled.stale && view.status == QuotaStatus::Ok {
        view.status = QuotaStatus::Unavailable;
    }
    view.note = Some(match view.note {
        Some(note) if !note.is_empty() => format!("{note} {}", labelled.words),
        _ => labelled.words,
    });
    view
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::antigravity::quotas::window_from_fraction;
    use crate::protocol::AgentKind;

    fn view(provider: &str, updated_at_ms: i64) -> AccountQuotaView {
        AccountQuotaView {
            id: "antigravity:1".to_owned(),
            agent: AgentKind::Antigravity,
            provider: provider.to_owned(),
            account_label: None,
            plan: None,
            status: QuotaStatus::Ok,
            windows: vec![window_from_fraction("5h".to_owned(), 0.5, None)],
            balance: None,
            balance_currency: None,
            note: None,
            updated_at_ms,
            reset_credits: None,
        }
    }

    #[test]
    fn each_source_is_told_apart() {
        let now = 1_000_000;
        assert_eq!(source_of(&view(LANGUAGE_SERVER, now)), Source::LanguageServer);
        assert_eq!(source_of(&view(STATUS_LINE, now)), Source::StatusLine);
        assert_eq!(source_of(&view(CLI_USAGE, now)), Source::CliUsage);
        assert_eq!(source_of(&view("something-else", now)), Source::Unknown);
        assert!(!Source::Unknown.known());
    }

    #[test]
    fn a_fresh_reading_says_where_it_came_from() {
        let now = 1_000_000;
        let labelled = label(&view(LANGUAGE_SERVER, now), now);
        assert!(labelled.usable && !labelled.stale);
        assert!(labelled.words.contains("local language server"), "{}", labelled.words);
        let labelled = label(&view(CLI_USAGE, now), now);
        assert!(labelled.usable);
        assert!(labelled.words.contains("/usage"), "{}", labelled.words);
    }

    #[test]
    fn an_old_status_line_reading_is_out_of_date_and_not_usable() {
        let now = 1_000_000;
        let old = now - (STALE_AFTER_SECONDS + 1) * 1000;
        let labelled = label(&view(STATUS_LINE, old), now);
        assert!(labelled.stale && !labelled.usable);
        assert!(labelled.words.contains("out of date"), "{}", labelled.words);
        // A language-server reading of the same age is not a status line, and
        // stands as long as it was read.
        let labelled = label(&view(LANGUAGE_SERVER, old), now);
        assert!(!labelled.stale && labelled.usable);
    }

    #[test]
    fn an_unknown_source_is_not_a_reading() {
        let now = 1_000_000;
        let labelled = label(&view("mystery", now), now);
        assert_eq!(labelled.source, Source::Unknown);
        assert!(!labelled.usable);
        assert!(labelled.words.contains("not counted"), "{}", labelled.words);
    }

    #[test]
    fn a_reading_with_no_percentage_is_not_a_reading() {
        let now = 1_000_000;
        let mut empty = view(LANGUAGE_SERVER, now);
        empty.windows.clear();
        let labelled = label(&empty, now);
        assert!(!labelled.usable);
        assert!(labelled.words.contains("no quota percentage"), "{}", labelled.words);
    }

    #[test]
    fn marking_writes_the_source_into_the_note_and_downgrades_a_stale_one() {
        let now = 1_000_000;
        let old = now - (STALE_AFTER_SECONDS + 1) * 1000;
        let stale = marked(view(STATUS_LINE, old), now);
        assert_eq!(stale.status, QuotaStatus::Unavailable);
        let note = stale.note.unwrap();
        assert!(note.contains("status line"), "{note}");
        assert!(note.contains("out of date"), "{note}");
        // A note that was already there is kept.
        let mut with_note = view(LANGUAGE_SERVER, now);
        with_note.note = Some("Cached.".to_owned());
        let note = super::marked(with_note, now).note.unwrap();
        assert!(note.starts_with("Cached."), "{note}");
        assert!(note.contains("local language server"), "{note}");
    }
}
