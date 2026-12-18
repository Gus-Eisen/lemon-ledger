use chk::profiles::Profile;
use chk::{
    Action, ActionItem, Bumper, Context, Display, Flow, Form, FormAction, FormComplete, FormItem,
    FormSubmit, Icons, ListItem, Offset, Page, PageType, Review, State, Success, TableItem, Theme,
    Watch,
};
use chrono::NaiveDate;
use ramp::prism::air::{Instance, Name};

use crate::{Change, ChangeId, Ledger, LedgerMessage, Receipt, Shares, Status, Verdict};

use super::{CreateScreen, Dates, Labels, Nav, ShareSteps};

/// Adding a partner to a ledger already in use (spec 10.1): proposing one, and the page where
/// the other partners approve or decline it.
pub struct MembersScreen;

impl MembersScreen {
    /// Part one of Add partner: the person, from this device's contacts (partners left out) or
    /// a new contact by pasting or scanning their AirName. Picking one opens part two.
    pub fn propose(ctx: &mut Context, theme: &Theme, ledger: Instance<Ledger>) -> Flow {
        let me = ctx.air.me();
        let partners = ledger.pending().partners();
        let mut known = ctx.air.instances::<Profile>().list().into_values()
            .filter_map(|profile| {
                let profile = profile.pending();
                let name = profile.name.filter(|name| *name != me && !partners.contains(name))?;
                Some((name, profile.avatar.clone(), profile.username.clone(), profile.name()))
            })
            .collect::<Vec<_>>();
        known.sort_by_key(|(name, ..)| *name);
        known.dedup_by_key(|(name, ..)| *name);
        let items = known.into_iter().map(|(name, avatar, username, key)| {
            (ListItem::avatar(avatar, &username, &key, None, None), name)
        }).collect();
        let new_contact = Action::flow(Flow::from_form(CreateScreen::new_contact(theme, me)));
        let new_contact = FormAction::Custom("New contact".into(), None, Icons::Add, new_contact);
        let search = FormItem::search("New Partner", "people", items, Some(vec![new_contact]));
        let inputs = vec![search];
        let submit = Box::new(move |_ctx: &mut Context, states: &Vec<State>| {
            let [State::Search(names)] = states.as_slice() else { return FormComplete::None };
            let mut picked = names.iter().copied().filter(|name| !partners.contains(name));
            let (Some(member), None) = (picked.next(), picked.next()) else {
                return Nav::replace(|_ctx: &mut Context, _theme: &Theme| {
                    Nav::notice("Pick One Person", &[
                        "Add partner adds one person at a time who isn't a partner yet.",
                    ])
                });
            };
            let ledger = ledger.clone();
            Nav::replace(move |ctx: &mut Context, theme: &Theme| {
                Flow::from_form(Self::shares(ctx, theme, ledger.clone(), member))
            })
        }) as Box<dyn FormSubmit>;
        Flow::from_form(Form::flow(theme, inputs, None, None, submit))
    }

    /// The proposals still waiting on partners, each opening its page.
    pub fn rows(ledger: &Instance<Ledger>, state: &Ledger, labels: &Labels) -> Vec<ListItem> {
        state.changes().iter().filter(|change| change.status() == Status::Pending)
            .filter_map(|change| {
                let member = change.adds()?;
                let subtitle = format!(
                    "Proposed by {} · joins {}", labels.name(change.proposer()),
                    Dates::label(change.effective_date()),
                );
                let page = Self::proposal(ledger.clone(), change.id());
                Some(ListItem::plain(&labels.name(member), &subtitle, None, Some(page)))
            })
            .collect()
    }

    /// Part two: a share in the new default split for each partner but this user and for the
    /// new partner (this user gets the rest), the join date, Review and Success.
    fn shares(ctx: &mut Context, theme: &Theme, ledger: Instance<Ledger>, member: Name) -> Form {
        let me = ctx.air.me();
        let state = ledger.pending().clone();
        // List the new partner only once, even if they are already in the ledger.
        let mut people = state.partners();
        if !people.contains(&member) { people.push(member); }
        let labels = Labels::new(ctx, &people, Some(&state));
        let asked = people.iter().copied().filter(|person| *person != me).collect::<Vec<_>>();
        let mut items = ShareSteps::items(&labels, &asked, me, false);
        items.push(Dates::join_step());

        let read = {
            let asked = asked.clone();
            move |states: &[State]| -> Option<(Shares, NaiveDate)> {
                let shares = ShareSteps::shares(states, &asked, me)?;
                let date = match states.get(asked.len()) {
                    Some(State::Number(date)) => Dates::join_date(date)?,
                    _ => return None,
                };
                Some((shares, date))
            }
        };
        let review = {
            let (read, labels, people) = (read.clone(), labels.clone(), people.clone());
            move |states: &Vec<State>| {
                let Some((shares, date)) = read(states) else {
                    return vec![Display::instructions("Go back and check the shares.")];
                };
                let rows = people.iter().map(|person| {
                    TableItem::new(&labels.you(*person), &Shares::percent(shares.get(*person)))
                }).collect();
                let about = vec![
                    TableItem::new("New partner", &labels.name(member)),
                    TableItem::new("Joins on", &Dates::label(date)),
                ];
                vec![
                    Display::table("Proposal", about, None),
                    Display::table("New default split", rows, None),
                    Display::instructions(
                        "Every other partner must approve. Then the new partner gets an \
                         invitation, the new split applies from the join date, and entries \
                         dated from then on need their approval too. Entries dated before it \
                         keep the old split.",
                    ),
                ]
            }
        };
        let name = labels.name(member);
        let success = {
            let read = read.clone();
            move |states: Vec<State>| match read(&states) {
                Some(_) => (Icons::Checkmark, format!("Proposed adding {name}.")),
                None => (Icons::Error, "Not proposed.".to_string()),
            }
        };
        let submit = Box::new(move |_ctx: &mut Context, states: &Vec<State>| {
            if let Some((default_split, effective_date)) = read(states) {
                let change = ChangeId::random();
                let message =
                    LedgerMessage::ProposeMember { change, member, default_split, effective_date };
                ledger.clone().send(message);
            }
            FormComplete::None
        }) as Box<dyn FormSubmit>;
        let review = Some(Review::new("Review", review));
        let success = Some(Success::new("Partner Proposed", success));
        Form::flow(theme, items, review, success, submit)
    }

    /// One proposal: who, when, the new split, and each partner's decision, with Approve and
    /// Decline for a partner who must decide it. The approval that completes it shares the
    /// ledger with the new partner.
    fn proposal(ledger: Instance<Ledger>, id: ChangeId) -> Flow {
        Flow::new(vec![Page::watching(
            (Watch::contract(ledger), Watch::list::<Profile>()),
            move |ctx: &mut Context, _theme: &Theme, (ledger, _)| {
                let state = ledger.pending().clone();
                let changes = state.changes();
                let Some((change, member)) = changes.iter()
                    .find_map(|change| (change.id() == id).then_some((change, change.adds()?)))
                else {
                    let items = vec![Display::instructions("This proposal isn't in the ledger.")];
                    return PageType::display("Proposal", items, None, Bumper::None, Offset::Center);
                };
                let me = ctx.air.me();
                // Once approved, the new partner is already a partner: list them only once.
                let mut people = state.partners();
                if !people.contains(&member) { people.push(member); }
                let labels = Labels::new(ctx, &people, Some(&state));
                let status = match change.status() {
                    Status::Approved => "Approved",
                    Status::Disputed => "Declined",
                    _ => "Waiting for approval",
                };
                let about = vec![
                    TableItem::new("New partner", &labels.name(member)),
                    TableItem::new("Joins on", &Dates::label(change.effective_date())),
                    TableItem::new("Proposed by", &labels.you(change.proposer())),
                    TableItem::new("Status", status),
                ];
                let split = people.iter()
                    .filter(|person| change.default_split().names().any(|name| name == **person))
                    .map(|person| {
                        let share = Shares::percent(change.default_split().get(*person));
                        TableItem::new(&labels.you(*person), &share)
                    })
                    .collect();
                let verdicts = state.settings_verdicts(id);
                let decisions = change.approvers().iter().map(|approver| {
                    let decision = match verdicts.get(approver) {
                        Some(Verdict::Approve) => "Approved",
                        Some(Verdict::Dispute { .. }) => "Declined",
                        None => "Waiting",
                    };
                    TableItem::new(&labels.you(*approver), decision)
                }).collect();
                let actions = Self::actions(&ledger, change, member, me);
                let items = vec![
                    Display::table("Proposal", about, (!actions.is_empty()).then_some(actions)),
                    Display::table("New default split", split, None),
                    Display::table("Approvals", decisions, None),
                ];
                PageType::display("Add Partner", items, None, Bumper::None, Offset::Start)
            },
        )])
    }

    /// Approve and Decline, while the proposal waits and this user must decide it. A decline
    /// is a dispute with a fixed reason; it closes the proposal, and anyone can propose again.
    fn actions(ledger: &Instance<Ledger>, change: &Change, member: Name, me: Name) -> Vec<ActionItem> {
        if change.status() != Status::Pending || !change.approvers().contains(&me) {
            return vec![];
        }
        let id = change.id();
        let mut approving = ledger.clone();
        let approve = Action::custom(move |ctx: &mut Context, _theme: &Theme| {
            approving.send(LedgerMessage::DecideSettings { change: id, verdict: Verdict::Approve });
            // The pending state already holds this approval: if it was the last one, invite,
            // with the ledger's receipts.
            if approving.pending().is_partner(member) {
                approving.share(member);
                Receipt::share_all(ctx, approving.id(), member);
            }
        });
        let mut declining = ledger.clone();
        let decline = Action::custom(move |_ctx: &mut Context, _theme: &Theme| {
            let verdict = Verdict::Dispute { reason: "Declined".to_string() };
            declining.send(LedgerMessage::DecideSettings { change: id, verdict });
        });
        let approved = matches!(
            ledger.pending().settings_verdicts(id).get(&me), Some(Verdict::Approve),
        );
        let mut actions = vec![];
        if !approved {
            actions.push(ActionItem::new(approve, "Approve", Icons::Checkmark));
        }
        actions.push(ActionItem::new(decline, "Decline", Icons::Close));
        actions
    }
}
