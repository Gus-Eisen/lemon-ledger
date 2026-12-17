use chk::profiles::Profile;
use chk::{
    Action, ActionItem, Bumper, Context, Display, Flow, Form, FormItem, FormSubmit, FormValidState,
    Icons, ListItem, Offset, Page, PageType, Root, State, TableItem, Theme, Watch,
};
use ramp::prism::air::{Instance, Name};

use crate::{Ledger, LedgerMessage, Prefs, Shares};

use super::{Dates, Labels, Nav};

/// The Partners tab: the picked ledger's partners, their default shares and display names.
pub struct PartnersScreen;

impl PartnersScreen {
    pub fn root(prefs: Instance<Prefs>) -> Root {
        let watch = (Watch::list::<Ledger>(), Watch::contract(prefs), Watch::list::<Profile>());
        Root::custom(Page::watching(
            watch,
            |ctx: &mut Context, _theme: &Theme, (ledgers, prefs, _)| {
                let Some(ledger) = prefs.pending().pick(&ledgers) else {
                    let items = vec![Display::instructions("Create a ledger to see its partners.")];
                    return PageType::root("Partners", vec![], items, None, None, None);
                };
                let state = ledger.pending().clone();
                let labels = Labels::of_ledger(ctx, &state);
                let split = state.default_split_on(Dates::today());
                let rows = state.partners().into_iter().map(|partner| {
                    let share = format!("{} share", Shares::percent(split.get(partner)));
                    let subtitle = match partner == state.creator() {
                        true => format!("{share} · created the ledger"),
                        false => share,
                    };
                    let detail = Self::detail(ledger.clone(), partner);
                    ListItem::plain(&labels.you(partner), &subtitle, None, Some(detail))
                }).collect();
                let items = vec![Display::list(Some(state.name()), rows, None)];
                PageType::root("Partners", vec![], items, None, None, None)
            },
        ))
    }

    /// One partner: the name shown for them, their share, their ledger display name and
    /// AirName, with Set display name.
    fn detail(ledger: Instance<Ledger>, member: Name) -> Flow {
        Flow::new(vec![Page::watching(
            (Watch::contract(ledger), Watch::list::<Profile>()),
            move |ctx: &mut Context, _theme: &Theme, (ledger, _)| {
                let state = ledger.pending().clone();
                let labels = Labels::of_ledger(ctx, &state);
                let share = state.default_split_on(Dates::today()).get(member);
                let display = state.display_name(member).unwrap_or("Not set").to_string();
                let rows = vec![
                    TableItem::new("Name", &labels.you(member)),
                    TableItem::new("Default share", &Shares::percent(share)),
                    TableItem::new("Ledger display name", &display),
                ];
                let current = state.display_name(member).unwrap_or("").to_string();
                let renaming = ledger.clone();
                let rename = Action::custom(move |ctx: &mut Context, theme: &Theme| {
                    let form = Self::rename(theme, renaming.clone(), member, &current);
                    Flow::from_form(form).build(ctx, theme)(ctx, theme)
                });
                let actions = vec![ActionItem::new(rename, "Set display name", Icons::Edit)];
                let key = member.to_string();
                let copy =
                    ActionItem::new_with_active(Action::copy(&key), "Copy", "Copied", Icons::Copy);
                let items = vec![
                    Display::table("Partner", rows, Some(actions)),
                    Display::cta("AirName", None, &key, vec![copy]),
                    Display::instructions(
                        "Every partner sees the display name. A name from your contacts shows \
                         first when you have one.",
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
