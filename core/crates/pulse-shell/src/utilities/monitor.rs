//! Reads the figures while the rail is out, on a thread of its own, and with
//! them the apps behind the processors' shares; those behind the memory only
//! while its card is open.
use super::{
    Tool, rules,
    views::{BatteryNow, MemoryNow, State},
};
use crate::words::Words;
use pulse_native::machine::{Adapter, CpuTimes, Machine, Process};
use std::{
    sync::{
        Arc,
        mpsc::{self, RecvTimeoutError},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// The first processor figure needs two samples; this far apart, it is there
/// about when the rail has finished opening.
const FIRST: Duration = Duration::from_millis(500);

/// Makes a fresh look at the PC each time the reading starts over, so that no
/// share is an average of the time away.
pub type Factory = Box<dyn FnMut() -> Box<dyn Machine> + Send>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config {
    pub tools: Vec<Tool>,
    pub seconds: u64,
    pub language: &'static str,
}

/// What a share or a speed is measured from.
struct Sample {
    taken: Instant,
    cpu: Option<CpuTimes>,
    network: Option<Vec<Adapter>>,
    processes: Vec<Process>,
}

/// The reading itself, without the thread or the clock.
#[derive(Default)]
pub struct Monitor {
    config: Config,
    machine: Option<Box<dyn Machine>>,
    state: State,
    last: Option<Sample>,
    card: Option<Tool>,
}

impl Monitor {
    /// The settings changed. What was being read starts over.
    pub fn configure(&mut self, config: Config) {
        self.config = config;
        self.stop();
    }

    /// Nobody can see the rail. The curve and the lists would have a gap, so
    /// they go; the last figures stay for when it opens.
    pub fn stop(&mut self) {
        self.machine = None;
        self.last = None;
        self.state.speeds.clear();
        self.state.cpu_apps = None;
        self.state.gpu_apps = None;
        self.state.memory_apps = None;
    }

    pub fn start(&mut self, factory: &mut Factory, now: Instant) {
        self.stop();
        let machine = factory();
        self.state.slots = (60 / self.config.seconds.max(1)) as usize;
        if self.config.tools.contains(&Tool::Network) {
            self.state.speeds = machine.earlier_speeds();
            self.trim();
        }
        self.machine = Some(machine);
        self.read(now);
    }

    fn trim(&mut self) {
        let over = self.state.speeds.len().saturating_sub(self.state.slots);
        self.state.speeds.drain(..over);
    }

    /// The card that is open. The memory's list takes one reading, so it is
    /// there at once.
    pub fn open(&mut self, card: Option<Tool>) {
        let opened = card == Some(Tool::Memory) && self.card != card;
        self.card = card;
        if card != Some(Tool::Memory) {
            self.state.memory_apps = None;
        } else if opened && self.config.tools.contains(&Tool::Memory) {
            if let Some(machine) = &mut self.machine {
                self.state.memory_apps = Some(rules::memory(&machine.processes()));
            }
        }
    }

    pub fn read(&mut self, now: Instant) {
        let Some(machine) = &mut self.machine else {
            return;
        };
        let has = |tool| self.config.tools.contains(&tool);
        let state = &mut self.state;
        if has(Tool::Battery) {
            state.battery = machine.battery().map(|battery| BatteryNow {
                charge: battery.charge,
                plugged_in: battery.plugged_in,
                charging: battery.charging,
                seconds_left: battery.seconds_left,
            });
            state.devices = rules::devices(&machine.bluetooth());
        }
        if has(Tool::Memory) {
            state.memory = machine.memory().map(|memory| MemoryNow {
                used: memory.total.saturating_sub(memory.available),
                total: memory.total,
                low: memory.low,
            });
        }
        let gpu = if has(Tool::Gpu) {
            machine.gpu().and_then(|sample| rules::gpu(&sample))
        } else {
            None
        };
        let listed = has(Tool::Cpu) || has(Tool::Gpu);
        let memory_open = has(Tool::Memory) && self.card == Some(Tool::Memory);
        let sample = Sample {
            taken: now,
            cpu: (listed || has(Tool::Cpu)).then(|| machine.cpu()).flatten(),
            network: has(Tool::Network).then(|| machine.network()).flatten(),
            processes: if listed || memory_open {
                machine.processes()
            } else {
                Vec::new()
            },
        };
        if memory_open {
            state.memory_apps = Some(rules::memory(&sample.processes));
        }
        // The first look has nothing to measure from.
        if let Some(last) = &self.last {
            if has(Tool::Gpu) {
                state.gpu = gpu.as_ref().map(|gpu| (gpu.busy, gpu.memory));
                state.gpu_apps = gpu
                    .as_ref()
                    .map(|gpu| rules::graphics(&sample.processes, &gpu.processes));
            }
            if let (Some(old), Some(new)) = (last.cpu, sample.cpu) {
                if has(Tool::Cpu) {
                    state.cpu = rules::cpu_share(old, new);
                    state.cpu_apps = rules::cpu_room(old, new)
                        .map(|room| rules::processor(&last.processes, &sample.processes, room));
                }
            }
            if let (Some(old), Some(new)) = (&last.network, &sample.network) {
                let seconds = now.saturating_duration_since(last.taken).as_secs_f64();
                if let Some(speed) = rules::speed(old, new, seconds) {
                    state.speeds.push(speed);
                }
            }
        }
        self.last = Some(sample);
        self.trim();
    }

    pub fn message(&self) -> Option<String> {
        let words = Words::new(self.config.language);
        serde_json::to_string(&self.state.message(&words, &self.config.tools)).ok()
    }
}

enum Order {
    Configure(Config),
    Watch { on: bool, card: Option<Tool> },
}

/// The thread, which waits for nothing while nobody watches.
pub struct Reader {
    orders: Option<mpsc::Sender<Order>>,
    thread: Option<JoinHandle<()>>,
}

impl Reader {
    /// `tell` is given `{"tools":…}` on this thread, when something changed.
    pub fn start(mut factory: Factory, tell: Arc<dyn Fn(&str) + Send + Sync>) -> Option<Self> {
        let (orders, received) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("pulse-utilities".into())
            .spawn(move || {
                let mut monitor = Monitor::default();
                let mut watching = false;
                let mut next = Instant::now();
                let mut told = String::new();
                loop {
                    let order = if watching {
                        received.recv_timeout(next.saturating_duration_since(Instant::now()))
                    } else {
                        received.recv().map_err(|_| RecvTimeoutError::Disconnected)
                    };
                    let interval = Duration::from_secs(monitor.config.seconds.max(1));
                    match order {
                        Ok(Order::Configure(config)) => {
                            if config == monitor.config {
                                continue;
                            }
                            monitor.configure(config);
                            if watching {
                                monitor.start(&mut factory, Instant::now());
                                next = Instant::now() + FIRST;
                            }
                        }
                        Ok(Order::Watch { on: true, card }) => {
                            if !watching {
                                watching = true;
                                // The window may be new, so it is told again.
                                told.clear();
                                monitor.start(&mut factory, Instant::now());
                                next = Instant::now() + FIRST;
                            }
                            monitor.open(card);
                        }
                        Ok(Order::Watch { on: false, .. }) => {
                            watching = false;
                            monitor.stop();
                            continue;
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            monitor.read(Instant::now());
                            next = Instant::now() + interval;
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    if watching {
                        if let Some(text) = monitor.message().filter(|text| *text != told) {
                            tell(&text);
                            told = text;
                        }
                    }
                }
            })
            .ok()?;
        Some(Self {
            orders: Some(orders),
            thread: Some(thread),
        })
    }

    pub fn configure(&self, config: Config) {
        if let Some(orders) = &self.orders {
            // The thread ends only when this is dropped.
            let _ = orders.send(Order::Configure(config));
        }
    }

    pub fn watch(&self, on: bool, card: Option<Tool>) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(Order::Watch { on, card });
        }
    }
}

impl Drop for Reader {
    /// Nothing is told after this returns.
    fn drop(&mut self) {
        self.orders = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo_machine::SampleMachine;

    fn factory() -> Factory {
        Box::new(|| Box::new(SampleMachine::default()))
    }

    fn all() -> Monitor {
        let mut monitor = Monitor::default();
        monitor.configure(Config {
            tools: Tool::ALL.to_vec(),
            seconds: 3,
            language: "en",
        });
        monitor
    }

    #[test]
    fn shares_need_two_looks_and_the_lists_come_with_them() {
        let (mut monitor, mut factory) = (all(), factory());
        let began = Instant::now();
        monitor.start(&mut factory, began);
        // What is there at once, and what is not.
        assert!(monitor.state.battery.is_some() && monitor.state.memory.is_some());
        assert_eq!((monitor.state.cpu, monitor.state.gpu), (None, None));
        assert_eq!(monitor.state.cpu_apps, None);
        // The sample PC's minute, cut to what a minute holds at this interval.
        assert_eq!(monitor.state.speeds.len(), 20);
        monitor.read(began + Duration::from_secs(3));
        assert!((monitor.state.cpu.unwrap() - 0.42).abs() < 1e-6);
        assert!(monitor.state.gpu.is_some());
        assert!(!monitor.state.cpu_apps.as_ref().unwrap().is_empty());
        assert!(!monitor.state.gpu_apps.as_ref().unwrap().is_empty());
        monitor.read(began + Duration::from_secs(6));
        assert_eq!(monitor.state.speeds.len(), 20);
    }

    #[test]
    fn the_memory_is_listed_only_while_its_card_is_open() {
        let (mut monitor, mut factory) = (all(), factory());
        monitor.start(&mut factory, Instant::now());
        assert_eq!(monitor.state.memory_apps, None);
        monitor.open(Some(Tool::Memory));
        assert!(!monitor.state.memory_apps.as_ref().unwrap().is_empty());
        monitor.open(Some(Tool::Cpu));
        assert_eq!(monitor.state.memory_apps, None);
    }

    #[test]
    fn nothing_that_would_have_a_gap_is_kept_while_nobody_looks() {
        let (mut monitor, mut factory) = (all(), factory());
        let began = Instant::now();
        monitor.start(&mut factory, began);
        monitor.read(began + Duration::from_secs(3));
        monitor.stop();
        assert!(monitor.state.speeds.is_empty());
        assert_eq!(monitor.state.cpu_apps, None);
        // The last figure stays for when the rail comes out.
        assert!(monitor.state.cpu.is_some());
        monitor.read(began + Duration::from_secs(60));
        assert!(monitor.state.speeds.is_empty());
    }

    #[test]
    fn the_thread_tells_while_watched_and_is_silent_after_it_is_dropped() {
        let (sender, told) = mpsc::channel::<String>();
        let sender = std::sync::Mutex::new(sender);
        let reader = Reader::start(
            factory(),
            Arc::new(move |text| {
                sender.lock().unwrap().send(text.to_owned()).unwrap();
            }),
        )
        .unwrap();
        reader.configure(Config {
            tools: vec![Tool::Memory],
            seconds: 1,
            language: "en",
        });
        reader.watch(true, None);
        let first = told.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(first.starts_with("{\"tools\":{\"readings\":[{\"id\":\"memory\""));
        reader.watch(false, None);
        drop(reader);
        assert!(told.try_iter().all(|text| text.starts_with("{\"tools\":")));
    }
}
