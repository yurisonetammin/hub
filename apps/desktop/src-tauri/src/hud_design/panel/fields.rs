use super::{Collection, Kind, Measure, Node, Panel};
use std::collections::HashSet;

impl Node {
    pub(super) fn validate_fields<'a>(
        &'a self,
        panel: Panel,
        slots: &mut HashSet<&'a str>,
        collection: Option<Collection>,
    ) -> Result<(), String> {
        let id = &self.id;
        let fail = |message: &str| Err(format!("Node {id} {message}."));
        if !field_text(&self.text, 160)
            || !field_text(&self.label, 80)
            || !field_text(&self.window, 100)
        {
            return fail("contains oversized, empty or invalid text");
        }
        if (self.kind == Kind::Grid) != self.columns.is_some()
            || self.columns.is_some_and(|n| !(1..=4).contains(&n))
        {
            return fail("needs columns between one and four only when it is a grid");
        }
        if (self.kind == Kind::Text) != self.text.is_some() {
            return fail("needs a text value only when it is a text control");
        }
        if (self.kind == Kind::Slot) != self.slot.is_some() {
            return fail("needs a slot name only when it is a slot");
        }
        if let Some(slot) = &self.slot {
            if collection.is_some()
                || !panel.slots().contains(&slot.as_str())
                || !slots.insert(slot)
            {
                return fail("uses an unavailable or repeated native slot");
            }
        }
        let daily = matches!(
            self.measure,
            Some(Measure::DailyTokens | Measure::DailyCost)
        );
        match self.kind {
            Kind::Metric if self.measure.is_none() || daily => {
                return fail("needs a metric measure")
            }
            Kind::Chart if !daily => return fail("needs daily_tokens or daily_cost"),
            Kind::Metric | Kind::Chart => {}
            _ if self.measure.is_some() => return fail("cannot define a measure"),
            _ => {}
        }
        if self.kind != Kind::Quota
            && (self.variant.is_some() || self.window.is_some() || self.remaining.is_some())
        {
            return fail("needs a quota control to specify a variant, window or remaining");
        }
        if self.agent.is_some() && !matches!(self.kind, Kind::Quota | Kind::Balance | Kind::Repeat)
        {
            return fail("needs a quota, balance or repeat control to filter by agent");
        }
        if (self.kind == Kind::Repeat) != self.collection.is_some()
            || self
                .limit
                .is_some_and(|limit| self.kind != Kind::Repeat || !(1..=12).contains(&limit))
            || (self.kind == Kind::Repeat && collection.is_some())
        {
            return fail(
                "needs a non-nested repeat collection with a limit between one and twelve",
            );
        }
        if (self.kind == Kind::Field) != self.field.is_some()
            || self
                .field
                .is_some_and(|field| !collection.is_some_and(|items| items.supports(field)))
        {
            return fail("needs a field supported by the containing repeat collection");
        }
        Ok(())
    }
}

fn field_text(value: &Option<String>, max: usize) -> bool {
    value.as_ref().is_none_or(|value| {
        !value.trim().is_empty()
            && value.chars().count() <= max
            && !value.chars().any(char::is_control)
    })
}
