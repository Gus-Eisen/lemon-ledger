use chk::profiles::Profile;
use chk::{
    Action, ActionItem, Bumper, Context, Display, Flow, Icons, Offset, Page, PageType, TableItem,
    Theme, Watch,
};
use ramp::prism::air::{Instance, Name};

use crate::{Amount, Decision, Entry, EntryId, Ledger, LedgerMessage, Receipt, Status, Verdict};

use super::{Dates, EntriesScreen, Labels, LogScreen, ReceiptScreen};

/// One entry: its fields, each partner's share, its status, the decisions on it and, for an
/// expense, its receipt.
pub struct DetailScreen;

impl DetailScreen {
    /// Rebuilds after every change to the ledger, so it always shows the current version, and
    /// when a receipt arrives.
    pub fn flow(ledger: Instance<Ledger>, id: EntryId) -> Flow {
        Flow::new(vec![Page::watching(
            (Watch::contract(ledger), Watch::list::<Profile>(), Watch::list::<Receipt>()),
            move |ctx: &mut Context, _theme: &Theme, (ledger, _, receipts)| {
                let state = ledger.pending().clone();
                let Some(entry) = Entry::find(&state, id) else {
                    let items = vec![Display::instructions("This entry isn't in the ledger.")];
                    return PageType::display("Entry", items, None, Bumper::None, Offset::Center);
                };
                let (me, labels) = (ctx.air.me(), Labels::of_ledger(ctx, &state));
                let current = entry.current();
                let version = current.record();
                let mut rows = LogScreen::describe(&state, &labels, version);
                rows.extend([
                    TableItem::new("Status", entry.status().label()),
                    TableItem::new("Logged by", &labels.you(current.signer())),
                    TableItem::new("Logged", &Dates::time_label(current.timestamp())),
                ]);
                if !EntriesScreen::synced(&ledger, version.version) {
                    rows.push(TableItem::new("Sync", "Saved here, not synced yet"));
                }
                let actions = Self::actions(&ledger, &state, &entry, me);
                let shares = state.split_cents(version).into_iter()
                    .map(|(partner, cents)| {
                        TableItem::new(&labels.you(partner), &Amount::dollars(u128::from(cents)))
                    })
                    .collect::<Vec<_>>();
                let verdicts = state.verdicts(version.version);
                let decisions = state.approvers(current).into_iter()
                    .map(|partner| {
                        let decision = match verdicts.get(&partner) {
                            Some(Verdict::Approve) => "Approved".to_string(),
                            Some(Verdict::Dispute { reason }) => format!("Disputed: {reason}"),
                            None => "Waiting".to_string(),
                        };
                        TableItem::new(&labels.you(partner), &decision)
                    })
                    .collect::<Vec<_>>();
                let notice = match entry.status() {
                    _ if entry.edited() => Some(
                        "Edited, awaiting approval. The last approved version counts until \
                         this one is approved.",
                    ),
                    Status::Conflict => Some(
                        "Partners edited this entry at the same time. Resolving it comes in a \
                         later update; until then the last approved version counts.",
                    ),
                    Status::Pending if current.signer() == me => {
                        Some("Your entry counts once every other partner approves it.")
                    }
                    _ => None,
                };
                // The contract keeps a receipt only on an expense, and only the current one shows.
                let receipt = version.receipt
                    .map(|receipt| ReceiptScreen::section(&receipts, ledger.id(), receipt));
                let items = [
                    notice.map(Display::instructions),
                    Some(Display::table("Entry", rows, (!actions.is_empty()).then_some(actions))),
                    receipt,
                    (!shares.is_empty()).then(|| Display::table("Shares", shares, None)),
                    Some(Display::table("Approvals", decisions, None)),
                ].into_iter().flatten().collect();
                PageType::display(version.kind.label(), items, None, Bumper::None, Offset::Start)
            },
        )])
    }

    /// Approve, for a partner who must approve the current version (`Ledger::approvers`) and
    /// hasn't; Edit, for any partner, unless it's voided or in conflict.
    fn actions(ledger: &Instance<Ledger>, state: &Ledger, entry: &Entry, me: Name) -> Vec<ActionItem> {
        let current = entry.current();
        let (id, version) = (entry.id(), current.record().version);
        let open = !matches!(entry.status(), Status::Conflict | Status::Voided);
        let approved = matches!(state.verdicts(version).get(&me), Some(Verdict::Approve));
        let approvable = open && state.approvers(current).contains(&me) && !approved;
        let mut approving = ledger.clone();
        let approve = Action::custom(move |_ctx: &mut Context, _theme: &Theme| {
            let decision = Decision { entry: id, version, verdict: Verdict::Approve };
            approving.send(LedgerMessage::Decide(decision));
        });
        let editing = ledger.clone();
        let edit = Action::custom(move |ctx: &mut Context, theme: &Theme| {
            LogScreen::edit(ctx, theme, editing.clone(), id).build(ctx, theme)(ctx, theme)
        });
        [
            (approvable, approve, "Approve", Icons::Checkmark),
            (open && state.is_partner(me), edit, "Edit", Icons::Edit),
        ]
            .into_iter()
            .filter(|(shown, ..)| *shown)
            .map(|(_, action, label, icon)| ActionItem::new(action, label, icon))
            .collect()
    }
}
