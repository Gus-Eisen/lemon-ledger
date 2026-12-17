use chk::Context;
use ramp::prism::air::{Contract, Id, Instance, Metadata, Name};
use serde::{Deserialize, Serialize};

use super::Ledger;

/// Postcard encodes variants by position: only append new variants, never insert or reorder.
#[derive(Debug, Clone, Hash, Serialize, Deserialize)]
pub enum PrefsMessage {
    /// `ledger` is the ledger's `Instance::id`.
    SelectLedger { ledger: Id },
}

/// This user's private app state (spec 11.1 `LocalPrefs`). `init` is always `()`, so it's
/// the same instance every launch. It's never shared.
#[derive(Debug, Clone, Hash, Serialize, Deserialize)]
pub struct Prefs {
    owner: Name,
    selected: Option<Id>,
}

impl Prefs {
    /// The location is `hash((), signer)`, so this returns the existing prefs if there are any.
    pub fn open(ctx: &mut Context) -> Instance<Prefs> { ctx.air.instances::<Prefs>().create(()) }

    /// The ledger to show from `ledgers`: the one picked last if `me` can still open it
    /// (`Ledger::open_to`), else the newest one `me` can. Invitations aren't picked until
    /// joined.
    pub fn pick(&self, me: Name, ledgers: &[Instance<Ledger>]) -> Option<Instance<Ledger>> {
        let valid = ledgers.iter().filter(|ledger| ledger.pending().open_to(me))
            .collect::<Vec<_>>();
        let selected = valid.iter().find(|ledger| Some(ledger.id()) == self.selected);
        let newest = || valid.iter().max_by_key(|ledger| (ledger.pending().created(), ledger.id()));
        selected.or_else(newest).map(|ledger| (*ledger).clone())
    }
}

impl Contract for Prefs {
    type Init = ();
    type Message = PrefsMessage;
    type Result = ();

    fn id() -> Id { Id::hash("LemonPrefsV1") }

    fn init(_init: (), metadata: Metadata) -> Self { Prefs { owner: metadata.signer, selected: None } }

    /// Only the owner changes their own prefs.
    fn apply(&mut self, message: PrefsMessage, metadata: Metadata) {
        if metadata.signer != self.owner { return; }
        match message {
            PrefsMessage::SelectLedger { ledger } => self.selected = Some(ledger),
        }
    }
}
