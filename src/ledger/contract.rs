use chk::Context;
use chrono::NaiveDate;
use ramp::prism::air::{Contract, Id, Instance, Metadata, Name};
use serde::{Deserialize, Serialize};

use std::collections::BTreeMap;

use super::{
    ChangeId, Currency, Decision, EntryKind, EntryVersion, Shares, Split, Verdict, VersionId,
};

/// The first state of one ledger's instance. AIR hashes the init and the signer into the
/// instance's location, so `id` is random to make every new ledger its own instance, even
/// with the same name and partners.
#[derive(Debug, Clone, Hash, Serialize, Deserialize)]
pub struct LedgerInit {
    pub id: Id,
    pub name: String,
    pub currency: Currency,
    /// One share per partner, the creator included, in the order they joined.
    pub default_split: Shares,
    /// Who usually receives sales: Log sale's default.
    pub sales_received_by: Name,
}

/// Postcard encodes variants by position: only append new variants, never insert or reorder.
#[derive(Debug, Clone, Hash, Serialize, Deserialize)]
pub enum LedgerMessage {
    /// Boxed only to keep the enum small; postcard encodes it the same as unboxed.
    AddVersion(Box<EntryVersion>),
    Decide(Decision),
    /// A blank `display_name`, once trimmed, clears it.
    SetMemberName { member: Name, display_name: String },
    /// A new default split for entries dated on or after `effective_date`, once every other
    /// partner approves. `base` is the change it was based on, if any.
    ProposeSettings {
        change: ChangeId,
        default_split: Shares,
        effective_date: NaiveDate,
        base: Option<ChangeId>,
    },
    DecideSettings { change: ChangeId, verdict: Verdict },
}

/// A stored record with who signed it and when, both from AIR's signed metadata.
#[derive(Debug, Clone, Hash, Serialize, Deserialize)]
pub struct Signed<T> {
    record: T,
    signer: Name,
    /// AIR's timestamp, in nanoseconds since the Unix epoch.
    timestamp: u64,
}

impl<T> Signed<T> {
    pub fn record(&self) -> &T { &self.record }
    pub fn signer(&self) -> Name { self.signer }
    pub fn timestamp(&self) -> u64 { self.timestamp }
}

/// One shared ledger. Every record is append-only: `apply` only ever pushes, and statuses
/// and balances are worked out from the records (`Entry`, `Balances`), never stored.
#[derive(Debug, Clone, Hash, Serialize, Deserialize)]
pub struct Ledger {
    name: String,
    currency: Currency,
    /// The default split from `LedgerInit`. Its names are the partners, in joining order.
    default_split: Shares,
    sales_received_by: Name,
    creator: Name,
    created: u64,
    /// `false` if the init broke the rules; such a ledger takes no records and isn't shown.
    valid: bool,
    versions: Vec<Signed<EntryVersion>>,
    decisions: Vec<Signed<Decision>>,
    member_names: Vec<Signed<MemberName>>,
    settings: Vec<Signed<SettingsChange>>,
    settings_decisions: Vec<Signed<SettingsDecision>>,
}

impl Ledger {
    /// Makes a new ledger instance with this user as the creator. It isn't shared with anyone.
    pub fn create(ctx: &mut Context, name: String, default_split: Shares, sales_received_by: Name) -> Instance<Ledger> {
        let init = LedgerInit {
            id: Id::random(), name, currency: Currency::Usd, default_split, sales_received_by,
        };
        ctx.air.instances::<Ledger>().create(init)
    }

    pub fn valid(&self) -> bool { self.valid }
    pub fn name(&self) -> &str { &self.name }
    pub fn currency(&self) -> Currency { self.currency }
    pub fn creator(&self) -> Name { self.creator }
    /// AIR's timestamp of the init, in nanoseconds.
    pub fn created(&self) -> u64 { self.created }
    pub fn sales_received_by(&self) -> Name { self.sales_received_by }
    pub fn versions(&self) -> &[Signed<EntryVersion>] { &self.versions }

    /// In the order they joined: the order of the first default split.
    pub fn partners(&self) -> Vec<Name> { self.default_split.names().collect() }

    pub fn is_partner(&self, name: Name) -> bool { self.default_split.names().any(|n| n == name) }

    /// The latest name a partner gave `member` here, if it isn't blank.
    pub fn display_name(&self, member: Name) -> Option<&str> {
        self.member_names.iter().rev()
            .find(|named| named.record.member == member)
            .map(|named| named.record.display_name.as_str())
            .filter(|name| !name.is_empty())
    }

    /// Each partner's latest decision on `version`.
    pub fn verdicts(&self, version: VersionId) -> BTreeMap<Name, &Verdict> {
        self.decisions.iter()
            .filter(|decision| decision.record.version == version)
            .map(|decision| (decision.signer, &decision.record.verdict))
            .collect()
    }

    /// The default split for entries dated `date`: the approved settings change with the
    /// latest effective date on or before it (the later record on a tie), else the first one.
    pub fn default_split_on(&self, date: NaiveDate) -> &Shares {
        self.settings.iter()
            .filter(|change| change.record.effective_date <= date)
            .filter(|change| {
                let verdicts = self.settings_decisions.iter()
                    .filter(|decision| decision.record.change == change.record.change)
                    .map(|decision| (decision.signer, &decision.record.verdict))
                    .collect::<BTreeMap<_, _>>();
                self.approved(change.signer, &verdicts)
            })
            .enumerate()
            .max_by_key(|(index, change)| (change.record.effective_date, *index))
            .map_or(&self.default_split, |(_, change)| &change.record.default_split)
    }

    /// Each partner's share of `version` in cents, in partner order. Empty for a payout,
    /// which isn't split.
    pub fn split_cents(&self, version: &EntryVersion) -> Vec<(Name, u64)> {
        match version.kind {
            EntryKind::Payout { .. } => vec![],
            _ => {
                let default = self.default_split_on(version.date);
                version.split.cents(version.amount, default, &self.partners())
            }
        }
    }

    /// Whether every partner but `author` approved, going by their latest `verdicts`.
    pub fn approved(&self, author: Name, verdicts: &BTreeMap<Name, &Verdict>) -> bool {
        self.partners().into_iter().filter(|partner| *partner != author)
            .all(|partner| matches!(verdicts.get(&partner), Some(Verdict::Approve)))
    }

    fn version(&self, version: VersionId) -> Option<&Signed<EntryVersion>> {
        self.versions.iter().find(|signed| signed.record.version == version)
    }

    /// A first version needs a new entry id; an edit needs a base in the same entry, and keeps
    /// the entry's kind. Every partner it names must be a partner, a payout goes between two
    /// different ones and may only settle a sale, a custom split must fit, and the amount is
    /// more than zero. A void must be an edit.
    fn accepts_version(&self, version: &EntryVersion) -> bool {
        let partners = self.partners();
        let fresh = self.version(version.version).is_none();
        let first = self.versions.iter().find(|signed| signed.record.entry == version.entry);
        let linked = match (version.base, first) {
            (None, None) => !version.void,
            (Some(base), Some(first)) => {
                self.version(base).is_some_and(|base| base.record.entry == version.entry)
                    && first.record.kind.same_type(version.kind)
            }
            _ => false,
        };
        let kind = match version.kind {
            EntryKind::Sale { received_by } => partners.contains(&received_by),
            EntryKind::Expense { paid_by } => partners.contains(&paid_by),
            EntryKind::Payout { from, to, settles_sale } => {
                let sale = settles_sale.is_none_or(|sale| {
                    self.versions.iter().find(|signed| signed.record.entry == sale)
                        .is_some_and(|signed| matches!(signed.record.kind, EntryKind::Sale { .. }))
                });
                from != to && partners.contains(&from) && partners.contains(&to) && sale
            }
        };
        let split = match &version.split {
            Split::Custom(shares) => shares.fits(&partners),
            Split::Default | Split::Equal => true,
        };
        fresh && linked && kind && split && version.amount.cents() > 0
    }

    /// Only from a partner other than the version's author, and a dispute needs a reason.
    fn accepts_decision(&self, decision: &Decision, signer: Name) -> bool {
        let version = self.version(decision.version)
            .filter(|version| version.record.entry == decision.entry);
        version.is_some_and(|version| version.signer != signer) && Self::reasoned(&decision.verdict)
    }

    fn reasoned(verdict: &Verdict) -> bool {
        match verdict {
            Verdict::Approve => true,
            Verdict::Dispute { reason } => !reason.trim().is_empty(),
        }
    }

    fn change(&self, change: ChangeId) -> Option<&Signed<SettingsChange>> {
        self.settings.iter().find(|signed| signed.record.change == change)
    }

    fn signed<T>(record: T, metadata: &Metadata) -> Signed<T> {
        Signed { record, signer: metadata.signer, timestamp: metadata.timestamp }
    }
}

impl Contract for Ledger {
    type Init = LedgerInit;
    type Message = LedgerMessage;
    type Result = ();

    fn id() -> Id { Id::hash("LemonLedgerV1") }

    /// `init` can't refuse, so a ledger that breaks the rules is kept but marked invalid: a
    /// blank name, fewer than 2 or more than 6 partners, a split that doesn't name each of them
    /// once and add up to 100%, or a creator or usual receiver who isn't one of them.
    fn init(init: LedgerInit, metadata: Metadata) -> Self {
        let name = init.name.trim().to_string();
        let partners = init.default_split.names().collect::<Vec<_>>();
        let valid = !name.is_empty() && (2..=6).contains(&partners.len())
            && init.default_split.covers(&partners) && partners.contains(&metadata.signer)
            && partners.contains(&init.sales_received_by);
        Ledger {
            name,
            currency: init.currency,
            default_split: init.default_split,
            sales_received_by: init.sales_received_by,
            creator: metadata.signer,
            created: metadata.timestamp,
            valid,
            versions: vec![],
            decisions: vec![],
            member_names: vec![],
            settings: vec![],
            settings_decisions: vec![],
        }
    }

    /// AIR checked the signature, so `metadata.signer` sent it. Anything from someone who isn't
    /// a partner, or that breaks a rule, is ignored whole. Nothing is ever removed.
    fn apply(&mut self, message: LedgerMessage, metadata: Metadata) {
        let signer = metadata.signer;
        if !self.valid || !self.is_partner(signer) { return; }
        match message {
            LedgerMessage::AddVersion(version) => {
                if !self.accepts_version(&version) { return; }
                let note = version.note.as_deref().map(str::trim).filter(|note| !note.is_empty())
                    .map(str::to_string);
                self.versions.push(Self::signed(EntryVersion { note, ..*version }, &metadata));
            }
            LedgerMessage::Decide(decision) => {
                if !self.accepts_decision(&decision, signer) { return; }
                self.decisions.push(Self::signed(decision, &metadata));
            }
            LedgerMessage::SetMemberName { member, display_name } => {
                if !self.is_partner(member) { return; }
                let display_name = display_name.trim().to_string();
                let name = MemberName { member, display_name };
                self.member_names.push(Self::signed(name, &metadata));
            }
            LedgerMessage::ProposeSettings { change, default_split, effective_date, base } => {
                let based = base.is_none_or(|base| self.change(base).is_some());
                let fresh = self.change(change).is_none();
                if !fresh || !based || !default_split.covers(&self.partners()) { return; }
                let change = SettingsChange { change, default_split, effective_date, base };
                self.settings.push(Self::signed(change, &metadata));
            }
            LedgerMessage::DecideSettings { change, verdict } => {
                let proposer = self.change(change).map(|change| change.signer);
                if proposer.is_none_or(|proposer| proposer == signer) || !Self::reasoned(&verdict) {
                    return;
                }
                let decision = SettingsDecision { change, verdict };
                self.settings_decisions.push(Self::signed(decision, &metadata));
            }
        }
    }
}

#[derive(Debug, Clone, Hash, Serialize, Deserialize)]
struct MemberName {
    member: Name,
    display_name: String,
}

#[derive(Debug, Clone, Hash, Serialize, Deserialize)]
struct SettingsChange {
    change: ChangeId,
    default_split: Shares,
    effective_date: NaiveDate,
    base: Option<ChangeId>,
}

#[derive(Debug, Clone, Hash, Serialize, Deserialize)]
struct SettingsDecision {
    change: ChangeId,
    verdict: Verdict,
}
