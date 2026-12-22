use std::collections::BTreeSet;

const CPUINFO: &str = "/proc/cpuinfo";
const BOARD: &str = "/proc/device-tree/compatible";

const APPLE_CHIPS: [(&str, &str); 13] = [
    ("apple,t8103", "Apple M1"),
    ("apple,t6000", "Apple M1 Pro"),
    ("apple,t6001", "Apple M1 Max"),
    ("apple,t6002", "Apple M1 Ultra"),
    ("apple,t8112", "Apple M2"),
    ("apple,t6020", "Apple M2 Pro"),
    ("apple,t6021", "Apple M2 Max"),
    ("apple,t6022", "Apple M2 Ultra"),
    ("apple,t8122", "Apple M3"),
    ("apple,t6030", "Apple M3 Pro"),
    ("apple,t6031", "Apple M3 Max"),
    ("apple,t6032", "Apple M3 Ultra"),
    ("apple,t8132", "Apple M4"),
];

const CORES: [(&str, &str, &str); 22] = [
    ("0x41", "0xd03", "Cortex-A53"),
    ("0x41", "0xd05", "Cortex-A55"),
    ("0x41", "0xd07", "Cortex-A57"),
    ("0x41", "0xd08", "Cortex-A72"),
    ("0x41", "0xd09", "Cortex-A73"),
    ("0x41", "0xd0a", "Cortex-A75"),
    ("0x41", "0xd0b", "Cortex-A76"),
    ("0x41", "0xd0c", "Neoverse-N1"),
    ("0x41", "0xd40", "Neoverse-V1"),
    ("0x41", "0xd41", "Cortex-A78"),
    ("0x41", "0xd44", "Cortex-X1"),
    ("0x41", "0xd49", "Neoverse-N2"),
    ("0x41", "0xd4b", "Cortex-A78C"),
    ("0x41", "0xd4c", "Cortex-X1C"),
    ("0x41", "0xd4f", "Neoverse-V2"),
    ("0x41", "0xd80", "Cortex-A520"),
    ("0x41", "0xd81", "Cortex-A720"),
    ("0x41", "0xd85", "Cortex-X925"),
    ("0x41", "0xd87", "Cortex-A725"),
    ("0x51", "0x001", "Qualcomm Oryon"),
    ("0xc0", "0xac3", "Ampere-1"),
    ("0xc0", "0xac4", "Ampere-1a"),
];

pub(crate) fn read() -> Option<String> {
    let cpuinfo = std::fs::read(CPUINFO).ok()?;
    let board = std::fs::read(BOARD).unwrap_or_default();
    named(
        &String::from_utf8_lossy(&cpuinfo),
        &String::from_utf8_lossy(&board),
    )
}

fn named(cpuinfo: &str, board: &str) -> Option<String> {
    values(cpuinfo, "model name")
        .next()
        .map(str::to_owned)
        .or_else(|| apple_chip(board).map(str::to_owned))
        .or_else(|| arm_cores(cpuinfo))
}

fn values<'a>(cpuinfo: &'a str, key: &'static str) -> impl Iterator<Item = &'a str> {
    cpuinfo
        .lines()
        .filter_map(move |line| {
            let (name, value) = line.split_once(':')?;
            (name.trim_end() == key).then(|| value.trim())
        })
        .filter(|value| !value.is_empty())
}

fn apple_chip(board: &str) -> Option<&'static str> {
    board.split('\0').find_map(|id| {
        APPLE_CHIPS
            .iter()
            .find(|(known, _)| *known == id)
            .map(|(_, name)| *name)
    })
}

fn arm_cores(cpuinfo: &str) -> Option<String> {
    let cores: BTreeSet<String> = values(cpuinfo, "CPU implementer")
        .zip(values(cpuinfo, "CPU part"))
        .map(|(maker, part)| {
            CORES
                .iter()
                .find(|(known_maker, known_part, _)| *known_maker == maker && *known_part == part)
                .map_or_else(
                    || format!("ARM {maker}/{part}"),
                    |(_, _, name)| (*name).to_owned(),
                )
        })
        .collect();
    (!cores.is_empty()).then(|| cores.into_iter().collect::<Vec<_>>().join(" + "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arm(cores: &[(&str, &str)]) -> String {
        cores
            .iter()
            .enumerate()
            .map(|(at, (maker, part))| {
                format!(
                    "processor\t: {at}\nBogoMIPS\t: 48.00\nCPU implementer\t: {maker}\nCPU architecture: 8\nCPU variant\t: 0x1\nCPU part\t: {part}\nCPU revision\t: 1\n\n"
                )
            })
            .collect()
    }

    #[test]
    fn an_x86_processor_is_named_by_its_model_name() {
        let cpuinfo = "processor\t: 0\nvendor_id\t: GenuineIntel\nmodel\t\t: 142\nmodel name\t: Intel(R) Core(TM) i7-8565U CPU @ 1.80GHz\n\nprocessor\t: 1\nmodel name\t: Intel(R) Core(TM) i7-8565U CPU @ 1.80GHz\n";
        assert_eq!(
            named(cpuinfo, "").as_deref(),
            Some("Intel(R) Core(TM) i7-8565U CPU @ 1.80GHz")
        );
    }

    #[test]
    fn an_apple_chip_has_the_name_macos_gives_it() {
        let cores = arm(&[("0x61", "0x022"), ("0x61", "0x023")]);
        let on = |board| named(&cores, board);
        assert_eq!(
            on("apple,j313\0apple,t8103\0apple,arm-platform\0").as_deref(),
            Some("Apple M1")
        );
        assert_eq!(
            on("apple,j375d\0apple,t6002\0apple,arm-platform\0").as_deref(),
            Some("Apple M1 Ultra")
        );
    }

    #[test]
    fn other_arm_processors_are_named_by_each_kind_of_core_once() {
        let mixed = arm(&[
            ("0x41", "0xd0b"),
            ("0x41", "0xd05"),
            ("0x41", "0xd05"),
            ("0x41", "0xd0b"),
        ]);
        assert_eq!(
            named(&mixed, "radxa,rock-5b\0rockchip,rk3588\0").as_deref(),
            Some("Cortex-A55 + Cortex-A76")
        );
    }

    #[test]
    fn an_unknown_chip_sends_its_codes_and_never_the_boards_name() {
        assert_eq!(
            named(
                &arm(&[("0x61", "0x999")]),
                "someones,own-laptop\0apple,t9999\0"
            )
            .as_deref(),
            Some("ARM 0x61/0x999")
        );
    }

    #[test]
    fn nothing_readable_is_no_name() {
        assert_eq!(named("", ""), None);
        assert_eq!(named("model name\t:\nprocessor\t: 0\n", ""), None);
    }

    #[test]
    fn this_machine_has_a_name() {
        assert!(read().is_some_and(|name| !name.is_empty()));
    }
}
