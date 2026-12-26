//! Test support: a local stand-in for Harvest, an app connected to it, and a way to run a
//! handler's task to its messages.

use super::booked_hours::YearBookings;
use super::past_years::PastYearsMsg;
use super::team::MemberFigures;
use super::{
    AccountRequest, AdjustmentMsg, EasyHarvest, EntryMsg, HarvestClient, Load, Message, Person,
    ProjectAssignment, StatsMsg, Task, TimeEntry, VacationMsg, VacationSummary,
};
use easy_harvest_core::booked::BookedHours;
use easy_harvest_core::secret::ApiToken;
use easy_harvest_core::stats::YearOverview;
use iced::futures::StreamExt;
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::ops::RangeInclusive;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// One request the stub received.
#[derive(Debug, Clone)]
pub(super) struct Request {
    pub(super) method: String,
    pub(super) path: String,
    pub(super) body: String,
}

impl Request {
    pub(super) fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap()
    }

    /// `METHOD /path`.
    pub(super) fn line(&self) -> String {
        format!("{} {}", self.method, self.path)
    }
}

/// The requests the stub received so far.
#[derive(Debug, Clone, Default)]
pub(super) struct Log(Arc<Mutex<Vec<Request>>>);

impl Log {
    fn push(&self, request: Request) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request);
    }

    pub(super) fn all(&self) -> Vec<Request> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(super) fn count(&self, method: &str) -> usize {
        self.all().iter().filter(|r| r.method == method).count()
    }
}

thread_local! {
    /// The request at which each stub of this test crashed.
    static CRASHES: RefCell<Vec<Arc<OnceLock<String>>>> = const { RefCell::new(Vec::new()) };
}

/// Fails the test when one of its stubs crashed: the app only sees a lost connection, which many
/// tests would take for the answer they expect.
fn assert_no_stub_crashed() {
    CRASHES.with_borrow(|crashes| {
        let crashed: Vec<&String> = crashes.iter().filter_map(|c| c.get()).collect();
        assert!(crashed.is_empty(), "the stub crashed at {crashed:?}");
    });
}

/// The answer of a stub that closes the connection without one.
pub(super) const NO_ANSWER: (u16, String) = (0, String::new());

pub(super) fn no_entries() -> (u16, String) {
    entry_list(&[])
}

pub(super) fn entry_list(entries: &[String]) -> (u16, String) {
    let entries = entries.join(",");
    (
        200,
        format!(r#"{{"time_entries":[{entries}],"total_pages":1}}"#),
    )
}

fn read_request(reader: &mut impl BufRead) -> Request {
    let mut first = String::new();
    reader.read_line(&mut first).unwrap();
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
            break;
        }
        if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let mut words = first.split_whitespace().map(str::to_owned);
    Request {
        method: words.next().unwrap(),
        path: words.next().unwrap(),
        body: String::from_utf8(body).unwrap(),
    }
}

/// Starts the stub. `reply` gets each request and how many of its method arrived, this one
/// included, and gives the status and body.
pub(super) fn stub(
    reply: impl Fn(&Request, usize) -> (u16, String) + Send + 'static,
) -> (String, Log) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let log = Log::default();
    let seen = log.clone();
    let crash = Arc::new(OnceLock::new());
    CRASHES.with_borrow_mut(|crashes| crashes.push(Arc::clone(&crash)));
    // Detached: the thread ends with the test process.
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut reader = BufReader::new(stream.unwrap());
            let mut line = "a request that cannot be read".to_owned();
            let answer = catch_unwind(AssertUnwindSafe(|| {
                let request = read_request(&mut reader);
                line = request.line();
                seen.push(request.clone());
                reply(&request, seen.count(&request.method))
            }));
            // Noted before the connection closes, so before the app goes on.
            let Ok((status, body)) = answer else {
                drop(crash.set(line));
                return;
            };
            if status != 0 {
                drop(write!(
                    reader.get_mut(),
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                ));
            }
        }
    });
    (url, log)
}

pub(super) fn client(url: &str) -> HarvestClient {
    HarvestClient::for_stub(&ApiToken::new("t"), "1", url).unwrap()
}

/// A URL nobody answers on, for tests that only count or drop tasks.
pub(super) const NOBODY: &str = "http://127.0.0.1:9";

/// Whether `log` tells down to the error of the system why nobody answers at [`NOBODY`]. Each
/// system words that error in its own way, some in the language of the user.
pub(super) fn names_refusal(log: &str) -> bool {
    let mut causes = log.split("tcp connect error <- ").skip(1);
    causes.any(|cause| cause.lines().next().unwrap().contains("(os error "))
}

/// The app of `test_instance` connected to `url` as user 1, assigned to project 10, task 1.
pub(super) fn connected(dir: &std::path::Path, url: &str) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.client = Some(client(url));
    app.harvest_user_id = Some(1);
    app.assignments = vec![assignment(10, "Alpha", 1)];
    app.recompute_project_options();
    app
}

/// Runs `task` to its end and returns the messages it sent.
pub(super) async fn messages(task: Task<Message>) -> Vec<Message> {
    messages_and_exit(task).await.0
}

/// [`messages`], and whether the task ends the app.
pub(super) async fn messages_and_exit(task: Task<Message>) -> (Vec<Message>, bool) {
    let mut messages = Vec::new();
    let mut exits = false;
    if let Some(mut actions) = iced_runtime::task::into_stream(task) {
        while let Some(action) = actions.next().await {
            match action {
                iced_runtime::Action::Output(message) => messages.push(message),
                iced_runtime::Action::Exit => exits = true,
                _ => {}
            }
        }
    }
    assert_no_stub_crashed();
    (messages, exits)
}

#[tokio::test]
#[should_panic(expected = "the stub crashed at [\"GET /time_entries")]
async fn a_crash_of_the_stub_fails_the_test() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| panic!("the stub does not know this request"));
    let mut app = connected(dir.path(), &url);
    run(&mut app, Message::Vacation(VacationMsg::Refresh)).await;
}

/// Sends `message` and everything that follows from it, until no task is left.
pub(super) async fn run(app: &mut EasyHarvest, message: Message) {
    let mut waiting = vec![message];
    while let Some(message) = waiting.pop() {
        let task = app.update(message);
        waiting.extend(messages(task).await);
    }
}

/// Runs `task` and everything that follows from its messages.
pub(super) async fn finish(app: &mut EasyHarvest, task: Task<Message>) {
    for message in messages(task).await {
        run(app, message).await;
    }
}

/// `answer` as it comes back from Harvest: to the request of `kind` that runs. One must run; a test
/// that only fills a page sends the message as it is.
pub(super) fn answer_to(app: &EasyHarvest, kind: AccountRequest, answer: Message) -> Message {
    let number = app.account_requests.reads.number_of(kind);
    let number = number.unwrap_or_else(|| panic!("no request of the kind {kind:?} runs"));
    Message::Answer(kind, number, Box::new(answer))
}

/// Presses the arrows of the Overtime page until it shows `year`. Each press closes the lists and
/// asks for the entries of the next year.
pub(super) fn show_overtime_of(app: &mut EasyHarvest, year: i32) {
    let step = if year < app.stats.year() {
        StatsMsg::YearPrev
    } else {
        StatsMsg::YearNext
    };
    for _ in 0..app.stats.year().abs_diff(year) {
        drop(app.update(Message::Stats(step.clone())));
    }
    assert_eq!(app.stats.year(), year);
}

/// The vacation that the page shows; `None` while it has none.
pub(super) fn shown_vacation(app: &EasyHarvest) -> Option<VacationSummary> {
    match app.vacation_summary() {
        Load::Loaded(summary) => Some(summary),
        _ => None,
    }
}

/// `entries` are what `who` has booked in `years`, all of them loaded.
pub(super) fn have_booked(
    app: &mut EasyHarvest,
    who: Person,
    years: RangeInclusive<i32>,
    entries: &[TimeEntry],
) {
    let this_year = app.now.date().year();
    let past_years = &mut app.account_requests.past_years;
    let asked = past_years.ask(who, years.clone(), this_year);
    let answer = PastYearsMsg::Loaded(asked, Ok(BookedHours::by_year(entries, years)));
    drop(app.update(Message::PastYears(answer)));
}

/// The answer of today with these bookings of the year on the Overtime page.
pub(super) fn overtime_answer(app: &EasyHarvest, entries: &[TimeEntry]) -> Message {
    let hours = BookedHours::of(entries);
    let booked = YearBookings::new(app.stats.year(), hours, app.now.date());
    Message::Stats(StatsMsg::Loaded(Ok(booked)))
}

/// Harvest answers the request of the Overtime page that runs with these bookings of its year.
pub(super) fn overtime_arrives(app: &mut EasyHarvest, entries: &[TimeEntry]) {
    let answer = overtime_answer(app, entries);
    let answer = answer_to(app, AccountRequest::Overtime, answer);
    drop(app.update(answer));
}

/// Harvest has answered for the card of the member `id` with these bookings of this year.
pub(super) fn card_arrives(app: &mut EasyHarvest, id: i64, entries: &[TimeEntry]) {
    let today = app.now.date();
    let booked = YearBookings::new(today.year(), BookedHours::of(entries), today);
    app.team.stats.entry(id).or_default().booked = Some(booked);
}

/// The figures on the card of the member `id`; `None` while it has none.
pub(super) fn shown_card(app: &EasyHarvest, id: i64) -> Option<MemberFigures> {
    match app.member_figures(id) {
        Load::Loaded(figures) => Some(figures),
        _ => None,
    }
}

/// The figures the Overtime page shows, before they are rounded; `None` while it loads as well.
pub(super) fn shown_year(app: &EasyHarvest) -> Option<YearOverview> {
    match app.overtime() {
        Load::Loaded(figures) => Some(figures),
        _ => None,
    }
}

/// Opens the form for an adjustment of `who` and types the date, the hours and the reason.
pub(super) fn type_adjustment(app: &mut EasyHarvest, who: Person, typed: [&str; 3]) {
    let [date, hours, reason] = typed.map(str::to_owned);
    for msg in [
        AdjustmentMsg::Open,
        AdjustmentMsg::DateChanged(date),
        AdjustmentMsg::HoursChanged(hours),
        AdjustmentMsg::ReasonChanged(reason),
    ] {
        drop(app.update(Message::Adjustment(who, msg)));
    }
}

/// The numbers of the requests of these kinds that run. One that is asked for again has a higher
/// number.
pub(super) fn numbers_of<const N: usize>(
    app: &EasyHarvest,
    kinds: [AccountRequest; N],
) -> [Option<u64>; N] {
    kinds.map(|kind| app.account_requests.reads.number_of(kind))
}

/// The user and the years a request for time entries asks for.
pub(super) fn asked(request: &Request) -> (i64, RangeInclusive<i32>) {
    let value = |name: &str| {
        let mut parts = request.path.split(['?', '&']);
        parts.find_map(|part| part.strip_prefix(name)).unwrap()
    };
    let year = |name| value(name).split('-').next().unwrap().parse().unwrap();
    let years = year("from=")..=year("to=");
    (value("user_id=").parse().unwrap(), years)
}

/// The answer with the entries of each year that `request` asks for.
pub(super) fn by_year(request: &Request, entries: impl FnMut(i32) -> Vec<String>) -> (u16, String) {
    let entries: Vec<_> = asked(request).1.flat_map(entries).collect();
    entry_list(&entries)
}

pub(super) fn entry_msg(msg: EntryMsg) -> Message {
    Message::Entry(Box::new(msg))
}

/// The JSON of an entry of user 1 on project 10 with the note "old note".
pub(super) fn entry_json(id: i64, date: &str, hours: f64, task: i64, running: bool) -> String {
    format!(
        r#"{{"id":{id},"spent_date":"{date}","hours":{hours},"hours_without_timer":null,"rounded_hours":null,"notes":"old note","is_locked":false,"is_running":{running},"is_billed":false,"timer_started_at":null,"project":{{"id":10,"name":"Alpha","code":null}},"task":{{"id":{task},"name":"T"}},"client":{{"id":1,"name":"C"}},"user":{{"id":1,"name":null}},"created_at":"x","updated_at":"x"}}"#
    )
}

/// [`entry_json`] of a stopped entry with an ID that no other has, as in Harvest. For lists whose
/// entries no test names by ID; the IDs start above those that the tests choose.
pub(super) fn booked_json(date: &str, hours: f64, task: i64) -> String {
    static NEXT_ID: AtomicI64 = AtomicI64::new(1_000_000);
    entry_json(
        NEXT_ID.fetch_add(1, Ordering::Relaxed),
        date,
        hours,
        task,
        false,
    )
}

pub(super) fn entry(id: i64, date: &str, hours: f64, task: i64, running: bool) -> TimeEntry {
    serde_json::from_str(&entry_json(id, date, hours, task, running)).unwrap()
}

pub(super) fn assignment(project: i64, name: &str, task: i64) -> ProjectAssignment {
    serde_json::from_str(&format!(
        r#"{{"id":{project},"project":{{"id":{project},"name":"{name}","code":null}},"client":{{"id":1,"name":"C"}},"is_active":true,"task_assignments":[{{"id":{project},"task":{{"id":{task},"name":"T{task}"}},"is_active":true,"billable":false}}]}}"#
    ))
    .unwrap()
}
