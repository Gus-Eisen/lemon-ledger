use chk::{
    Action, Bumper, Context, Display, Flow, Form, FormComplete, FormItem, FormSubmit,
    FormValidState, Icons, NumberVariant, Offset, Page, PageType, Review, State, Success,
    TableItem, Theme,
};
use chrono::NaiveDate;
use ramp::prism::air::{Instance, Name};

use crate::{
    Amount, Currency, Entry, EntryId, EntryKind, EntryVersion, Hundredths, Ledger, LedgerMessage,
    Receipt, Shares, Split, Status, VersionId,
};

use super::{Dates, Labels, Nav, ReceiptPick, ReceiptScreen, ShareSteps};

/// Which form Log sale and Log expense show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    Sale,
    Expense,
}

/// Log sale, Log expense, Log payout and Edit. Each new-entry form comes in two parts,
/// because chk's form steps are fixed when the form is built and later steps depend on
/// earlier answers (the custom shares on the split, To on From). Log expense has a third for
/// its receipt.
pub struct LogScreen;

impl LogScreen {
    /// Part one: Amount, Date, Paid by (expenses only) and Split. A sale is always received by
    /// this user: only the partner who got the money logs it. chk always selects the first
    /// option, so for an expense this user comes first.
    pub fn entry(ctx: &mut Context, theme: &Theme, ledger: Instance<Ledger>, kind: LogKind) -> Flow {
        let state = ledger.pending().clone();
        let (me, labels) = (ctx.air.me(), Labels::of_ledger(ctx, &state));
        let partners = state.partners();
        let first = match kind {
            LogKind::Sale => me,
            LogKind::Expense if state.is_partner(me) => me,
            LogKind::Expense => state.creator(),
        };
        let people = [first].into_iter().chain(partners.iter().copied().filter(|p| *p != first))
            .collect::<Vec<_>>();
        let names = people.iter().map(|person| labels.you(*person)).collect::<Vec<_>>();
        let default = state.default_split_on(Dates::today());
        let default = format!("The ledger's split, {} now", default.label(&partners));
        let splits = vec![
            ("Default", default.as_str()),
            ("Equal", "The same share for every partner"),
            ("Custom", "A percentage for each partner"),
        ];
        let mut items = vec![Self::amount_step(), Dates::step()];
        if let LogKind::Expense = kind {
            let options = names.iter().map(|name| (name.as_str(), "")).collect();
            items.push(FormItem::enumerator("Paid By", options));
        }
        items.push(FormItem::enumerator("Split", splits));
        let submit = Box::new(move |_ctx: &mut Context, states: &Vec<State>| {
            let (amount, date, who, split) = match states.as_slice() {
                [State::Number(amount), State::Number(date), State::Enumerator(split)] => {
                    (amount, date, people.first().copied(), split)
                }
                [
                    State::Number(amount), State::Number(date), State::Enumerator(who),
                    State::Enumerator(split),
                ] => (amount, date, people.get(*who).copied(), split),
                _ => return FormComplete::None,
            };
            let (amount, date) = (Amount::parse(amount), Dates::entry_date(date));
            let split = SplitChoice::options().get(*split).copied();
            let (Some(amount), Some(date), Some(who), Some(split)) = (amount, date, who, split)
            else { return FormComplete::None };
            let kind = match kind {
                LogKind::Sale => EntryKind::Sale { received_by: who },
                LogKind::Expense => EntryKind::Expense { paid_by: who },
            };
            let (ledger, labels) = (ledger.clone(), labels.clone());
            let draft = Draft { ledger, labels, kind, amount, date, split };
            Nav::replace(move |_ctx: &mut Context, theme: &Theme| {
                Self::details(theme, draft.clone())
            })
        }) as Box<dyn FormSubmit>;
        Flow::from_form(Form::flow(theme, items, None, None, submit))
    }

    /// Log payout, part one: Amount, Date and From (this user first).
    pub fn payout(ctx: &mut Context, theme: &Theme, ledger: Instance<Ledger>) -> Flow {
        let state = ledger.pending().clone();
        let (me, labels) = (ctx.air.me(), Labels::of_ledger(ctx, &state));
        let mut people = state.partners();
        people.sort_by_key(|person| *person != me);
        let names = people.iter().map(|person| labels.you(*person)).collect::<Vec<_>>();
        let items = vec![
            Self::amount_step(),
            Dates::step(),
            FormItem::enumerator("From", names.iter().map(|name| (name.as_str(), "")).collect()),
        ];
        let submit = Box::new(move |_ctx: &mut Context, states: &Vec<State>| {
            let [State::Number(amount), State::Number(date), State::Enumerator(from)] =
                states.as_slice() else { return FormComplete::None };
            let (amount, date) = (Amount::parse(amount), Dates::entry_date(date));
            let from = people.get(*from).copied();
            let (Some(amount), Some(date), Some(from)) = (amount, date, from) else {
                return FormComplete::None;
            };
            let state = ledger.pending().clone();
            let to = state.partners().into_iter().filter(|partner| *partner != from).collect();
            let sales = Entry::all(&state).into_iter()
                .filter(|entry| matches!(entry.current().record().kind, EntryKind::Sale { .. }))
                .filter(|entry| matches!(entry.status(), Status::Approved | Status::Pending))
                .map(|entry| entry.id())
                .collect();
            let (ledger, labels) = (ledger.clone(), labels.clone());
            let draft = PayoutDraft { ledger, labels, amount, date, from, to, sales };
            Nav::replace(move |_ctx: &mut Context, theme: &Theme| {
                Flow::from_form(Self::payout_details(theme, draft.clone()))
            })
        }) as Box<dyn FormSubmit>;
        Flow::from_form(Form::flow(theme, items, None, None, submit))
    }

    /// Edit, on one page filled with the current version: chk's number inputs can't start
    /// with a value, so Amount and Date are text here. Saving adds a new version based on the
    /// current one; saving it unchanged sends nothing. A conflict or a voided entry has no
    /// Edit. A sale keeps who received it (only the receiver logs a sale), a payout keeps its
    /// linked sale, and an expense keeps, replaces or removes its receipt: replacing opens the
    /// Receipt page in place of this one and saves from there.
    pub fn edit(ctx: &mut Context, theme: &Theme, ledger: Instance<Ledger>, id: EntryId) -> Flow {
        let state = ledger.pending().clone();
        let labels = Labels::of_ledger(ctx, &state);
        let Some(entry) = Entry::find(&state, id) else {
            return Nav::notice("Edit", &["This entry isn't in the ledger."]);
        };
        let current = entry.current().record().clone();
        let partners = state.partners();
        let amount = Hundredths::format(u128::from(current.amount.cents()), false);
        let date = current.date.format("%Y-%m-%d").to_string();
        let mut items = vec![
            FormItem::text_with_preset(
                "Amount", &amount, None,
                |_ctx: &mut Context, input: String| match Amount::parse(&input) {
                    Some(_) => FormValidState::Valid,
                    None => FormValidState::InvalidWithData("Enter an amount, like 12.50.".into()),
                },
            ),
            FormItem::text_with_preset(
                "Date (YYYY-MM-DD)", &date, None,
                |_ctx: &mut Context, input: String| match Self::typed_date(&input) {
                    Some(_) => FormValidState::Valid,
                    None => FormValidState::InvalidWithData("Type a date like 2026-12-16.".into()),
                },
            ),
        ];
        // The options each choice step shows, current first, kept for reading the answers.
        let (people, pairs, splits) = match current.kind {
            EntryKind::Sale { .. } | EntryKind::Expense { .. } => {
                let mut people = vec![];
                if let EntryKind::Expense { paid_by } = current.kind {
                    people = partners.clone();
                    people.sort_by_key(|person| *person != paid_by);
                    let names = people.iter().map(|person| labels.you(*person))
                        .collect::<Vec<_>>();
                    let options = names.iter().map(|name| (name.as_str(), "")).collect();
                    items.push(FormItem::enumerator("Paid By", options));
                }
                let mut splits = SplitChoice::options().to_vec();
                splits.sort_by_key(|split| *split != SplitChoice::of(&current.split));
                let options = splits.iter().map(|split| match split {
                    SplitChoice::Default => "Default",
                    SplitChoice::Equal => "Equal",
                    SplitChoice::Custom => "Custom",
                }).map(|label| (label, "")).collect();
                items.push(FormItem::enumerator("Split", options));
                let shares = match &current.split {
                    Split::Custom(shares) => shares.label(&partners),
                    _ => state.default_split_on(current.date).label(&partners),
                };
                let order = partners.iter().map(|partner| labels.name(*partner))
                    .collect::<Vec<_>>().join("/");
                let check = partners.clone();
                let valid = move |_ctx: &mut Context, input: String| {
                    match Shares::parse_list(&input, &check) {
                        Some(_) => {
                            FormValidState::ValidWithData("Used when Split is Custom.".into())
                        }
                        None => FormValidState::InvalidWithData(
                            "One percentage per partner, like 80/20, adding up to 100.".into(),
                        ),
                    }
                };
                let custom = format!("Custom Shares, % ({order})");
                items.push(FormItem::text_with_preset(&custom, &shares, None, valid));
                (people, vec![], splits)
            }
            EntryKind::Payout { from, to, .. } => {
                let mut pairs = partners.iter()
                    .flat_map(|a| partners.iter().map(move |b| (*a, *b)))
                    .filter(|(a, b)| a != b)
                    .collect::<Vec<_>>();
                pairs.sort_by_key(|pair| *pair != (from, to));
                let names = pairs.iter()
                    .map(|(a, b)| format!("{} → {}", labels.name(*a), labels.name(*b)))
                    .collect::<Vec<_>>();
                items.push(FormItem::enumerator(
                    "From → To", names.iter().map(|n| (n.as_str(), "")).collect(),
                ));
                (vec![], pairs, vec![])
            }
        };
        items.push(FormItem::text_with_preset(
            "Note", current.note.as_deref().unwrap_or(""), None,
            |_ctx: &mut Context, _note: String| FormValidState::Valid,
        ));
        let receipts = match current.kind {
            EntryKind::Expense { .. } => {
                let has = current.receipt.is_some();
                let receipts = ReceiptChoice::options(has);
                let options = receipts.iter().map(|choice| (choice.label(has), "")).collect();
                items.push(FormItem::enumerator("Receipt", options));
                receipts
            }
            _ => &[],
        };

        let title = format!("Edit {}", current.kind.label());
        let theme = theme.clone();
        let submit = Box::new(move |ctx: &mut Context, states: &Vec<State>| {
            let read = Self::edited(&current, &partners, states, &people, &pairs, &splits, receipts);
            // chk edit pages discard the submit callback's return value, so each case runs its own.
            match read {
                Some((version, ReceiptChoice::Replace)) => {
                    let pick = ReceiptPick::default();
                    pick.start(ctx);
                    let (ledger, current) = (ledger.clone(), current.clone());
                    Nav::replace(move |_ctx: &mut Context, _theme: &Theme| {
                        Self::replace_receipt(
                            ledger.clone(), current.clone(), version.clone(), pick.clone(),
                        )
                    }).run(ctx, &theme);
                }
                Some((version, _)) => {
                    if Self::changed(&current, &version) {
                        ledger.clone().send(LedgerMessage::AddVersion(Box::new(version)));
                    }
                    Nav::back().run(ctx, &theme);
                }
                None => Nav::back().run(ctx, &theme),
            }
            FormComplete::None
        }) as Box<dyn FormSubmit>;
        Flow::from_form(Form::page(&title, items, vec![], submit))
    }

    /// The Receipt page in place of an edit that replaces the receipt. Save attaches the new
    /// photo, or keeps the current receipt when none was picked, and adds the version as Edit
    /// does.
    fn replace_receipt(ledger: Instance<Ledger>, current: EntryVersion, version: EntryVersion, pick: ReceiptPick) -> Flow {
        let without = match current.receipt {
            Some(_) => "Saving without a new photo keeps the current receipt.",
            None => "Saving without a photo leaves the expense without a receipt.",
        };
        let picked = pick.clone();
        let save = Action::custom(move |ctx: &mut Context, theme: &Theme| {
            let mut version = version.clone();
            if let Some(photo) = picked.photo() {
                version.receipt = Some(Receipt::create(ctx, &ledger, photo));
            }
            if Self::changed(&current, &version) {
                ledger.clone().send(LedgerMessage::AddVersion(Box::new(version)));
            }
            Nav::back().run(ctx, theme);
        });
        Flow::new(vec![ReceiptScreen::step(&pick, without, Bumper::custom("Save", save))])
    }

    /// The rows describing `version`: type, amount, date, who, split and note. Entry detail and
    /// the reviews show them.
    pub fn describe(ledger: &Ledger, labels: &Labels, version: &EntryVersion) -> Vec<TableItem> {
        let partners = ledger.partners();
        let mut rows = vec![
            ("Type", version.kind.label().to_string()),
            ("Amount", version.amount.label()),
            ("Date", Dates::label(version.date)),
        ];
        match version.kind {
            EntryKind::Sale { received_by } => rows.push(("Received by", labels.you(received_by))),
            EntryKind::Expense { paid_by } => rows.push(("Paid by", labels.you(paid_by))),
            EntryKind::Payout { from, to, settles_sale } => {
                let sale = settles_sale.map_or("None".to_string(), |sale| {
                    Entry::find(ledger, sale).map_or("Not found".to_string(), |sale| {
                        let sale = sale.current().record();
                        format!("{} on {}", sale.amount.label(), Dates::label(sale.date))
                    })
                });
                rows.extend([
                    ("From", labels.you(from)), ("To", labels.you(to)), ("Linked sale", sale),
                ]);
            }
        }
        let split = match &version.split {
            Split::Default => {
                format!("Default ({})", ledger.default_split_on(version.date).label(&partners))
            }
            Split::Equal => "Equal".to_string(),
            Split::Custom(shares) => format!("Custom ({})", shares.label(&partners)),
        };
        if !matches!(version.kind, EntryKind::Payout { .. }) { rows.push(("Split", split)); }
        if let Some(note) = &version.note { rows.push(("Note", note.clone())); }
        if version.void { rows.push(("Void", "Yes".to_string())); }
        rows.into_iter().map(|(label, value)| TableItem::new(label, &value)).collect()
    }

    /// Part two of Log sale or Log expense: a share for each partner but the last if the
    /// split is Custom (the last gets the rest, or pays it on an expense) and Note. A sale this
    /// user received asks Cut sent now, since the receiver signs the payouts (spec 9); a sale
    /// then goes to Review, with each partner's dollar share, and Success. An expense asks
    /// Receipt and goes on to part three (`receipt`), opening the photo library first when this
    /// user chose a photo.
    fn details(theme: &Theme, draft: Draft) -> Flow {
        let (asked, rest) = draft.asked();
        let paying = matches!(draft.kind, EntryKind::Expense { .. });
        let mut items = match rest {
            Some(rest) => ShareSteps::items(&draft.labels, &asked, rest, paying),
            None => vec![],
        };
        items.push(Self::note_step());
        match draft.kind {
            EntryKind::Sale { received_by } if received_by == draft.labels.me() => {
                items.push(FormItem::enumerator("Cut Sent Now?", vec![
                    ("Yes, cut sent now", "Also logs a payout to each partner for their share"),
                    ("Not yet", "The cut stays unpaid until a payout is logged"),
                ]));
            }
            EntryKind::Expense { .. } => {
                items.push(FormItem::enumerator("Receipt", vec![
                    ("No receipt", ""),
                    ("Choose a photo", "From your library. Take it with the Camera app first."),
                ]));
                let submit = Box::new(move |ctx: &mut Context, states: &Vec<State>| {
                    let Some(versions) = draft.versions(states) else { return FormComplete::None };
                    let pick = ReceiptPick::default();
                    let choose = matches!(states.last(), Some(State::Enumerator(1)));
                    if choose { pick.start(ctx); }
                    let draft = draft.clone();
                    Nav::replace(move |_ctx: &mut Context, _theme: &Theme| {
                        Self::receipt(draft.clone(), versions.clone(), pick.clone(), choose)
                    })
                }) as Box<dyn FormSubmit>;
                return Flow::from_form(Form::flow(theme, items, None, None, submit));
            }
            _ => {}
        }
        let review = {
            let draft = draft.clone();
            move |states: &Vec<State>| match draft.versions(states) {
                Some(versions) => Self::review(&draft.ledger, &draft.labels, &versions, None),
                None => vec![Display::instructions("Go back and check the shares.")],
            }
        };
        let label = draft.kind.label();
        let success = {
            let draft = draft.clone();
            move |states: Vec<State>| match draft.versions(&states) {
                Some(versions) => {
                    let payouts = versions.len().saturating_sub(1);
                    let message = match payouts {
                        0 => format!("{label} of {} logged.", draft.amount.label()),
                        1 => format!("{label} of {} and 1 payout logged.", draft.amount.label()),
                        n => format!("{label} of {} and {n} payouts logged.", draft.amount.label()),
                    };
                    (Icons::Checkmark, message)
                }
                None => (Icons::Error, format!("{label} not saved.")),
            }
        };
        let submit = Box::new(move |_ctx: &mut Context, states: &Vec<State>| {
            let mut ledger = draft.ledger.clone();
            for version in draft.versions(states).into_iter().flatten() {
                ledger.send(LedgerMessage::AddVersion(Box::new(version)));
            }
            FormComplete::None
        }) as Box<dyn FormSubmit>;
        let review = Some(Review::new("Review", review));
        let success = Some(Success::new(&format!("{label} Logged"), success));
        Flow::from_form(Form::flow(theme, items, review, success, submit))
    }

    /// Part three of Log expense: the Receipt page if this user chose a photo, then Review and
    /// Success. Review follows the receipt as it changes; chk's own Review only rebuilds when
    /// a form answer changes, so it's a page of its own here. Logging creates and shares the
    /// receipt first, then logs the expense pointing at it. With no photo ready, the expense is
    /// logged without one.
    fn receipt(draft: Draft, versions: Vec<EntryVersion>, pick: ReceiptPick, choose: bool) -> Flow {
        let mut pages = vec![];
        if choose {
            let without = "The expense is logged without a receipt.";
            pages.push(ReceiptScreen::step(&pick, without, Bumper::Default));
        }
        let (picked, logging, mut ledger) = (pick.clone(), versions.clone(), draft.ledger.clone());
        let log = Action::custom(move |ctx: &mut Context, _theme: &Theme| {
            let mut versions = logging.clone();
            if let (Some(entry), Some(photo)) = (versions.first_mut(), picked.photo()) {
                entry.receipt = Some(Receipt::create(ctx, &ledger, photo));
            }
            for version in versions {
                ledger.send(LedgerMessage::AddVersion(Box::new(version)));
            }
        });
        let amount = draft.amount.label();
        let review = move |_ctx: &mut Context, _theme: &Theme, pick: ReceiptPick| {
            let attached = Some(pick.photo().is_some());
            let items = Self::review(&draft.ledger, &draft.labels, &versions, attached);
            let bumper = Bumper::custom("Continue", log.clone());
            PageType::display("Review", items, None, bumper, Offset::Start)
        };
        pages.push(Page::watching(pick.clone(), review));
        let success = move |_states: Vec<State>| {
            let receipt = match pick.photo() {
                Some(_) => " with its receipt",
                None => "",
            };
            (Icons::Checkmark, format!("Expense of {amount} logged{receipt}."))
        };
        let success = PageType::success("Expense Logged", Box::new(success), None);
        pages.push(Page::Static(Box::new(success)));
        Flow::new(pages)
    }

    /// Part two of Log payout: To, Linked sale (None first), Note, Review and Success.
    fn payout_details(theme: &Theme, draft: PayoutDraft) -> Form {
        let to = draft.to.iter().map(|person| draft.labels.you(*person)).collect::<Vec<_>>();
        let state = draft.ledger.pending().clone();
        let sales = draft.sales.iter()
            .filter_map(|sale| Entry::find(&state, *sale))
            .map(|sale| {
                let version = sale.current().record();
                let received = match version.kind {
                    EntryKind::Sale { received_by } => draft.labels.name(received_by),
                    _ => String::new(),
                };
                let title = format!("{} on {}", version.amount.label(), Dates::label(version.date));
                (title, format!("Received by {received} · {}", sale.status().label()))
            })
            .collect::<Vec<_>>();
        let sales = [("None", "A general settlement")].into_iter()
            .chain(sales.iter().map(|(title, about)| (title.as_str(), about.as_str())))
            .collect();
        let items = vec![
            FormItem::enumerator("To", to.iter().map(|name| (name.as_str(), "")).collect()),
            FormItem::enumerator("Linked Sale", sales),
            Self::note_step(),
        ];
        let review = {
            let draft = draft.clone();
            move |states: &Vec<State>| match draft.version(states) {
                Some(version) => Self::review(&draft.ledger, &draft.labels, &[version], None),
                None => vec![Display::instructions("Go back and check the payout.")],
            }
        };
        let amount = draft.amount.label();
        let success = {
            let draft = draft.clone();
            move |states: Vec<State>| match draft.version(&states) {
                Some(_) => (Icons::Checkmark, format!("Payout of {amount} logged.")),
                None => (Icons::Error, "Payout not saved.".to_string()),
            }
        };
        let submit = Box::new(move |_ctx: &mut Context, states: &Vec<State>| {
            if let Some(version) = draft.version(states) {
                let mut ledger = draft.ledger.clone();
                ledger.send(LedgerMessage::AddVersion(Box::new(version)));
            }
            FormComplete::None
        }) as Box<dyn FormSubmit>;
        let review = Some(Review::new("Review", review));
        let success = Some(Success::new("Payout Logged", success));
        Form::flow(theme, items, review, success, submit)
    }

    /// The entry, each partner's dollar share, and any cut payouts that come with it. An
    /// expense's review also says whether a receipt is `attached`.
    fn review(ledger: &Instance<Ledger>, labels: &Labels, versions: &[EntryVersion], attached: Option<bool>) -> Vec<Display> {
        let Some(first) = versions.first() else { return vec![] };
        let state = ledger.pending().clone();
        let mut rows = Self::describe(&state, labels, first);
        if let Some(attached) = attached {
            rows.push(TableItem::new("Receipt", if attached { "Attached" } else { "None" }));
        }
        let shares = state.split_cents(first).into_iter()
            .map(|(partner, cents)| {
                TableItem::new(&labels.you(partner), &Amount::dollars(u128::from(cents)))
            })
            .collect::<Vec<_>>();
        let payouts = versions.iter().skip(1)
            .filter_map(|payout| match payout.kind {
                EntryKind::Payout { to, .. } => {
                    Some(TableItem::new(&labels.you(to), &payout.amount.label()))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        [
            Some(Display::table(first.kind.label(), rows, None)),
            (!shares.is_empty()).then(|| Display::table("Shares", shares, None)),
            (!payouts.is_empty()).then(|| Display::table("Cut sent now", payouts, None)),
            Some(Display::instructions("It counts once every other partner approves it.")),
        ].into_iter().flatten().collect()
    }

    /// The edit page's answers as a new version based on `current`, with the Receipt choice
    /// (Keep for a sale or payout). The fields follow the edit page: a payout has From → To, a
    /// sale has Split and its shares, and an expense also has Paid by and Receipt. `people`,
    /// `pairs`, `splits` and `receipts` are the choice steps' options in the order shown.
    /// Replace keeps the current receipt until a new photo is attached.
    fn edited(
        current: &EntryVersion, partners: &[Name], states: &[State], people: &[Name],
        pairs: &[(Name, Name)], splits: &[SplitChoice], receipts: &[ReceiptChoice],
    ) -> Option<(EntryVersion, ReceiptChoice)> {
        let split = |index: usize, shares: &str| match splits.get(index)? {
            SplitChoice::Default => Some(Split::Default),
            SplitChoice::Equal => Some(Split::Equal),
            SplitChoice::Custom => Some(Split::Custom(Shares::parse_list(shares, partners)?)),
        };
        let (amount, date, kind, split, note, receipt) = match (current.kind, states) {
            (
                EntryKind::Payout { settles_sale, .. },
                [
                    State::Text(amount), State::Text(date), State::Enumerator(pair),
                    State::Text(note),
                ],
            ) => {
                let (from, to) = *pairs.get(*pair)?;
                let kind = EntryKind::Payout { from, to, settles_sale };
                (amount, date, kind, Split::Default, note, ReceiptChoice::Keep)
            }
            (
                EntryKind::Sale { received_by },
                [
                    State::Text(amount), State::Text(date), State::Enumerator(index),
                    State::Text(shares), State::Text(note),
                ],
            ) => {
                let kind = EntryKind::Sale { received_by };
                (amount, date, kind, split(*index, shares)?, note, ReceiptChoice::Keep)
            }
            (
                EntryKind::Expense { .. },
                [
                    State::Text(amount), State::Text(date), State::Enumerator(who),
                    State::Enumerator(index), State::Text(shares), State::Text(note),
                    State::Enumerator(receipt),
                ],
            ) => {
                let kind = EntryKind::Expense { paid_by: *people.get(*who)? };
                (amount, date, kind, split(*index, shares)?, note, *receipts.get(*receipt)?)
            }
            _ => return None,
        };
        let version = EntryVersion {
            version: VersionId::random(),
            base: Some(current.version),
            kind,
            amount: Amount::parse(amount)?,
            date: Self::typed_date(date)?,
            note: Self::note(note),
            split,
            void: false,
            receipt: match receipt {
                ReceiptChoice::Remove => None,
                ReceiptChoice::Keep | ReceiptChoice::Replace => current.receipt,
            },
            ..current.clone()
        };
        Some((version, receipt))
    }

    /// Whether `edited` differs from `current` in anything a partner would see.
    fn changed(current: &EntryVersion, edited: &EntryVersion) -> bool {
        (current.kind, current.amount, current.date, &current.note, &current.split, current.receipt)
            != (edited.kind, edited.amount, edited.date, &edited.note, &edited.split, edited.receipt)
    }

    fn amount_step() -> FormItem {
        FormItem::number("Amount", NumberVariant::Currency, |_ctx: &mut Context, input: String| {
            match Amount::parse(&input) {
                Some(_) => FormValidState::Valid,
                None => FormValidState::Invalid,
            }
        })
    }

    fn note_step() -> FormItem {
        FormItem::text("Note", "Note (optional)", None, |_ctx: &mut Context, _note: String| {
            FormValidState::Valid
        })
    }

    /// Trimmed; blank is no note.
    fn note(note: &str) -> Option<String> {
        Some(note.trim().to_string()).filter(|note| !note.is_empty())
    }

    /// "2026-12-16", as the edit page shows it.
    fn typed_date(input: &str) -> Option<NaiveDate> {
        NaiveDate::parse_from_str(input.trim(), "%Y-%m-%d").ok()
    }
}

/// The Split step's choices. UI-only: the stored `Split` holds the shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SplitChoice {
    Default,
    Equal,
    Custom,
}

impl SplitChoice {
    fn options() -> [SplitChoice; 3] { [SplitChoice::Default, SplitChoice::Equal, SplitChoice::Custom] }

    fn of(split: &Split) -> SplitChoice {
        match split {
            Split::Default => SplitChoice::Default,
            Split::Equal => SplitChoice::Equal,
            Split::Custom(_) => SplitChoice::Custom,
        }
    }
}

/// Edit expense's Receipt choices. UI-only: the stored version holds the receipt's id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReceiptChoice {
    /// The current receipt, or none if there isn't one.
    Keep,
    /// A new photo, picked after Save.
    Replace,
    Remove,
}

impl ReceiptChoice {
    /// Keep first, so leaving the step alone changes nothing. Remove only when there's a receipt.
    fn options(has: bool) -> &'static [ReceiptChoice] {
        match has {
            true => &[ReceiptChoice::Keep, ReceiptChoice::Replace, ReceiptChoice::Remove],
            false => &[ReceiptChoice::Keep, ReceiptChoice::Replace],
        }
    }

    fn label(self, has: bool) -> &'static str {
        match (self, has) {
            (ReceiptChoice::Keep, true) => "Keep the receipt",
            (ReceiptChoice::Keep, false) => "No receipt",
            (ReceiptChoice::Replace, true) => "Replace with a new photo",
            (ReceiptChoice::Replace, false) => "Add a photo",
            (ReceiptChoice::Remove, _) => "Remove the receipt",
        }
    }
}

/// What part one of Log sale or Log expense collected.
#[derive(Debug, Clone)]
struct Draft {
    ledger: Instance<Ledger>,
    labels: Labels,
    /// With who received or paid.
    kind: EntryKind,
    amount: Amount,
    date: NaiveDate,
    split: SplitChoice,
}

impl Draft {
    /// The partners asked for a custom share, and the last partner, who gets the rest. No one
    /// unless the split is Custom.
    fn asked(&self) -> (Vec<Name>, Option<Name>) {
        let partners = self.ledger.pending().partners();
        match (self.split, partners.split_last()) {
            (SplitChoice::Custom, Some((last, asked))) => (asked.to_vec(), Some(*last)),
            _ => (vec![], None),
        }
    }

    /// The entry from part two's `states` (any custom shares, the note, then Cut sent now or
    /// Receipt when part two asks it), followed by a payout from the receiver to every other
    /// partner with a share when Cut sent now is on. The receipt is attached later, in part
    /// three. Each call makes new ids; only the submitted ones are stored.
    fn versions(&self, states: &[State]) -> Option<Vec<EntryVersion>> {
        let (asked, rest) = self.asked();
        let split = match (self.split, rest) {
            (SplitChoice::Custom, Some(rest)) => {
                Split::Custom(ShareSteps::shares(states, &asked, rest)?)
            }
            (SplitChoice::Equal, _) => Split::Equal,
            _ => Split::Default,
        };
        let (note, cut) = match (self.kind, states.get(asked.len()..)?) {
            (EntryKind::Sale { .. }, [State::Text(note), State::Enumerator(cut)]) => {
                (note, *cut == 0)
            }
            (EntryKind::Expense { .. }, [State::Text(note), State::Enumerator(_)])
            | (_, [State::Text(note)]) => (note, false),
            _ => return None,
        };
        let entry = EntryVersion {
            entry: EntryId::random(),
            version: VersionId::random(),
            base: None,
            kind: self.kind,
            amount: self.amount,
            currency: Currency::Usd,
            date: self.date,
            note: LogScreen::note(note),
            split,
            void: false,
            receipt: None,
        };
        let mut versions = vec![entry.clone()];
        if let (true, EntryKind::Sale { received_by }) = (cut, self.kind) {
            let shares = self.ledger.pending().split_cents(&entry);
            for (partner, cents) in shares.into_iter().filter(|(p, _)| *p != received_by) {
                let Some(amount) = Amount::new(cents) else { continue };
                let settles_sale = Some(entry.entry);
                versions.push(EntryVersion {
                    entry: EntryId::random(),
                    version: VersionId::random(),
                    kind: EntryKind::Payout { from: received_by, to: partner, settles_sale },
                    amount,
                    note: None,
                    split: Split::Default,
                    ..entry.clone()
                });
            }
        }
        Some(versions)
    }
}

/// What part one of Log payout collected.
#[derive(Debug, Clone)]
struct PayoutDraft {
    ledger: Instance<Ledger>,
    labels: Labels,
    amount: Amount,
    date: NaiveDate,
    from: Name,
    /// The To step's options: every partner but `from`.
    to: Vec<Name>,
    /// The Linked sale step's options after None.
    sales: Vec<EntryId>,
}

impl PayoutDraft {
    fn version(&self, states: &[State]) -> Option<EntryVersion> {
        let [State::Enumerator(to), State::Enumerator(sale), State::Text(note)] = states else {
            return None;
        };
        let settles_sale = match sale.checked_sub(1) {
            None => None,
            Some(index) => Some(*self.sales.get(index)?),
        };
        Some(EntryVersion {
            entry: EntryId::random(),
            version: VersionId::random(),
            base: None,
            kind: EntryKind::Payout { from: self.from, to: *self.to.get(*to)?, settles_sale },
            amount: self.amount,
            currency: Currency::Usd,
            date: self.date,
            note: LogScreen::note(note),
            split: Split::Default,
            void: false,
            receipt: None,
        })
    }
}
