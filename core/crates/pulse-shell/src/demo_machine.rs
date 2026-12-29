//! A sample PC for the utilities: a battery and a paired mouse running low, a
//! few busy apps and a minute of network speeds. Nothing is read.
use pulse_native::machine::{
    Adapter, Battery, BluetoothNode, CpuTimes, Gpu, Machine, Memory, Process,
};

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;
/// Of the processors' time each look moves on by.
const STEP: u64 = 100_000_000;
/// Made-up apps: their number, parent, file, share of the processors, share of
/// the graphics processor and memory.
const APPS: [(u32, u32, &str, &str, f64, f64, u64); 6] = [
    (10, 1, "Code.exe", "Visual Studio Code", 0.14, 0., 2100),
    (20, 1, "msedge.exe", "Microsoft Edge", 0.05, 0.08, 900),
    (21, 20, "msedge.exe", "Microsoft Edge", 0.06, 0.21, 1400),
    (30, 1, "blender.exe", "Blender", 0.07, 0.38, 3200),
    (40, 1, "dwm.exe", "", 0.01, 0.05, 120),
    (50, 1, "node.exe", "", 0.09, 0., 640),
];

#[derive(Default)]
pub(crate) struct SampleMachine {
    looks: u64,
    counted: u64,
}

impl Machine for SampleMachine {
    fn battery(&mut self) -> Option<Battery> {
        Some(Battery {
            charge: Some(0.76),
            plugged_in: false,
            charging: false,
            seconds_left: Some(3 * 3600 + 20 * 60),
        })
    }

    fn cpu(&mut self) -> Option<CpuTimes> {
        self.looks += 1;
        // 42% busy between any two looks.
        Some(CpuTimes {
            idle: self.looks * STEP * 58 / 100,
            kernel: self.looks * STEP * 70 / 100,
            user: self.looks * STEP * 30 / 100,
        })
    }

    fn memory(&mut self) -> Option<Memory> {
        Some(Memory {
            total: 32 * GIB,
            available: 12 * GIB,
            low: Some(false),
        })
    }

    fn gpu(&mut self) -> Option<Gpu> {
        let adapter = "luid_0x00000000_0x0000d1ce_phys_0";
        Some(Gpu {
            engines: APPS
                .iter()
                .filter(|app| app.5 > 0.)
                .map(|app| {
                    let name = format!("pid_{}_{adapter}_eng_0_engtype_3D", app.0);
                    (name, app.5 * 100.)
                })
                .chain([(format!("pid_30_{adapter}_eng_5_engtype_Copy"), 6.)])
                .collect(),
            memory: vec![(adapter.to_owned(), 3 * GIB + 200 * MIB)],
        })
    }

    fn network(&mut self) -> Option<Vec<Adapter>> {
        self.counted += 1;
        Some(vec![Adapter {
            id: 1,
            down: self.counted * 1_850_000,
            up: self.counted * 96_000,
        }])
    }

    fn processes(&mut self) -> Vec<Process> {
        // Each has worked its share of the time that has passed.
        let passed = self.looks as f64 * STEP as f64;
        APPS.iter()
            .map(|(pid, parent, exe, name, share, _, memory)| Process {
                pid: *pid,
                parent: *parent,
                exe: (*exe).to_owned(),
                path: None,
                description: (!name.is_empty()).then(|| (*name).to_owned()),
                started: Some(u64::from(*pid)),
                busy: Some((passed * share) as u64),
                memory: Some(memory * MIB),
            })
            .collect()
    }

    fn bluetooth(&mut self) -> Vec<BluetoothNode> {
        [("MX Master 3S", "a", 15), ("WH-1000XM5", "b", 80)]
            .into_iter()
            .map(|(name, container, battery)| BluetoothNode {
                instance: format!("BTHLE\\DEV_{container}"),
                container: container.to_owned(),
                name: Some(name.to_owned()),
                battery: Some(battery),
                connected: Some(true),
            })
            .collect()
    }

    fn earlier_speeds(&self) -> Vec<(f64, f64)> {
        (0..59)
            .map(|at| {
                let at = f64::from(at);
                let wave = (at / 7.).sin().abs() + (at / 3.).cos().abs() / 3.;
                (wave * 900_000., wave * 90_000. + 20_000.)
            })
            .collect()
    }
}
