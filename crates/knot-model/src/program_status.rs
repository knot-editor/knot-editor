//! What a terminal's program says it is doing: the records it reports with
//! OSC 7501, or its OSC 9;4 progress when it reports none, summed up as the
//! one state the terminal shows.

use std::collections::BTreeMap;

/// How many records a terminal keeps.
const RECORD_LIMIT: usize = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    /// At rest, which shows nothing.
    Idle,
    Working,
    /// Only OSC 9;4 progress can be paused.
    Paused,
    /// Unable to continue until the user acts.
    Blocked,
    Done,
    Error,
}

impl State {
    /// Whether the state is the outcome of finished work, which counts until
    /// the user has seen it.
    fn is_result(self) -> bool {
        matches!(self, Self::Done | Self::Error)
    }

    /// The order in which states claim the summary, or `None` for a state
    /// that shows nothing.
    fn urgency(self) -> Option<u8> {
        match self {
            Self::Idle => None,
            Self::Done => Some(0),
            Self::Working | Self::Paused => Some(1),
            Self::Error => Some(2),
            Self::Blocked => Some(3),
        }
    }
}

/// One thing a program reports on. Text is empty when the program gave none.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Record {
    pub state: State,
    pub percent: Option<u8>,
    pub title: String,
    pub message: String,
}

#[derive(Clone, Debug)]
struct Entry {
    record: Record,
    /// Whether the user has seen the record's result.
    seen: bool,
    /// When the record was last updated, in [`ProgramStatus::updates`].
    updated: u64,
}

impl Entry {
    fn seen_result(&self) -> bool {
        self.seen && self.record.state.is_result()
    }
}

#[derive(Clone, Debug, Default)]
pub struct ProgramStatus {
    /// Records by ID. The root's is empty, so it comes first.
    records: BTreeMap<String, Entry>,
    progress: Option<Entry>,
    /// How many reports have arrived.
    updates: u64,
}

impl ProgramStatus {
    /// Apply `change` to the records. Returns the record the user should hear
    /// about: the one the terminal comes to show, when it is blocked or has a
    /// result and what showed before was in another state.
    pub fn update(&mut self, change: impl FnOnce(&mut Self)) -> Option<Record> {
        let unseen = |entry: &Entry| !entry.seen_result();
        let before = self.most_urgent_record(unseen).map(|record| record.state);
        change(self);
        self.most_urgent_record(unseen)
            .filter(|record| record.state == State::Blocked || record.state.is_result())
            .filter(|record| Some(record.state) != before)
            .cloned()
    }

    /// Replace the record `id`, dropping the least recently updated one when
    /// there are too many.
    pub fn report(&mut self, id: String, mut record: Record) {
        record.title.retain(|c| !is_invisible_format(c));
        record.message.retain(|c| !is_invisible_format(c));
        if !self.records.contains_key(&id) && self.records.len() == RECORD_LIMIT {
            let oldest = self
                .records
                .iter()
                .min_by_key(|(_, entry)| entry.updated)
                .map(|(id, _)| id.clone());
            if let Some(oldest) = oldest {
                self.records.remove(&oldest);
            }
        }
        let entry = self.entry(record);
        self.records.insert(id, entry);
    }

    /// Remove the record `id` and those beneath it: all of them for the
    /// root's empty ID.
    pub fn clear(&mut self, id: &str) {
        if id.is_empty() {
            self.records.clear();
            return;
        }
        self.records.retain(|other, _| {
            !other
                .strip_prefix(id)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        });
    }

    /// Set or remove the program's OSC 9;4 progress.
    pub fn set_progress(&mut self, progress: Option<(State, Option<u8>)>) {
        self.progress = progress.map(|(state, percent)| {
            self.entry(Record {
                state,
                percent,
                title: String::new(),
                message: String::new(),
            })
        });
    }

    /// Drop everything but results, once the program that reported it no
    /// longer runs.
    pub fn clear_stale(&mut self) {
        self.records
            .retain(|_, entry| entry.record.state.is_result());
        self.progress = None;
    }

    /// Note that the user has seen the results reported so far. Returns
    /// whether any was unseen.
    pub fn mark_seen(&mut self) -> bool {
        let mut changed = false;
        for entry in self.records.values_mut().chain(&mut self.progress) {
            changed |= entry.record.state.is_result() && !entry.seen;
            entry.seen = true;
        }
        changed
    }

    /// The record the terminal shows: the most urgent one, leaving out seen
    /// results.
    pub fn summary(&self) -> Option<&Record> {
        self.most_urgent(|entry| !entry.seen_result())
    }

    /// [`summary`](Self::summary), counting seen results too.
    pub fn summary_with_seen(&self) -> Option<&Record> {
        self.most_urgent(|_| true)
    }

    /// The program's records, the root's first and then by ID.
    pub fn records(&self) -> impl Iterator<Item = &Record> {
        self.records.values().map(|entry| &entry.record)
    }

    /// A line of text per record that has any: its title, its message, or
    /// both.
    pub fn descriptions(&self) -> impl Iterator<Item = String> {
        self.records().filter_map(
            |record| match (record.title.as_str(), record.message.as_str()) {
                ("", "") => None,
                (text, "") | ("", text) => Some(text.to_owned()),
                (title, message) => Some(format!("{title}: {message}")),
            },
        )
    }

    /// The most urgent record among those that `counts` accepts. Progress
    /// stands in when none is accepted.
    fn most_urgent(&self, counts: impl Fn(&Entry) -> bool) -> Option<&Record> {
        if self.records.values().any(&counts) {
            return self.most_urgent_record(counts);
        }
        self.progress
            .as_ref()
            .filter(|entry| counts(entry))
            .map(|entry| &entry.record)
    }

    /// The most urgent record among those that `counts` accepts, the first by
    /// ID among equals, leaving out progress.
    fn most_urgent_record(&self, counts: impl Fn(&Entry) -> bool) -> Option<&Record> {
        self.records
            .values()
            .filter(|entry| counts(entry))
            .map(|entry| &entry.record)
            .filter(|record| record.state.urgency().is_some())
            .min_by_key(|record| std::cmp::Reverse(record.state.urgency()))
    }

    fn entry(&mut self, record: Record) -> Entry {
        self.updates += 1;
        Entry {
            record,
            seen: false,
            updated: self.updates,
        }
    }
}

/// Whether `c` is invisible and could disguise the text around it, such as a
/// direction override. The joiners are kept: scripts and emoji need them.
fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{61c}'
            | '\u{180e}'
            | '\u{200b}'
            | '\u{200e}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e007f}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(state: State) -> Record {
        Record {
            state,
            percent: None,
            title: String::new(),
            message: String::new(),
        }
    }

    /// A status with a record per ID and state.
    fn status(records: &[(&str, State)]) -> ProgramStatus {
        let mut status = ProgramStatus::default();
        for (id, state) in records {
            status.report((*id).to_owned(), record(*state));
        }
        status
    }

    fn shown(status: &ProgramStatus) -> Option<State> {
        status.summary().map(|record| record.state)
    }

    fn ids(status: &ProgramStatus) -> Vec<&str> {
        status.records.keys().map(String::as_str).collect()
    }

    #[test]
    fn the_most_urgent_record_is_shown() {
        let order = [
            State::Idle,
            State::Done,
            State::Working,
            State::Error,
            State::Blocked,
        ];
        assert_eq!(shown(&status(&[("", State::Idle)])), None);
        for pair in order.windows(2) {
            assert_eq!(
                shown(&status(&[("a", pair[0]), ("b", pair[1])])),
                Some(pair[1])
            );
            assert_eq!(
                shown(&status(&[("a", pair[1]), ("b", pair[0])])),
                Some(pair[1])
            );
        }

        // Among equals the first ID wins, whichever reported last.
        let mut status = ProgramStatus::default();
        for (id, percent) in [("b", 20), ("a", 10), ("b", 30)] {
            status.report(
                id.into(),
                Record {
                    percent: Some(percent),
                    ..record(State::Working)
                },
            );
        }
        assert_eq!(status.summary().unwrap().percent, Some(10));
    }

    #[test]
    fn a_report_replaces_its_whole_record() {
        let mut status = ProgramStatus::default();
        status.report(
            String::new(),
            Record {
                state: State::Working,
                percent: Some(42),
                title: "Build".into(),
                message: "Compiling".into(),
            },
        );
        status.report(String::new(), record(State::Working));
        assert_eq!(
            status.records().collect::<Vec<_>>(),
            [&record(State::Working)]
        );
    }

    #[test]
    fn clearing_removes_a_record_and_those_beneath_it() {
        let mut status = status(&[
            ("", State::Idle),
            ("build", State::Working),
            ("build/test", State::Working),
            ("builder", State::Working),
        ]);
        status.clear("build");
        assert_eq!(ids(&status), ["", "builder"]);
        status.clear("");
        assert_eq!(ids(&status), [""; 0]);
    }

    #[test]
    fn the_least_recently_updated_record_makes_room() {
        let mut status = ProgramStatus::default();
        for id in 0..RECORD_LIMIT {
            status.report(id.to_string(), record(State::Working));
        }
        status.report("0".into(), record(State::Working));
        assert_eq!(status.records.len(), RECORD_LIMIT);
        status.report("new".into(), record(State::Working));
        assert_eq!(status.records.len(), RECORD_LIMIT);
        assert!(status.records.contains_key("0"));
        assert!(!status.records.contains_key("1"));
    }

    #[test]
    fn progress_counts_only_without_records() {
        let mut status = ProgramStatus::default();
        status.set_progress(Some((State::Paused, Some(50))));
        assert_eq!(
            status.summary(),
            Some(&Record {
                percent: Some(50),
                ..record(State::Paused)
            })
        );
        status.report(String::new(), record(State::Idle));
        assert_eq!(shown(&status), None);
        status.clear_stale();
        assert_eq!(shown(&status), None);

        // A seen result does not hide the progress of a later program.
        status.report(String::new(), record(State::Done));
        status.set_progress(Some((State::Working, None)));
        assert_eq!(shown(&status), Some(State::Done));
        status.mark_seen();
        status.set_progress(Some((State::Working, None)));
        assert_eq!(shown(&status), Some(State::Working));
        status.set_progress(None);
        assert_eq!(shown(&status), None);
    }

    #[test]
    fn only_results_outlive_their_program() {
        let mut status = status(&[
            ("a", State::Idle),
            ("b", State::Working),
            ("c", State::Blocked),
            ("d", State::Done),
            ("e", State::Error),
        ]);
        status.set_progress(Some((State::Error, None)));
        status.clear_stale();
        assert_eq!(ids(&status), ["d", "e"]);
        assert!(status.progress.is_none());
    }

    #[test]
    fn a_seen_result_leaves_the_summary_until_the_next_report() {
        let mut status = status(&[("a", State::Error), ("b", State::Working)]);
        assert_eq!(shown(&status), Some(State::Error));
        assert!(status.mark_seen());
        assert!(!status.mark_seen());
        assert_eq!(shown(&status), Some(State::Working));
        assert_eq!(status.summary_with_seen().unwrap().state, State::Error);
        status.report("b".into(), record(State::Done));
        assert_eq!(shown(&status), Some(State::Done));
        status.report("a".into(), record(State::Error));
        assert_eq!(shown(&status), Some(State::Error));

        // Being blocked lasts however often the terminal is shown.
        status.report("a".into(), record(State::Blocked));
        status.mark_seen();
        assert!(!status.mark_seen());
        assert_eq!(shown(&status), Some(State::Blocked));
    }

    #[test]
    fn a_change_to_blocked_or_a_result_is_news() {
        let mut status = ProgramStatus::default();
        let report = |status: &mut ProgramStatus, id: &str, state| {
            status
                .update(|status| status.report(id.into(), record(state)))
                .map(|record| record.state)
        };
        for (state, news) in [
            (State::Working, None),
            (State::Blocked, Some(State::Blocked)),
            (State::Blocked, None),
            (State::Working, None),
            (State::Done, Some(State::Done)),
            (State::Done, None),
            (State::Error, Some(State::Error)),
            (State::Error, None),
            (State::Idle, None),
        ] {
            assert_eq!(report(&mut status, "", state), news, "{state:?}");
        }

        // A result beneath a more urgent record is news once it shows.
        assert_eq!(report(&mut status, "", State::Working), None);
        assert_eq!(report(&mut status, "a", State::Done), None);
        let news = status.update(ProgramStatus::clear_stale);
        assert_eq!(news.map(|record| record.state), Some(State::Done));

        // A result reported again after the user saw it is a new one.
        status.mark_seen();
        assert_eq!(report(&mut status, "a", State::Done), Some(State::Done));
    }

    #[test]
    fn progress_is_never_news() {
        let mut status = ProgramStatus::default();
        let failed = Some((State::Error, None));
        assert_eq!(status.update(|status| status.set_progress(failed)), None);
        assert_eq!(shown(&status), Some(State::Error));
        // Nor does it hide the news of a record in the same state.
        let news = status.update(|status| status.report(String::new(), record(State::Error)));
        assert_eq!(news, Some(record(State::Error)));
    }

    #[test]
    fn records_with_text_are_described() {
        let mut status = ProgramStatus::default();
        for (id, title, message) in [
            ("d", "", "Compiling"),
            ("c", "Tests", ""),
            ("b", "", ""),
            ("a", "Build", "Linking"),
        ] {
            status.report(
                id.into(),
                Record {
                    title: title.into(),
                    message: message.into(),
                    ..record(State::Working)
                },
            );
        }
        assert_eq!(
            status.descriptions().collect::<Vec<_>>(),
            ["Build: Linking", "Tests", "Compiling"]
        );
    }

    #[test]
    fn invisible_formatting_is_dropped_from_text() {
        let mut status = ProgramStatus::default();
        status.report(
            String::new(),
            Record {
                title: "a\u{202e}b\u{200b}".into(),
                message: "\u{2066}👩\u{200d}💻\u{2069}".into(),
                ..record(State::Working)
            },
        );
        let record = status.summary().unwrap();
        assert_eq!(record.title, "ab");
        assert_eq!(record.message, "👩\u{200d}💻");
    }
}
