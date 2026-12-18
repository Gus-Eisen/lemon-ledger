use chk::Context;
use chk::messages::Photo;
use ramp::prism::air::{Contract, Id, Instance, Metadata, Name};
use serde::{Deserialize, Serialize};

use std::collections::BTreeSet;

use super::{Entry, Ledger, Status};

/// One receipt photo. AIR hashes the init and the signer into the instance's location, so `id`
/// is random to give identical photos their own instances.
#[derive(Debug, Clone, Hash, Serialize, Deserialize)]
pub struct ReceiptInit {
    id: Id,
    /// The `Instance::id` of the ledger it belongs to.
    ledger: Id,
    photo: Photo,
}

/// A receipt photo in its own instance, shared with each partner of its ledger (spec 11.1).
/// An entry version points at it by `Instance::id`. Nothing changes after it's created.
#[derive(Debug, Clone, Hash, Serialize, Deserialize)]
pub struct Receipt {
    ledger: Id,
    photo: Photo,
}

impl Receipt {
    /// Asks AIR for receipt instances, which starts receiving the ones partners share.
    pub fn listen(ctx: &mut Context) { let _ = ctx.air.instances::<Receipt>().list(); }

    /// Makes a receipt instance for `ledger` and shares it with every other partner. Returns
    /// the id an entry version points at.
    pub fn create(ctx: &mut Context, ledger: &Instance<Ledger>, photo: Photo) -> Id {
        let init = ReceiptInit { id: Id::random(), ledger: ledger.id(), photo };
        let receipt = ctx.air.instances::<Receipt>().create(init);
        // AIR panics when an instance is shared with its own creator.
        let me = ctx.air.me();
        let partners = ledger.pending().partners();
        partners.into_iter().filter(|partner| *partner != me)
            .for_each(|partner| receipt.share(partner));
        receipt.id()
    }

    /// Shares every receipt this device holds for `ledger` with `partner`, who was just invited
    /// or added. AIR ignores an instance the receiver already holds.
    pub fn share_all(ctx: &mut Context, ledger: Id, partner: Name) {
        if partner == ctx.air.me() { return; }
        ctx.air.instances::<Receipt>().list().into_values()
            .filter(|receipt| receipt.pending().ledger == ledger)
            .for_each(|receipt| receipt.share(partner));
    }

    /// Catch-up for a share that never arrived, say after logging offline and closing the app:
    /// shares again the receipt of each of `me`'s expenses still pending, once per receipt in
    /// `resent`.
    pub fn resend(ledger: &Instance<Ledger>, receipts: &[Instance<Receipt>], me: Name, resent: &mut BTreeSet<Id>) {
        let state = ledger.pending().clone();
        let partners = state.partners().into_iter().filter(|partner| *partner != me)
            .collect::<Vec<_>>();
        for entry in Entry::all(&state) {
            let current = entry.current();
            let Some(id) = current.record().receipt else { continue };
            if entry.status() != Status::Pending || current.signer() != me || resent.contains(&id) {
                continue;
            }
            let Some(receipt) = receipts.iter().find(|receipt| receipt.id() == id) else { continue };
            partners.iter().for_each(|partner| receipt.share(*partner));
            resent.insert(id);
        }
    }

    /// The photo of receipt `id` from `receipts`, if it has arrived and belongs to `ledger`.
    pub fn find(receipts: &[Instance<Receipt>], ledger: Id, id: Id) -> Option<Photo> {
        let receipt = receipts.iter().find(|receipt| receipt.id() == id)?;
        let receipt = receipt.pending();
        (receipt.ledger == ledger).then(|| receipt.photo.clone())
    }
}

impl Contract for Receipt {
    type Init = ReceiptInit;
    type Message = ();
    type Result = ();

    fn id() -> Id { Id::hash("LemonReceiptV1") }

    fn init(init: ReceiptInit, _metadata: Metadata) -> Self { Receipt { ledger: init.ledger, photo: init.photo } }

    fn apply(&mut self, _message: (), _metadata: Metadata) {}
}
