//! One model's page: Swift's `ModelSpendDetailView` and `ModelPriceGroup`.
use super::{Block, Field, Form, Press, Row, Said, Told, Total, cache_is_unreported, share};
use crate::money;
use pulse_engine::{
    prices::{CustomModelPrice, DefaultSource, ModelPrice, ModelPriceLookup},
    tokens::TokenCost,
};
use pulse_spend::ModelSpendSummary;

/// The four rates, as typed. None while one of them is not a figure, or the
/// input or output is missing.
pub fn typed_price(typed: &[String; 4]) -> Option<CustomModelPrice> {
    // The outer None is nonsense, the inner one an empty field.
    let read = |text: &String| -> Option<Option<f64>> {
        let text = text.trim().replace(',', ".");
        if text.is_empty() {
            return Some(None);
        }
        let figure = text.strip_prefix('$').unwrap_or(&text);
        let plain = figure.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        figure.parse().ok().filter(|_| plain).map(Some)
    };
    let [input, output, cache_read, cache_write] = typed;
    let price = CustomModelPrice {
        input: read(input)??,
        output: read(output)??,
        cache_read: read(cache_read)?,
        cache_write: read(cache_write)?,
    };
    price.is_valid().then_some(price)
}

fn as_typed(price: Option<CustomModelPrice>) -> [String; 4] {
    let text = |rate: Option<f64>| rate.map_or_else(String::new, money::plain);
    [
        text(price.map(|price| price.input)),
        text(price.map(|price| price.output)),
        text(price.and_then(|price| price.cache_read)),
        text(price.and_then(|price| price.cache_write)),
    ]
}

fn rates_of(price: &ModelPrice) -> CustomModelPrice {
    CustomModelPrice {
        input: price.input,
        output: price.output,
        cache_read: price.cache_read,
        cache_write: price.cache_write,
    }
}

impl Told<'_> {
    pub(super) fn model(&self, model: &ModelSpendSummary) -> Vec<Block> {
        let unreported = model.tally.as_ref().is_some_and(|t| t.reports_no_cache())
            || cache_is_unreported(model.agents.iter().map(|row| row.agent));
        let hours = model
            .hours
            .as_ref()
            .filter(|hours| !model.has_aggregate_timing && hours.values().any(|n| *n > 0));
        let mut blocks = vec![
            self.model_total(model),
            self.trends(model),
            self.model_kinds(model, unreported),
            self.hours(hours),
        ];
        if !model.agents.is_empty() {
            blocks.push(self.model_agents(model));
        }
        blocks.push(self.days(
            &model.days,
            unreported,
            model.unclassified_tokens > 0,
            false,
        ));
        blocks.push(self.price(model));
        blocks.push(Block {
            id: "notes",
            bare: true,
            notes: self.notes(
                model.uses_custom_price,
                model.has_partial_counts,
                false,
                model.has_aggregate_timing,
            ),
            ..Block::default()
        });
        blocks
    }

    fn model_total(&self, model: &ModelSpendSummary) -> Block {
        let cost = model.cost.map(TokenCost::total);
        let partial = model.unpriced_tokens > 0 || model.has_partial_counts;
        let mut lines = vec![self.count(model.tokens)];
        if cost.is_some() && model.unpriced_tokens > 0 {
            lines.push(Said {
                text: self.fill("%@ tokens unpriced", &[&self.short(model.unpriced_tokens)]),
                tip: Some(self.unpriced(model.unpriced_tokens)),
                quiet: true,
            });
        }
        let mut block = self.block("total", "Total");
        block.total = Some(Total {
            amount: match cost {
                Some(cost) => Said {
                    text: self.amount(cost),
                    tip: Some(self.exact(cost)),
                    quiet: false,
                },
                None => self.line("Estimate unavailable"),
            },
            note: cost.map(|_| {
                self.say(if partial {
                    "Partial estimate"
                } else {
                    "API estimate"
                })
            }),
            lines,
        });
        block.chart = self.day_chart(model.days.iter().map(|day| (day.date, day.tokens)));
        block.facts.push(self.fact(
            "Active days",
            self.count_of(model.active_days(), model.days.len().max(1)),
        ));
        if let Some(day) = model.busiest_day().filter(|day| day.tokens > 0) {
            let mut fact = self.fact(
                "Busiest",
                format!("{} · {}", self.day(day.date), self.short(day.tokens)),
            );
            fact.tip = Some(self.exact_tokens(day.tokens));
            block.facts.push(fact);
        }
        block
    }

    fn model_kinds(&self, model: &ModelSpendSummary, unreported: bool) -> Block {
        let mut block = self.block("kinds", "By kind");
        match &model.tally {
            Some(tally) => {
                block.rows = self.kind_rows(
                    tally,
                    model.unclassified_tokens,
                    model.cost,
                    model.unpriced_tokens,
                    unreported,
                );
            }
            None => block.message = Some(self.say("Token breakdown unavailable.")),
        }
        if model.cost.is_some() && model.unpriced_tokens > 0 {
            block.notes.push(Said {
                text: format!("* {}", self.say("Excludes unpriced tokens.")),
                tip: Some(self.unpriced(model.unpriced_tokens)),
                quiet: true,
            });
        }
        block
    }

    fn model_agents(&self, model: &ModelSpendSummary) -> Block {
        let mut block = self.block("agents", "By agent");
        block.rows = model
            .agents
            .iter()
            .map(|row| Row {
                icon: Some(row.agent.icon().unwrap_or("line-code").into()),
                name: row.agent.name().into(),
                note: Some(self.tokens(row.tokens)),
                share: Some(share(row.tokens, model.tokens)),
                figures: vec![self.cost(row.cost, row.unpriced_tokens)],
                ..Row::default()
            })
            .collect();
        block
    }

    /// The user's price, where every id behind the name has one.
    fn own_price(&self, model: &ModelSpendSummary) -> Option<CustomModelPrice> {
        let mut prices = model.raw_ids.iter().map(|id| self.custom.get(id));
        let first = prices.next()??;
        prices.all(|price| price.is_some()).then_some(first)
    }

    /// What it costs without a price of the user's: the maker's own rate, then
    /// that of a plan an agent used it through, then the maker's page.
    fn default_price(&self, model: &ModelSpendSummary) -> Option<(ModelPrice, DefaultSource)> {
        let mut lookup = ModelPriceLookup::new(self.published);
        let vendors = model
            .agents
            .iter()
            .filter_map(|row| row.agent.price_vendor())
            .map(Some)
            .chain([None]);
        for vendor in vendors {
            for id in &model.raw_ids {
                if let Some(found) = lookup.default_price(id, vendor) {
                    return Some(found);
                }
            }
        }
        None
    }

    fn price(&self, model: &ModelSpendSummary) -> Block {
        let own = self.own_price(model);
        let default = self.default_price(model);
        let used = own.or(default.as_ref().map(|(price, _)| rates_of(price)));
        let source = self.say(match (own, default) {
            (Some(_), _) => "Set by you. Every amount for this model uses it.",
            (None, Some((_, DefaultSource::ModelsDev))) => {
                "The published rate, from models.dev."
            }
            (None, Some((_, DefaultSource::MakerPage))) => {
                "The rate on the maker's own price page."
            }
            (None, None) => {
                "No published price, so its tokens are counted without money. Set one to price them."
            }
        });
        let press = |id: &str, name: &str| Press {
            id: id.into(),
            value: String::new(),
            name: self.say(name),
        };
        let mut block = self.block("price", "Price");
        let mut row = Row {
            icon: Some("line-currency-dollar".into()),
            name: self.say("Per million tokens"),
            note: Some(match used {
                Some(price) => format!("{}\n{source}", self.rates(price)),
                None => source,
            }),
            ..Row::default()
        };
        let Some(typed) = &self.look.typing else {
            if !model.raw_ids.is_empty() {
                row.buttons.push(press(
                    "typePrice",
                    if used.is_some() {
                        "Change…"
                    } else {
                        "Set a price…"
                    },
                ));
            }
            if own.is_some() {
                row.buttons.push(press("restoreModel", "Restore default"));
            }
            block.rows.push(row);
            return block;
        };
        block.rows.push(row);
        let field = |name: &str, needed: bool, value: &String| Field {
            name: self.say(name),
            note: (!needed).then(|| self.say("Optional")),
            value: value.clone(),
        };
        let [input, output, cache_read, cache_write] = typed;
        block.form = Some(Form {
            fields: vec![
                field("Input", true, input),
                field("Output", true, output),
                field("Cached", false, cache_read),
                field("Cache write", false, cache_write),
            ],
            note: self.say(if self.look.refused {
                "Enter the input and output prices as numbers."
            } else {
                "US dollars per million tokens. A cache rate left empty is charged at the input rate."
            }),
            cancel: press("cancelPrice", "Cancel"),
            save: press("savePrice", "Save"),
        });
        block
    }

    /// What the fields start out with.
    pub fn price_to_change(&self, model: &ModelSpendSummary) -> [String; 4] {
        as_typed(
            self.own_price(model)
                .or_else(|| Some(rates_of(&self.default_price(model)?.0))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_price_needs_both_rates() {
        let typed = |fields: [&str; 4]| typed_price(&fields.map(str::to_owned));
        let price = typed(["3", "$15", "0,3", ""]).unwrap();
        assert_eq!((price.input, price.output), (3., 15.));
        assert_eq!((price.cache_read, price.cache_write), (Some(0.3), None));
        assert!(typed(["0", "0", "", ""]).is_some());
        for refused in [
            ["", "15", "", ""],
            ["3", "", "", ""],
            ["3", "x", "", ""],
            ["-3", "15", "", ""],
            ["3", "inf", "", ""],
            ["3", "15", "1.2.3", ""],
        ] {
            assert!(typed(refused).is_none(), "{refused:?}");
        }
        assert_eq!(as_typed(Some(price)), ["3", "15", "0.3", ""]);
        assert_eq!(as_typed(None), ["", "", "", ""]);
    }
}
