use chk::profiles::Profile;
use chk::{
    Action, ActionItem, Bumper, Context, Display, Flow, FlowBuilder, Form, FormItem, FormSubmit,
    FormValidState, Icons, ListItem, Offset, Page, PageType, Root, State, TableItem, Theme, Watch,
};
use ramp::prism::air::{Instance, Name};

use crate::{Ledger, LedgerMessage, Prefs, Receipt, Shares, Status};

use super::{Dates, Labels, MembersScreen, Nav};

/// The Partners tab: the picked ledger's partners, their default shares, whether each has
/// joined, and partners proposed but not yet approved. Add Partner proposes a new one.
pub struct PartnersScreen;

impl PartnersScreen {
    pub fn root(prefs: Instance<Prefs>) -> Root {
        let watch = (Watch::list::<Ledger>(), Watch::contract(prefs), Watch::list::<Profile>());
        Root::custom(Page::watching(
            watch,
            |ctx: &mut Context, _theme: &Theme, (ledgers, prefs, _)| {
                let me = ctx.air.me();
                let Some(ledger) = prefs.pending().pick(me, &ledgers) else {
                    let items = vec![Display::instructions(
                        "Create or join a ledger to see its partners.",
                    )];
                    return PageType::root("Partners", vec![], items, None, None, None);
                };
                let state = ledger.pending().clone();
                let labels = Labels::of_ledger(ctx, &state);
                let split = state.default_split_on(Dates::today());
                let rows = state.partners().into_iter().map(|partner| {
                    let share = format!("{} share", Shares::percent(split.get(partner)));
                    let subtitle = match (partner == state.creator(), state.joined(partner)) {
                        (true, _) => format!("{share} · created the ledger"),
                        (false, true) => format!("{share} · Joined"),
                        (false, false) => format!("{share} · Invited"),
                    };
                    let detail = Self::detail(ledger.clone(), partner);
                    ListItem::plain(&labels.you(partner), &subtitle, None, Some(detail))
                }).collect();
                let proposals = MembersScreen::rows(&ledger, &state, &labels);
                let open = state.changes().iter()
                    .any(|change| change.adds().is_some() && change.status() == Status::Pending);
                let full = state.partners().len() >= 6;
                let note = match (full, open) {
                    (true, _) => Some("A ledger holds at most 6 partners."),
                    (false, true) => {
                        Some("Another partner can be proposed once this one is decided.")
                    }
                    (false, false) => None,
                };
                let items = [
                    Some(Display::list(Some(state.name()), rows, None)),
                    (!proposals.is_empty())
                        .then(|| Display::list(Some("Proposed partners"), proposals, None)),
                    note.map(Display::instructions),
                ].into_iter().flatten().collect();
                let add = (!full && !open && state.is_partner(me)).then(|| {
                    let add = move |ctx: &mut Context, theme: &Theme| {
                        MembersScreen::propose(ctx, theme, ledger.clone())
                    };
                    ("Add Partner".to_string(), Box::new(add) as Box<dyn FlowBuilder>)
                });
                PageType::root("Partners", vec![], items, None, add, None)
            },
        ))
    }

    /// One partner: the name shown for them, their share, whether they've joined, their ledger
    /// display name and AirName, with Set display name, and Invite partner while they're still
    /// Invited.
    fn detail(ledger: Instance<Ledger>, member: Name) -> Flow {
        Flow::new(vec![Page::watching(
            (Watch::contract(ledger), Watch::list::<Profile>()),
            move |ctx: &mut Context, _theme: &Theme, (ledger, _)| {
                let state = ledger.pending().clone();
                let me = ctx.air.me();
                let labels = Labels::of_ledger(ctx, &state);
                let share = state.default_split_on(Dates::today()).get(member);
                let display = state.display_name(member).unwrap_or("Not set").to_string();
                let joined = match state.joined(member) {
                    true => "Joined",
                    false => "Invited, hasn't opened the ledger yet",
                };
                let mut rows = vec![
                    TableItem::new("Name", &labels.you(member)),
                    TableItem::new("Default share", &Shares::percent(share)),
                    TableItem::new("Status", joined),
                    TableItem::new("Ledger display name", &display),
                ];
                if let Some(since) = state.partner_since(member) {
                    rows.push(TableItem::new("Partner since", &Dates::label(since)));
                }
                let current = state.display_name(member).unwrap_or("").to_string();
                let renaming = ledger.clone();
                let rename = Action::custom(move |ctx: &mut Context, theme: &Theme| {
                    let form = Self::rename(theme, renaming.clone(), member, &current);
                    Flow::from_form(form).build(ctx, theme)(ctx, theme)
                });
                let mut actions = vec![ActionItem::new(rename, "Set display name", Icons::Edit)];
                // Sharing again is harmless: AIR ignores an instance the receiver already holds.
                // The receipts are separate instances, so they're shared too.
                if !state.joined(member) && member != me && state.is_partner(me) {
                    let inviting = ledger.clone();
                    let invite = Action::custom(move |ctx: &mut Context, _theme: &Theme| {
                        inviting.share(member);
                        Receipt::share_all(ctx, inviting.id(), member);
                    });
                    actions.push(ActionItem::new_with_active(
                        invite, "Invite partner", "Invitation sent", Icons::Send,
                    ));
                }
                let key = member.to_string();
                let copy =
                    ActionItem::new_with_active(Action::copy(&key), "Copy", "Copied", Icons::Copy);
                let items = vec![
                    Display::table("Partner", rows, Some(actions)),
                    Display::cta("AirName", None, &key, vec![copy]),
                    Display::instructions(
                        "The display name is saved in the ledger and shown to every partner in \
                         place of the auto-generated profile name.",
                    ),
                ];
                PageType::display(&labels.name(member), items, None, Bumper::None, Offset::Start)
            },
        )])
    }

    /// Starts with the current display name. Saving it unchanged sends nothing; saving it blank
    /// clears it.
    fn rename(theme: &Theme, mut ledger: Instance<Ledger>, member: Name, current: &str) -> Form {
        let current = current.to_string();
        let input = FormItem::text_with_preset(
            "Display Name", &current, None,
            |_ctx: &mut Context, _value: String| FormValidState::Valid,
        );
        let submit = Box::new(move |_ctx: &mut Context, states: &Vec<State>| {
            let [State::Text(name)] = states.as_slice() else { return Nav::back() };
            let display_name = name.trim().to_string();
            if display_name != current {
                ledger.send(LedgerMessage::SetMemberName { member, display_name });
            }
            Nav::back()
        }) as Box<dyn FormSubmit>;
        Form::flow(theme, vec![input], None, None, submit)
    }
}
