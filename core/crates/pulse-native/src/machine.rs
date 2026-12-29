//! Raw figures about this PC, for the utilities on the rail. Nothing is judged
//! here: what a figure means is worked out by `pulse-shell`, where it can be
//! tested on any computer. All of it is read without administrator rights.

/// What the PC can supply at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Available {
    pub battery: bool,
    pub gpu: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Battery {
    /// 0 to 1. None while Windows does not say.
    pub charge: Option<f64>,
    pub plugged_in: bool,
    pub charging: bool,
    /// Until empty, on battery. Windows gives no time until full.
    pub seconds_left: Option<u64>,
}

/// The processors' time since the start, in one unit. `kernel` includes `idle`,
/// as `GetSystemTimes` has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTimes {
    pub idle: u64,
    pub kernel: u64,
    pub user: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    pub total: u64,
    pub available: u64,
    /// Windows' low-memory signal. None when it cannot be asked.
    pub low: Option<bool>,
}

/// Windows' "GPU Engine" and "GPU Adapter Memory" counters as they are, each
/// with its instance name. `engines` is empty until there are two collections.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gpu {
    /// Percent, by `pid_…_luid_…_phys_…_eng_…_engtype_…`.
    pub engines: Vec<(String, f64)>,
    /// Bytes, dedicated and shared added, by `luid_…_phys_…`.
    pub memory: Vec<(String, u64)>,
}

/// What a network adapter has carried since it came up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Adapter {
    pub id: u64,
    pub down: u64,
    pub up: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    /// The file's name, `chrome.exe`.
    pub exe: String,
    /// The full path, where Windows lets this user ask.
    pub path: Option<String>,
    /// The file's description, "Google Chrome".
    pub description: Option<String>,
    /// When it started, which tells a reused number apart.
    pub started: Option<u64>,
    /// Processor time, in 100 ns.
    pub busy: Option<u64>,
    /// Bytes of private working set, or of private commit on a Windows that
    /// does not say.
    pub memory: Option<u64>,
}

/// One device node of a Bluetooth device. A device has several.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BluetoothNode {
    pub instance: String,
    /// The same for every node of one device.
    pub container: String,
    pub name: Option<String>,
    /// Percent.
    pub battery: Option<u8>,
    pub connected: Option<bool>,
}

/// One PC, read on one thread.
pub trait Machine {
    fn battery(&mut self) -> Option<Battery>;
    fn cpu(&mut self) -> Option<CpuTimes>;
    fn memory(&mut self) -> Option<Memory>;
    /// None when the PC has no such counters.
    fn gpu(&mut self) -> Option<Gpu>;
    fn network(&mut self) -> Option<Vec<Adapter>>;
    fn processes(&mut self) -> Vec<Process>;
    fn bluetooth(&mut self) -> Vec<BluetoothNode>;
    /// Speeds from before this was started, newest last, as bytes a second down
    /// and up. Only sample data has any.
    fn earlier_speeds(&self) -> Vec<(f64, f64)> {
        Vec::new()
    }
}

/// This PC. Anywhere but on Windows it has nothing to say.
pub fn this_pc() -> Box<dyn Machine> {
    #[cfg(windows)]
    return Box::new(crate::win_machine::Pc::default());
    #[cfg(not(windows))]
    Box::new(Nothing)
}

/// Asked once, as it may take a moment.
pub fn available() -> Available {
    #[cfg(windows)]
    return crate::win_machine::available();
    #[cfg(not(windows))]
    Available::default()
}

#[cfg(not(windows))]
struct Nothing;

#[cfg(not(windows))]
impl Machine for Nothing {
    fn battery(&mut self) -> Option<Battery> {
        None
    }
    fn cpu(&mut self) -> Option<CpuTimes> {
        None
    }
    fn memory(&mut self) -> Option<Memory> {
        None
    }
    fn gpu(&mut self) -> Option<Gpu> {
        None
    }
    fn network(&mut self) -> Option<Vec<Adapter>> {
        None
    }
    fn processes(&mut self) -> Vec<Process> {
        Vec::new()
    }
    fn bluetooth(&mut self) -> Vec<BluetoothNode> {
        Vec::new()
    }
}
