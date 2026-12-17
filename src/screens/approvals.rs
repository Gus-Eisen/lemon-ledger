use chk::profiles::Profile;
use chk::{Action, Bumper, Context, Display, Flow, Offset, Page, PageType, Theme, Watch};
use ramp::prism::air::Instance;

use crate::{Amount, Decision, Entry, EntryId, Ledger, LedgerMessage, Verdict, VersionId};

use super::{EntriesScreen, Nav};

/// The versions waiting on this user, with Approve all.
pub struct ApprovalsScreen;

impl ApprovalsScreen {
    pub fn flow(ledger: Instance<Ledger>) -> Flow {
        Flow::new(vec![Page::watching(
            (Watch::contract(ledger), Watch::list::<Profile>()),
            |ctx: &mut Context, _theme: &Theme, (ledger, _)| {
                let state = ledger.pending().clone();
                let me = ctx.air.me();
                let entries = Entry::all(&state);
                let waiting = entries.iter().filter(|entry| entry.waiting_on(&state, me))
                    .collect::<Vec<_>>();
                if waiting.is_empty() {
                    let items = vec![Display::instructions("Nothing is waiting for your approval.")];
                    let offset = Offset::Center;
                    return PageType::display("Waiting for You", items, None, Bumper::None, offset);
                }
                let rows = waiting.iter().map(|entry| EntriesScreen::row(&ledger, entry)).collect();
                let picks = waiting.iter()
                    .map(|entry| (entry.id(), entry.current().record().version))
                    .collect::<Vec<_>>();
                let total = waiting.iter()
                    .map(|entry| u128::from(entry.current().record().amount.cents()))
                    .sum::<u128>();
                let confirm = Action::flow(Self::confirm(ledger.clone(), picks, total));
                let bumper = Bumper::custom("Approve All", confirm);
                let items = vec![Display::list(None, rows, None)];
                PageType::display("Waiting for You", items, None, bumper, Offset::Start)
            },
        )])
    }

    /// Asks first, with the count and total. Approve all approves each of `picks` that's still
    /// the current version and still waiting on this user, then closes this page.
    fn confirm(ledger: Instance<Ledger>, picks: Vec<(EntryId, VersionId)>, total: u128) -> Flow {
        let count = picks.len();
        let approve = Action::custom(move |ctx: &mut Context, theme: &Theme| {
            let me = ctx.air.me();
            let state = ledger.pending().clone();
            let mut sending = ledger.clone();
            for (entry, version) in picks.iter().copied() {
                let waiting = Entry::find(&state, entry).is_some_and(|found| {
                    found.waiting_on(&state, me) && found.current().record().version == version
                });
                if waiting {
                    let decision = Decision { entry, version, verdict: Verdict::Approve };
                    sending.send(LedgerMessage::Decide(decision));
                }
            }
            Nav::back().run(ctx, theme);
        });
        let entries = if count == 1 { "entry" } else { "entries" };
        let items = vec![
            Display::confirmation_message(&format!("Approve {count} {entries}?")),
            Display::instructions(&format!("They add up to {}.", Amount::dollars(total))),
        ];
        let bumper = Bumper::double("Approve All", approve, "Cancel", Action::None);
        let page = PageType::display("Approve All", items, None, bumper, Offset::Center);
        Flow::new(vec![Page::Static(Box::new(page))])
    }
}
