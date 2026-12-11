//! Protocol verification with a **simulated process**: a real child process
//! that speaks the Agent Client Protocol the way `agy acp` is asked to, and
//! nothing like the real server beyond that.
//!
//! These tests verify the driver's rules. They are **not** evidence about a
//! real Antigravity Windows install: no real `agy` was run, no real sign-in
//! was made, and every capability that needs one is marked 待实测 in
//! `matrix`.
use super::fake;
use super::*;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The test that is the simulated server when it is started as a child.
const FAKE: &str = "agents::antigravity::acp::tests::simulated_agy_acp_server";

const QUIET: Duration = Duration::from_millis(400);
const BUDGET: Duration = Duration::from_secs(4);

/// When this binary is started as the simulated server, it is one.
#[test]
fn simulated_agy_acp_server() {
    if std::env::var_os("HUD_FAKE_AGY").is_none() {
        return;
    }
    fake::run();
}

struct Fixture {
    dir: tempfile::TempDir,
    log: PathBuf,
    scenario: String,
    version: String,
}

fn fixture(scenario: &str) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    Fixture {
        log: dir.path().join("wire.log"),
        dir,
        scenario: scenario.to_owned(),
        version: "1.5.24".to_owned(),
    }
}

impl Fixture {
    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    fn folder(&self) -> PathBuf {
        self.dir.path().join("project")
    }

    fn notes(&self) -> Notes {
        Notes::at(self.dir.path().join("acp-sessions"))
    }

    fn lock(&self) -> PathBuf {
        route::lock_path(&self.home())
    }

    /// How the simulated server is started: this test binary, told to be it.
    fn command(&self) -> AgentCommand {
        let mut environment: BTreeMap<String, String> = route::ENVIRONMENT
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        environment.insert("HUD_FAKE_AGY".to_owned(), self.scenario.clone());
        environment.insert("HUD_FAKE_AGY_VERSION".to_owned(), self.version.clone());
        environment.insert("HUD_FAKE_AGY_LOG".to_owned(), self.log.to_string_lossy().into_owned());
        AgentCommand {
            client: "antigravity".to_owned(),
            executable: std::env::current_exe().unwrap(),
            arguments: vec!["--exact".to_owned(), FAKE.to_owned(), "--nocapture".to_owned()],
            environment,
            lock: Some(self.lock()),
        }
    }

    fn driver(&self) -> Result<Driver, AcpError> {
        Driver::start(&self.command(), self.notes(), QUIET, BUDGET)
    }

    /// What the simulated server was asked for, as it wrote it down.
    fn server_log(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

fn count(driver: &Driver, method: &str) -> usize {
    driver.sent().iter().filter(|sent| *sent == method).count()
}

/// Reads what the server wrote until `done` says so.
fn until(driver: &mut Driver, what: &str, done: impl Fn(&Driver) -> bool) {
    let began = Instant::now();
    while !done(driver) {
        assert!(began.elapsed() < Duration::from_secs(20), "waited too long for {what}");
        driver.pump(Duration::from_millis(40)).unwrap();
    }
}

fn started(fixture: &Fixture) -> (Driver, String) {
    let mut driver = fixture.driver().unwrap();
    let session = driver
        .new_session(&fixture.folder(), "Look at the failing test", &[])
        .unwrap();
    (driver, session)
}

#[test]
fn the_handshake_names_the_server_what_it_offers_and_its_version() {
    let fixture = fixture("ok");
    let driver = fixture.driver().unwrap();
    assert_eq!(driver.about().version.as_deref(), Some("1.5.24"));
    assert!(driver.about().offers.contains("resume"));
    assert!(driver.about().offers.contains("close"));
    assert!(!driver.about().offers.contains("load"));
    assert_eq!(driver.about().sign_ins, ["antigravity-login"]);
    assert_eq!(driver.sent(), ["initialize"]);
    // The server's data folder is its own, beside the ones Google's
    // programs keep theirs in.
    assert!(fixture.lock().starts_with(fixture.home().join(".gemini/antigravity-agent-hud")));
    for other in route::OTHER_FOLDERS {
        assert!(!fixture.lock().to_string_lossy().contains(&format!("/{other}/")));
    }
    driver.stop();
}

#[test]
fn a_server_older_than_is_driven_is_told_nothing_and_ends() {
    let mut fixture = fixture("ok");
    fixture.version = "1.5.20".to_owned();
    let error = fixture.driver().err().expect("an old server is refused");
    assert!(matches!(error, AcpError::Old(_)), "{error:?}");
    assert!(error.words().starts_with("Antigravity CLI 1.5.20 is older than 1.5.22"));
    // It was told nothing after `initialize`, and its lock is given back.
    assert_eq!(fixture.server_log(), ["initialize"]);
    assert!(Lock::acquire(&fixture.lock()).is_ok(), "the failed startup releases the lock");
}

#[test]
fn a_start_makes_a_session_and_notes_where_it_was_started() {
    let fixture = fixture("ok");
    let (driver, session) = started(&fixture);
    assert_eq!(session, "session_1");
    assert_eq!(count(&driver, "session/new"), 1);
    assert_eq!(count(&driver, "session/prompt"), 1);
    assert_eq!(driver.unnoted(), None);
    assert!(driver.notes().is_own(&session));
    assert_eq!(driver.notes().folder_of(&session), Noted::In(fixture.folder()));
    assert_eq!(driver.notes().managed(), ["session_1"]);
    driver.stop();
}

#[test]
fn a_message_goes_into_a_session_agent_hud_started_and_no_other() {
    let fixture = fixture("ok");
    let (mut driver, session) = started(&fixture);
    // The first turn ends; the session is idle when the next message comes.
    until(&mut driver, "the first turn's end", |d| !d.turn_running(&session));
    let sent = driver.send(&session, "And the other test", &[]).unwrap();
    assert_eq!(sent, Sent::Sent);
    assert_eq!(count(&driver, "session/prompt"), 2);
    // A session it did not start takes nothing, and the server is not asked
    // about it.
    let before = driver.sent().len();
    let other = driver.send("2269bea1", "into a desktop conversation", &[]);
    assert!(matches!(other, Err(AcpError::Failed(_))), "{other:?}");
    assert!(other.unwrap_err().words().contains("did not start this session"));
    assert_eq!(driver.sent().len(), before, "{:?}", driver.sent());
    // A slash command never leaves for a server.
    let slash = driver.send(&session, "/usage", &[]);
    assert!(slash.is_err());
    assert_eq!(count(&driver, "session/prompt"), 2);
    driver.stop();
}

#[test]
fn a_second_prompt_returns_the_second_text_not_the_first() {
    let fixture = fixture("ok");
    let (mut driver, session) = started(&fixture);
    until(&mut driver, "the first turn's end", |d| !d.turn_running(&session));
    let first = driver.ended(&session).and_then(|end| end.words.clone()).unwrap_or_default();
    assert!(first.contains("Look at the failing test"), "{first}");
    driver.send(&session, "second-only-text", &[]).unwrap();
    if driver.turn_running(&session) {
        assert!(driver.ended(&session).is_none(), "a running turn must not replay the previous end");
    }
    until(&mut driver, "the second turn's end", |d| !d.turn_running(&session));
    let second = driver.ended(&session).and_then(|end| end.words.clone()).unwrap_or_default();
    assert!(second.contains("second-only-text"), "{second}");
    assert!(!second.contains("Look at the failing test"), "{second}");
    driver.stop();
}

#[test]
fn tool_calls_do_not_erase_the_streamed_turn() {
    let fixture = fixture("stream");
    let (mut driver, session) = started(&fixture);
    until(&mut driver, "the streamed turn's end", |d| !d.turn_running(&session));
    let words = driver.ended(&session).and_then(|end| end.words.clone()).unwrap_or_default();
    assert!(words.contains("alpha-message"), "{words}");
    assert!(words.contains("omega-message"), "{words}");
    let pieces = driver.drain_updates();
    assert!(pieces.iter().any(|piece| piece.kind == "thinking" && piece.text.contains("thinking-bit")), "{pieces:?}");
    assert!(pieces.iter().any(|piece| piece.role == "tool" && piece.text.contains("run tests")), "{pieces:?}");
    assert!(pieces.iter().any(|piece| piece.role == "assistant" && piece.text.contains("alpha-message")), "{pieces:?}");
    driver.stop();
}

#[test]
fn a_message_in_a_running_turn_waits_for_its_end() {
    let fixture = fixture("busy");
    let (mut driver, session) = started(&fixture);
    // The turn of the first prompt runs until the person answers its
    // request, so a second message must wait and must not be a second
    // prompt yet.
    until(&mut driver, "the permission request", |d| !d.asks().is_empty());
    assert_eq!(count(&driver, "session/prompt"), 1);
    let second = driver.send(&session, "And then this", &[]).unwrap();
    assert_eq!(second, Sent::Queued);
    assert_eq!(count(&driver, "session/prompt"), 1, "{:?}", driver.sent());
    // The person answers, which ends the turn; the waiting message goes in.
    let ask = driver.asks()[0].clone();
    assert_eq!(ask.title, "echo ran");
    assert_eq!(ask.kind.as_deref(), Some("execute"));
    assert!(!ask.question);
    assert_eq!(ask.options.len(), 2);
    driver.answer(ask.id, Some("allow-once")).unwrap();
    until(&mut driver, "the queued message", |d| count(d, "session/prompt") == 2);
    assert!(driver.errors().is_empty(), "{:?}", driver.errors());
    driver.stop();
}

#[test]
fn an_order_that_is_not_answered_is_uncertain_and_never_sent_again() {
    let fixture = fixture("silent_new");
    let mut driver = fixture.driver().unwrap();
    let error = driver
        .new_session(&fixture.folder(), "Look at the failing test", &[])
        .expect_err("no session id comes");
    assert!(matches!(error, AcpError::Uncertain(_)), "{error:?}");
    assert!(error.words().contains("session/new"));
    // Its words may have left: it is written once and never again.
    assert_eq!(count(&driver, "session/new"), 1);
    assert_eq!(count(&driver, "session/prompt"), 0);
    assert!(driver.notes().managed().is_empty());
    driver.stop();
}

#[test]
fn a_turn_that_shows_nothing_is_taken_as_the_server_took_it() {
    let fixture = fixture("silent");
    let (driver, session) = started(&fixture);
    // Nothing was shown and nothing was answered, and after `quiet` the
    // driver stops waiting for a refusal: the prompt was taken.
    assert_eq!(count(&driver, "session/prompt"), 1);
    assert!(driver.notes().is_own(&session));
    driver.stop();
}

#[test]
fn an_explicit_failure_is_reported_with_the_servers_words_and_not_retried() {
    let fixture = fixture("no_session");
    let mut driver = fixture.driver().unwrap();
    // A session Agent HUD started in an earlier run: it is noted, and this
    // driver has it not open.
    driver.notes().started("session_1", &fixture.folder()).unwrap();
    let error = driver.send("session_1", "And the other test", &[]).unwrap_err();
    assert!(matches!(error, AcpError::Failed(_)), "{error:?}");
    assert_eq!(error.words(), "Session not found");
    assert_eq!(count(&driver, "session/resume"), 1, "{:?}", driver.sent());
    assert_eq!(count(&driver, "session/prompt"), 0);
    driver.stop();
}

#[test]
fn a_server_that_asks_for_a_sign_in_takes_nothing() {
    let fixture = fixture("signed_out");
    let mut driver = fixture.driver().unwrap();
    let error = driver
        .new_session(&fixture.folder(), "Look at the failing test", &[])
        .unwrap_err();
    assert!(matches!(error, AcpError::SignedOut(_)), "{error:?}");
    assert_eq!(error.words(), "Authentication required");
    assert_eq!(error.kind(), "signedOut");
    assert!(route::sign_in_words().contains("`agy acp --app-data-dir antigravity-agent-hud --login`"));
    assert_eq!(count(&driver, "session/new"), 1);
    assert!(driver.notes().managed().is_empty());
    driver.stop();
}

#[test]
fn a_line_that_is_no_message_in_the_middle_of_a_conversation_fails() {
    let fixture = fixture("noisy");
    let mut driver = fixture.driver().unwrap();
    // The banner before the first answer is tolerated; the line the server
    // wrote after it is not.
    let error = driver
        .new_session(&fixture.folder(), "Look at the failing test", &[])
        .unwrap_err();
    assert!(matches!(error, AcpError::Failed(_)), "{error:?}");
    assert!(error.words().contains("no message"), "{error:?}");
    driver.stop();
}

#[test]
fn nothing_ever_asks_the_server_for_its_list_of_sessions() {
    let fixture = fixture("busy");
    let (mut driver, session) = started(&fixture);
    until(&mut driver, "the permission request", |d| !d.asks().is_empty());
    let ask = driver.asks()[0].clone();
    driver.answer(ask.id, Some("allow-once")).unwrap();
    driver.send(&session, "And then this", &[]).unwrap();
    until(&mut driver, "the queued message", |d| count(d, "session/prompt") == 2);
    let written = driver.sent().to_vec();
    driver.stop();
    // The list is what opens the desktop app's conversations in the
    // server's own folder, so it is never asked for, here or anywhere.
    assert!(!written.contains(&"session/list".to_owned()));
    assert!(!fixture.server_log().contains(&"session/list".to_owned()));
}

#[test]
fn stopping_cancels_the_running_turn_closes_the_session_and_gives_the_lock_back() {
    let fixture = fixture("busy");
    let (mut driver, session) = started(&fixture);
    until(&mut driver, "the permission request", |d| !d.asks().is_empty());
    assert!(driver.turn_running(&session));
    let report = driver.stop();
    assert_eq!(report.cancelled, ["session_1"]);
    assert_eq!(report.closed, ["session_1"]);
    assert_eq!(report.managed, ["session_1"]);
    assert!(report.exited, "{report:?}");
    assert!(!report.killed, "{report:?}");
    assert!(report.lock_released, "{report:?}");
    assert!(Lock::acquire(&fixture.lock()).is_ok(), "stop releases the lock");
    assert!(fixture.server_log().contains(&"session/cancel".to_owned()));
    assert!(fixture.server_log().contains(&"session/close".to_owned()));
}

#[test]
fn a_second_copy_of_agent_hud_cannot_run_the_server_on_the_same_folder() {
    let fixture = fixture("ok");
    let first = fixture.driver().unwrap();
    let second = match fixture.driver() {
        Ok(_) => panic!("a second copy must not start the server on the same folder"),
        Err(error) => error,
    };
    assert!(matches!(second, AcpError::Unsupported(_)), "{second:?}");
    assert!(second.words().contains("another copy of Agent HUD"));
    assert!(fixture.lock().exists());
    first.stop();
    assert!(Lock::acquire(&fixture.lock()).is_ok(), "another copy can now lock the same file");
    assert!(fixture.driver().is_ok());
}

#[test]
fn every_scenario_the_tests_play_is_one_the_simulated_server_has() {
    for scenario in [
        "ok", "silent_new", "silent", "signed_out", "no_session", "busy", "noisy", "stream",
    ] {
        assert!(fake::SCENARIOS.contains(&scenario), "{scenario}");
    }
}

#[test]
fn a_failed_turn_is_told_by_the_words_the_server_wrote() {
    let words = "\n⚠ agent executor error: Error 403, Message: no quota left\n";
    assert_eq!(route::turn_failure(words), Some("Error 403, Message: no quota left"));
}
