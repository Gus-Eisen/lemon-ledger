use chk::profiles::Profile;
use chk::{App, Assets, ChkTheme, Color, Context, Icons, RootInfo, Theme};
use include_dir::include_dir;
use prism::drawable::Drawable;
use ramp::prism;

mod ledger;
pub use ledger::*;
mod screens;
pub use screens::*;

ramp::run!(LemonLedger);

pub struct LemonLedger;

impl prism::Application for LemonLedger {
    fn name() -> String { "Lemon Ledger".into() }

    fn new(ctx: &mut Context) -> impl Drawable {
        LemonLedger.build(ctx, Assets::new(vec![include_dir!("$CARGO_MANIFEST_DIR/resources")]))
    }
}

impl App for LemonLedger {
    fn roots(&self, ctx: &mut Context, theme: &Theme) -> Vec<RootInfo> {
        Receipt::listen(ctx);
        let prefs = Prefs::open(ctx);
        let (home, partners) = (HomeScreen::root(prefs.clone()), PartnersScreen::root(prefs));
        let profile = ProfileScreen::root(Profile::me(ctx));
        vec![
            RootInfo::icon(ctx, theme, Icons::Wallet, "Ledger", home),
            RootInfo::icon(ctx, theme, Icons::Group, "Partners", partners),
            RootInfo::icon(ctx, theme, Icons::Profile, "Profile", profile),
        ]
    }

    fn theme(&self) -> ChkTheme { ChkTheme::Dark(Color::from_hex("#F2C94C", 255)) }
}
