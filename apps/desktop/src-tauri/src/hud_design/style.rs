use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Align {
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Style {
    color: Option<String>,
    background: Option<String>,
    border_color: Option<String>,
    radius: Option<u8>,
    padding: Option<u8>,
    gap: Option<u8>,
    width: Option<u16>,
    font_size: Option<u8>,
    bold: bool,
    align: Option<Align>,
    pub(super) col_span: Option<u8>,
    row_span: Option<u8>,
}

pub(super) fn valid_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value.as_bytes()[1..]
            .iter()
            .all(|byte| byte.is_ascii_hexdigit())
}

impl Style {
    pub(super) fn validate(&self, node: &str) -> Result<(), String> {
        for color in [&self.color, &self.background, &self.border_color]
            .into_iter()
            .flatten()
        {
            if !valid_color(color) {
                return Err(format!("Node {node} requires six-digit hex colors."));
            }
        }
        for (name, value, min, max) in [
            ("radius", self.radius, 0, 24),
            ("padding", self.padding, 0, 24),
            ("gap", self.gap, 0, 24),
            ("fontSize", self.font_size, 9, 32),
            ("colSpan", self.col_span, 1, 4),
            ("rowSpan", self.row_span, 1, 4),
        ] {
            if value.is_some_and(|value| !(min..=max).contains(&value)) {
                return Err(format!("Node {node} style {name} must be {min}–{max}."));
            }
        }
        if self.width.is_some_and(|value| !(24..=400).contains(&value)) {
            return Err(format!("Node {node} style width must be 24–400."));
        }
        Ok(())
    }
}
