use chrono::NaiveDate;
use ramp::prism::air::{Id, Name};
use serde::{Deserialize, Serialize};

mod balance;
pub use balance::*;
mod contract;
pub use contract::*;
mod prefs;
pub use prefs::*;
mod receipt;
pub use receipt::*;
mod split;
pub use split::*;

/// Chosen at random by the device that logs the entry, so it's known before AIR confirms it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EntryId(Id);

impl EntryId {
    pub fn random() -> Self { EntryId(Id::random()) }
}

/// Chosen at random by the device that adds the version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct VersionId(Id);

impl VersionId {
    pub fn random() -> Self { VersionId(Id::random()) }
}

/// Chosen at random by the device that proposes a settings change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ChangeId(Id);

impl ChangeId {
    pub fn random() -> Self { ChangeId(Id::random()) }
}

/// Whole cents. The contract ignores a version whose amount is zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Amount(u64);

impl Amount {
    /// `None` for zero: an amount is always more than nothing.
    pub fn new(cents: u64) -> Option<Amount> { (cents > 0).then_some(Amount(cents)) }

    /// Reads dollars as chk's currency input or a typed edit gives them: "$1,234.5", "12".
    pub fn parse(input: &str) -> Option<Amount> { Amount::new(Hundredths::parse(input)?) }

    pub fn cents(self) -> u64 { self.0 }
    pub fn label(self) -> String { Amount::dollars(u128::from(self.0)) }

    /// "$1,234.56".
    pub fn dollars(cents: u128) -> String { format!("${}", Hundredths::format(cents, true)) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Currency {
    Usd,
}

impl Currency {
    pub fn label(self) -> &'static str {
        match self {
            Currency::Usd => "USD",
        }
    }
}

/// What an entry is, with the partners it names. An edit can't change a sale into an expense
/// or a payout: the contract ignores a version whose kind differs from the entry's first one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EntryKind {
    Sale { received_by: Name },
    Expense { paid_by: Name },
    /// `from` and `to` are always different partners. `settles_sale` is the sale it pays a cut of.
    Payout { from: Name, to: Name, settles_sale: Option<EntryId> },
}

impl EntryKind {
    pub fn label(self) -> &'static str {
        match self {
            EntryKind::Sale { .. } => "Sale",
            EntryKind::Expense { .. } => "Expense",
            EntryKind::Payout { .. } => "Payout",
        }
    }

    pub fn same_type(self, other: EntryKind) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

/// One full snapshot of an entry's fields. Every edit adds a new one based on the one it
/// changed. Who wrote it, and when, come from AIR's signed metadata, never from these fields.
/// Postcard encodes fields by position: only append new fields at the end.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EntryVersion {
    pub entry: EntryId,
    pub version: VersionId,
    /// `None` only for an entry's first version.
    pub base: Option<VersionId>,
    pub kind: EntryKind,
    pub amount: Amount,
    pub currency: Currency,
    /// When the sale, expense or payout happened.
    pub date: NaiveDate,
    pub note: Option<String>,
    /// Ignored for payouts.
    pub split: Split,
    pub void: bool,
    /// The `Instance::id` of the expense's `Receipt`. The contract drops it on a sale or payout.
    pub receipt: Option<Id>,
}

/// A partner's approval or dispute of one version of an entry.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Decision {
    pub entry: EntryId,
    pub version: VersionId,
    pub verdict: Verdict,
}

/// Postcard encodes variants by position: only append new variants, never insert or reorder.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Verdict {
    Approve,
    Dispute { reason: String },
}

/// Numbers typed or shown with two decimal places: cents of a dollar, or basis points of a
/// percent.
pub struct Hundredths;

impl Hundredths {
    /// "1,234.5" is 123,450. A leading "$" and grouping commas are skipped; more than two
    /// decimals, or anything else that isn't a digit, is `None`.
    pub fn parse(input: &str) -> Option<u64> {
        let digits = input.trim().trim_start_matches('$').replace(',', "");
        let (whole, fraction) = digits.split_once('.').unwrap_or((&digits, ""));
        let numeric = |part: &str| part.chars().all(|c| c.is_ascii_digit());
        if (whole.is_empty() && fraction.is_empty()) || fraction.len() > 2 { return None; }
        if !numeric(whole) || !numeric(fraction) { return None; }
        let whole = match whole { "" => 0, whole => whole.parse::<u64>().ok()? };
        let fraction = format!("{fraction:0<2}").parse::<u64>().ok()?;
        whole.checked_mul(100)?.checked_add(fraction)
    }

    /// "1,234.56", or "1234.56" without `grouped`.
    pub fn format(value: u128, grouped: bool) -> String {
        let whole = (value / 100).to_string();
        let whole = match grouped {
            false => whole,
            true => {
                let digits = whole.chars().rev().collect::<Vec<_>>();
                let groups = digits.chunks(3).map(|group| group.iter().rev().collect::<String>())
                    .collect::<Vec<_>>();
                groups.into_iter().rev().collect::<Vec<_>>().join(",")
            }
        };
        format!("{whole}.{:02}", value % 100)
    }
}
