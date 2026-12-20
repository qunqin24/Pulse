use crate::UsageProvider;
use pulse_model::ProviderId;

pub static ALL: &[&dyn UsageProvider] = &[];

pub fn lookup(id: ProviderId) -> Option<&'static dyn UsageProvider> {
    ALL.iter().copied().find(|p| p.meta().id == id)
}
