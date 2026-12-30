//! What the raw figures mean: shares of time, speeds between two counts, which
//! process belongs to which app, which device nodes are one device, and how a
//! figure is written.
use pulse_native::machine::{Adapter, BluetoothNode, CpuTimes, Gpu, Process};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const LOW_BATTERY: f64 = 0.2;
/// A processor turns red from here.
pub const BUSY: f64 = 0.9;
pub const SHOWN_APPS: usize = 4;
pub const SHOWN_DEVICES: usize = 5;
/// The least share that is listed.
const LEAST_SHARE: f64 = 0.005;

/// How busy all the processors were between two looks. None when no time passed
/// or a count went back.
pub fn cpu_share(old: CpuTimes, new: CpuTimes) -> Option<f64> {
    let idle = new.idle.checked_sub(old.idle)?;
    let all = cpu_room(old, new)?;
    // The kernel's time includes the idle time.
    Some((all.saturating_sub(idle) as f64 / all as f64).clamp(0., 1.))
}

/// The time there was on all the processors together.
pub fn cpu_room(old: CpuTimes, new: CpuTimes) -> Option<u64> {
    let kernel = new.kernel.checked_sub(old.kernel)?;
    let user = new.user.checked_sub(old.user)?;
    kernel.checked_add(user).filter(|all| *all > 0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct GpuNow {
    pub busy: f64,
    /// Bytes in use on the adapter the figure is of.
    pub memory: Option<u64>,
    /// Each process's busiest engine.
    pub processes: HashMap<u32, f64>,
}

/// `pid_4_luid_0x00000000_0x0000C1B2_phys_0_eng_3_engtype_3D` as the process,
/// the adapter and the engine.
fn engine(name: &str) -> Option<(u32, &str, &str)> {
    let rest = name.strip_prefix("pid_")?;
    let (pid, rest) = rest.split_once('_')?;
    let at = rest.find("_eng_")?;
    let (adapter, engine) = (rest.get(..at)?, rest.get(at + 1..)?);
    Some((pid.parse().ok()?, adapter, engine))
}

/// Combined as Task Manager does: an engine's share is that of all processes on
/// it together, and the GPU is as busy as its busiest engine, not the average.
/// With two GPUs, the busier one. None until there is a share to go by.
pub fn gpu(sample: &Gpu) -> Option<GpuNow> {
    let mut engines: BTreeMap<(&str, &str), f64> = BTreeMap::new();
    let mut own: HashMap<(u32, &str, &str), f64> = HashMap::new();
    for (name, percent) in &sample.engines {
        let Some((pid, adapter, which)) = engine(name) else {
            continue;
        };
        if !percent.is_finite() || *percent < 0. {
            continue;
        }
        *engines.entry((adapter, which)).or_default() += percent / 100.;
        *own.entry((pid, adapter, which)).or_default() += percent / 100.;
    }
    let mut adapters: BTreeMap<&str, f64> = BTreeMap::new();
    for ((adapter, _), share) in engines {
        let busiest = adapters.entry(adapter).or_default();
        *busiest = busiest.max(share.min(1.));
    }
    let memory = |adapter: &str| {
        sample
            .memory
            .iter()
            .find(|(name, _)| name == adapter)
            .map(|(_, bytes)| *bytes)
    };
    // At rest, the one that holds the most.
    let (adapter, busy) = adapters
        .into_iter()
        .max_by(|(a, x), (b, y)| x.total_cmp(y).then_with(|| memory(a).cmp(&memory(b))))?;
    let mut processes: HashMap<u32, f64> = HashMap::new();
    for ((pid, _, _), share) in own {
        let busiest = processes.entry(pid).or_default();
        *busiest = busiest.max(share.min(1.));
    }
    Some(GpuNow {
        busy,
        memory: memory(adapter).filter(|bytes| *bytes > 0),
        processes,
    })
}

/// Bytes a second, down and up.
pub type Speed = (f64, f64);

/// None when a count went back, as after an adapter was replugged: what passed
/// cannot be known, so the sample is left out. An adapter that has just come
/// has no earlier count to go by.
pub fn speed(old: &[Adapter], new: &[Adapter], seconds: f64) -> Option<Speed> {
    if seconds.is_nan() || seconds <= 0. {
        return None;
    }
    let (mut down, mut up, mut counted) = (0u64, 0u64, false);
    for now in new {
        let Some(before) = old.iter().find(|before| before.id == now.id) else {
            continue;
        };
        down = down.saturating_add(now.down.checked_sub(before.down)?);
        up = up.saturating_add(now.up.checked_sub(before.up)?);
        counted = true;
    }
    counted.then_some((down as f64 / seconds, up as f64 / seconds))
}

/// The app a process is counted under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub name: String,
    /// The program whose icon stands for it. None where Windows did not tell.
    pub path: Option<String>,
}

/// The folder of a path, in lower case with one kind of separator.
fn folder(path: &str) -> Option<String> {
    let path = path.replace('/', "\\").to_lowercase();
    path.rsplit_once('\\').map(|(folder, _)| folder.to_owned())
}

/// A folder that is an app's own: not Windows' and not a drive or the folder
/// that all programs share.
fn own_folder(folder: &str) -> bool {
    let mut parts = folder.split('\\');
    let (_drive, first) = (parts.next(), parts.next());
    match first {
        None | Some("windows") => false,
        Some("program files" | "program files (x86)" | "programdata") => parts.next().is_some(),
        Some(_) => true,
    }
}

fn stem(exe: &str) -> &str {
    match exe
        .len()
        .checked_sub(4)
        .and_then(|at| exe.split_at_checked(at))
    {
        Some((stem, ending)) if ending.eq_ignore_ascii_case(".exe") && !stem.is_empty() => stem,
        _ => exe,
    }
}

/// Which app each process is counted under, so that a browser's helpers count
/// as the browser. The Mac's rule is the outermost `.app`; here it is the
/// highest process above whose own folder the program lies in. A WebView2
/// helper belongs to the app that shows the page.
pub fn owners(processes: &[Process]) -> HashMap<u32, Owner> {
    let by_pid: HashMap<u32, &Process> = processes.iter().map(|one| (one.pid, one)).collect();
    // A parent's number may have been given to a later process since.
    let parent = |child: &Process| {
        let found = by_pid.get(&child.parent).copied()?;
        let older = match (found.started, child.started) {
            (Some(found), Some(child)) => found <= child,
            _ => true,
        };
        (older && found.pid != child.pid).then_some(found)
    };
    let webview = |one: &Process| one.exe.eq_ignore_ascii_case("msedgewebview2.exe");
    processes
        .iter()
        .map(|process| {
            let mut seen = HashSet::from([process.pid]);
            let mut head = process;
            while webview(head) {
                match parent(head) {
                    Some(above) if seen.insert(above.pid) => head = above,
                    _ => break,
                }
            }
            if let Some(inside) = head.path.as_deref().and_then(folder) {
                let mut at = head;
                while let Some(above) = parent(at) {
                    if !seen.insert(above.pid) {
                        break;
                    }
                    at = above;
                    let Some(outer) = at.path.as_deref().and_then(folder) else {
                        continue;
                    };
                    let holds = inside == outer
                        || inside
                            .strip_prefix(outer.as_str())
                            .is_some_and(|rest| rest.starts_with('\\'));
                    if holds && own_folder(&outer) {
                        head = at;
                    }
                }
            }
            let name = head
                .description
                .clone()
                .unwrap_or_else(|| stem(&head.exe).to_owned());
            let owner = Owner {
                name,
                path: head.path.clone(),
            };
            (process.pid, owner)
        })
        .collect()
}

/// What one app takes: a share of a processor, or bytes of memory.
#[derive(Clone, Debug, PartialEq)]
pub struct Load {
    pub name: String,
    pub amount: f64,
    pub path: Option<String>,
}

/// The largest by app: a browser's many helpers are one.
pub fn top<'a>(least: f64, parts: impl IntoIterator<Item = (&'a Owner, f64)>) -> Vec<Load> {
    let mut sums: BTreeMap<&str, Load> = BTreeMap::new();
    for (owner, amount) in parts {
        let sum = sums.entry(&owner.name).or_insert_with(|| Load {
            name: owner.name.clone(),
            amount: 0.,
            path: None,
        });
        sum.amount += amount;
        if sum.path.is_none() {
            sum.path.clone_from(&owner.path);
        }
    }
    let mut loads: Vec<Load> = sums
        .into_values()
        .filter(|one| one.amount >= least)
        .collect();
    // By name where equal, so that the list does not jump about.
    loads.sort_by(|a, b| {
        b.amount
            .total_cmp(&a.amount)
            .then_with(|| a.name.cmp(&b.name))
    });
    loads.truncate(SHOWN_APPS);
    loads
}

/// Shares of all the processors, as the ring's figure is. `room` is the time
/// there was on all of them between the two looks.
pub fn processor(old: &[Process], new: &[Process], room: u64) -> Vec<Load> {
    if room == 0 {
        return Vec::new();
    }
    let owners = owners(new);
    let before: HashMap<u32, &Process> = old.iter().map(|one| (one.pid, one)).collect();
    top(
        LEAST_SHARE,
        new.iter().filter_map(|now| {
            let then = before.get(&now.pid)?;
            // A number given to another process would give a wrong figure.
            if then.started != now.started {
                return None;
            }
            let worked = now.busy?.checked_sub(then.busy?)?;
            Some((owners.get(&now.pid)?, worked as f64 / room as f64))
        }),
    )
}

pub fn graphics(processes: &[Process], shares: &HashMap<u32, f64>) -> Vec<Load> {
    let owners = owners(processes);
    top(
        LEAST_SHARE,
        shares
            .iter()
            .filter_map(|(pid, share)| Some((owners.get(pid)?, *share))),
    )
}

pub fn memory(processes: &[Process]) -> Vec<Load> {
    let owners = owners(processes);
    top(
        1.,
        processes
            .iter()
            .filter_map(|one| Some((owners.get(&one.pid)?, one.memory? as f64))),
    )
}

/// A connected mouse, keyboard or pair of earphones with a battery of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub name: String,
    pub charge: f64,
}

/// Windows' containers for the PC itself and for nothing.
fn no_device(container: &str) -> bool {
    container.is_empty()
        || container.chars().all(|c| c == '0')
        || container == "0000000000000000ffffffffffffffff"
}

/// One device for the nodes of one container, the emptiest first. Only one that
/// is connected and says how full it is: Windows keeps the last figure of a
/// device that has gone.
pub fn devices(nodes: &[BluetoothNode]) -> Vec<Device> {
    let mut containers: BTreeMap<&str, Vec<&BluetoothNode>> = BTreeMap::new();
    for node in nodes {
        if !no_device(&node.container) {
            containers.entry(&node.container).or_default().push(node);
        }
    }
    let mut devices: Vec<Device> = containers
        .values()
        .filter_map(|nodes| {
            let battery = nodes
                .iter()
                .find_map(|node| node.battery.filter(|percent| *percent <= 100))?;
            nodes
                .iter()
                .any(|node| node.connected == Some(true))
                .then_some(())?;
            // The device's own node has the name the user knows; a service's
            // ("… Hands-Free AG") comes second.
            let own = |node: &&&BluetoothNode| {
                let instance = node.instance.to_ascii_uppercase();
                instance.starts_with("BTHENUM\\DEV_") || instance.starts_with("BTHLE\\DEV_")
            };
            let name = nodes
                .iter()
                .filter(own)
                .find_map(|node| node.name.clone())
                .or_else(|| nodes.iter().find_map(|node| node.name.clone()))?;
            Some(Device {
                name,
                charge: f64::from(battery) / 100.,
            })
        })
        .collect();
    devices.sort_by(|a, b| {
        a.charge
            .total_cmp(&b.charge)
            .then_with(|| a.name.cmp(&b.name))
    });
    devices.truncate(SHOWN_DEVICES);
    devices
}

pub fn percent(share: f64) -> String {
    format!("{}%", (share * 100.).round() as i64)
}

/// At most `digits` decimals, trailing zeros left off, with the language's
/// decimal mark.
fn number(language: &str, value: f64, digits: usize) -> String {
    let mut text = format!("{value:.digits$}");
    if text.contains('.') {
        text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
    }
    if language == "ru" {
        text = text.replace('.', ",");
    }
    text
}

/// For the rail, where three figures and a letter have to do: "85K", "1.2M".
pub fn short_speed(language: &str, speed: f64) -> String {
    let mut value = speed.max(0.) / 1000.;
    let mut unit = 0;
    while value >= 999.5 && unit < 2 {
        value /= 1000.;
        unit += 1;
    }
    let digits = usize::from(unit > 0 && value < 9.95);
    let mut text = format!("{value:.digits$}");
    if language == "ru" {
        text = text.replace('.', ",");
    }
    text + ["K", "M", "G"][unit]
}

fn units(language: &str) -> [&'static str; 3] {
    if language == "ru" {
        ["КБ", "МБ", "ГБ"]
    } else {
        ["kB", "MB", "GB"]
    }
}

/// "85 kB", "1.2 MB": decimal units, as network speeds are counted. "%@/s" is
/// put round it by the caller.
pub fn network_bytes(language: &str, count: f64) -> String {
    let count = count.max(0.);
    let [kilo, mega, giga] = units(language);
    if count < 999_500. {
        format!("{} {kilo}", number(language, count / 1000., 0))
    } else if count < 999_950_000. {
        format!("{} {mega}", number(language, count / 1e6, 1))
    } else {
        format!("{} {giga}", number(language, count / 1e9, 2))
    }
}

/// "812 MB", "8.42 GB": binary units, as Windows counts memory.
pub fn memory_bytes(language: &str, count: u64) -> String {
    let [kilo, mega, giga] = units(language);
    let count = count as f64;
    let (kib, mib, gib) = (1024., 1024. * 1024., 1024. * 1024. * 1024.);
    if count < mib {
        format!("{} {kilo}", number(language, count / kib, 0))
    } else if count < 1000. * mib {
        format!("{} {mega}", number(language, count / mib, 0))
    } else {
        format!("{} {giga}", number(language, count / gib, 2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(idle: u64, kernel: u64, user: u64) -> CpuTimes {
        CpuTimes { idle, kernel, user }
    }

    #[test]
    fn processor_time_that_did_not_pass_or_went_back_gives_no_figure() {
        let old = times(100, 150, 50);
        // Kernel time includes idle time: 40 of 160 were idle.
        assert_eq!(cpu_share(old, times(140, 250, 110)), Some(0.75));
        assert_eq!(cpu_share(old, old), None);
        assert_eq!(cpu_share(old, times(90, 250, 110)), None);
        assert_eq!(cpu_share(old, times(140, 100, 110)), None);
    }

    fn engines(list: &[(u32, &str, &str, f64)]) -> Gpu {
        Gpu {
            engines: list
                .iter()
                .map(|(pid, adapter, engine, percent)| {
                    let name = format!("pid_{pid}_luid_0x0_0x{adapter}_phys_0_{engine}");
                    (name, *percent)
                })
                .collect(),
            memory: vec![
                ("luid_0x0_0xA_phys_0".into(), 1000),
                ("luid_0x0_0xB_phys_0".into(), 2000),
            ],
        }
    }

    #[test]
    fn a_gpu_is_as_busy_as_its_busiest_engine_over_all_processes() {
        let now = gpu(&engines(&[
            (1, "A", "eng_0_engtype_3D", 30.),
            (2, "A", "eng_0_engtype_3D", 25.),
            (1, "A", "eng_1_engtype_Copy", 40.),
            (3, "B", "eng_0_engtype_3D", 10.),
        ]))
        .unwrap();
        assert!((now.busy - 0.55).abs() < 1e-9);
        assert_eq!(now.memory, Some(1000));
        // A process's figure is its own busiest engine.
        assert!((now.processes[&1] - 0.4).abs() < 1e-9);
        assert!((now.processes[&2] - 0.25).abs() < 1e-9);
        // At rest, the adapter that holds the most.
        let rest = gpu(&engines(&[
            (1, "A", "eng_0_engtype_3D", 0.),
            (1, "B", "eng_0_engtype_3D", 0.),
        ]))
        .unwrap();
        assert_eq!(rest.memory, Some(2000));
        assert_eq!(gpu(&Gpu::default()), None);
        assert_eq!(gpu(&engines(&[(1, "A", "odd", 4.)])), None);
    }

    fn adapter(id: u64, down: u64, up: u64) -> Adapter {
        Adapter { id, down, up }
    }

    #[test]
    fn a_count_that_went_back_leaves_the_sample_out() {
        let old = [adapter(1, 1000, 500), adapter(2, 10, 10)];
        let new = [
            adapter(1, 3000, 700),
            adapter(2, 10, 10),
            adapter(3, 900, 9),
        ];
        // A new adapter has nothing to measure from.
        assert_eq!(speed(&old, &new, 2.), Some((1000., 100.)));
        assert_eq!(speed(&old, &[adapter(1, 500, 700)], 2.), None);
        assert_eq!(speed(&old, &[adapter(3, 1, 1)], 2.), None);
        assert_eq!(speed(&old, &new, 0.), None);
    }

    fn process(pid: u32, parent: u32, path: &str, description: &str) -> Process {
        Process {
            pid,
            parent,
            exe: path.rsplit('\\').next().unwrap().into(),
            path: (!path.is_empty()).then(|| path.to_owned()),
            description: (!description.is_empty()).then(|| description.to_owned()),
            started: Some(u64::from(pid)),
            busy: Some(0),
            memory: Some(1),
        }
    }

    #[test]
    fn helpers_are_counted_under_the_app_whose_folder_they_are_in() {
        let processes = [
            process(1, 0, r"C:\Windows\explorer.exe", "Windows Explorer"),
            process(
                10,
                1,
                r"C:\Program Files\Google\Chrome\Application\chrome.exe",
                "Google Chrome",
            ),
            process(
                11,
                10,
                r"C:\Program Files\Google\Chrome\Application\chrome.exe",
                "Renderer",
            ),
            process(
                12,
                10,
                r"C:\Program Files\Google\Chrome\Application\128.0\helper.exe",
                "Helper",
            ),
            // Started by Chrome, but an app of its own.
            process(13, 10, r"C:\Tools\viewer.exe", "Viewer"),
            process(20, 1, r"C:\Windows\System32\notepad.exe", "Notepad"),
            process(30, 1, r"C:\Apps\Mail\mail.exe", "Mail"),
            process(
                31,
                30,
                r"C:\Program Files (x86)\Edge\msedgewebview2.exe",
                "WebView2",
            ),
            process(
                32,
                31,
                r"C:\Program Files (x86)\Edge\msedgewebview2.exe",
                "WebView2",
            ),
            process(40, 1, r"C:\Apps\bare.exe", ""),
            // Its parent's number has been given to a younger process.
            process(5, 50, r"C:\Apps\Old\child.exe", "Child"),
            process(50, 1, r"C:\Apps\Old\parent.exe", "Young"),
        ];
        let owners = owners(&processes);
        let of = |pid: u32| owners[&pid].name.as_str();
        assert_eq!(of(11), "Google Chrome");
        assert_eq!(of(12), "Google Chrome");
        assert_eq!(of(13), "Viewer");
        assert_eq!(of(20), "Notepad");
        assert_eq!(of(32), "Mail");
        assert_eq!(of(40), "bare");
        assert_eq!(of(5), "Child");
    }

    #[test]
    fn the_list_adds_up_by_app_and_keeps_an_order_among_equals() {
        let owner = |name: &str| Owner {
            name: name.into(),
            path: None,
        };
        let (a, b, c, d, e, f) = (
            owner("a"),
            owner("b"),
            owner("c"),
            owner("d"),
            owner("e"),
            owner("f"),
        );
        let loads = top(
            0.005,
            [
                (&f, 0.001),
                (&b, 0.1),
                (&a, 0.1),
                (&c, 0.04),
                (&c, 0.08),
                (&d, 0.02),
                (&e, 0.01),
            ],
        );
        let names: Vec<_> = loads.iter().map(|load| load.name.as_str()).collect();
        assert_eq!(names, ["c", "a", "b", "d"]);
    }

    #[test]
    fn a_process_that_is_new_or_reused_has_no_share() {
        let mut old = process(1, 0, r"C:\Apps\A\a.exe", "A");
        old.busy = Some(100);
        let mut now = old.clone();
        now.busy = Some(350);
        let loads = processor(&[old.clone()], &[now.clone()], 1000);
        assert_eq!((loads[0].name.as_str(), loads[0].amount), ("A", 0.25));
        now.started = Some(99);
        assert!(processor(&[old.clone()], &[now.clone()], 1000).is_empty());
        now.started = old.started;
        now.busy = Some(50);
        assert!(processor(&[old], &[now], 1000).is_empty());
    }

    fn node(
        instance: &str,
        container: &str,
        battery: Option<u8>,
        connected: bool,
    ) -> BluetoothNode {
        BluetoothNode {
            instance: instance.into(),
            container: container.into(),
            name: Some(instance.into()),
            battery,
            connected: Some(connected),
        }
    }

    #[test]
    fn a_device_is_one_row_however_many_nodes_it_has() {
        let found = devices(&[
            // The service node has the figure, the device's own the name.
            node("BTHENUM\\{111e}_HF", "a", Some(70), false),
            node("BTHENUM\\DEV_A", "a", None, true),
            node("BTHLE\\DEV_B", "b", Some(15), true),
            // Gone, silent, and the PC itself.
            node("BTHLE\\DEV_C", "c", Some(50), false),
            node("BTHLE\\DEV_D", "d", None, true),
            node(
                "BTHLE\\DEV_E",
                "00000000000000000000000000000000",
                Some(50),
                true,
            ),
        ]);
        let rows: Vec<_> = found
            .iter()
            .map(|device| (device.name.as_str(), device.charge))
            .collect();
        assert_eq!(rows, [("BTHLE\\DEV_B", 0.15), ("BTHENUM\\DEV_A", 0.7)]);
    }

    #[test]
    fn figures_are_written_short() {
        assert_eq!(percent(0.426), "43%");
        for (speed, text) in [
            (0., "0K"),
            (85_000., "85K"),
            (999_400., "999K"),
            (999_600., "1.0M"),
            (1_240_000., "1.2M"),
            (12_400_000., "12M"),
            (2_000_000_000., "2.0G"),
        ] {
            assert_eq!(short_speed("en", speed), text);
        }
        assert_eq!(short_speed("ru", 1_240_000.), "1,2M");
        assert_eq!(network_bytes("en", 85_400.), "85 kB");
        assert_eq!(network_bytes("en", 1_250_000.), "1.2 MB");
        assert_eq!(network_bytes("en", 2_000_000.), "2 MB");
        assert_eq!(network_bytes("ru", 1_500_000.), "1,5 МБ");
        assert_eq!(memory_bytes("en", 812 << 20), "812 MB");
        assert_eq!(memory_bytes("en", 20 << 30), "20 GB");
        assert_eq!(memory_bytes("en", 8632 << 20), "8.43 GB");
    }
}
