//! Desktop entry point. Everything lives in the library so the same code is also the Android
//! `cdylib` that Rune's host loads through `JNI_OnLoad`.

fn main() {
    // One window per user: a later launch hands its arguments to the running process instead of
    // opening a second window. Headless runs (--snap / --tree / --script ...) skip the claim so
    // they stay usable beside a live window.
    if !rune::is_headless() && !rune::single_instance("dev.polygon.wallet") {
        return;
    }
    polygon_wallet::start();
    // Let a launch that arrived while this one was quitting start immediately instead of waiting
    // for the process to disappear (Windows/Linux; a no-op elsewhere).
    rune::release_instance();
}
