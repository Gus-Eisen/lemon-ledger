use ramp::prism::air::Name;

use std::cmp::Reverse;
use std::collections::BTreeMap;

use super::{EntryId, EntryKind, EntryVersion, Ledger, Signed, Verdict};

/// Where an entry stands (spec section 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Pending,
    Approved,
    Disputed,
    Voided,
    Conflict,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Pending => "Pending",
            Status::Approved => "Approved",
            Status::Disputed => "Disputed",
            Status::Voided => "Voided",
            Status::Conflict => "Conflict",
        }
    }
}

/// One entry as worked out from the ledger's records. Every device gets the same answer from
/// the same records: versions are linked by their base, and only a version's own decisions
/// count toward its status.
#[derive(Debug, Clone)]
pub struct Entry<'a> {
    id: EntryId,
    /// The version shown: the only one no other version is based on, or with a conflict, the
    /// last such one stored.
    current: &'a Signed<EntryVersion>,
    status: Status,
    /// The version the balance uses: the nearest approved one at or before `current` (before
    /// every conflicting version, with a conflict). `None` if there's none, or it's a void.
    counted: Option<&'a Signed<EntryVersion>>,
}

impl<'a> Entry<'a> {
    /// Newest date first, then the most recently logged.
    pub fn all(ledger: &'a Ledger) -> Vec<Entry<'a>> {
        let mut ids = vec![];
        for version in ledger.versions() {
            if !ids.contains(&version.record().entry) { ids.push(version.record().entry); }
        }
        let mut entries = ids.into_iter().filter_map(|id| Entry::find(ledger, id))
            .map(|entry| {
                let first = ledger.versions().iter().find(|v| v.record().entry == entry.id)
                    .map_or(0, Signed::timestamp);
                (Reverse((entry.current.record().date, first)), entry)
            })
            .collect::<Vec<_>>();
        entries.sort_by_key(|(key, _)| *key);
        entries.into_iter().map(|(_, entry)| entry).collect()
    }

    pub fn find(ledger: &'a Ledger, id: EntryId) -> Option<Entry<'a>> {
        let versions = ledger.versions().iter().filter(|v| v.record().entry == id)
            .collect::<Vec<_>>();
        let leaves = versions.iter().copied()
            .filter(|leaf| {
                !versions.iter().any(|v| v.record().base == Some(leaf.record().version))
            })
            .collect::<Vec<_>>();
        let current = *leaves.last()?;
        let chains = leaves.iter().map(|leaf| Self::chain(&versions, leaf)).collect::<Vec<_>>();
        let counted = chains.first().and_then(|chain| {
            chain.iter().copied().find(|version| {
                let shared = chains.iter().all(|other| {
                    other.iter().any(|v| v.record().version == version.record().version)
                });
                shared && Self::state(ledger, version) == Status::Approved
            })
        });
        let status = match (leaves.len() > 1, Self::state(ledger, current)) {
            (true, _) => Status::Conflict,
            (false, Status::Approved) if current.record().void => Status::Voided,
            (false, state) => state,
        };
        let counted = counted.filter(|version| !version.record().void);
        Some(Entry { id, current, status, counted })
    }

    pub fn id(&self) -> EntryId { self.id }
    pub fn current(&self) -> &'a Signed<EntryVersion> { self.current }
    pub fn status(&self) -> Status { self.status }
    pub fn counted(&self) -> Option<&'a Signed<EntryVersion>> { self.counted }

    /// An approved version still counts while a newer one waits.
    pub fn edited(&self) -> bool {
        let current = self.current.record().version;
        self.status != Status::Approved
            && self.counted.is_some_and(|counted| counted.record().version != current)
    }

    /// Pending, and `me` is a partner who isn't its author and hasn't decided on it.
    pub fn waiting_on(&self, ledger: &Ledger, me: Name) -> bool {
        let current = self.current;
        self.status == Status::Pending && current.signer() != me && ledger.is_partner(me)
            && !ledger.verdicts(current.record().version).contains_key(&me)
    }

    /// Pending, but not on `me`.
    pub fn waiting_on_others(&self, ledger: &Ledger, me: Name) -> bool {
        self.status == Status::Pending && !self.waiting_on(ledger, me)
    }

    /// `from`, then the version it's based on, and so on back to the first.
    fn chain(versions: &[&'a Signed<EntryVersion>], from: &'a Signed<EntryVersion>) -> Vec<&'a Signed<EntryVersion>> {
        let mut chain = vec![from];
        let mut next = from.record().base;
        // `apply` only takes a base that's already stored, so there's no loop; the length
        // check is a backstop.
        while let Some(base) = next && chain.len() <= versions.len() {
            let Some(version) = versions.iter().find(|v| v.record().version == base) else { break };
            chain.push(version);
            next = version.record().base;
        }
        chain
    }

    /// One version on its own: Disputed if any partner's latest decision disputes it,
    /// Approved once every partner but its author approves, else Pending.
    fn state(ledger: &Ledger, version: &Signed<EntryVersion>) -> Status {
        let verdicts = ledger.verdicts(version.record().version);
        if verdicts.values().any(|verdict| matches!(verdict, Verdict::Dispute { .. })) {
            return Status::Disputed;
        }
        match ledger.approved(version.signer(), &verdicts) {
            true => Status::Approved,
            false => Status::Pending,
        }
    }
}

/// What each pair of partners owes, from the counted version of every entry (spec 8.1).
#[derive(Debug, Clone, Default)]
pub struct Balances(BTreeMap<(Name, Name), i128>);

impl Balances {
    pub fn new(ledger: &Ledger, entries: &[Entry]) -> Balances {
        let mut balances = Balances::default();
        for version in entries.iter().filter_map(Entry::counted).map(Signed::record) {
            let shares = ledger.split_cents(version);
            match version.kind {
                EntryKind::Sale { received_by } => {
                    for (partner, cents) in shares.into_iter().filter(|(p, _)| *p != received_by) {
                        balances.add(received_by, partner, cents);
                    }
                }
                EntryKind::Expense { paid_by } => {
                    for (partner, cents) in shares.into_iter().filter(|(p, _)| *p != paid_by) {
                        balances.add(partner, paid_by, cents);
                    }
                }
                // Lowers `from`'s debt to `to`, which is the same as `to` owing `from` more.
                EntryKind::Payout { from, to, .. } => {
                    balances.add(to, from, version.amount.cents())
                }
            }
        }
        balances
    }

    /// How many cents `debtor` owes `creditor`, net; below zero when it's the other way round.
    pub fn owed(&self, debtor: Name, creditor: Name) -> i128 {
        match debtor < creditor {
            true => self.0.get(&(debtor, creditor)).copied().unwrap_or(0),
            false => -self.0.get(&(creditor, debtor)).copied().unwrap_or(0),
        }
    }

    fn add(&mut self, debtor: Name, creditor: Name, cents: u64) {
        let cents = i128::from(cents);
        match debtor < creditor {
            true => *self.0.entry((debtor, creditor)).or_default() += cents,
            false => *self.0.entry((creditor, debtor)).or_default() -= cents,
        }
    }
}
