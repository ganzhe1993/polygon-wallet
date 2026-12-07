use rune::Color;

pub fn lighten(c: Color, dark: bool) -> Color {
    let [l, a, b, alpha] = c.to_oklab();
    let step = if dark { 0.06 } else { -0.05 };
    Color::from_oklab([(l + step).clamp(0.0, 1.0), a, b, alpha])
}

