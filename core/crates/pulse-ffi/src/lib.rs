//! Ownership boundary for the future UniFFI and C adapters.
//! No exported symbols or host callbacks until the Mac integration.
use pulse_platform::Env;

pub struct Core {
    pub env: Env,
    pub prices: pulse_engine::ModelPrices,
}

impl Core {
    pub fn new(env: Env) -> Self {
        Self {
            env,
            prices: Default::default(),
        }
    }
}
