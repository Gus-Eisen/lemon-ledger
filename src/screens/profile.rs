use chk::profiles::Profile;
use chk::{Action, ActionItem, Context, Display, Flow, Icons, Page, PageType, Root, Theme, Watch};
use ramp::prism::air::Instance;

/// The Profile tab: this user's AirName with Copy and a QR code, so a partner can add them by
/// pasting or scanning it.
pub struct ProfileScreen;

impl ProfileScreen {
    /// Rebuilds when this user's CHK profile changes.
    pub fn root(profile: Instance<Profile>) -> Root {
        Root::custom(Page::watching(
            Watch::contract(profile),
            |ctx: &mut Context, _theme: &Theme, profile| {
                let key = ctx.air.me().to_string();
                let username = profile.pending().username.clone();
                let qr_code = PageType::display_qr_code(
                    "My AirName", &key, "Scan to add me as a partner on Lemon Ledger.",
                    ctx.window.is_mobile,
                );
                let qr_code = Action::flow(Flow::new(vec![Page::Static(Box::new(qr_code))]));
                let actions = vec![
                    ActionItem::new_with_active(Action::copy(&key), "Copy", "Copied", Icons::Copy),
                    ActionItem::new(qr_code, "Display QR Code", Icons::QrCode),
                ];
                let items = vec![
                    Display::cta("My AirName", None, &key, actions),
                    Display::instructions(&format!(
                        "Give your AirName to a partner so they can add you to a ledger. Partners \
                         see the display name set in each ledger; until one is set, devices that \
                         know you show your profile name, {username}.",
                    )),
                ];
                PageType::root("Profile", vec![], items, None, None, None)
            },
        ))
    }
}
