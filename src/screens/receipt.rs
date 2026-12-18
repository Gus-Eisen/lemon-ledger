use chk::messages::Photo;
use chk::{
    Action, ActionItem, Bumper, Context, Display, Flow, Icons, ListItem, Offset, Page, PageType,
    Theme, Watcher,
};
use ramp::prism::air::{Id, Instance};
use ramp::prism::hardware::{Image, Picked};

use std::cell::RefCell;
use std::future::poll_fn;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Poll, Waker};

use crate::Receipt;

/// The receipt step, the receipt section of an entry and the full-size receipt page.
pub struct ReceiptScreen;

impl ReceiptScreen {
    /// The Receipt page of Log expense and of a receipt replaced on Edit. It follows `pick`:
    /// waiting while the photo library is open and the photo is prepared, then the photo
    /// attached (View, Choose another, Remove) or `without` when there's none. `done` is the
    /// bumper, hidden while waiting.
    pub fn step(pick: &ReceiptPick, without: &str, done: Bumper) -> Page {
        let without = without.to_string();
        Page::watching(pick.clone(), move |_ctx: &mut Context, _theme: &Theme, pick: ReceiptPick| {
            let state = pick.0.borrow();
            let waiting = match state.stage {
                Stage::Picking(_) => Some("Choose the receipt in your photo library."),
                Stage::Encoding(_) => Some("Preparing the photo..."),
                Stage::Idle | Stage::Cancelled | Stage::Failed => None,
            };
            if let Some(waiting) = waiting {
                let items = vec![Display::instructions(waiting)];
                return PageType::display("Receipt", items, None, Bumper::None, Offset::Center);
            }
            let note = match state.stage {
                Stage::Cancelled => Some("No new photo was chosen."),
                Stage::Failed => Some("That photo couldn't be opened. Choose another one."),
                _ => None,
            };
            let picking = pick.clone();
            let choose = Action::custom(move |ctx: &mut Context, _theme: &Theme| {
                picking.start(ctx);
            });
            let (title, about, actions) = match &state.photo {
                Some(photo) => {
                    let (width, height) = photo.size();
                    let view = Action::flow(Self::viewer(photo.clone()));
                    let removing = pick.clone();
                    let remove = Action::custom(move |_ctx: &mut Context, _theme: &Theme| {
                        removing.attach(None);
                    });
                    let actions = vec![
                        ActionItem::new(view, "View", Icons::Photos),
                        ActionItem::new(choose, "Choose another", Icons::Edit),
                        ActionItem::new(remove, "Remove", Icons::Close),
                    ];
                    ("Receipt attached", format!("A photo, {width} × {height} pixels."), actions)
                }
                None => {
                    let actions = vec![ActionItem::new(choose, "Choose a photo", Icons::Photos)];
                    ("No receipt", without.clone(), actions)
                }
            };
            let items = [
                Some(Display::confirmation_message(title)),
                Some(Display::instructions(&about)),
                note.map(Display::instructions),
                Some(Display::actions(actions, false)),
            ].into_iter().flatten().collect();
            PageType::display("Receipt", items, None, done.clone(), Offset::Center)
        })
    }

    /// Entry detail's Receipt section: a row opening the full-size receipt, or saying it
    /// hasn't arrived on this device yet.
    pub fn section(receipts: &[Instance<Receipt>], ledger: Id, receipt: Id) -> Display {
        let row = match Receipt::find(receipts, ledger, receipt) {
            Some(photo) => ListItem::plain("Receipt", "View", None, Some(Self::viewer(photo))),
            None => ListItem::plain("Receipt", "Not received yet", None, None),
        };
        Display::list(Some("Receipt"), vec![row], None)
    }

    /// The receipt fitted to the screen. Back returns to the page under it.
    pub fn viewer(photo: Photo) -> Flow {
        Flow::new(vec![Page::Static(Box::new(PageType::photo(photo, None)))])
    }
}

/// A receipt photo being chosen on one form. Clones share it: the Receipt page watches it, and
/// Review and saving read the photo from it.
#[derive(Clone, Default)]
pub struct ReceiptPick(Rc<RefCell<PickState>>);

impl ReceiptPick {
    /// Opens the photo library. The photo attached so far stays until a new one is ready.
    pub fn start(&self, ctx: &mut Context) {
        self.set(Stage::Picking(ctx.hardware.pick::<Image>()));
    }

    pub fn photo(&self) -> Option<Photo> { self.0.borrow().photo.clone() }

    fn attach(&self, photo: Option<Photo>) {
        self.0.borrow_mut().photo = photo;
        self.set(Stage::Idle);
    }

    /// Moves to `stage` and wakes the pages waiting for a change.
    fn set(&self, stage: Stage) {
        let wakers = {
            let mut state = self.0.borrow_mut();
            state.stage = stage;
            state.generation += 1;
            std::mem::take(&mut state.wakers)
        };
        wakers.into_iter().for_each(Waker::wake);
    }

    fn generation(&self) -> u64 { self.0.borrow().generation }

    /// Waits until the state is past `generation`.
    async fn changed(&self, generation: u64) {
        poll_fn(|context| {
            let mut state = self.0.borrow_mut();
            if state.generation != generation { return Poll::Ready(()); }
            if !state.wakers.iter().any(|waker| waker.will_wake(context.waker())) {
                state.wakers.push(context.waker().clone());
            }
            Poll::Pending
        }).await
    }
}

impl std::fmt::Debug for ReceiptPick {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("ReceiptPick") }
}

/// Each step moves the pick on once: the library returns a photo (or is cancelled), then the
/// photo is prepared (or can't be). Every clone of a page's watcher may wait on the same step;
/// only the first to finish it moves the state on.
impl Watcher for ReceiptPick {
    type Output = ReceiptPick;

    async fn next(&mut self) -> Option<()> {
        let (generation, stage) = {
            let state = self.0.borrow();
            (state.generation, state.stage.clone())
        };
        match stage {
            Stage::Picking(mut picked) => {
                let picked = picked.get().await;
                if self.generation() == generation {
                    match picked {
                        Ok(image) => self.set(Stage::Encoding(Encoding::start(image))),
                        Err(_) => self.set(Stage::Cancelled),
                    }
                }
            }
            Stage::Encoding(encoding) => {
                let photo = encoding.wait().await;
                if self.generation() == generation {
                    match photo {
                        Some(photo) => self.attach(Some(photo)),
                        None => self.set(Stage::Failed),
                    }
                }
            }
            Stage::Idle | Stage::Cancelled | Stage::Failed => self.changed(generation).await,
        }
        Some(())
    }

    fn get(&mut self, _ctx: &mut Context) -> ReceiptPick { self.clone() }
}

#[derive(Default)]
struct PickState {
    photo: Option<Photo>,
    stage: Stage,
    /// Counts changes, so a page waiting on an older state rebuilds.
    generation: u64,
    wakers: Vec<Waker>,
}

#[derive(Clone, Default)]
enum Stage {
    /// Nothing happening; `photo` is the result.
    #[default]
    Idle,
    /// The photo library is open.
    Picking(Picked<Image>),
    /// Turning the picked image into a JPEG `Photo`, off the UI thread.
    Encoding(Encoding),
    /// The library was closed without a photo.
    Cancelled,
    /// The picked image couldn't be turned into a photo.
    Failed,
}

/// `Photo::from_image` scales and JPEG-encodes a full-size image, which takes long enough to
/// stall the UI, so it runs on its own thread and wakes the page when done.
#[derive(Clone)]
struct Encoding(Arc<Mutex<Encoded>>);

impl Encoding {
    fn start(image: Image) -> Encoding {
        let encoding = Encoding(Arc::default());
        let done = encoding.0.clone();
        std::thread::spawn(move || {
            // A panic inside the encoder counts as a photo that couldn't be opened.
            let photo = catch_unwind(AssertUnwindSafe(|| Photo::from_image(&image))).ok().flatten();
            let wakers = {
                let mut encoded = done.lock().unwrap_or_else(PoisonError::into_inner);
                encoded.photo = Some(photo);
                std::mem::take(&mut encoded.wakers)
            };
            wakers.into_iter().for_each(Waker::wake);
        });
        encoding
    }

    async fn wait(&self) -> Option<Photo> {
        poll_fn(|context| {
            let mut encoded = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            match &encoded.photo {
                Some(photo) => Poll::Ready(photo.clone()),
                None => {
                    if !encoded.wakers.iter().any(|waker| waker.will_wake(context.waker())) {
                        encoded.wakers.push(context.waker().clone());
                    }
                    Poll::Pending
                }
            }
        }).await
    }
}

/// The encoder's result once it's done (`Some(None)` if it failed), and who's waiting for it.
#[derive(Default)]
struct Encoded {
    photo: Option<Option<Photo>>,
    wakers: Vec<Waker>,
}
