use crate::{Instant, swift_date};
use chrono::TimeDelta;
use pulse_platform::{Env, Request, Storage};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};

pub type PriceTable = BTreeMap<String, ModelPrice>;
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPrice {
    pub input: f64,
    pub output: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_read: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tiers: Option<Vec<ContextTier>>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextTier {
    pub threshold: i64,
    #[serde(flatten)]
    pub rates: CustomModelPrice,
}
impl ContextTier {
    pub fn price(&self) -> ModelPrice {
        self.rates.as_price(None)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomModelPrice {
    pub input: f64,
    pub output: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_read: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<f64>,
}
impl CustomModelPrice {
    pub fn is_valid(self) -> bool {
        [
            self.input,
            self.output,
            self.cache_read.unwrap_or_default(),
            self.cache_write.unwrap_or_default(),
        ]
        .into_iter()
        .all(|n| n >= 0. && n.is_finite())
    }
    fn as_price(self, name: Option<String>) -> ModelPrice {
        ModelPrice {
            input: self.input,
            output: self.output,
            cache_read: self.cache_read,
            cache_write: self.cache_write,
            name,
            tiers: None,
        }
    }
    fn parse(v: &Value) -> Option<Self> {
        Some(Self {
            input: number(v.get("input")?)?,
            output: number(v.get("output")?)?,
            cache_read: v.get("cache_read").and_then(number),
            cache_write: v.get("cache_write").and_then(number),
        })
    }
}
pub(crate) fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_bool().map(|b| if b { 1. } else { 0. }))
}
impl ModelPrice {
    pub fn tier(&self, band: i64) -> Option<&ContextTier> {
        self.tiers
            .as_ref()?
            .iter()
            .filter(|t| t.threshold <= band)
            // Swift's `max(by:)` keeps the first of equal thresholds.
            .rev()
            .max_by_key(|t| t.threshold)
    }
    fn parse(v: &Value) -> Option<Self> {
        let cost = v.get("cost")?;
        let mut price = CustomModelPrice::parse(cost)?
            .as_price(v.get("name").and_then(Value::as_str).map(str::to_owned));
        let mut tiers = Vec::new();
        if let Some(entries) = cost
            .get("tiers")
            .and_then(Value::as_array)
            .filter(|a| a.iter().all(Value::is_object))
        {
            for entry in entries {
                let Some(t) = entry
                    .get("tier")
                    .filter(|t| t.get("type").and_then(Value::as_str) == Some("context"))
                else {
                    continue;
                };
                let Some(size) = t
                    .get("size")
                    .and_then(number)
                    .map(|s| s as i64)
                    .filter(|s| *s > 1)
                else {
                    continue;
                };
                if let Some(rates) = CustomModelPrice::parse(entry) {
                    tiers.push(ContextTier {
                        threshold: if size % 1000 == 1 { size - 1 } else { size },
                        rates,
                    });
                }
            }
        }
        if tiers.is_empty() {
            if let Some(rates) = cost
                .get("context_over_200k")
                .and_then(CustomModelPrice::parse)
            {
                tiers.push(ContextTier {
                    threshold: 200000,
                    rates,
                });
            }
        }
        tiers.sort_by_key(|t| t.threshold);
        price.tiers = (!tiers.is_empty()).then_some(tiers);
        Some(price)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CustomModelPrices(BTreeMap<String, CustomModelPrice>);
impl CustomModelPrices {
    const KEY: &'static str = "settings.customModelPrices";
    pub fn load(storage: &dyn Storage) -> Self {
        let mut prices: Self = storage
            .load(Self::KEY)
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        prices.0.retain(|k, p| !k.is_empty() && p.is_valid());
        prices
    }
    pub fn set(&mut self, ids: &[&str], price: Option<CustomModelPrice>) {
        if price.is_some_and(|p| !p.is_valid()) {
            return;
        }
        for &id in ids.iter().filter(|id| !id.is_empty()) {
            if let Some(p) = price {
                self.0.insert(id.into(), p);
            } else {
                self.0.remove(id);
            }
        }
    }
    /// The model ids with a price the user set, in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, CustomModelPrice)> {
        self.0.iter().map(|(id, price)| (id.as_str(), *price))
    }
    pub fn get(&self, id: &str) -> Option<CustomModelPrice> {
        self.0.get(id).copied()
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    pub fn save(&self, storage: &dyn Storage) -> bool {
        if self.0.is_empty() {
            return storage.save(Self::KEY, None);
        }
        serde_json::to_vec(self).is_ok_and(|b| storage.save(Self::KEY, Some(b)))
    }
    pub fn signature(&self) -> String {
        let rate = |v: Option<f64>| v.map_or_else(|| "-".to_string(), |x| format!("{x:?}"));
        self.0
            .iter()
            .map(|(k, p)| {
                format!(
                    "{k}={:?},{:?},{},{}",
                    p.input,
                    p.output,
                    rate(p.cache_read),
                    rate(p.cache_write)
                )
            })
            .collect::<Vec<_>>()
            .join(";")
    }
    pub fn applying(&self, table: &PriceTable) -> PriceTable {
        let mut lookup = ModelPriceLookup::new(table);
        let mut result = table.clone();
        for (id, p) in &self.0 {
            result.insert(
                id.clone(),
                p.as_price(lookup.price(id, None).and_then(|x| x.name)),
            );
        }
        result
    }
}

fn dotted(model: &str) -> String {
    let mut chars = model.chars().peekable();
    let mut digit = false;
    let mut out = String::new();
    while let Some(c) = chars.next() {
        out.push(
            if digit && c == '-' && chars.peek().is_some_and(|c| c.is_numeric()) {
                '.'
            } else {
                c
            },
        );
        digit = c.is_numeric();
    }
    out
}
pub fn aliases(mut model: &str) -> Vec<String> {
    let mut out = Vec::new();
    loop {
        let mut add = |s: String| {
            if s != model {
                out.push(s)
            }
        };
        if let Some(base) = model.strip_suffix("-build") {
            add(base.into());
        }
        for effort in ["-medium", "-high", "-extra-low", "-low", "-minimal"] {
            if let Some(base) = model.strip_suffix(effort) {
                add(base.into());
                add(dotted(base));
            }
        }
        add(dotted(model));
        if model.starts_with("gemini-") {
            for tag in ["-n", "-control", "-xpe", "-trial"] {
                if let Some(base) = model.strip_suffix(tag) {
                    add(base.into());
                }
            }
        }
        if let Some((base, suffix)) = model.rsplit_once('-') {
            if suffix
                .strip_suffix(['k', 'K', 'm', 'M'])
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            {
                add(base.into());
                model = base;
                continue;
            }
        }
        if model
            .strip_prefix('k')
            .is_some_and(|s| s.chars().all(|c| c.is_numeric() || c == 'p'))
        {
            add(format!("kimi-{}", model.replace('p', ".")));
        }
        break;
    }
    out
}
fn published(id: &str) -> Option<ModelPrice> {
    let (input, output, read, write, name) = match id {
        "swe-2" | "swe-2-max" => (3., 15., 0.3, 0., "SWE-2"),
        "swe-2.1" | "swe-2-1-xhigh" | "swe-2-1-max" => (2., 10., 0.2, 0., "SWE-2.1"),
        "swe-2-flash" | "swe-2-flash-max" => (0.1, 0.5, 0.01, 0.125, "SWE-2 Flash"),
        "swe-1.6" => (0.5, 2.5, 0.2, 0., "SWE-1.6"),
        "swe-1.7" | "swe-1-7-medium" => (0.5, 2.5, 0.2, 0., "SWE-1.7"),
        "swe-2-1-lightning"
        | "swe-2-1-low-lightning"
        | "swe-2-1-medium-lightning"
        | "swe-2-1-high-lightning"
        | "swe-2-1-xhigh-lightning"
        | "swe-2-1-max-lightning" => (5., 25., 0.5, 0., "SWE-2.1 Ultrafast"),
        _ => return None,
    };
    Some(ModelPrice {
        input,
        output,
        cache_read: Some(read),
        cache_write: Some(write),
        name: Some(name.into()),
        tiers: None,
    })
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DefaultSource {
    ModelsDev,
    MakerPage,
}
pub struct ModelPriceLookup<'a> {
    table: &'a PriceTable,
    folded: Option<HashMap<String, &'a ModelPrice>>,
    resolved: HashMap<(String, Option<String>), Option<ModelPrice>>,
}
impl<'a> ModelPriceLookup<'a> {
    pub fn new(table: &'a PriceTable) -> Self {
        Self {
            table,
            folded: None,
            resolved: HashMap::new(),
        }
    }
    pub fn price(&mut self, model: &str, vendor: Option<&str>) -> Option<ModelPrice> {
        if let Some(p) = self.table.get(model) {
            return Some(p.clone());
        }
        let key = (model.to_owned(), vendor.map(str::to_owned));
        if let Some(v) = self.resolved.get(&key) {
            return v.clone();
        }
        let answer = self.default_price(model, vendor).map(|(p, _)| p);
        self.resolved.insert(key, answer.clone());
        answer
    }
    pub fn default_price(
        &mut self,
        model: &str,
        vendor: Option<&str>,
    ) -> Option<(ModelPrice, DefaultSource)> {
        let folded = self.folded.get_or_insert_with(|| {
            let mut index = HashMap::new();
            for (id, p) in self.table {
                index.entry(id.to_lowercase()).or_insert(p);
            }
            index
        });
        let candidates = aliases(model);
        let ids = || std::iter::once(model).chain(candidates.iter().map(String::as_str));
        let find = |id: &str| {
            self.table
                .get(id)
                .or_else(|| folded.get(&id.to_lowercase()).copied())
        };
        let listed = ids().find_map(find).or_else(|| {
            let v = vendor?;
            find(&format!("{v}|{model}")).or_else(|| {
                candidates
                    .iter()
                    .find_map(|id| self.table.get(&format!("{v}|{id}")))
            })
        });
        if let Some(price) = listed {
            return Some((price.clone(), DefaultSource::ModelsDev));
        }
        if let Some(price) = ids().find_map(|id| published(&id.to_lowercase())) {
            return Some((price, DefaultSource::MakerPage));
        }
        // Last of all, the model a gateway was asked for, at its own rate:
        // `auto/deepseek-v4.1-flash` is `deepseek-v4.1-flash` (#152).
        let (_, bare) = model.rsplit_once('/')?;
        if bare.is_empty() {
            return None;
        }
        self.default_price(bare, vendor)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cache {
    #[serde(with = "swift_date")]
    fetched_at: Instant,
    prices: PriceTable,
}
#[derive(Default)]
struct Snapshot {
    cache: Option<Cache>,
    next: Option<Instant>,
}
#[derive(Default)]
pub struct ModelPrices(tokio::sync::Mutex<Snapshot>);
impl ModelPrices {
    const FILE: &'static str = "model-prices-5.json";
    pub fn table(root: &Value) -> Option<PriceTable> {
        let mut table = PriceTable::new();
        let models = |k: &str| root.get(k)?.get("models")?.as_object();
        for maker in [
            "anthropic",
            "openai",
            "xai",
            "moonshotai",
            "zhipuai",
            "minimax",
            "deepseek",
            "google",
            "xiaomi",
            "alibaba",
            "mistral",
            "meta",
        ] {
            for (id, m) in models(maker).into_iter().flatten() {
                if let Some(p) = ModelPrice::parse(m) {
                    table.entry(id.clone()).or_insert(p);
                }
            }
        }
        for vendor in ["opencode-go", "kilo", "cline-pass", "commandcode"] {
            let mut rows: Vec<_> = models(vendor).into_iter().flatten().collect();
            rows.sort_by_key(|(id, _)| (id.contains('/'), *id));
            for (id, m) in rows {
                let Some(price) = ModelPrice::parse(m) else {
                    continue;
                };
                for key in
                    std::iter::once(id.as_str()).chain(id.rsplit('/').find(|s| !s.is_empty()))
                {
                    if !table.contains_key(key) {
                        table
                            .entry(format!("{vendor}|{key}"))
                            .or_insert_with(|| price.clone());
                    }
                }
            }
        }
        (!table.is_empty()).then_some(table)
    }
    async fn download(env: &Env) -> Option<PriceTable> {
        let mut request = Request::get("https://models.dev/api.json");
        request.timeout = Duration::from_secs(30);
        let response = env.http.send(request).await.ok()?;
        if response.status != 200 {
            return None;
        }
        Self::table(&serde_json::from_slice(&response.body).ok()?)
    }
    pub async fn published_prices(&self, env: &Env) -> PriceTable {
        // One download owns the snapshot until both memory and disk are current.
        let mut state = self.0.lock().await;
        let now = env.clock.now();
        if state.cache.is_none() && state.next.is_none() {
            let load = |file: &str| serde_json::from_slice::<Cache>(&env.storage.load(file)?).ok();
            if let Some(cache) = load(Self::FILE) {
                state.next = cache.fetched_at.checked_add_signed(TimeDelta::days(1));
                state.cache = Some(cache);
            } else {
                state.cache = load("model-prices-4.json");
            }
        }
        if state.next.is_none_or(|at| now >= at) {
            if let Some(prices) = Self::download(env).await {
                let cache = Cache {
                    fetched_at: env.clock.now(),
                    prices,
                };
                state.next = cache.fetched_at.checked_add_signed(TimeDelta::days(1));
                if let Ok(bytes) = serde_json::to_vec(&cache) {
                    env.storage.save(Self::FILE, Some(bytes));
                }
                state.cache = Some(cache);
            } else {
                state.next = env.clock.now().checked_add_signed(TimeDelta::minutes(5));
            }
        }
        state
            .cache
            .as_ref()
            .map(|c| c.prices.clone())
            .unwrap_or_default()
    }
    pub async fn prices(&self, env: &Env) -> PriceTable {
        CustomModelPrices::load(env.storage.as_ref()).applying(&self.published_prices(env).await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // ContextTierPricingTests.parsed, priced, neverEarly
    #[test]
    fn tiers() {
        use crate::TokenTally;
        let mut price=ModelPrice::parse(&serde_json::json!({"cost":{"input":5,"output":30,
            "tiers":[{"input":10,"output":45,"cache_read":1,"tier":{"type":"context","size":272001}}]}})).unwrap();
        let tier = price.tier(272000).unwrap();
        assert_eq!(tier.threshold, 272000);
        assert_eq!(tier.rates.input, 10.);
        assert_eq!(tier.rates.cache_read, Some(1.));
        let tally = TokenTally {
            input: 1000000,
            ..Default::default()
        };
        let short = tally.clone().request(100000);
        let long = tally.clone().request(300000);
        assert_eq!(short.cost(&price), 5.);
        assert_eq!(long.cost(&price), 10.);
        let both = short + long;
        assert_eq!(both.cost(&price), 15.);
        price.tiers = None;
        assert_eq!(both.cost(&price), 10.);
        let odd = ModelPrice::parse(&serde_json::json!({"cost":{"input":1,"output":1,
            "tiers":[{"input":9,"output":9,"tier":{"type":"context","size":262144}}]}}))
        .unwrap();
        assert_eq!(tally.request(260000).cost(&odd), 1.);
    }
    // ModelPriceLookupTests.precedence
    #[test]
    fn precedence() {
        let maker = ModelPrice {
            input: 2.,
            output: 4.,
            cache_read: Some(1.),
            cache_write: Some(3.),
            name: Some("Maker".into()),
            tiers: None,
        };
        let plan = ModelPrice {
            input: 8.,
            output: 9.,
            name: Some("Plan".into()),
            ..Default::default()
        };
        let table = PriceTable::from([
            ("gpt-5.6-sol".into(), maker.clone()),
            ("MiniMax-M3".into(), maker.clone()),
            ("opencode-go|gpt-5-6-sol-medium".into(), plan.clone()),
            ("opencode-go|plan-only".into(), plan.clone()),
            ("kilo|plan-only".into(), maker.clone()),
            ("opencode-go|kimi-k3".into(), plan.clone()),
        ]);
        let mut lookup = ModelPriceLookup::new(&table);
        for _ in 0..3 {
            let go = Some("opencode-go");
            for (id, v, p) in [
                ("gpt-5.6-sol", None, Some(&maker)),
                ("gpt-5-6-sol-medium", go, Some(&maker)),
                ("MINIMAX-M3", None, Some(&maker)),
                ("plan-only", None, None),
                ("plan-only", go, Some(&plan)),
                ("PLAN-ONLY", go, Some(&plan)),
                ("plan-only", Some("kilo"), Some(&maker)),
                ("k3-256k", go, Some(&plan)),
                ("unpublished", go, None),
                // A gateway's route comes off last (#152).
                ("auto/k3-256k", go, Some(&plan)),
                ("auto/unpublished", go, None),
                ("auto/", go, None),
            ] {
                assert_eq!(lookup.price(id, v).as_ref(), p);
            }
        }
    }
    // CustomModelPriceTests.winsAndKeepsName
    #[test]
    fn custom() {
        let mut c = CustomModelPrices::default();
        c.set(
            &["swe-2-high", "unknown-y"],
            Some(CustomModelPrice {
                input: 9.,
                output: 9.,
                cache_read: None,
                cache_write: Some(1.),
            }),
        );
        let table = c.applying(&PriceTable::new());
        assert_eq!(
            table.get("swe-2-high").and_then(|p| p.name.as_deref()),
            Some("SWE-2")
        );
        assert_eq!(table.get("unknown-y").map(|p| p.output), Some(9.));
    }
}
