use chk::profiles::Profile;
use chk::{Bumper, Context, Display, Flow, ListItem, Offset, Page, PageType, Theme, Watch};
use ramp::prism::air::{Instance, Name};

use crate::{Entry, Ledger, Status, VersionId};

use super::{Dates, DetailScreen};

/// Which entries a list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    WaitingOnOthers,
    Disputed,
}

impl Filter {
    fn title(self) -> &'static str {
        match self {
            Filter::All => "All Entries",
            Filter::WaitingOnOthers => "Waiting on Others",
            Filter::Disputed => "Disputed",
        }
    }

    fn empty(self) -> &'static str {
        match self {
            Filter::All => "No entries yet.",
            Filter::WaitingOnOthers => "Nothing is waiting on other partners.",
            Filter::Disputed => "No disputed entries.",
        }
    }

    fn keeps(self, entry: &Entry, ledger: &Ledger, me: Name) -> bool {
        match self {
            Filter::All => true,
            Filter::WaitingOnOthers => entry.waiting_on_others(ledger, me),
            Filter::Disputed => entry.status() == Status::Disputed,
        }
    }
}

/// A list of entries, newest date first.
pub struct EntriesScreen;

impl EntriesScreen {
    pub fn flow(ledger: Instance<Ledger>, filter: Filter) -> Flow {
        Flow::new(vec![Page::watching(
            (Watch::contract(ledger), Watch::list::<Profile>()),
            move |ctx: &mut Context, _theme: &Theme, (ledger, _)| {
                let state = ledger.pending().clone();
                let me = ctx.air.me();
                let rows = Entry::all(&state).iter()
                    .filter(|entry| filter.keeps(entry, &state, me))
                    .map(|entry| Self::row(&ledger, entry))
                    .collect::<Vec<_>>();
                let (items, offset) = match rows.is_empty() {
                    true => (vec![Display::instructions(filter.empty())], Offset::Center),
                    false => (vec![Display::list(None, rows, None)], Offset::Start),
                };
                PageType::display(filter.title(), items, None, Bumper::None, offset)
            },
        )])
    }

    /// "Sale · $100.00" over its date and status, and "Not synced" while AIR hasn't stored
    /// its current version. It opens the entry's detail page.
    pub fn row(ledger: &Instance<Ledger>, entry: &Entry) -> ListItem {
        let version = entry.current().record();
        let title = format!("{} · {}", version.kind.label(), version.amount.label());
        let status = match entry.edited() {
            true => "Edited, awaiting approval",
            false => entry.status().label(),
        };
        let subtitle = match Self::synced(ledger, version.version) {
            true => format!("{} · {status}", Dates::label(version.date)),
            false => format!("{} · {status} · Not synced", Dates::label(version.date)),
        };
        let detail = DetailScreen::flow(ledger.clone(), entry.id());
        ListItem::plain(&title, &subtitle, None, Some(detail))
    }

    /// Whether AIR has stored `version`: its confirmed state holds it. Until then it's only
    /// saved on this device and the other partners can't see it.
    pub fn synced(ledger: &Instance<Ledger>, version: VersionId) -> bool {
        ledger.confirmed().is_some_and(|confirmed| confirmed.holds(version))
    }
}
