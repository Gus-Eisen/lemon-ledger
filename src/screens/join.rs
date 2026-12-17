use chk::{
    Action, ActionItem, Bumper, Context, Display, Flow, Form, FormComplete, FormItem, FormSubmit,
    Icons, Offset, Page, PageType, Review, State, Success, TableItem, Theme,
};
use ramp::prism::air::{Instance, Name};

use crate::{Ledger, LedgerMessage, Prefs, PrefsMessage, Shares};

use super::{Dates, Labels};

/// Ledgers shared with this user. AIR has no accept step: a shared ledger simply arrives on
/// this device. So it's shown as an invitation, outside the Ledger and Partners tabs, until
/// this user joins it. There's no decline: AIR can't refuse or remove a shared instance, and
/// an invitation left alone just stays listed.
pub struct JoinScreen;

impl JoinScreen {
    /// The ledgers held here that invite this user (`Ledger::invites`), newest first.
    pub fn invites(ctx: &mut Context, ledgers: &[Instance<Ledger>]) -> Vec<Instance<Ledger>> {
        let me = ctx.air.me();
        let mut invites = ledgers.iter().filter(|ledger| ledger.pending().invites(me)).cloned()
            .collect::<Vec<_>>();
        invites.sort_by_key(|ledger| std::cmp::Reverse((ledger.pending().created(), ledger.id())));
        invites
    }

    /// Opens `ledger` in the tabs, sending a join record first if `me` hasn't joined it yet.
    pub fn join(mut ledger: Instance<Ledger>, me: Name, mut prefs: Instance<Prefs>) {
        if ledger.pending().invites(me) { ledger.send(LedgerMessage::Join); }
        prefs.send(PrefsMessage::SelectLedger { ledger: ledger.id() });
    }

    /// Pick one of `invites`, see what it is on Review, and join it. With none, a page saying
    /// how invitations arrive, with this user's AirName to give a partner.
    pub fn flow(ctx: &mut Context, theme: &Theme, invites: Vec<Instance<Ledger>>, prefs: Instance<Prefs>) -> Flow {
        let me = ctx.air.me();
        if invites.is_empty() { return Self::none(me); }
        let invites = invites.into_iter().map(|ledger| {
            let labels = Labels::of_ledger(ctx, &ledger.pending());
            (ledger, labels)
        }).collect::<Vec<_>>();
        let options = invites.iter().map(|(ledger, labels)| {
            let state = ledger.pending();
            let about = format!(
                "From {} · {} partners", labels.name(state.creator()), state.partners().len(),
            );
            (state.name().to_string(), about)
        }).collect::<Vec<_>>();
        let options = options.iter().map(|(name, about)| (name.as_str(), about.as_str()))
            .collect();
        let items = vec![FormItem::enumerator("Join a Ledger", options)];

        let picked = {
            let invites = invites.clone();
            move |states: &[State]| match states {
                [State::Enumerator(index)] => invites.get(*index).cloned(),
                _ => None,
            }
        };
        let review = {
            let picked = picked.clone();
            move |states: &Vec<State>| match picked(states) {
                Some((ledger, labels)) => Self::describe(&ledger.pending(), &labels),
                None => vec![Display::instructions("Go back and pick a ledger.")],
            }
        };
        let success = {
            let picked = picked.clone();
            move |states: Vec<State>| match picked(&states) {
                Some((ledger, _)) => {
                    (Icons::Checkmark, format!("You joined {}.", ledger.pending().name()))
                }
                None => (Icons::Error, "Not joined.".to_string()),
            }
        };
        let submit = Box::new(move |_ctx: &mut Context, states: &Vec<State>| {
            if let Some((ledger, _)) = picked(states) { Self::join(ledger, me, prefs.clone()); }
            FormComplete::None
        }) as Box<dyn FormSubmit>;
        let review = Some(Review::new("Review Invitation", review));
        let success = Some(Success::new("Ledger Joined", success));
        Flow::from_form(Form::flow(theme, items, review, success, submit))
    }

    /// What joining `ledger` means: its name, who shared it, each partner's default share and
    /// whether they've joined.
    fn describe(ledger: &Ledger, labels: &Labels) -> Vec<Display> {
        let split = ledger.default_split_on(Dates::today());
        let partners = ledger.partners().into_iter().map(|partner| {
            let state = match ledger.joined(partner) {
                true => "Joined",
                false => "Invited",
            };
            let share = format!("{} · {state}", Shares::percent(split.get(partner)));
            TableItem::new(&labels.you(partner), &share)
        }).collect();
        let rows = vec![
            TableItem::new("Name", ledger.name()),
            TableItem::new("Shared by", &labels.name(ledger.creator())),
            TableItem::new("Receives sales", &labels.you(ledger.sales_received_by())),
            TableItem::new("Created", &Dates::time_label(ledger.created())),
        ];
        vec![
            Display::table("Ledger", rows, None),
            Display::table("Partners", partners, None),
            Display::instructions(
                "Joining opens this ledger with its full history, and shows you as Joined to \
                 your partners. Entries wait for your approval too.",
            ),
        ]
    }

    /// No invitations: how one arrives, with this user's AirName to copy.
    fn none(me: Name) -> Flow {
        let key = me.to_string();
        let copy = ActionItem::new_with_active(Action::copy(&key), "Copy", "Copied", Icons::Copy);
        let items = vec![
            Display::confirmation_message("No invitations yet"),
            Display::instructions(
                "A partner invites you by adding your AirName to their ledger. Their invitation \
                 shows up here on its own; there's no invite code to paste. Your AirName and its \
                 QR code are also on the Profile tab.",
            ),
            Display::cta("My AirName", None, &key, vec![copy]),
        ];
        let page = PageType::display("Join a Ledger", items, None, Bumper::Done, Offset::Center);
        Flow::new(vec![Page::Static(Box::new(page))])
    }
}
