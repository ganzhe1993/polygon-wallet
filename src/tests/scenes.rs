use super::*;
use super::testkit::*;

#[test]
fn every_screen_has_a_scene_that_renders() {
    let _locale = i18n::test_guard();
    for (name, scene) in SCENES {
        let mut state = State::with_fixtures();
        scene(&mut state);
        assert!(
            state.is_scene,
            "scene {name} must never persist its placeholder over real records"
        );
        let mut rt = rt(state);
        rt.frame(0.0);
        assert!(
            !rt.elements().is_empty(),
            "scene {name} rendered no elements"
        );
    }
    i18n::set_locale(0);
}
