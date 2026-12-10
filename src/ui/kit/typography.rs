use rune::TextStyle;

pub const TITLE: TextStyle = TextStyle::new(21.0, 600.0);

pub const HEADING: TextStyle = TextStyle::new(16.0, 600.0);

pub const AMOUNT: TextStyle = TextStyle::new(16.0, 600.0);

/// A full-width button's label. The one style that is not in the reading scale: a button is a
/// control, and its label sits a point above `BODY` so it does not read as body copy.
pub const BUTTON: TextStyle = TextStyle::new(15.0, 600.0);

pub const BODY: TextStyle = TextStyle::new(14.0, 450.0);

pub const LABEL: TextStyle = TextStyle::new(13.0, 550.0);

pub const CAPTION: TextStyle = TextStyle::new(12.0, 450.0);

pub const MICRO: TextStyle = TextStyle::new(10.5, 600.0);

pub const MONO: TextStyle = TextStyle::new(12.5, 450.0).mono();

pub const BODY_LH: TextStyle = TextStyle::new(14.0, 450.0).lh(20.0);

pub const CAPTION_LH: TextStyle = TextStyle::new(12.0, 450.0).lh(17.0);

