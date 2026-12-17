use chk::profiles::Profile;
use chk::{
    Action, Context, Display, Flow, Form, FormAction, FormComplete, FormItem, FormSubmit,
    FormValidState, Icons, ListItem, Review, State, Success, TableItem, Theme,
};
use ramp::prism::air::{Instance, Name};

use crate::{Ledger, PrefsMessage, Prefs, Shares};

use super::{Labels, Nav, ShareSteps};

/// Create ledger, in two parts because chk's form steps are fixed when the form is built:
/// the name and partners first, then a share step for each partner picked.
pub struct CreateScreen;

impl CreateScreen {
    /// The name, then the partners: people this device knows, or a new contact by pasting or
    /// scanning their AirName. With 1 to 5 picked, it opens the shares part in its place.
    pub fn flow(ctx: &mut Context, theme: &Theme, prefs: Instance<Prefs>) -> Flow {
        let me = ctx.air.me();
        let mut known = ctx.air.instances::<Profile>().list().into_values()
            .filter_map(|profile| {
                let profile = profile.pending();
                let name = profile.name.filter(|name| *name != me)?;
                Some((name, profile.avatar.clone(), profile.username.clone(), profile.name()))
            })
            .collect::<Vec<_>>();
        known.sort_by_key(|(name, ..)| *name);
        known.dedup_by_key(|(name, ..)| *name);
        let items = known.into_iter().map(|(name, avatar, username, key)| {
            (ListItem::avatar(avatar, &username, &key, None, None), name)
        }).collect();
        let new_contact = Action::flow(Flow::from_form(Self::new_contact(theme, me)));
        let new_contact = FormAction::Custom("New contact".into(), None, Icons::Add, new_contact);
        let inputs = vec![
            FormItem::text(
                "Ledger Name", "Ledger name", None,
                |_ctx: &mut Context, name: String| match name.trim().is_empty() {
                    true => FormValidState::Invalid,
                    false => FormValidState::Valid,
                },
            ),
            FormItem::search("Partners", "people", items, Some(vec![new_contact])),
        ];
        let submit = Box::new(move |_ctx: &mut Context, states: &Vec<State>| {
            let [State::Text(name), State::Search(names)] = states.as_slice() else {
                return FormComplete::None;
            };
            let mut others = vec![];
            for name in names.iter().copied().filter(|name| *name != me) {
                if !others.contains(&name) { others.push(name); }
            }
            if others.is_empty() || others.len() > 5 {
                return Nav::replace(|_ctx: &mut Context, _theme: &Theme| {
                    Nav::notice("Too Many Partners", &[
                        "A ledger has 2 to 6 partners: you and 1 to 5 others.",
                        "Start again and pick fewer people.",
                    ])
                });
            }
            let (name, prefs) = (name.trim().to_string(), prefs.clone());
            Nav::replace(move |ctx: &mut Context, theme: &Theme| {
                let form = Self::shares(ctx, theme, prefs.clone(), name.clone(), others.clone());
                Flow::from_form(form)
            })
        }) as Box<dyn FormSubmit>;
        Flow::from_form(Form::flow(theme, inputs, None, None, submit))
    }

    /// A share for each of `others`, with this user getting the rest, then who usually
    /// receives sales (this user first), Review and Success. Creating picks the new ledger in
    /// `prefs` and shares it with each other partner, which is their invitation.
    fn shares(ctx: &mut Context, theme: &Theme, mut prefs: Instance<Prefs>, name: String, others: Vec<Name>) -> Form {
        let me = ctx.air.me();
        let people = [me].into_iter().chain(others.iter().copied()).collect::<Vec<_>>();
        let labels = Labels::new(ctx, &people, None);
        let receivers = people.iter().map(|person| labels.you(*person)).collect::<Vec<_>>();
        let mut items = ShareSteps::items(&labels, &others, me, false);
        items.push(FormItem::enumerator(
            "Who Usually Receives Sales?",
            receivers.iter().map(|receiver| (receiver.as_str(), "")).collect(),
        ));

        let read = {
            let (people, others) = (people.clone(), others.clone());
            move |states: &[State]| -> Option<(Shares, Name)> {
                let shares = ShareSteps::shares(states, &others, me)?;
                let receiver = match states.get(others.len()) {
                    Some(State::Enumerator(index)) => people.get(*index).copied()?,
                    _ => return None,
                };
                Some((shares, receiver))
            }
        };
        let review = {
            let (read, labels) = (read.clone(), labels.clone());
            let (people, name) = (people.clone(), name.clone());
            move |states: &Vec<State>| {
                let Some((shares, receiver)) = read(states) else {
                    return vec![Display::instructions("Go back and check the shares.")];
                };
                let rows = [TableItem::new("Name", &name)].into_iter()
                    .chain(people.iter().map(|person| {
                        TableItem::new(&labels.you(*person), &Shares::percent(shares.get(*person)))
                    }))
                    .chain([TableItem::new("Receives sales", &labels.you(receiver))])
                    .collect();
                vec![
                    Display::table("New ledger", rows, None),
                    Display::instructions(
                        "Each partner gets an invitation to this ledger. They show as Invited \
                         until they open it.",
                    ),
                ]
            }
        };
        let success = {
            let (read, name) = (read.clone(), name.clone());
            move |states: Vec<State>| match read(&states) {
                Some(_) => (Icons::Checkmark, format!("{name} created.")),
                None => (Icons::Error, "Ledger not created.".to_string()),
            }
        };
        let submit = Box::new(move |ctx: &mut Context, states: &Vec<State>| {
            if let Some((shares, receiver)) = read(states) {
                let ledger = Ledger::create(ctx, name.clone(), shares, receiver);
                prefs.send(PrefsMessage::SelectLedger { ledger: ledger.id() });
                // AIR panics when an instance is shared with its own creator.
                for other in others.iter().copied().filter(|other| *other != me) {
                    ledger.share(other);
                }
            }
            FormComplete::None
        }) as Box<dyn FormSubmit>;
        let review = Some(Review::new("Review", review));
        let success = Some(Success::new("Ledger Created", success));
        Form::flow(theme, items, review, success, submit)
    }

    /// Paste or scan someone's AirName. It makes them a profile on this device and selects
    /// them in the search, as Coconut's People does. Add partner uses it too.
    pub fn new_contact(theme: &Theme, me: Name) -> Form {
        let submit = Box::new(|ctx: &mut Context, states: &Vec<State>| {
            let [State::Text(value)] = states.as_slice() else { return FormComplete::None };
            let Ok(name) = value.trim().parse::<Name>() else { return FormComplete::None };
            Profile::from_name(ctx, name);
            FormComplete::Return(Box::new(move |ctx: &mut Context, theme: &Theme| {
                Action::choose_search(name).get()(ctx, theme)
            }))
        }) as Box<dyn FormSubmit>;
        let actions = vec![FormAction::Paste, FormAction::scan_qr_code("Scan a partner's AirName")];
        let name = FormItem::text(
            "New Contact", "AirName", Some(actions),
            move |_ctx: &mut Context, value: String| match value.trim().parse::<Name>() {
                Ok(name) if name == me => {
                    FormValidState::InvalidWithData("That's your own AirName.".into())
                }
                Ok(_) => FormValidState::Valid,
                Err(_) => FormValidState::InvalidWithData("Enter a valid AirName.".into()),
            },
        );
        Form::flow(theme, vec![name], None, None, submit)
    }
}
