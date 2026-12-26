use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use ardia_engine::{CapturedImage, Reply};
use base64::Engine as _;

use crate::capture::ImageCopy;
use crate::capture::full_page::{PageBitmap, bitmap_of, decoded};

const CHILD: &str = "ARDIA_TEST_CAPTURE_MEMORY";
const NAME: &str = "platform::backend::capture_memory_tests::little_memory_costs_a_capture_its_bitmap_and_nothing_else";
const MB: usize = 1 << 20;
static LEFT_OUT: AtomicUsize = AtomicUsize::new(0);

struct CountsLeftOut;

impl log::Log for CountsLeftOut {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        let said = record.args().to_string();
        LEFT_OUT.fetch_add(said.contains("without a bitmap").into(), Relaxed);
    }

    fn flush(&self) {}
}

#[test]
fn little_memory_costs_a_capture_its_bitmap_and_nothing_else() {
    if std::env::var_os(CHILD).is_some() {
        return copy_with_little_memory();
    }
    let ran = std::process::Command::new(std::env::current_exe().expect("this test"))
        .args([NAME, "--exact", "--test-threads=1"])
        .env(CHILD, "1")
        .env("MALLOC_MMAP_THRESHOLD_", "131072")
        .env("MALLOC_ARENA_MAX", "1")
        .output()
        .expect("a second run of this test");
    let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let (out, err) = (said(&ran.stdout), said(&ran.stderr));
    assert!(ran.status.success(), "{}: {out}{err}", ran.status);
    assert!(out.contains("1 passed"), "{out}");
}

fn copy_with_little_memory() {
    log::set_logger(&CountsLeftOut).expect("no other logger");
    log::set_max_level(log::LevelFilter::Warn);
    let png = noise(1024, 2048);
    assert!((6 * MB..7 * MB).contains(&png.len()), "{}", png.len());

    let made: Vec<bool> = (4 * MB..9 * MB)
        .step_by(MB / 16)
        .map(|room| limited(room, || bitmap_of(&png).is_some()))
        .collect();
    assert!(
        made.is_sorted() && !made[0] && made[made.len() - 1],
        "{made:?}"
    );

    let kept: Vec<bool> = (8 * MB..20 * MB)
        .step_by(MB / 4)
        .map(|room| {
            let mut copy = pending(&png, bitmap_of(&png));
            limited(room, || {
                let item = copy.take_item().expect("the picture");
                let both = item.entries.len() == 2;
                let mut native: Vec<u8> = Vec::new();
                assert!(!both || native.try_reserve_exact(png.len()).is_ok());
                both
            })
        })
        .collect();
    assert!(
        kept.is_sorted() && !kept[0] && kept[kept.len() - 1],
        "{kept:?}"
    );

    let text = base64::engine::general_purpose::STANDARD.encode(&png);
    for room in (2 * MB..6 * MB).step_by(MB / 2) {
        let mut first = pending(&png, bitmap_of(&png));
        assert!(first.bitmap.is_some());
        let mut second = pending(&png, None);
        let copied = limited(room, || second.take_item().map(|item| item.entries.len()));
        assert_eq!(copied, Some(1), "the other bitmap gives way at {room}");
        let said = LEFT_OUT.load(Relaxed);
        assert_eq!(first.take_item().unwrap().entries.len(), 1);
        assert_eq!(LEFT_OUT.load(Relaxed), said + 1, "the log says why");
        assert!(limited(room, || second.take_item().is_none()), "{room}");

        let first = pending(&png, bitmap_of(&png));
        assert!(first.bitmap.is_some());
        let arrived = limited(room, || decoded(&text, false).is_some());
        assert!(arrived, "a capture arrives at {room}");
        assert!(limited(room, || decoded(&text, false).is_none()), "{room}");
    }

    let mut first = pending(&png, bitmap_of(&png));
    let mut second = pending(&png, bitmap_of(&png));
    assert_eq!(first.take_item().unwrap().entries.len(), 1);
    assert_eq!(second.take_item().unwrap().entries.len(), 2);
}

fn pending(png: &[u8], bitmap: Option<PageBitmap>) -> ImageCopy {
    ImageCopy {
        image: CapturedImage {
            width: 1024,
            height: 2048,
            png: png.to_vec(),
            copied: false,
        },
        bitmap,
        answer: Reply::channel().0,
    }
}

fn noise(width: u32, height: u32) -> Vec<u8> {
    let mut state = 1u32;
    let pixels: Vec<u8> = std::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as u8
    })
    .take((width * height * 3) as usize)
    .collect();
    let mut png = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut png),
        &pixels,
        width,
        height,
        image::ExtendedColorType::Rgb8,
    )
    .expect("encoded");
    png
}

fn limited<R>(room: usize, run: impl FnOnce() -> R) -> R {
    let sizes =
        String::from_utf8(std::fs::read("/proc/self/statm").expect("the size of this process"))
            .expect("numbers");
    let pages: usize = sizes.split(' ').next().unwrap().parse().expect("pages");
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
    let mut whole = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    assert_eq!(unsafe { libc::getrlimit(libc::RLIMIT_AS, &mut whole) }, 0);
    let small = libc::rlimit {
        rlim_cur: (pages * page + room) as libc::rlim_t,
        rlim_max: whole.rlim_max,
    };
    assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_AS, &small) }, 0);
    let result = run();
    assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_AS, &whole) }, 0);
    result
}
