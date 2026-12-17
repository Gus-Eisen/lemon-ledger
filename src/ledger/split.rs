use ramp::prism::air::Name;
use serde::{Deserialize, Serialize};

use std::cmp::Reverse;
use std::collections::BTreeSet;

use super::{Amount, Hundredths};

/// How an entry's amount is divided between the partners. Postcard encodes variants by
/// position: only append new variants, never insert or reorder.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Split {
    /// The ledger's default split in effect on the entry's date.
    Default,
    /// The same share for every partner.
    Equal,
    /// A share for some or all partners; anyone left out gets nothing.
    Custom(Shares),
}

impl Split {
    pub fn label(&self) -> &'static str {
        match self {
            Split::Default => "Default",
            Split::Equal => "Equal",
            Split::Custom(_) => "Custom",
        }
    }

    /// Each of `partners`' share of `amount` in cents, in `partners` order: their weight's
    /// share rounded down, then the leftover cents one at a time to the largest weights, ties
    /// going to whoever comes first in `partners`. The shares always add up to `amount`.
    /// `default` is the ledger's default split on the entry's date.
    pub fn cents(&self, amount: Amount, default: &Shares, partners: &[Name]) -> Vec<(Name, u64)> {
        let weights = partners.iter().map(|partner| {
            let weight = match self {
                Split::Default => u64::from(default.get(*partner)),
                Split::Equal => 1,
                Split::Custom(shares) => u64::from(shares.get(*partner)),
            };
            (*partner, weight)
        }).collect::<Vec<_>>();
        let total = weights.iter().map(|(_, weight)| u128::from(*weight)).sum::<u128>();
        let amount = u128::from(amount.cents());
        let mut shares = weights.iter().map(|(partner, weight)| {
            let share = amount * u128::from(*weight) / total.max(1);
            (*partner, u64::try_from(share).unwrap_or(0))
        }).collect::<Vec<_>>();
        if total == 0 { return shares; }
        let given = shares.iter().map(|(_, share)| u128::from(*share)).sum::<u128>();
        // Each nonzero weight leaves less than a cent behind, so the leftover never reaches
        // a partner whose weight is zero.
        let leftover = usize::try_from(amount.saturating_sub(given)).unwrap_or(0);
        let mut order = weights.iter().enumerate()
            .map(|(index, (_, weight))| (Reverse(*weight), index))
            .collect::<Vec<_>>();
        order.sort();
        for (_, index) in order.into_iter().take(leftover) {
            if let Some((_, share)) = shares.get_mut(index) { *share += 1; }
        }
        shares
    }
}

/// Shares in basis points (hundredths of a percent), one per partner named.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Shares(Vec<(Name, u16)>);

impl Shares {
    pub fn new(shares: Vec<(Name, u16)>) -> Shares { Shares(shares) }

    pub fn names(&self) -> impl Iterator<Item = Name> + '_ { self.0.iter().map(|(name, _)| *name) }

    /// 0 for anyone not named.
    pub fn get(&self, name: Name) -> u16 {
        self.0.iter().find(|(named, _)| *named == name).map_or(0, |(_, points)| *points)
    }

    /// Each name once and in `partners`, adding up to exactly 10,000 (100%).
    pub fn fits(&self, partners: &[Name]) -> bool {
        let names = self.names().collect::<BTreeSet<_>>();
        let total = self.0.iter().map(|(_, points)| u32::from(*points)).sum::<u32>();
        names.len() == self.0.len() && names.iter().all(|name| partners.contains(name))
            && total == 10_000
    }

    /// `fits`, naming every one of `partners`: what a default split must do.
    pub fn covers(&self, partners: &[Name]) -> bool {
        self.fits(partners) && self.0.len() == partners.len()
    }

    /// "80/20": each of `partners`' percentage, in that order.
    pub fn label(&self, partners: &[Name]) -> String {
        partners.iter().map(|partner| Shares::number(self.get(*partner)))
            .collect::<Vec<_>>().join("/")
    }

    /// "80%" or "33.33%".
    pub fn percent(points: u16) -> String { format!("{}%", Shares::number(points)) }

    /// A typed percentage, "20" or "12.5", as basis points; `None` above 100.
    pub fn parse_percent(input: &str) -> Option<u16> {
        u16::try_from(Hundredths::parse(input)?).ok().filter(|points| *points <= 10_000)
    }

    /// "80/20" typed in partner order, one percentage per partner, adding up to 100.
    pub fn parse_list(input: &str, partners: &[Name]) -> Option<Shares> {
        let points = input.split('/').map(Shares::parse_percent).collect::<Option<Vec<_>>>()?;
        if points.len() != partners.len() { return None; }
        let shares = Shares(partners.iter().copied().zip(points).collect());
        shares.covers(partners).then_some(shares)
    }

    /// "80" or "33.33".
    fn number(points: u16) -> String {
        let text = Hundredths::format(u128::from(points), false);
        text.strip_suffix(".00").map_or(text.clone(), str::to_string)
    }
}
