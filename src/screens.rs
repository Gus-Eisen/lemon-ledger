use chk::profiles::Profile;
use chk::{
    Bumper, Context, Display, Flow, FormComplete, FormItem, FormValidState, NumberVariant, Offset,
    Page, PageType, State, Theme,
};
use chrono::{DateTime, Datelike, Local, NaiveDate};
use ramp::prism::air::Name;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::{Ledger, Shares};

mod approvals;
pub use approvals::ApprovalsScreen;
mod create;
pub use create::CreateScreen;
mod detail;
pub use detail::DetailScreen;
mod entries;
pub use entries::{EntriesScreen, Filter};
mod home;
pub use home::HomeScreen;
mod log;
pub use log::{LogKind, LogScreen};
mod join;
pub use join::JoinScreen;
mod members;
pub use members::MembersScreen;
mod partners;
pub use partners::PartnersScreen;
mod profile;
pub use profile::ProfileScreen;
mod receipt;
pub use receipt::{ReceiptPick, ReceiptScreen};

/// The names to show for people, read once per page build: review and success pages get no
/// `Context` to look them up.
#[derive(Debug, Clone)]
pub struct Labels {
    me: Name,
    names: BTreeMap<Name, String>,
}

impl Labels {
    /// Each of `names` by the ledger's display name for them when one is set, else their CHK
    /// profile's username if this device has one, else a short form of their AirName.
    pub fn new(ctx: &mut Context, names: &[Name], ledger: Option<&Ledger>) -> Labels {
        let me = ctx.air.me();
        let names = names.iter().map(|name| {
            let display = ledger.and_then(|ledger| ledger.display_name(*name)).map(str::to_string);
            let label = display.or_else(|| {
                let profile = match *name == me {
                    true => Some(Profile::me(ctx)),
                    false => Profile::try_from_name(ctx, *name),
                };
                profile.map(|profile| profile.pending().username.clone())
            });
            (*name, label.unwrap_or_else(|| Labels::short(*name)))
        }).collect();
        Labels { me, names }
    }

    /// Every partner of `ledger`.
    pub fn of_ledger(ctx: &mut Context, ledger: &Ledger) -> Labels {
        Labels::new(ctx, &ledger.partners(), Some(ledger))
    }

    pub fn me(&self) -> Name { self.me }

    pub fn name(&self, name: Name) -> String {
        self.names.get(&name).cloned().unwrap_or_else(|| Labels::short(name))
    }

    /// `name`, marked "(you)" for this user.
    pub fn you(&self, name: Name) -> String {
        match name == self.me {
            true => format!("{} (you)", self.name(name)),
            false => self.name(name),
        }
    }

    /// The start and end of an AirName, as chk's `Profile::name` shows it.
    pub fn short(name: Name) -> String {
        let key = name.to_string().chars().collect::<Vec<_>>();
        let head = key.iter().take(17).collect::<String>();
        let tail = key.iter().skip(key.len().saturating_sub(4)).collect::<String>();
        format!("{head}...{tail}")
    }
}

/// Moving between flows.
pub struct Nav;

impl Nav {
    /// Ends the current flow and shows the page under it.
    pub fn back() -> FormComplete { FormComplete::Return(Box::new(|_: &mut Context, _: &Theme| {})) }

    /// Ends the current flow, then opens the flow `open` makes in its place.
    pub fn replace(mut open: impl FnMut(&mut Context, &Theme) -> Flow + Clone + 'static) -> FormComplete {
        FormComplete::Return(Box::new(move |ctx: &mut Context, theme: &Theme| {
            open(ctx, theme).build(ctx, theme)(ctx, theme)
        }))
    }

    /// One page of `lines` with a Done button.
    pub fn notice(title: &str, lines: &[&str]) -> Flow {
        let items = lines.iter().map(|line| Display::instructions(line)).collect();
        let page = PageType::display(title, items, None, Bumper::Done, Offset::Center);
        Flow::new(vec![Page::Static(Box::new(page))])
    }
}

/// Dates as the forms read them and the pages show them, in the device's time zone.
pub struct Dates;

impl Dates {
    pub fn today() -> NaiveDate { Local::now().date_naive() }

    /// chk's date input gives "DD-MM", or "" until all four digits are typed. Blank is today;
    /// otherwise it's the latest such date on or before today, since entries record what has
    /// already happened.
    pub fn entry_date(input: &str) -> Option<NaiveDate> {
        let (input, today) = (input.trim(), Dates::today());
        if input.is_empty() { return Some(today); }
        [today.year(), today.year() - 1].into_iter()
            .filter_map(|year| {
                NaiveDate::parse_from_str(&format!("{input}-{year}"), "%d-%m-%Y").ok()
            })
            .find(|date| *date <= today)
    }

    /// The Date step: blank means today.
    pub fn step() -> FormItem {
        FormItem::number("Date", NumberVariant::Date, |_ctx: &mut Context, input: String| {
            match Dates::entry_date(&input) {
                Some(date) if input.is_empty() => {
                    let today = format!("Today, {}. Or type a day and month.", Dates::label(date));
                    FormValidState::ValidWithData(today)
                }
                Some(date) => FormValidState::ValidWithData(Dates::label(date)),
                None => FormValidState::InvalidWithData("Not a valid date.".into()),
            }
        })
    }

    /// A partner's join date: blank is today; otherwise the earliest such date on or after
    /// today, so joining never makes entries that are already approved wait again.
    pub fn join_date(input: &str) -> Option<NaiveDate> {
        let (input, today) = (input.trim(), Dates::today());
        if input.is_empty() { return Some(today); }
        [today.year(), today.year() + 1].into_iter()
            .filter_map(|year| {
                NaiveDate::parse_from_str(&format!("{input}-{year}"), "%d-%m-%Y").ok()
            })
            .find(|date| *date >= today)
    }

    /// The Joins On step of Add partner: blank means today.
    pub fn join_step() -> FormItem {
        FormItem::number("Joins On", NumberVariant::Date, |_ctx: &mut Context, input: String| {
            match Dates::join_date(&input) {
                Some(date) if input.is_empty() => {
                    let date = Dates::label(date);
                    FormValidState::ValidWithData(format!("Today, {date}. Or type a later date."))
                }
                Some(date) => FormValidState::ValidWithData(Dates::label(date)),
                None => FormValidState::InvalidWithData("Not a valid date.".into()),
            }
        })
    }

    /// "Wed 16 Dec 2026".
    pub fn label(date: NaiveDate) -> String { date.format("%a %-d %b %Y").to_string() }

    /// An AIR timestamp (nanoseconds) as "16 Dec 2026, 3:04 PM".
    pub fn time_label(timestamp: u64) -> String {
        let nanos = i64::try_from(timestamp).unwrap_or(i64::MAX);
        let time = DateTime::from_timestamp_nanos(nanos).with_timezone(&Local);
        time.format("%-d %b %Y, %-I:%M %p").to_string()
    }
}

/// A percentage step for each partner in `asked`, with `rest` getting what's left: Create
/// ledger's shares, Add partner's and a custom split use them.
pub struct ShareSteps;

impl ShareSteps {
    /// A partner's step title, "<name> (%)". chk draws a step's title on one line, so a long
    /// name is cut to 14 characters and "…" to fit an iPhone's width: at most 19 characters.
    fn partner_title(name: &str) -> String {
        match name.chars().count() > 15 {
            true => format!("{}… (%)", name.chars().take(14).collect::<String>()),
            false => format!("{name} (%)"),
        }
    }

    /// chk only shows each validator its own step, so the steps share their answers here to
    /// say what's left for `rest`: "Partner A gets 20%." or, when `paying` (an expense's
    /// shares), "Partner A pays 20%.".
    pub fn items(labels: &Labels, asked: &[Name], rest: Name, paying: bool) -> Vec<FormItem> {
        let answers = Rc::new(RefCell::new(vec![0u16; asked.len()]));
        let rest = match (rest == labels.me(), paying) {
            (true, false) => "You get".to_string(),
            (true, true) => "You pay".to_string(),
            (false, false) => format!("{} gets", labels.name(rest)),
            (false, true) => format!("{} pays", labels.name(rest)),
        };
        asked.iter().enumerate().map(|(index, name)| {
            let title = match *name == labels.me() {
                true => "Your Share (%)".to_string(),
                false => Self::partner_title(&labels.name(*name)),
            };
            let (answers, rest) = (answers.clone(), rest.clone());
            let check = move |_ctx: &mut Context, input: String| {
                let Some(points) = Shares::parse_percent(&input) else {
                    let error = "Enter a percentage from 0 to 100.";
                    return FormValidState::InvalidWithData(error.into());
                };
                let mut answers = answers.borrow_mut();
                if let Some(answer) = answers.get_mut(index) { *answer = points; }
                let total = answers.iter().map(|answer| u32::from(*answer)).sum::<u32>();
                match 10_000u32.checked_sub(total).and_then(|left| u16::try_from(left).ok()) {
                    Some(left) => {
                        FormValidState::ValidWithData(format!("{rest} {}.", Shares::percent(left)))
                    }
                    None => {
                        FormValidState::InvalidWithData("That's more than 100% in total.".into())
                    }
                }
            };
            FormItem::number(&title, NumberVariant::Number, check)
        }).collect()
    }

    /// The shares from the first `asked.len()` of `states`, with `rest` first getting what's
    /// left. `None` if one isn't a percentage or they add up to more than 100%.
    pub fn shares(states: &[State], asked: &[Name], rest: Name) -> Option<Shares> {
        let points = asked.iter().zip(states)
            .map(|(name, state)| match state {
                State::Number(input) => Shares::parse_percent(input).map(|points| (*name, points)),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        if points.len() != asked.len() { return None; }
        let total = points.iter().map(|(_, points)| u32::from(*points)).sum::<u32>();
        let left = u16::try_from(10_000u32.checked_sub(total)?).ok()?;
        Some(Shares::new([(rest, left)].into_iter().chain(points).collect()))
    }
}
