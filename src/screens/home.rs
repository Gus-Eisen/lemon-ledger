use chk::profiles::Profile;
use chk::{
    Action, ActionItem, Context, Display, Flow, FlowBuilder, Form, FormSubmit, FormItem, Icons,
    ListItem, Page, PageType, Root, State, Theme, Watch,
};
use ramp::prism::air::Instance;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use crate::{Amount, Balances, Entry, Ledger, Prefs, Receipt, Status};

use super::{
    ApprovalsScreen, CreateScreen, EntriesScreen, Filter, JoinScreen, Labels, LogKind, LogScreen,
    Nav,
};

/// The Ledger tab: the ledger picked in `Prefs`, or Create ledger when there's none.
pub struct HomeScreen;

impl HomeScreen {
    /// Rebuilds when any ledger changes or arrives, when the pick changes, when a profile is
    /// added (names may change), and when a receipt arrives. It also catches up on receipt
    /// shares for the ledger shown (`Receipt::resend`), once per receipt each launch.
    pub fn root(prefs: Instance<Prefs>) -> Root {
        let watch = (
            Watch::list::<Ledger>(), Watch::contract(prefs), Watch::list::<Profile>(),
            Watch::list::<Receipt>(),
        );
        let resent = Rc::new(RefCell::new(BTreeSet::new()));
        Root::custom(Page::watching(
            watch,
            move |ctx: &mut Context, theme: &Theme, (ledgers, prefs, _, receipts)| {
                let me = ctx.air.me();
                match prefs.pending().pick(me, &ledgers) {
                    Some(ledger) => {
                        Receipt::resend(&ledger, &receipts, me, &mut resent.borrow_mut());
                        Self::home(ctx, theme, ledger, &ledgers, prefs.clone())
                    }
                    None => Self::empty(ctx, &ledgers, prefs.clone()),
                }
            },
        ))
    }

    /// No ledger yet: Create ledger, or Join a ledger when one was shared with this user.
    fn empty(ctx: &mut Context, ledgers: &[Instance<Ledger>], prefs: Instance<Prefs>) -> PageType {
        let invites = JoinScreen::invites(ctx, ledgers);
        let create = {
            let prefs = prefs.clone();
            move |ctx: &mut Context, theme: &Theme| CreateScreen::flow(ctx, theme, prefs.clone())
        };
        let join = move |ctx: &mut Context, theme: &Theme| {
            JoinScreen::flow(ctx, theme, invites.clone(), prefs.clone())
        };
        let items = vec![
            Display::confirmation_message("No ledger yet"),
            Display::instructions(
                "Create a ledger to log sales, expenses and payouts with your partners, or join \
                 one a partner shared with you.",
            ),
        ];
        let create = Some(("Create Ledger".to_string(), Box::new(create) as Box<dyn FlowBuilder>));
        let join = Some(("Join a Ledger".to_string(), Box::new(join) as Box<dyn FlowBuilder>));
        PageType::root("Lemon Ledger", vec![], items, None, create, join)
    }

    /// Balances, the approval counts, recent entries and the other actions. Bumpers: Log sale
    /// and Log expense.
    fn home(ctx: &mut Context, theme: &Theme, ledger: Instance<Ledger>, ledgers: &[Instance<Ledger>], prefs: Instance<Prefs>) -> PageType {
        let state = ledger.pending().clone();
        let (me, labels) = (ctx.air.me(), Labels::of_ledger(ctx, &state));
        let entries = Entry::all(&state);
        let balances = Balances::new(&state, &entries);
        let balance = Self::balances(&state, &labels, &balances);

        let waiting = entries.iter().filter(|entry| entry.waiting_on(&state, me))
            .collect::<Vec<_>>();
        let total = waiting.iter().map(|entry| u128::from(entry.current().record().amount.cents()))
            .sum::<u128>();
        let waiting = match waiting.len() {
            0 => "Nothing".to_string(),
            count => format!("{} · {}", Self::count(count), Amount::dollars(total)),
        };
        let others = entries.iter().filter(|entry| entry.waiting_on_others(&state, me)).count();
        let disputed = entries.iter().filter(|entry| entry.status() == Status::Disputed).count();
        let approvals = vec![
            ListItem::plain(
                "Waiting for your approval", &waiting, None,
                Some(ApprovalsScreen::flow(ledger.clone())),
            ),
            ListItem::plain(
                "Waiting on others", &Self::count(others), None,
                Some(EntriesScreen::flow(ledger.clone(), Filter::WaitingOnOthers)),
            ),
            ListItem::plain(
                "Disputed", &Self::count(disputed), None,
                Some(EntriesScreen::flow(ledger.clone(), Filter::Disputed)),
            ),
        ];
        let recent = entries.iter().take(5).map(|entry| EntriesScreen::row(&ledger, entry))
            .collect::<Vec<_>>();
        let recent = match recent.is_empty() {
            true => Display::instructions("No entries yet. Log a sale or an expense to start."),
            false => Display::list(Some("Recent entries"), recent, None),
        };

        let invites = JoinScreen::invites(ctx, ledgers);
        let invitations = (!invites.is_empty()).then(|| {
            let count = match invites.len() {
                1 => "1 waiting".to_string(),
                count => format!("{count} waiting"),
            };
            let join = JoinScreen::flow(ctx, theme, invites.clone(), prefs.clone());
            let row = ListItem::plain("Ledger invitations", &count, None, Some(join));
            Display::list(None, vec![row], None)
        });
        let actions = Self::actions(ctx, &ledger, ledgers, &prefs);
        let items = [
            balance,
            invitations.into_iter().collect(),
            vec![Display::list(Some("Approvals"), approvals, None), recent, actions],
        ].into_iter().flatten().collect();
        let log = |kind: LogKind| {
            let ledger = ledger.clone();
            let log = move |ctx: &mut Context, theme: &Theme| {
                LogScreen::entry(ctx, theme, ledger.clone(), kind)
            };
            Box::new(log) as Box<dyn FlowBuilder>
        };
        let sale = Some(("Log Sale".to_string(), log(LogKind::Sale)));
        let expense = Some(("Log Expense".to_string(), log(LogKind::Expense)));
        PageType::root(state.name(), vec![], items, None, sale, expense)
    }

    /// With two partners, one headline such as "Partner A owes Gus $20.00". With more, a row
    /// for each other partner from this user's side.
    fn balances(ledger: &Ledger, labels: &Labels, balances: &Balances) -> Vec<Display> {
        let me = labels.me();
        if !ledger.is_partner(me) {
            return vec![Display::instructions("You aren't a partner on this ledger.")];
        }
        let others = ledger.partners().into_iter().filter(|partner| *partner != me)
            .collect::<Vec<_>>();
        if let [other] = others.as_slice() {
            let owed = balances.owed(*other, me);
            let amount = Amount::dollars(owed.unsigned_abs());
            let (me, other) = (labels.name(me), labels.name(*other));
            let headline = match owed {
                0 => "Settled".to_string(),
                owed if owed > 0 => format!("{other} owes {me} {amount}"),
                _ => format!("{me} owes {other} {amount}"),
            };
            return vec![Display::confirmation_message(&headline)];
        }
        let rows = others.into_iter().map(|other| {
            let owed = balances.owed(other, me);
            let amount = Amount::dollars(owed.unsigned_abs());
            let line = match owed {
                0 => "Settled".to_string(),
                owed if owed > 0 => format!("Owes you {amount}"),
                _ => format!("You owe {amount}"),
            };
            ListItem::plain(&labels.name(other), &line, None, None)
        }).collect();
        vec![Display::list(Some("Balances"), rows, None)]
    }

    /// Log payout, All entries, New ledger, and Switch ledger when this user holds more than
    /// one ledger, counting invitations.
    fn actions(ctx: &mut Context, ledger: &Instance<Ledger>, ledgers: &[Instance<Ledger>], prefs: &Instance<Prefs>) -> Display {
        let payout = {
            let ledger = ledger.clone();
            Action::custom(move |ctx: &mut Context, theme: &Theme| {
                LogScreen::payout(ctx, theme, ledger.clone()).build(ctx, theme)(ctx, theme)
            })
        };
        let all = Action::flow(EntriesScreen::flow(ledger.clone(), Filter::All));
        let create = {
            let prefs = prefs.clone();
            Action::custom(move |ctx: &mut Context, theme: &Theme| {
                CreateScreen::flow(ctx, theme, prefs.clone()).build(ctx, theme)(ctx, theme)
            })
        };
        let me = ctx.air.me();
        let shown = ledgers.iter()
            .filter(|other| other.pending().open_to(me) || other.pending().invites(me))
            .cloned().collect::<Vec<_>>();
        let switch = (shown.len() > 1).then(|| {
            let (ledger, prefs) = (ledger.clone(), prefs.clone());
            Action::custom(move |ctx: &mut Context, theme: &Theme| {
                let form = Self::switch(ctx, theme, &ledger, shown.clone(), prefs.clone());
                Flow::from_form(form).build(ctx, theme)(ctx, theme)
            })
        });
        // The pinned icon set has no list icon; Forward reads as "see all" rather than search.
        let mut actions = vec![
            ActionItem::new(payout, "Log payout", Icons::Send),
            ActionItem::new(all, "All entries", Icons::Forward),
            ActionItem::new(create, "New ledger", Icons::Add),
        ];
        let switch = switch.map(|switch| ActionItem::new(switch, "Switch ledger", Icons::Wallet));
        actions.extend(switch);
        Display::actions(actions, false)
    }

    /// Picks which ledger the Ledger and Partners tabs show. chk always selects the first
    /// option, so the one showing now comes first. An invitation is marked as one, and picking
    /// it joins it (`JoinScreen::join`).
    fn switch(ctx: &mut Context, theme: &Theme, current: &Instance<Ledger>, ledgers: Vec<Instance<Ledger>>, prefs: Instance<Prefs>) -> Form {
        let me = ctx.air.me();
        let mut ledgers = ledgers;
        ledgers.sort_by_key(|ledger| ledger.id() != current.id());
        let options = ledgers.iter().map(|ledger| {
            let state = ledger.pending();
            let partners = format!("{} partners", state.partners().len());
            let about = match state.invites(me) {
                true => format!("Invitation · {partners} · picking it joins"),
                false => partners,
            };
            (state.name().to_string(), about)
        }).collect::<Vec<_>>();
        let options = options.iter().map(|(name, about)| (name.as_str(), about.as_str()))
            .collect();
        let submit = Box::new(move |_ctx: &mut Context, states: &Vec<State>| {
            let [State::Enumerator(index)] = states.as_slice() else { return Nav::back() };
            if let Some(ledger) = ledgers.get(*index) {
                JoinScreen::join(ledger.clone(), me, prefs.clone());
            }
            Nav::back()
        }) as Box<dyn FormSubmit>;
        Form::flow(theme, vec![FormItem::enumerator("Switch Ledger", options)], None, None, submit)
    }

    /// "1 entry", "3 entries", or "None".
    fn count(count: usize) -> String {
        match count {
            0 => "None".to_string(),
            1 => "1 entry".to_string(),
            count => format!("{count} entries"),
        }
    }
}
